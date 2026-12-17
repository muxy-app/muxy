use super::{Effect, Effects, Msg, Quitting, S, Then, Win, tr};
use muxy_app_core::{ServerId, TabId};
use muxy_core::capability::Feature;
use muxy_desktop_core::{
    ai, cli_install,
    extensions::authoring::{self, AgentTask, CliPlan},
};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub(crate) struct Request {
    win: Win,
    tab: Option<TabId>,
    task: Option<Box<AgentTask>>,
    provider: &'static str,
    install: bool,
}

impl S {
    pub(in crate::state) fn choose_settings_agent(
        &mut self,
        win: Win,
        provider: &'static str,
        out: &mut Effects,
    ) {
        if let Some(reason) = self.capabilities.reason(Feature::CommandLineTool) {
            return self.fail(reason, out);
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let shell = self
                .local_settings
                .doc
                .as_ref()
                .and_then(|d| d.default_shell.as_ref())
                .map(|s| std::ffi::OsStr::from_bytes(&s.0).to_owned())
                .or_else(|| std::env::var_os("SHELL"));
            if shell.is_some_and(|s| !authoring::reads_launch_line(Path::new(&s))) {
                return self.fail(tr!("Agents start from sh, bash, zsh or fish. Change the default shell in Settings → Local Server, then try again."),out);
            }
        }
        let task = self.host.agent.take().map(Box::new);
        let tab = self.state.settings_tab().map(|(_, tab)| tab);
        if task.is_some() || tab.is_some() {
            out.push(Effect::PrepareAgent(Request {
                win,
                tab,
                task,
                provider,
                install: false,
            }));
        }
    }
}

impl Request {
    pub(in crate::state) fn prepare(self, path: &Path) -> Box<dyn FnOnce() -> Msg + Send> {
        let mut profile = path.to_owned();
        profile.pop();
        Box::new(move || {
            let result = self.command(&profile);
            Msg::SettingsAgentReady(self, result)
        })
    }

    fn command(&self, profile: &Path) -> Result<Option<(PathBuf, String)>, String> {
        let provider =
            ai::provider(self.provider).ok_or_else(|| tr!("Unknown provider").into_owned())?;
        let agent = provider
            .executable_path()
            .ok_or_else(|| tr!("%@ CLI is not installed", provider.name).to_string())?;
        let directory = if self.install {
            let path = cli_install::install().map_err(|e| e.to_string())?;
            path.parent().map(Path::to_owned)
        } else {
            let app = muxy_core::executable::current_path().map_err(|e| e.to_string())?;
            let tool = cli_install::installed_tool(&app).map_err(|e| e.to_string());
            let sibling = app.with_file_name("muxy");
            match authoring::plan_cli(
                tool,
                ai::find_program("muxy").as_deref(),
                ai::find_in_login_shell("muxy").as_deref(),
                (cfg!(debug_assertions) && sibling.is_file()).then_some(&sibling),
            ) {
                CliPlan::Ready(dir) => dir,
                CliPlan::Unavailable(error) => return Err(error),
                CliPlan::AskToInstall => return Ok(None),
            }
        };
        let settings = AgentTask::Settings {
            profile: profile.to_owned(),
        };
        let task = self.task.as_deref().unwrap_or(&settings);
        let root = if self.task.is_none() {
            profile.to_owned()
        } else if cfg!(test) {
            profile.join("extension-workspace")
        } else {
            muxy_core::dirs::extension_workspace().map_err(|e| e.to_string())?
        };
        let start = task.start(&root);
        let command = authoring::launch_line(
            provider,
            &agent,
            &start.prompt,
            directory.as_deref(),
            self.task.is_none().then_some(profile),
        );
        authoring::typed_safely(&command)?;
        task.prepare(&root)?;
        Ok(Some((start.directory, command)))
    }

