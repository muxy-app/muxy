use std::collections::BTreeMap;
use std::env;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use muxy_protocol::ErrorCode;
use muxy_terminal::pty::{Pty, PtySize, SpawnRequest};

use crate::error::ServerError;
use crate::settings::ServerSettings;

const TERMINAL_ENV: [(&str, &str); 3] = [
    ("TERM", "xterm-256color"),
    ("COLORTERM", "truecolor"),
    ("TERM_PROGRAM", "muxy"),
];

pub(crate) struct Shell {
    pub(crate) pty: Pty,
    #[cfg(windows)]
    pub(crate) job: crate::platform::windows::Job,
}

impl Shell {
    pub(crate) fn end(self) {
        let _ = self.pty.discard();
    }
}

#[derive(Debug, Default)]
pub(crate) struct Resume<'a> {
    pub(crate) token: Option<&'a str>,
    pub(crate) record: Option<&'a crate::resume::Record>,
}

pub(crate) fn spawn_shell(
    settings: &ServerSettings,
    integration: Option<&crate::ShellIntegration>,
    directory: &Path,
    size: PtySize,
    identity: (muxy_protocol::ServerIdentity, muxy_protocol::SessionId),
    extra: &BTreeMap<String, String>,
    resume: &Resume<'_>,
) -> Result<Shell, ServerError> {
    if !directory.is_dir() {
        return Err(ServerError::new(
            ErrorCode::BadPath,
            format!("{} is not a directory", directory.display()),
        ));
    }
    let program = resolve_shell(settings);
    let mut request = SpawnRequest {
        args: shell_arguments(&program),
        program,
        cwd: directory.to_path_buf(),
        env: environment(identity, extra),
        remove: Vec::new(),
        size,
    };
    request.env.retain(|(name, _)| !same_name(name, "SHELL"));
    request.env.push((
        OsString::from("SHELL"),
        request.program.clone().into_os_string(),
    ));
    if let Some(integration) = integration {
        integration.configure(&mut request, settings.shell_integration);
    }
    apply_resume(
        &mut request,
        resume,
        settings.shell_integration && integration.is_some(),
    );
    let pty = Pty::spawn(request).map_err(ServerError::spawn_failed)?;
    #[cfg(windows)]
    {
        let mut pty = pty;
        let job = pty
            .process_handle()
            .ok_or_else(|| std::io::Error::other("the shell has no process handle"))
            .and_then(|process| {
                let job = crate::platform::windows::Job::killed_on_drop()?;
                job.assign(process)?;
                Ok(job)
            });
        match job {
            Ok(job) => Ok(Shell { pty, job }),
            Err(error) => {
                let _ = pty.kill();
                let _ = pty.wait();
                Err(ServerError::spawn_failed(error))
            }
        }
    }
    #[cfg(unix)]
    Ok(Shell { pty })
}

fn apply_resume(request: &mut SpawnRequest, resume: &Resume<'_>, integrated: bool) {
    let variables = [
        crate::resume::TOKEN_VARIABLE,
        crate::resume::ARGV_VARIABLE,
        crate::resume::PARENT_VARIABLE,
    ];
    request
        .env
        .retain(|(name, _)| !variables.iter().any(|variable| same_name(name, variable)));
    request
        .remove
        .extend(variables.iter().map(|variable| OsString::from(*variable)));
    if let Some(token) = resume.token {
        request
            .env
            .push((crate::resume::TOKEN_VARIABLE.into(), token.into()));
    }
    let Some(record) = resume
        .record
        .filter(|_| integrated && resumes_in(&request.program))
    else {
        return;
    };
    request.env.push((
        crate::resume::ARGV_VARIABLE.into(),
        record.argv.join("\n").into(),
    ));
    request.env.push((
        crate::resume::PARENT_VARIABLE.into(),
        std::process::id().to_string().into(),
    ));
    if let Some(cwd) = &record.cwd {
        request.cwd.clone_from(cwd);
    }
}