    pub(in crate::state) fn finish(
        self,
        s: &mut S,
        result: Result<Option<(PathBuf, String)>, String>,
        out: &mut Effects,
    ) {
        if s.quitting != Quitting::Idle
            || self.task.is_none()
                && s.state
                    .settings_tab()
                    .is_none_or(|(_, tab)| Some(tab) != self.tab)
        {
            return;
        }
        let (directory, command) = match result {
            Err(error) => return s.fail(error, out),
            Ok(None) => {
                let dialog = muxy_ui_next::Dialog::confirm(
                    tr!("Install the muxy Command?"),
                    if self.task.is_some() {
                        tr!(
                            "Agents use the muxy command to work on extensions. Muxy will link it at ~/.local/bin/muxy."
                        )
                    } else {
                        tr!(
                            "Agents use the muxy command to change settings. Muxy will link it at ~/.local/bin/muxy."
                        )
                    },
                    tr!("Install and Continue"),
                    tr!("Cancel"),
                );
                return s.confirm(
                    self.win,
                    dialog,
                    Effect::PrepareAgent(Self {
                        install: true,
                        ..self
                    }),
                );
            }
            Ok(Some(start)) => start,
        };
        let title = self.task.map_or_else(
            || tr!("Muxy Settings").into_owned(),
            |task| task.start(&directory).title,
        );
        let local = ServerId::local();
        crate::state::transact(out, Then::Project(Some(local)), move |state| {
            let tab = state.open_home_tab(local)?;
            let pane = crate::state::tabs::new_pane(state)?;
            state.set_tab_title(tab, Some(title))?;
            state.plan_creation(pane, Some(&directory), None);
            state.set_startup_command(pane, &command)?;
            state.reveal_current_project();
            Ok(())
        });
        out.push(Effect::Preference("settings-agent", self.provider.into()));
    }
}

#[test]
fn settings_agent_requires_consent_and_the_original_settings_tab()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::{
        state::{messages::Answer, update},
        test_support::{Harness, stub_boot},
    };
    use muxy_app_core::AppState;
    use muxy_protocol::ServerPath;

    let mut state = AppState::bootstrap()?;
    let tab = state.show_settings_tab(None, "Settings")?;
    let req = Request {
        win: Win::Main,
        provider: "claude",
        tab: Some(tab),
        task: None,
        install: false,
    };
    let mut h = Harness::new(stub_boot(state));
    let s = &mut h.desktop.model;
    for answer in [Answer::Cancel, Answer::Confirm] {
        let install = matches!(answer, Answer::Confirm);
        update(s, Msg::SettingsAgentReady(req.clone(), Ok(None)));
        let id = s.windows[&Win::Main].prompts[0].0;
        let effects = update(s, Msg::Answer(Win::Main, id, answer));
        assert_eq!(
            effects
                .iter()
                .any(|e| matches!(e, Effect::PrepareAgent(r) if r.install)),
            install
        );
    }

    let profile = h.desktop.runner.state_path.with_file_name("profile");
    let ready = || {
        Msg::SettingsAgentReady(
            req.clone(),
            Ok(Some((profile.clone(), "launch-agent".to_owned()))),
        )
    };
    let mut h = h.into_headless((900., 600.), rune::Env::default());
    h.post(ready());
    h.frame(std::time::Duration::ZERO);
    let mut state = h.rt.state.model.state.clone();
    let pane = state.window().active_pane.ok_or("no pane")?;
    assert_eq!(
        state.current_project_id(),
        Some(state.home_project(ServerId::local()).ok_or("no home")?.id)
    );
    assert_eq!(state.startup_command(pane), Some("launch-agent"));
    assert_eq!(
        state.prepare_creation(pane, Path::new("/fallback")),
        ServerPath::from(profile.as_path())
    );
    let mut h = Harness::new(stub_boot(AppState::bootstrap()?));
    assert!(
        !update(&mut h.desktop.model, ready())
            .iter()
            .any(|e| matches!(e, Effect::Save(..)))
    );
    Ok(())
}

#[test]
fn extension_install_continues_only_the_approved_task() -> Result<(), Box<dyn std::error::Error>> {
    use crate::{
        state::{messages::Answer, update},
        test_support::{Harness, stub_boot},
    };
    let mut h = Harness::new(stub_boot(muxy_app_core::AppState::bootstrap()?));
    let s = &mut h.desktop.model;
    for answer in [Answer::Cancel, Answer::Confirm] {
        let request = Request {
            win: Win::Main,
            tab: None,
            task: Some(Box::new(AgentTask::Create)),
            provider: "codex",
            install: false,
        };
        update(s, Msg::SettingsAgentReady(request, Ok(None)));
        let id = s.windows[&Win::Main].prompts[0].0;
        let approved = matches!(answer, Answer::Confirm);
        let effects = update(s, Msg::Answer(Win::Main, id, answer));
        assert_eq!(effects.iter().any(|e|matches!(e,Effect::PrepareAgent(r) if r.install&&r.task.as_deref()==Some(&AgentTask::Create))),approved);
    }
    Ok(())
}