fn resumes_in(shell: &Path) -> bool {
    cfg!(unix)
        && shell
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| matches!(name, "zsh" | "bash"))
}

fn shell_arguments(program: &Path) -> Vec<OsString> {
    #[cfg(unix)]
    {
        let _ = program;
        vec!["-l".into()]
    }
    #[cfg(windows)]
    {
        if crate::shell::is_powershell(program) {
            vec!["-NoLogo".into()]
        } else {
            Vec::new()
        }
    }
}

fn resolve_shell(settings: &ServerSettings) -> PathBuf {
    settings
        .default_shell
        .clone()
        .unwrap_or_else(crate::process::user_shell)
}

fn environment(
    identity: (muxy_protocol::ServerIdentity, muxy_protocol::SessionId),
    extra: &BTreeMap<String, String>,
) -> Vec<(OsString, OsString)> {
    let mut env: Vec<_> = env::vars_os()
        .filter(|(name, _)| inherited(name) && !extra.keys().any(|key| same_name(name, key)))
        .collect();
    env.extend(
        extra
            .iter()
            .map(|(key, value)| (OsString::from(key), OsString::from(value))),
    );
    env.retain(|(name, _)| {
        !same_name(name, "MUXY_SERVER_ID") && !same_name(name, "MUXY_SESSION_ID")
    });
    env.push(("MUXY_SERVER_ID".into(), identity.0.to_string().into()));
    env.push((
        "MUXY_SESSION_ID".into(),
        identity.1.get().to_string().into(),
    ));
    env.extend(
        TERMINAL_ENV
            .iter()
            .map(|(key, value)| (OsString::from(key), OsString::from(value))),
    );
    apply_utf8_locale(&mut env);
    env
}

fn inherited(name: &OsStr) -> bool {
    !(cfg!(windows) && same_name(name, "PATH"))
}

pub(crate) fn same_name(name: &OsStr, expected: &str) -> bool {
    if cfg!(windows) {
        name.eq_ignore_ascii_case(expected)
    } else {
        name == expected
    }
}

#[cfg(windows)]
pub(crate) fn exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| !metadata.is_dir())
}

const CHARSET_LOCALE_KEYS: [&str; 3] = ["LC_ALL", "LC_CTYPE", "LANG"];
const FALLBACK_UTF8_LOCALES: [&str; 2] = ["C.UTF-8", "en_US.UTF-8"];

fn apply_utf8_locale(env: &mut Vec<(OsString, OsString)>) {
    ensure_utf8_locale(env, system_locale().as_deref(), locale_installed);
}

fn ensure_utf8_locale(
    env: &mut Vec<(OsString, OsString)>,
    system: Option<&str>,
    installed: impl FnMut(&str) -> bool,
) {
    if locale_is_set(env) {
        return;
    }
    let Some(value) = preferred_utf8_locale(system, installed) else {
        return;
    };
    for (name, item) in env.iter_mut() {
        if is_charset_locale_key(name) && is_blank(item) {
            item.clear();
        }
    }
    set_env(env, "LANG", &value);
}

fn preferred_utf8_locale(
    system: Option<&str>,
    mut installed: impl FnMut(&str) -> bool,
) -> Option<String> {
    system
        .and_then(language_and_region)
        .map(|locale| format!("{locale}.UTF-8"))
        .into_iter()
        .chain(FALLBACK_UTF8_LOCALES.map(String::from))
        .find(|name| installed(name))
}

fn language_and_region(identifier: &str) -> Option<String> {
    let head = identifier.split(['@', '.']).next()?.trim();
    let mut subtags = head.split(['-', '_']);
    let language = subtags.next()?;
    let region = subtags.find(|subtag| !is_script(subtag))?;
    let valid = (2..=3).contains(&language.len())
        && language.bytes().all(|byte| byte.is_ascii_alphabetic())
        && (2..=3).contains(&region.len())
        && region.bytes().all(|byte| byte.is_ascii_alphanumeric());
    valid.then(|| format!("{language}_{region}"))
}

fn is_script(subtag: &str) -> bool {
    subtag.len() == 4 && subtag.bytes().all(|byte| byte.is_ascii_alphabetic())
}

fn locale_is_set(env: &[(OsString, OsString)]) -> bool {
    CHARSET_LOCALE_KEYS.iter().any(|key| {
        env.iter()
            .rev()
            .find(|(name, _)| name == key)
            .is_some_and(|(_, value)| !is_blank(value))
    })
}

fn is_charset_locale_key(name: &OsStr) -> bool {
    CHARSET_LOCALE_KEYS.iter().any(|key| name == *key)
}

fn is_blank(value: &OsStr) -> bool {
    value.to_str().is_some_and(|text| text.trim().is_empty())
}

fn set_env(env: &mut Vec<(OsString, OsString)>, key: &str, value: &str) {
    env.retain(|(name, _)| name != key);
    env.push((OsString::from(key), OsString::from(value)));
}

#[cfg(unix)]
#[allow(
    unsafe_code,
    reason = "the C library is the only authority on which locales it can load"
)]
fn locale_installed(name: &str) -> bool {
    let Ok(name) = std::ffi::CString::new(name) else {
        return false;
    };
    let locale =
        unsafe { libc::newlocale(libc::LC_CTYPE_MASK, name.as_ptr(), std::ptr::null_mut()) };
    if locale.is_null() {
        return false;
    }
    unsafe { libc::freelocale(locale) };
    true
}

#[cfg(windows)]
fn locale_installed(_name: &str) -> bool {
    false
}

fn system_locale() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let identifier = objc2_foundation::NSLocale::currentLocale()
            .localeIdentifier()
            .to_string();
        (!identifier.is_empty()).then_some(identifier)
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn last<'a>(env: &'a [(OsString, OsString)], name: &str) -> Option<&'a OsString> {
        env.iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    }

    #[test]
    fn inherited_resume_variables_never_reach_a_new_shell() {
        let record = crate::resume::Record {
            argv: vec!["claude".into(), "--resume".into(), "a b".into()],
            cwd: Some(PathBuf::from("/srv/project")),
        };
        let request = |program: &str| SpawnRequest {
            program: PathBuf::from(program),
            args: Vec::new(),
            cwd: PathBuf::from("/tmp"),
            env: pairs(&[
                ("OSC7577_TOKEN", "outer-terminal-token"),
                ("MUXY_RESUME_ARGV", "rm"),
                ("MUXY_RESUME_PARENT", "1"),
            ]),
            remove: Vec::new(),
            size: PtySize { cols: 80, rows: 24 },
        };
        let mut plain = request("/bin/zsh");
        apply_resume(&mut plain, &Resume::default(), true);
        assert_eq!(plain.env, []);
        assert_eq!(
            plain.remove,
            ["OSC7577_TOKEN", "MUXY_RESUME_ARGV", "MUXY_RESUME_PARENT"]
        );

        let mut resumed = request("/bin/zsh");
        apply_resume(
            &mut resumed,
            &Resume {
                token: Some("fresh"),
                record: Some(&record),
            },
            true,
        );
        assert_eq!(value(&resumed.env, "OSC7577_TOKEN"), Some("fresh"));
        assert_eq!(
            value(&resumed.env, "MUXY_RESUME_ARGV"),
            cfg!(unix).then_some("claude\n--resume\na b")
        );
        assert_eq!(
            resumed
                .env
                .iter()
                .filter(|(key, _)| key == "OSC7577_TOKEN")
                .count(),
            1
        );
        assert_eq!(
            resumed.cwd,
            PathBuf::from(if cfg!(unix) { "/srv/project" } else { "/tmp" })
        );

        for (program, integrated) in [("/usr/bin/fish", true), ("/bin/zsh", false)] {
            let mut other = request(program);
            apply_resume(
                &mut other,
                &Resume {
                    token: None,
                    record: Some(&record),
                },
                integrated,
            );
            assert!(other.env.is_empty(), "{program}");
            assert_eq!(other.cwd, PathBuf::from("/tmp"));
        }
    }

    #[test]
    fn requested_variables_replace_inherited_ones_but_not_muxys_own() {
        let session = muxy_protocol::SessionId::new(7).expect("non-zero");
        let extra = BTreeMap::from([
            ("PATH".to_owned(), "/proxy/bin".to_owned()),
            ("http_proxy".to_owned(), "http://proxy:8080".to_owned()),
            ("LC_ALL".to_owned(), "C".to_owned()),
            ("MUXY_SESSION_ID".to_owned(), "1".to_owned()),
            ("TERM".to_owned(), "dumb".to_owned()),
        ]);
        let env = environment(
            (muxy_protocol::ServerIdentity::from_u128(1), session),
            &extra,
        );
        assert_eq!(env.iter().filter(|(key, _)| key == "PATH").count(), 1);
        assert_eq!(last(&env, "PATH"), Some(&OsString::from("/proxy/bin")));
        assert_eq!(
            last(&env, "http_proxy"),
            Some(&OsString::from("http://proxy:8080"))
        );
        assert_eq!(last(&env, "LC_ALL"), Some(&OsString::from("C")));
        assert_eq!(last(&env, "MUXY_SESSION_ID"), Some(&OsString::from("7")));
        assert_eq!(last(&env, "TERM"), Some(&OsString::from("xterm-256color")));
    }

    fn pairs(values: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        values
            .iter()
            .map(|(key, value)| (OsString::from(*key), OsString::from(*value)))
            .collect()
    }

    fn value<'a>(env: &'a [(OsString, OsString)], key: &str) -> Option<&'a str> {
        env.iter()
            .rev()
            .find(|(name, _)| name == key)
            .and_then(|(_, item)| item.to_str())
    }

    fn chinese_installed(name: &str) -> bool {
        name == "zh_CN.UTF-8" || name == "C.UTF-8"
    }

    #[test]
    fn apple_locale_becomes_installed_utf8_locale() {
        assert_eq!(
            preferred_utf8_locale(Some("zh_CN"), chinese_installed).as_deref(),
            Some("zh_CN.UTF-8")
        );
        assert_eq!(
            preferred_utf8_locale(Some(" zh_CN.GB2312 "), chinese_installed).as_deref(),
            Some("zh_CN.UTF-8")
        );
        assert_eq!(
            preferred_utf8_locale(Some("en_US@rg=cnzzzz"), |name| name == "en_US.UTF-8").as_deref(),
            Some("en_US.UTF-8")
        );
        assert_eq!(
            preferred_utf8_locale(Some("zh-Hant_CN"), chinese_installed).as_deref(),
            Some("zh_CN.UTF-8")
        );
        assert_eq!(
            preferred_utf8_locale(Some("sr-Latn_RS"), |name| name == "sr_RS.UTF-8").as_deref(),
            Some("sr_RS.UTF-8")
        );
    }

    #[test]
    fn unknown_locale_uses_installed_c_utf8() {
        assert_eq!(
            preferred_utf8_locale(Some("../tmp"), |_| true).as_deref(),
            Some("C.UTF-8")
        );
        assert_eq!(
            preferred_utf8_locale(Some("zz_ZZ"), |name| name == "C.UTF-8").as_deref(),
            Some("C.UTF-8")
        );
        assert_eq!(
            preferred_utf8_locale(Some("zh-Hans"), chinese_installed).as_deref(),
            Some("C.UTF-8")
        );
        assert_eq!(
            preferred_utf8_locale(None, |name| name == "C.UTF-8").as_deref(),
            Some("C.UTF-8")
        );
        assert_eq!(preferred_utf8_locale(None, |_| false), None);
    }

    #[test]
    fn uninstalled_language_and_region_without_c_utf8_uses_en_us() {
        let mut env = pairs(&[("LANG", ""), ("LC_MESSAGES", "C")]);
        ensure_utf8_locale(&mut env, Some("en_UA"), |name| name == "en_US.UTF-8");
        assert_eq!(value(&env, "LANG"), Some("en_US.UTF-8"));
        assert_eq!(value(&env, "LC_MESSAGES"), Some("C"));
    }

    #[test]
    fn explicit_locale_is_preserved() {
        let mut posix = pairs(&[("LANG", "C"), ("TERM", "xterm-256color")]);
        ensure_utf8_locale(&mut posix, Some("zh_CN"), |_| true);
        assert_eq!(value(&posix, "LANG"), Some("C"));

        let mut utf8 = pairs(&[("LC_CTYPE", "en_US.UTF-8")]);
        ensure_utf8_locale(&mut utf8, Some("zh_CN"), |_| true);
        assert_eq!(value(&utf8, "LANG"), None);
        assert_eq!(value(&utf8, "LC_CTYPE"), Some("en_US.UTF-8"));

        let mut forced = pairs(&[("LC_ALL", "C"), ("LANG", "zh_CN.UTF-8")]);
        ensure_utf8_locale(&mut forced, Some("en_US"), |_| true);
        assert_eq!(value(&forced, "LC_ALL"), Some("C"));
        assert_eq!(value(&forced, "LANG"), Some("zh_CN.UTF-8"));
    }

    #[test]
    fn blank_locale_variables_are_replaced() {
        let mut env = pairs(&[
            ("LC_ALL", ""),
            ("LC_CTYPE", "   "),
            ("LANG", ""),
            ("LC_MESSAGES", "C"),
            ("TERM", "dumb"),
            ("http_proxy", "http://proxy:8080"),
        ]);
        ensure_utf8_locale(&mut env, Some("zh_CN"), chinese_installed);
        assert_eq!(value(&env, "LANG"), Some("zh_CN.UTF-8"));
        assert_eq!(value(&env, "LC_ALL"), Some(""));
        assert_eq!(value(&env, "LC_CTYPE"), Some(""));
        assert_eq!(value(&env, "LC_MESSAGES"), Some("C"));
        assert_eq!(value(&env, "http_proxy"), Some("http://proxy:8080"));
        assert_eq!(value(&env, "TERM"), Some("dumb"));
        assert_eq!(env.iter().filter(|(key, _)| key == "LANG").count(), 1);
    }

    #[test]
    fn missing_locale_stays_unset_when_nothing_is_installed() {
        let mut env = pairs(&[("PATH", "/usr/bin"), ("LANG", "")]);
        ensure_utf8_locale(&mut env, Some("zh_CN"), |_| false);
        assert_eq!(value(&env, "LANG"), Some(""));
        assert_eq!(value(&env, "PATH"), Some("/usr/bin"));
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn store_pwsh_alias_counts_as_an_existing_shell() {
        let Some(local) = env::var_os("LOCALAPPDATA") else {
            return;
        };
        let alias = PathBuf::from(local).join(r"Microsoft\WindowsApps\pwsh.exe");
        if std::fs::symlink_metadata(&alias).is_err() {
            return;
        }
        assert!(exists(&alias));
        assert!(std::fs::metadata(&alias).is_err() || alias.is_file());
    }

    #[test]
    fn sessions_read_path_from_the_registry_and_match_names_without_case() {
        assert!(!inherited(OsStr::new("Path")));
        assert!(inherited(OsStr::new("TEMP")));
        assert!(same_name(OsStr::new("shell"), "SHELL"));
        let session = muxy_protocol::SessionId::new(7).expect("non-zero");
        let extra = BTreeMap::from([("muxy_session_id".to_owned(), "1".to_owned())]);
        let env = environment(
            (muxy_protocol::ServerIdentity::from_u128(1), session),
            &extra,
        );
        let ids: Vec<_> = env
            .iter()
            .filter(|(name, _)| same_name(name, "MUXY_SESSION_ID"))
            .map(|(_, value)| value)
            .collect();
        assert_eq!(ids, [&OsString::from("7")]);
    }
}
