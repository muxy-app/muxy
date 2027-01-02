#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::float_cmp,
    reason = "Tests fail immediately on fixture errors and compare exact parsed values"
)]
use super::*;
use serde_json::json;
use std::fs;

fn package(root: &Path, name: &str) {
    fs::create_dir_all(root).unwrap();
    fs::write(root.join("index.html"), "<!doctype html>").unwrap();
    fs::write(root.join("package.json"),json!({"name":name,"version":"1.0.0","muxy":{"permissions":["files:read","panels:write"],"tabTypes":[{"id":"editor","title":"Editor","entry":"index.html"}],"commands":[{"id":"open","title":"Open","action":{"kind":"openTab","tabType":"editor"}}]}}).to_string()).unwrap();
}

#[test]
fn unpacked_packages_require_explicit_enable_and_unload_keeps_sources() {
    let profile = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    package(&source.path().join("dist"), "files");
    let mut registry = Registry::load(profile.path());
    assert_eq!(registry.load_unpacked(source.path()).unwrap().name, "files");
    assert!(registry.enabled("files").is_none());
    assert!(registry.load_unpacked(source.path()).is_err());
    registry.set_enabled("files", true).unwrap();
    let mut restored = Registry::load(profile.path());
    assert!(restored.enabled("files").is_some());
    restored.remove("files").unwrap();
    assert!(source.path().join("dist/package.json").is_file());
    assert!(Registry::load(profile.path()).extensions.is_empty());
}

#[cfg(windows)]
#[test]
fn extension_folders_are_paths_windows_programs_accept() {
    let profile = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    package(source.path(), "files");
    package(
        &Registry::empty(profile.path()).directory().join("notes"),
        "notes",
    );
    let accepted = |path: &Path| !path.to_string_lossy().starts_with(r"\\?\");
    let mut registry = Registry::load(profile.path());
    let installed = &registry.extensions["notes"];
    assert!(accepted(&installed.directory));
    assert!(accepted(&installed.resource("index.html").unwrap()));
    registry.load_unpacked(source.path()).unwrap();
    assert!(accepted(registry.source_folder("files").unwrap()));
    let device_name = source.path().canonicalize().unwrap().join("aux.js");
    fs::write(device_name, "").unwrap();
    registry.extensions["files"].resource("aux.js").unwrap();

    fs::write(
        profile.path().join("extension-folders.json"),
        json!({"files": source.path().canonicalize().unwrap()}).to_string(),
    )
    .unwrap();
    let restored = Registry::load(profile.path());
    assert!(accepted(restored.source_folder("files").unwrap()));
}

#[test]
fn reloading_replaces_old_load_errors_instead_of_piling_them_up() {
    let profile = tempfile::tempdir().unwrap();
    let broken = Registry::load(profile.path()).directory().join("broken");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("package.json"), "not json").unwrap();
    let mut registry = Registry::load(profile.path());
    assert_eq!(registry.errors.len(), 1);
    registry.reload();
    registry.reload();
    assert_eq!(registry.errors.len(), 1);
    fs::remove_dir_all(&broken).unwrap();
    registry.reload();
    assert_eq!(registry.errors, Vec::<String>::new());
}

#[test]
fn a_saved_preference_error_outlives_a_reload() {
    let profile = tempfile::tempdir().unwrap();
    fs::write(profile.path().join("extension-enabled.json"), "{}").unwrap();
    let mut registry = Registry::load(profile.path());
    assert_eq!(registry.errors.len(), 1);
    registry.reload();
    assert_eq!(registry.errors.len(), 1);
}

#[test]
fn reloading_one_extension_reads_only_it_and_keeps_it_when_broken() {
    let profile = tempfile::tempdir().unwrap();
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    package(first.path(), "first");
    package(second.path(), "second");
    let mut registry = Registry::load(profile.path());
    registry.load_unpacked(first.path()).unwrap();
    registry.load_unpacked(second.path()).unwrap();
    assert_eq!(
        registry.source_folder("first"),
        Some(canonicalize(first.path()).unwrap().as_path())
    );

    let bump = |root: &Path, name: &str, version: &str| {
        fs::write(
            root.join("package.json"),
            json!({"name": name, "version": version, "muxy": {}}).to_string(),
        )
        .unwrap();
    };
    bump(first.path(), "first", "2.0.0");
    bump(second.path(), "second", "2.0.0");
    registry.reload_one("first").unwrap();
    assert_eq!(registry.extensions["first"].version, "2.0.0");
    assert_eq!(registry.extensions["second"].version, "1.0.0");

    fs::write(first.path().join("package.json"), "not json").unwrap();
    assert!(registry.reload_one("first").is_err());
    assert_eq!(registry.extensions["first"].version, "2.0.0");

    bump(first.path(), "renamed", "3.0.0");
    assert!(
        registry
            .reload_one("first")
            .unwrap_err()
            .contains("renamed")
    );
    assert_eq!(registry.extensions["first"].version, "2.0.0");
    assert!(registry.reload_one("missing").is_err());
}

#[test]
fn reloading_a_folder_that_failed_at_startup_loads_it_and_clears_its_error() {
    let profile = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    package(source.path(), "hello");
    Registry::load(profile.path())
        .load_unpacked(source.path())
        .unwrap();
    let good = fs::read(source.path().join("package.json")).unwrap();
    fs::write(source.path().join("package.json"), "not json").unwrap();
    let mut registry = Registry::load(profile.path());
    assert!(registry.extensions.is_empty());
    assert_eq!(registry.errors.len(), 1);
    fs::write(source.path().join("package.json"), good).unwrap();
    registry.reload_one("hello").unwrap();
    assert!(registry.extensions.contains_key("hello"));
    assert!(registry.errors.is_empty(), "{:?}", registry.errors);
}

#[test]
fn a_folder_that_no_longer_loads_can_still_be_unloaded() {
    let profile = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    package(source.path(), "gone");
    let mut registry = Registry::load(profile.path());
    registry.load_unpacked(source.path()).unwrap();
    registry.set_enabled("gone", true).unwrap();
    fs::remove_file(source.path().join("package.json")).unwrap();

    let mut restarted = Registry::load(profile.path());
    assert!(restarted.extensions.is_empty());
    assert_eq!(restarted.errors.len(), 1);
    assert!(restarted.set_enabled("gone", true).is_err());
    restarted.remove("gone").unwrap();
    assert!(restarted.errors.is_empty(), "{:?}", restarted.errors);

    let later = Registry::load(profile.path());
    assert!(later.errors.is_empty(), "{:?}", later.errors);
    assert!(!later.is_unpacked("gone"));
}

#[test]
fn a_folder_cant_be_loaded_twice_under_two_names() {
    let profile = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    package(source.path(), "hello");
    let mut registry = Registry::load(profile.path());
    registry.load_unpacked(source.path()).unwrap();
    package(source.path(), "renamed");
    let error = registry.load_unpacked(source.path()).unwrap_err();
    assert!(error.contains("'hello'"), "{error}");
    assert!(!registry.extensions.contains_key("renamed"));
}

#[test]
fn a_name_moved_to_another_folder_starts_disabled() {
    let profile = tempfile::tempdir().unwrap();
    let original = tempfile::tempdir().unwrap();
    let replacement = tempfile::tempdir().unwrap();
    package(original.path(), "hello");
    package(replacement.path(), "hello");
    let mut registry = Registry::load(profile.path());
    assert!(registry.load_unpacked(original.path()).unwrap().new_source);
    registry.set_enabled("hello", true).unwrap();
    fs::write(original.path().join("package.json"), "not json").unwrap();

    let mut registry = Registry::load(profile.path());
    assert!(registry.extensions.is_empty());
    let target = registry.unpacked_target(replacement.path()).unwrap();
    assert_eq!((target.name.as_str(), target.new_source), ("hello", true));
    assert!(registry.extensions.is_empty());
    let loaded = registry.load_unpacked(replacement.path()).unwrap();
    assert!(loaded.new_source);
    assert!(registry.enabled("hello").is_none());
    assert!(Registry::load(profile.path()).enabled("hello").is_none());
}

#[test]
fn a_folder_whose_name_changed_while_loading_is_refused_before_anything_changes() {
    let profile = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    package(source.path(), "hello");
    let mut registry = Registry::load(profile.path());
    let target = registry.unpacked_target(source.path()).unwrap();
    package(source.path(), "renamed");

    assert!(registry.load_unpacked_as(source.path(), &target).is_err());
    let swapped = Unpacked {
        name: "renamed".into(),
        new_source: false,
    };
    assert!(registry.load_unpacked_as(source.path(), &swapped).is_err());
    assert!(registry.extensions.is_empty());
    assert!(Registry::load(profile.path()).extensions.is_empty());
    let renamed = registry.unpacked_target(source.path()).unwrap();
    assert_eq!(
        registry
            .load_unpacked_as(source.path(), &renamed)
            .unwrap()
            .name,
        "renamed"
    );
}

#[test]
fn a_folder_refused_for_a_loaded_name_is_refused_before_anything_changes() {
    let profile = tempfile::tempdir().unwrap();
    let loaded = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    package(loaded.path(), "hello");
    package(other.path(), "hello");
    let mut registry = Registry::load(profile.path());
    registry.load_unpacked(loaded.path()).unwrap();
    assert!(registry.unpacked_target(other.path()).is_err());
    assert!(registry.load_unpacked(other.path()).is_err());
    assert_eq!(
        registry.source_folder("hello"),
        Some(canonicalize(loaded.path()).unwrap().as_path())
    );
}

#[cfg(unix)]
#[test]
fn a_link_swapped_while_checking_cannot_split_the_loaded_folder_from_the_recorded_one() {
    let profile = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let root = canonicalize(root.path()).unwrap();
    package(&root.join("a"), "hello");
    package(&root.join("b"), "hello");
    let link = root.join("link");
    std::os::unix::fs::symlink(root.join("a"), &link).unwrap();
    let registry = Registry::load(profile.path());
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let swapping = {
        let (done, root, link) = (done.clone(), root.clone(), link.clone());
        std::thread::spawn(move || {
            let mut flip = false;
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                flip = !flip;
                let next = root.join("next");
                let target = root.join(if flip { "b" } else { "a" });
                std::os::unix::fs::symlink(target, &next).unwrap();
                fs::rename(&next, &link).unwrap();
            }
        })
    };
    let (mut checked, mut split) = (0, 0);
    for _ in 0..300 {
        if let Ok((extension, folder)) = registry.checked_unpacked(&link) {
            checked += 1;
            split += usize::from(extension.directory != folder);
        }
    }
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    swapping.join().unwrap();
    assert!(checked > 0);
    assert_eq!(split, 0);
}

#[test]
fn a_repaired_folder_can_be_loaded_again_after_failing_at_startup() {
    let profile = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    package(source.path(), "hello");
    Registry::load(profile.path())
        .load_unpacked(source.path())
        .unwrap();
    let good = fs::read(source.path().join("package.json")).unwrap();
    fs::write(source.path().join("package.json"), "not json").unwrap();
    let mut registry = Registry::load(profile.path());
    assert!(registry.extensions.is_empty());
    fs::write(source.path().join("package.json"), good).unwrap();
    let loaded = registry.load_unpacked(source.path()).unwrap();
    assert_eq!(loaded.name, "hello");
    assert!(!loaded.new_source);
}

#[test]
fn rewriting_a_preferences_file_clears_the_error_it_was_read_with() {
    let profile = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    package(source.path(), "hello");
    Registry::load(profile.path())
        .load_unpacked(source.path())
        .unwrap();
    fs::write(profile.path().join("extension-enabled.json"), "{}").unwrap();
    let mut registry = Registry::load(profile.path());
    assert_eq!(registry.errors.len(), 1);
    registry.set_enabled("hello", true).unwrap();
    assert!(registry.errors.is_empty(), "{:?}", registry.errors);
    registry.reload();
    assert!(registry.errors.is_empty(), "{:?}", registry.errors);
}

#[test]
fn manifests_reject_escaping_resources_and_invalid_commands() {
    let root = tempfile::tempdir().unwrap();
    package(root.path(), "files");
    let extension = Extension::load(root.path()).unwrap();
    assert!(extension.resource("../package.json").is_err());
    assert!(extension.resource("/etc/passwd").is_err());
    let outside = tempfile::NamedTempFile::new().unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.path(), root.path().join("outside")).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(outside.path(), root.path().join("outside")).unwrap();
    assert!(extension.resource("outside").is_err());
    let path = root.path().join("package.json");
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    value["muxy"]["commands"][0]["action"]["tabType"] = json!("absent");
    fs::write(path, value.to_string()).unwrap();
    assert!(Extension::load(root.path()).is_err());
}

#[test]
fn a_malformed_marketplace_listing_never_stops_an_extension_loading() {
    let root = tempfile::tempdir().unwrap();
    package(root.path(), "files");
    let path = root.path().join("package.json");
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        Extension::load(root.path()).unwrap().manifest.marketplace,
        Listing::default()
    );
    value["muxy"]["marketplace"] = json!({
        "author": " Ada ",
        "categories": ["git", 7, ""],
        "icon": "assets/icon.svg",
        "screenshots": "one.png",
        "homepage": {"url": "https://example.com"},
        "repository": "https://github.com/example/files",
    });
    fs::write(&path, value.to_string()).unwrap();
    assert_eq!(
        Extension::load(root.path()).unwrap().manifest.marketplace,
        Listing {
            author: Some("Ada".into()),
            categories: vec!["git".into()],
            icon: Some("assets/icon.svg".into()),
            screenshots: Vec::new(),
            homepage: None,
            repository: Some("https://github.com/example/files".into()),
        }
    );
    value["muxy"]["marketplace"] = json!("not a listing");
    fs::write(&path, value.to_string()).unwrap();
    assert_eq!(
        Extension::load(root.path()).unwrap().manifest.marketplace,
        Listing::default()
    );
}

#[test]
fn grants_scope_exact_shell_and_program_and_storage_is_per_extension() {
    let root = tempfile::tempdir().unwrap();
    let mut grants = Grants::load(root.path()).unwrap();
    let request = |args: serde_json::Value| Request::for_call("files", "exec", &args, "").unwrap();
    let status = request(json!({"argv":["git","status"]}));
    grants
        .remember("files", &status, Choice::AllowAndRemember)
        .unwrap();
    assert_eq!(
        Grants::load(root.path())
            .unwrap()
            .decision("files", &status),
        Consent::Allow
    );
    assert_eq!(grants.decision("git", &status), Consent::Ask);
    assert_eq!(
        grants.decision("files", &request(json!({"argv":["git","push"]}))),
        Consent::Allow
    );
    let shell = request(json!({"shell":"git status"}));
    let reset = request(json!({"shell":"git reset --hard"}));
    grants
        .remember("files", &shell, Choice::AllowAndRemember)
        .unwrap();
    assert_eq!(grants.decision("files", &reset), Consent::Ask);
    grants.remember("files", &reset, Choice::Block).unwrap();
    assert_eq!(grants.decision("files", &status), Consent::Blocked);
    assert_eq!(grants.decision("files", &shell), Consent::Blocked);
    grants.clear("files").unwrap();
    assert_eq!(grants.decision("files", &status), Consent::Ask);
    package(&root.path().join("first"), "first");
    package(&root.path().join("second"), "second");
    let first = Extension::load(&root.path().join("first")).unwrap();
    let second = Extension::load(&root.path().join("second")).unwrap();
    let storage = Storage::new(root.path());
    storage
        .call(
            &first,
            "storage.set",
            &json!({"key":"cache","value":{"number":42}}),
        )
        .unwrap();
    assert_eq!(
        storage
            .call(&first, "storage.get", &json!({"key":"cache"}))
            .unwrap(),
        json!({"number":42})
    );
    assert_eq!(
        storage
            .call(&second, "storage.get", &json!({"key":"cache"}))
            .unwrap(),
        serde_json::Value::Null
    );
}

#[test]
fn names_that_differ_only_in_case_keep_separate_data() {
    let root = tempfile::tempdir().unwrap();
    package(&root.path().join("upper"), "Notes");
    package(&root.path().join("lower"), "notes");
    let upper = Extension::load(&root.path().join("upper")).unwrap();
    let lower = Extension::load(&root.path().join("lower")).unwrap();
    let saved = root.path().join("extension-storage");
    fs::create_dir_all(&saved).unwrap();
    fs::write(saved.join("Notes.json"), r#"{"cache":1}"#).unwrap();

    let storage = Storage::new(root.path());
    let get = |extension| storage.call(extension, "storage.get", &json!({"key":"cache"}));
    assert_eq!(get(&upper).unwrap(), json!(1));
    assert_eq!(get(&lower).unwrap(), serde_json::Value::Null);
    storage
        .call(&lower, "storage.set", &json!({"key":"cache","value":2}))
        .unwrap();
    assert_eq!(get(&upper).unwrap(), json!(1));
    assert_eq!(get(&lower).unwrap(), json!(2));
    assert!(saved.join("^notes.json").is_file());
    assert!(saved.join("notes.json").is_file());
}

#[test]
fn files_and_git_bridge_payloads_match_main_contract() {
    use muxy_protocol::*;
    assert_eq!(
        api::files_action(
            "files.write",
            &json!({"path":"readme.md","contents":"hello"})
        )
        .unwrap(),
        FilesAction::Write {
            path: ServerPath(b"readme.md".to_vec()),
            content: "hello".into()
        }
    );
    assert_eq!(
        api::files_reply(FilesReply::Content(FileContent {
            path: ServerPath(b"a.rs".to_vec()),
            content: "fn main() {}".into(),
            size: 12
        }))
        .unwrap(),
        json!({"path":"a.rs","content":"fn main() {}","size":12})
    );
    assert_eq!(
        api::git_action(
            "git.diff",
            &json!({"filePath":"src/main.rs","staged":true,"raw":true})
        )
        .unwrap(),
        GitAction::Diff(GitDiffRequest {
            path: Some(ServerPath(b"src/main.rs".to_vec())),
            raw: true,
            staged: true,
            line_limit: None
        })
    );
    assert!(api::files_action("files.move", &json!({"paths":[5],"into":"src"})).is_err());
    assert!(api::git_action("git.pr.merge", &json!({"number":0})).is_err());
    assert!(api::files_reply(FilesReply::Path(ServerPath(vec![0xff]))).is_err());
    assert_eq!(
        required_permission("modal.openWebview", &json!({})),
        Some("panels:write")
    );
    assert_eq!(
        required_permission("exec.start", &json!({})),
        Some("commands:exec")
    );
    for (args, permission) in [
        (
            json!({"tabId": "t", "args": [{"text": "Done"}]}),
            "browser:read",
        ),
        (json!({"tabId": "t", "function": "go()"}), "browser:write"),
        (
            json!({"tabId": "t", "args": [{"function": "go()"}]}),
            "browser:write",
        ),
    ] {
        assert_eq!(
            required_permission("browser.wait", &args),
            Some(permission),
            "{args}"
        );
    }
    assert_eq!(
        api::git_reply("git.commit", GitReply::Commit("abc123".into())).unwrap(),
        json!({"hash":"abc123"})
    );
}

fn write_package(root: &Path, muxy: &serde_json::Value, files: &[(&str, &str)]) {
    for (relative, contents) in files {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    fs::write(
        root.join("package.json"),
        json!({"name":"sample","version":"1.0.0","muxy":muxy}).to_string(),
    )
    .unwrap();
}

#[test]
fn failed_grant_changes_keep_the_previous_permissions() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("profile");
    let saved = root.path().join("saved");
    fs::create_dir(&profile).unwrap();
    let request = Request::file("write", "a.txt");
    let mut grants = Grants::load(&profile).unwrap();
    for owner in ["files", "files-extra", "trusted"] {
        grants
            .remember(owner, &request, Choice::DenyAndRemember)
            .unwrap();
    }
    grants.set_trusted("trusted", true).unwrap();
    let original = fs::read(profile.join("extension-grants.json")).unwrap();
    fs::rename(&profile, &saved).unwrap();
    fs::write(&profile, b"not a directory").unwrap();

    let mutations = [
        (
            "allow",
            (|grants, request| grants.remember("files", request, Choice::AllowAndRemember))
                as fn(&mut Grants, &Request) -> Result<(), String>,
        ),
        ("deny", |grants, request| {
            grants.remember("new", request, Choice::DenyAndRemember)
        }),
        ("block", |grants, request| {
            grants.remember("files", request, Choice::Block)
        }),
        ("trust choice", |grants, request| {
            grants.remember("files", request, Choice::Trust)
        }),
        ("trust", |grants, _| grants.set_trusted("files", true)),
        ("revoke trust", |grants, _| {
            grants.set_trusted("trusted", false)
        }),
        ("remove", |grants, request| {
            grants.remove("files", &request.rule(Choice::DenyAndRemember).unwrap())
        }),
        ("clear", |grants, _| grants.clear("files")),
        ("clear trusted", |grants, _| grants.clear("trusted")),
    ];
    for (name, mutate) in mutations {
        let mut changed = grants.clone();
        assert!(mutate(&mut changed, &request).is_err(), "{name}");
        for owner in ["files", "files-extra", "trusted", "new"] {
            assert_eq!(changed.rules(owner), grants.rules(owner), "{name}: {owner}");
            assert_eq!(
                changed.trusted(owner),
                grants.trusted(owner),
                "{name}: {owner}"
            );
            assert_eq!(
                changed.decision(owner, &request),
                grants.decision(owner, &request),
                "{name}: {owner}"
            );
        }
    }
    for choice in [Choice::Allow, Choice::Cancel] {
        grants.remember("files", &request, choice).unwrap();
        assert_eq!(grants.decision("files", &request), Consent::Deny);
    }
    assert_eq!(
        fs::read(saved.join("extension-grants.json")).unwrap(),
        original
    );
    assert_eq!(fs::read(&profile).unwrap(), b"not a directory");
}

#[test]
fn removing_a_grant_persists_without_changing_other_scopes() {
    let root = tempfile::tempdir().unwrap();
    let mut grants = Grants::load(root.path()).unwrap();
    let write = Request::file("write", "a.txt");
    let remove = Request::file("delete", "a.txt");
    for (owner, request) in [
        ("files", &write),
        ("files", &remove),
        ("files-extra", &write),
    ] {
        grants
            .remember(owner, request, Choice::AllowAndRemember)
            .unwrap();
    }
    grants
        .remove("files", &write.rule(Choice::AllowAndRemember).unwrap())
        .unwrap();
    for saved in [grants, Grants::load(root.path()).unwrap()] {
        assert_eq!(saved.decision("files", &write), Consent::Ask);
        assert_eq!(saved.decision("files", &remove), Consent::Allow);
        assert_eq!(saved.decision("files-extra", &write), Consent::Allow);
    }
}

#[test]
fn trust_allows_every_gate_over_saved_rules_until_removed() {
    let root = tempfile::tempdir().unwrap();
    let mut grants = Grants::load(root.path()).unwrap();
    let exec = Request::for_call("files", "exec", &json!({"argv":["rm","-rf"]}), "").unwrap();
    let push = Request::for_call("files", "git.push", &json!({}), "/repo").unwrap();
    let fetch = Request::http("example.com", "GET", "https://example.com");
    grants.remember("files", &exec, Choice::Block).unwrap();
    grants
        .remember("files", &push, Choice::DenyAndRemember)
        .unwrap();
    assert!(Choice::Trust.allows() && Choice::Trust.remembers());
    assert_eq!(exec.rule(Choice::Trust), None);
    grants.remember("files", &fetch, Choice::Trust).unwrap();
    let reloaded = Grants::load(root.path()).unwrap();
    assert!(reloaded.trusted("files"));
    assert!(!reloaded.trusted("git"));
    for request in [&exec, &push, &fetch] {
        assert_eq!(reloaded.decision("files", request), Consent::Allow);
        assert_eq!(reloaded.decision("git", request), Consent::Ask);
    }
    assert_eq!(reloaded.rules("files").len(), 2);
    grants.set_trusted("files", false).unwrap();
    assert_eq!(grants.decision("files", &exec), Consent::Blocked);
    assert_eq!(grants.decision("files", &push), Consent::Deny);
    assert_eq!(grants.decision("files", &fetch), Consent::Ask);
    grants.set_trusted("files", true).unwrap();
    grants.clear("files").unwrap();
    assert!(!Grants::load(root.path()).unwrap().trusted("files"));
}

#[test]
fn earlier_grant_keys_keep_their_decisions() {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("extension-grants.json"),
        json!({"git:git.commit":"Allow","files:files.write":"Deny","files:exec:argv:rg":"Allow"})
            .to_string(),
    )
    .unwrap();
    let grants = Grants::load(root.path()).unwrap();
    let call = |owner: &str, verb: &str, args: serde_json::Value| {
        grants.decision(
            owner,
            &Request::for_call(owner, verb, &args, "/repo").unwrap(),
        )
    };
    assert_eq!(call("git", "git.commit", json!({})), Consent::Allow);
    assert_eq!(call("git", "git.push", json!({})), Consent::Ask);
    assert_eq!(
        call("files", "files.write", json!({"path":"a"})),
        Consent::Deny
    );
    assert_eq!(
        call("files", "exec", json!({"argv":["rg","needle"]})),
        Consent::Allow
    );
    assert!(Request::for_call("git", "git.status", &json!({}), "").is_none());
    assert!(Request::for_call("git", "git.worktree.switch", &json!({}), "").is_none());
    let own = json!({"kind":"extensionWebView","extension":{"id":"git","tabType":"diff"}});
    assert!(Request::for_call("git", "tabs.open", &own, "").is_none());
    let browser = json!({"kind":"browser","url":"localhost:3000"});
    assert!(Request::for_call("git", "tabs.open", &browser, "").is_none());
    let foreign = Request::for_call(
        "git",
        "tabs.open",
        &json!({"kind":"extensionWebView","extension":{"id":"files","tabType":"code-editor"}}),
        "",
    )
    .unwrap();
    assert_eq!(foreign.gate, Gate::TabsOpenForeign);
    let command = Request::for_call(
        "git",
        "tabs.open",
        &json!({"kind":"terminal","command":" npm test "}),
        "",
    )
    .unwrap();
    assert_eq!(
        (command.gate, command.summary.as_str()),
        (Gate::TabsRunCommand, "npm test")
    );
    assert!(
        Request::for_call(
            "git",
            "tabs.open",
            &json!({"kind":"terminal","directory":"src"}),
            ""
        )
        .is_none()
    );
}

#[test]
fn event_subscriptions_need_their_read_permissions() {
    let root = tempfile::tempdir().unwrap();
    write_package(
        root.path(),
        &json!({"events":["agent.status","file.changed","projects.changed"],"permissions":["files:read"]}),
        &[],
    );
    let extension = Extension::load(root.path()).unwrap();
    assert!(extension.allows_event("file.changed"));
    assert!(!extension.allows_event("agent.status"));
    assert!(!extension.allows_event("projects.changed"));
    assert!(extension.allows_event("extension.sample.refresh"));
    assert!(!extension.allows_event("extension."));
    assert!(!extension.allows_event("extension.bad name"));
}

#[test]
fn manifests_load_whatever_main_accepts() {
    let root = tempfile::tempdir().unwrap();
    write_package(
        root.path(),
        &json!({
            "permissions": null,
            "description": null,
            "commands": [
                {"id": "a", "title": "A", "action": null, "subtitle": null},
                {"id": "a", "title": "Again"},
            ],
            "tabTypes": [{"id": "", "title": "Unnamed", "entry": "index.html"}],
            "panels": [{"id": "p", "entry": "index.html", "hiddenControls": null, "defaultData": {"keep": null}}],
            "fileOpeners": [{"id": "o", "tabType": "", "patterns": ["*", "a*b", "Read?e.MD"], "singleton": null}],
        }),
        &[("index.html", "")],
    );
    let extension = Extension::load(root.path()).unwrap();
    let manifest = &extension.manifest;
    assert_eq!(manifest.commands[0].action, Action::Event);
    assert_eq!(manifest.command("a").map(|c| c.title.as_str()), Some("A"));
    assert_eq!(manifest.panels[0].default_data, json!({"keep": null}));
    let opener = &manifest.file_openers[0];
    assert!(opener.singleton, "a null singleton keeps main's default");
    for path in ["*a", "a*xb", "readme.md", "notes/any"] {
        assert!(opener.matches(path), "{path}");
    }
    let only = |pattern: &str| FileOpener {
        patterns: vec![pattern.into()],
        ..opener.clone()
    };
    assert!(!only("a*b").matches("a*x"));
    assert!(!only("?").matches("ab"));
    assert!(only("src/*.rs").matches("SRC/lib.RS"));
    assert!(only("Dockerfile").matches("nested/Dockerfile"));
    assert!(
        !FileOpener {
            patterns: Vec::new(),
            ..opener.clone()
        }
        .matches("anything.md")
    );
    let unregistered: FileOpener =
        serde_json::from_value(json!({"id":"viewer", "tabType":"view"})).unwrap();
    assert!(!unregistered.matches("anything.md"));
}

#[test]
fn file_type_registrations_override_legacy_patterns_without_changing_the_tab_contract() {
    let root = tempfile::tempdir().unwrap();
    write_package(
        root.path(),
        &json!({
            "tabTypes": [{"id": "editor", "title": "Editor", "entry": "index.html"}],
            "fileOpeners": [{"id": "editor", "tabType": "editor", "singleton": false,
                "patterns": ["*"], "fileTypes": ["*.md", "*.png", "Dockerfile"]}]
        }),
        &[("index.html", "")],
    );
    let extension = Extension::load(root.path()).unwrap();
    let opener = &extension.manifest.file_openers[0];
    assert_eq!(opener.patterns, ["*"]);
    assert_eq!(opener.tab_type, "editor");
    assert!(!opener.singleton);
    assert!(opener.matches("docs/README.MD"));
    assert!(opener.matches("image.png"));
    assert!(opener.matches("app/Dockerfile"));
    assert!(!opener.matches("archive.zip"));
    let disabled = FileOpener {
        file_types: Some(Vec::new()),
        ..opener.clone()
    };
    assert!(!disabled.matches("readme.md"));
}

#[test]
fn a_one_x_sidebar_manifest_loads_unchanged() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir_all(root.path().join("sidebar")).unwrap();
    fs::write(root.path().join("sidebar/index.html"), "<!doctype html>").unwrap();
    fs::write(
        root.path().join("package.json"),
        json!({
            "name": "workspace-nav",
            "version": "0.1.0",
            "private": true,
            "type": "module",
            "scripts": { "dev": "vite", "build": "vite build" },
            "devDependencies": { "vite": "^5.0.0" },
            "muxy": {
                "permissions": ["projects:read", "projects:write"],
                "events": ["project.switched"],
                "sidebar": {
                    "id": "main",
                    "title": "Workspace",
                    "icon": "sidebar.left",
                    "entry": "sidebar/index.html"
                }
            }
        })
        .to_string(),
    )
    .unwrap();
    let extension = Registry::unpacked_extension(root.path()).unwrap();
    let sidebar = extension.manifest.sidebar.unwrap();
    assert_eq!(sidebar.id, "main");
    assert_eq!(sidebar.title.as_deref(), Some("Workspace"));
    assert_eq!(sidebar.entry, "sidebar/index.html");
}

#[test]
fn detached_panels_declare_their_floating_defaults() {
    use crate::extensions::panels::{PanelChrome, PanelScope};
    let root = tempfile::tempdir().unwrap();
    write_package(
        root.path(),
        &json!({
            "panels": [
                {"id": "plain", "entry": "index.html"},
                {
                    "id": "pet",
                    "entry": "index.html",
                    "mode": "detached",
                    "frame": {"x": 40, "y": 60, "width": 160, "height": 120},
                    "minSize": {"width": 32, "height": 32},
                    "chrome": "none",
                    "transparent": true,
                    "clickThrough": true,
                    "movable": false,
                    "resizable": false,
                    "scope": "project",
                    "hiddenControls": ["detach"]
                }
            ],
        }),
        &[("index.html", "")],
    );
    let extension = Extension::load(root.path()).unwrap();
    let plain = extension.manifest.panel("plain").unwrap();
    assert_eq!(plain.mode, PanelMode::Floating);
    assert_eq!(plain.chrome, PanelChrome::Standard);
    assert!(plain.movable && plain.resizable && !plain.click_through);
    assert_eq!(plain.transparent, None);
    assert_eq!(plain.scope, PanelScope::Global);
    assert!(plain.allows_detach_selection());
    let pet = extension.manifest.panel("pet").unwrap();
    assert_eq!(pet.mode, PanelMode::Detached);
    assert_eq!(pet.frame.unwrap().width, Some(160.0));
    assert_eq!(pet.min_size.unwrap().height, 32.0);
    assert_eq!(pet.chrome, PanelChrome::None);
    assert!(pet.click_through && !pet.movable && !pet.resizable);
    assert_eq!(pet.transparent, Some(true));
    assert_eq!(pet.scope, PanelScope::Project);
    assert!(!pet.allows_detach_selection());
}

#[test]
fn detached_panel_frames_must_be_sane() {
    for frame in [
        json!({"frame": {"width": 0}}),
        json!({"frame": {"height": -10}}),
        json!({"frame": {"x": 1e30}}),
        json!({"minSize": {"width": -1, "height": 4}}),
        json!({"minSize": {"width": 90, "height": 4}, "maxSize": {"width": 40, "height": 40}}),
    ] {
        let root = tempfile::tempdir().unwrap();
        let mut panel = json!({"id": "p", "entry": "index.html", "mode": "detached"});
        panel
            .as_object_mut()
            .unwrap()
            .extend(frame.as_object().unwrap().clone());
        write_package(
            root.path(),
            &json!({"panels": [panel]}),
            &[("index.html", "")],
        );
        assert!(Extension::load(root.path()).is_err(), "{frame}");
    }
}

#[test]
fn app_control_verbs_need_their_permissions() {
    let none = json!({});
    for (verb, permission) in [
        ("tabs.close", Some("tabs:write")),
        ("tabs.rename", Some("tabs:write")),
        ("tabs.pin", Some("tabs:write")),
        ("tabs.move", Some("tabs:write")),
        ("tabs.list", Some("tabs:read")),
        ("panes.split", Some("panes:write")),
        ("panes.zoom", Some("panes:write")),
        ("panes.list", Some("panes:read")),
        ("projects.next", Some("projects:write")),
        ("projects.removed", Some("projects:read")),
        ("projects.openIn", Some("system:open")),
        ("projects.reveal", Some("system:open")),
        ("app.openExternal", Some("system:open")),
        ("agents.focus", Some("agents:write")),
        ("ui.setSidebar", Some("ui:write")),
        ("ui.quickTerminal", Some("ui:write")),
        ("commands.list", Some("commands:read")),
        ("commands.run", Some("commands:run")),
        ("commands.anything", Some("commands:run")),
        ("composer.setDraft", Some("composer:write")),
        ("composer.submit", Some("composer:write")),
        ("layouts.list", Some("layouts:read")),
        ("layouts.apply", Some("layouts:write")),
        ("preferences.get", Some("preferences:read")),
        ("preferences.set", Some("preferences:write")),
        ("clipboard.readText", Some("clipboard:read")),
        ("clipboard.writeText", Some("clipboard:write")),
        ("secrets.get", Some("secrets:read")),
        ("secrets.set", Some("secrets:write")),
        ("secrets.delete", Some("secrets:write")),
        ("ui.state", None),
        ("app.info", None),
        ("settings.get", None),
        ("settings.set", None),
    ] {
        assert_eq!(required_permission(verb, &none), permission, "{verb}");
        if let Some(permission) = permission {
            assert!(PERMISSIONS.contains(&permission), "{permission}");
        }
    }
    assert_eq!(
        event_permission("preferences.changed"),
        Some("preferences:read")
    );
    for event in ["settings.changed", "theme.changed", "ui.changed"] {
        assert_eq!(event_permission(event), None, "{event}");
    }
}

#[test]
fn sending_the_composer_and_reading_the_clipboard_ask_first() {
    let none = json!({});
    for verb in ["composer.submit", "composer.insert"] {
        let request = Request::for_call("sample", verb, &none, "").unwrap();
        assert_eq!(request.gate, Gate::PanesSend, "{verb}");
    }
    let request = Request::for_call("sample", "clipboard.readText", &none, "").unwrap();
    assert_eq!(request.gate, Gate::ClipboardRead);
    assert_eq!(request.gate.name(), "clipboard.read");
    let request = Request::custom_command("Deploy", "make deploy");
    assert_eq!(request.gate, Gate::TabsRunCommand);
    assert_eq!(request.pattern, "command:make deploy");
    for verb in [
        "composer.setDraft",
        "clipboard.writeText",
        "commands.run",
        "ui.setSidebar",
    ] {
        assert!(
            Request::for_call("sample", verb, &none, "").is_none(),
            "{verb}"
        );
    }
}

#[test]
fn manifests_accept_the_app_control_permissions() {
    let root = tempfile::tempdir().unwrap();
    write_package(
        root.path(),
        &json!({
            "permissions": ["ui:write", "commands:read", "commands:run", "composer:write", "layouts:read", "layouts:write", "preferences:read", "preferences:write", "clipboard:read", "clipboard:write", "system:open", "agents:write"],
            "events": ["preferences.changed", "settings.changed", "theme.changed", "ui.changed"],
        }),
        &[],
    );
    let extension = Extension::load(root.path()).unwrap();
    assert!(extension.allows("clipboard:read"));
    assert!(extension.allows_event("preferences.changed"));
    assert!(extension.allows_event("ui.changed"));
}

#[test]
fn rail_items_are_checked_like_topbar_items() {
    let root = tempfile::tempdir().unwrap();
    let manifest = |rail: serde_json::Value| {
        json!({
            "commands": [{"id": "toggle", "title": "Toggle"}],
            "topbarItems": [{"id": "same", "icon": "star", "command": "toggle"}],
            "railItems": rail,
        })
    };
    write_package(
        root.path(),
        &manifest(json!([
            {"id": "same", "icon": "star", "command": "toggle", "tooltip": "Star"},
            {"id": "hidden", "icon": "bolt", "command": "toggle", "visible": false},
        ])),
        &[],
    );
    let extension = Extension::load(root.path()).unwrap();
    let rail = &extension.manifest.rail_items;
    assert_eq!(rail.len(), 2);
    assert_eq!(rail[0].tooltip.as_deref(), Some("Star"));
    assert!(rail[0].visible);
    assert!(!rail[1].visible);
    for invalid in [
        json!([{"id": "a", "icon": "star", "command": "absent"}]),
        json!([
            {"id": "a", "icon": "star", "command": "toggle"},
            {"id": "a", "icon": "bolt", "command": "toggle"},
        ]),
        json!([{"id": "", "icon": "star", "command": "toggle"}]),
    ] {
        write_package(root.path(), &manifest(invalid.clone()), &[]);
        assert!(Extension::load(root.path()).is_err(), "{invalid}");
    }
    assert_eq!(
        required_permission("rail.set", &json!({})),
        Some("panels:write")
    );
}

#[test]
fn localizations_that_share_a_bundle_and_language_read_it_once() {
    let root = tempfile::tempdir().unwrap();
    let localizations: Vec<_> = (0..40)
        .map(|index| {
            json!({"id":format!("de{index}"),"language":"de","title":"Deutsch","bundle":"German.bundle"})
        })
        .collect();
    let catalog = format!("\"A\" = \"{}\";", "x".repeat(3 * 1024 * 1024));
    write_package(
        root.path(),
        &json!({"localizations":localizations}),
        &[
            (
                "German.bundle/Info.plist",
                r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict></dict></plist>"#,
            ),
            ("German.bundle/de.lproj/Localizable.strings", &catalog),
        ],
    );
    let extension = Extension::load(root.path()).unwrap();
    assert_eq!(extension.manifest.localizations.len(), 40);
}

#[test]
fn marketplaces_are_plain_github_repositories() {
    for (input, expected) in [
        ("owner/repo", "owner/repo"),
        ("  Owner/My.Repo_1-x  ", "owner/my.repo_1-x"),
        ("https://github.com/Owner/Repo", "owner/repo"),
        ("https://github.com/owner/repo.git", "owner/repo"),
        ("github.com/owner/repo/", "owner/repo"),
        ("Owner/Repo.GIT", "owner/repo"),
    ] {
        assert_eq!(
            Marketplace::parse(input).unwrap().as_str(),
            expected,
            "{input}"
        );
    }
    for input in [
        "",
        "owner",
        "a/../b",
        "a/b/c",
        "../b",
        "a/..",
        "a/.",
        "a%2Fb/c",
        "owner/re%2epo",
        "-owner/repo",
        "owner-/repo",
        "own_er/repo",
        "owner/re po",
        "https://example.com/owner/repo",
        "http://github.com/owner/repo",
        "https://github.com/owner/repo/releases",
        &format!("{}/repo", "a".repeat(40)),
        &format!("owner/{}", "a".repeat(101)),
        "123456789012345678é/repo",
        "éé",
        "owner/repo.git.git",
    ] {
        assert!(Marketplace::parse(input).is_err(), "{input}");
    }
    let stored = Marketplace::parse("Someone/Extensions.Git").unwrap();
    assert_eq!(Marketplace::parse(stored.as_str()).unwrap(), stored);
    let official = Marketplace::parse("Muxy-App/Extensions").unwrap();
    assert!(official.is_official());
    assert_eq!(official, Marketplace::official());
}

#[test]
fn installed_sources_persist_and_default_to_the_official_marketplace() {
    let profile = tempfile::tempdir().unwrap();
    let mut registry = Registry::load(profile.path());
    package(&registry.directory().join("files"), "files");
    package(&registry.directory().join("theirs"), "theirs");
    registry.reload();
    let added = Marketplace::parse("someone/extensions").unwrap();
    assert!(registry.source("files").is_official());
    registry.add_marketplace(added.clone()).unwrap();
    registry.set_source("theirs", &added).unwrap();

    let mut restored = Registry::load(profile.path());
    assert!(restored.source("files").is_official());
    assert_eq!(restored.source("theirs"), added);
    assert_eq!(
        restored.marketplaces(),
        [Marketplace::official(), added.clone()]
    );

    assert!(restored.add_marketplace(added.clone()).is_err());
    assert!(restored.add_marketplace(Marketplace::official()).is_err());
    assert!(
        restored
            .remove_marketplace(&Marketplace::official())
            .is_err()
    );
    restored.remove_marketplace(&added).unwrap();
    let restored = Registry::load(profile.path());
    assert!(!restored.has_marketplace(&added));
    assert!(restored.extensions.contains_key("theirs"));
    assert_eq!(restored.source("theirs"), added);
}

#[test]
fn removing_an_extension_forgets_its_marketplace() {
    let profile = tempfile::tempdir().unwrap();
    let mut registry = Registry::load(profile.path());
    package(&registry.directory().join("theirs"), "theirs");
    registry.reload();
    let added = Marketplace::parse("someone/extensions").unwrap();
    registry.set_source("theirs", &added).unwrap();
    registry.remove("theirs").unwrap();
    package(&registry.directory().join("theirs"), "theirs");
    let restored = Registry::load(profile.path());
    assert!(restored.source("theirs").is_official());
}

#[test]
fn a_hand_edited_sources_file_keeps_its_valid_entries() {
    let profile = tempfile::tempdir().unwrap();
    fs::write(
        profile.path().join("extension-sources.json"),
        json!({
            "marketplaces": ["someone/extensions", 7, "a/../b", "muxy-app/extensions", "SOMEONE/extensions"],
            "installed": {"theirs": "someone/extensions", "bad": "a/b/c", "typed": 3}
        })
        .to_string(),
    )
    .unwrap();
    let registry = Registry::load(profile.path());
    let added = Marketplace::parse("someone/extensions").unwrap();
    assert_eq!(
        registry.marketplaces(),
        [Marketplace::official(), added.clone()]
    );
    assert_eq!(registry.source("theirs"), added);
    assert!(registry.source("bad").is_official());
    assert!(registry.errors.is_empty(), "{:?}", registry.errors);
}

#[test]
fn a_command_that_opens_a_modal_counts_as_a_page() {
    let has_pages = |action: serde_json::Value| {
        let command = json!({"id": "run", "title": "Run", "action": action});
        serde_json::from_value::<Manifest>(json!({ "commands": [command] }))
            .unwrap()
            .has_pages()
    };
    assert!(has_pages(
        json!({"kind": "openModal", "entry": "index.html"})
    ));
    assert!(!has_pages(json!({"kind": "event"})));
}

type VaultEntries = std::sync::Arc<std::sync::Mutex<BTreeMap<(String, String), Vec<u8>>>>;

#[derive(Clone, Copy, Default)]
enum Saving {
    #[default]
    Works,
    LosesReply,
    Declined,
}

#[derive(Clone, Default)]
struct FakeVault {
    entries: VaultEntries,
    unavailable: bool,
    failing_deletes: bool,
    saving: Saving,
}

impl Vault for FakeVault {
    fn get(&self, service: &str, account: &str) -> Result<Option<Vec<u8>>, VaultError> {
        if self.unavailable {
            return Err(VaultError::Unavailable("no Secret Service".into()));
        }
        Ok(self
            .entries
            .lock()
            .unwrap()
            .get(&(service.into(), account.into()))
            .cloned())
    }

    fn set(&self, service: &str, account: &str, secret: &[u8]) -> Result<(), VaultError> {
        if self.unavailable {
            return Err(VaultError::Unavailable("no Secret Service".into()));
        }
        if matches!(self.saving, Saving::Declined) {
            return Err(VaultError::Declined("unlock dismissed".into()));
        }
        self.entries
            .lock()
            .unwrap()
            .insert((service.into(), account.into()), secret.to_vec());
        if matches!(self.saving, Saving::LosesReply) {
            return Err(VaultError::Failed("reply lost".into()));
        }
        Ok(())
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), VaultError> {
        if self.unavailable {
            return Err(VaultError::Unavailable("no Secret Service".into()));
        }
        if self.failing_deletes {
            return Err(VaultError::Failed("locked".into()));
        }
        self.entries
            .lock()
            .unwrap()
            .remove(&(service.into(), account.into()));
        Ok(())
    }
}

fn files_containing(root: &Path, needle: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if fs::read(&path)
                .unwrap()
                .windows(needle.len())
                .any(|window| window == needle.as_bytes())
            {
                found.push(path);
            }
        }
    }
    found
}

#[test]
fn an_extension_sees_only_its_own_secrets_and_uninstall_removes_them() {
    let root = tempfile::tempdir().unwrap();
    let vault = FakeVault::default();
    let secrets = Secrets::new(&root.path().join("Muxy"), Box::new(vault.clone()));
    let call = |extension, verb, args| secrets.call(extension, verb, &args).unwrap();

    call(
        "first",
        "secrets.set",
        json!({"key":"token","value":"first-token"}),
    );
    call(
        "second",
        "secrets.set",
        json!({"key":"token","value":"second-token"}),
    );
    assert_eq!(
        call("first", "secrets.get", json!({"key":"token"})),
        json!("first-token")
    );
    assert_eq!(
        call("second", "secrets.get", json!({"key":"token"})),
        json!("second-token")
    );
    assert_eq!(
        call("second", "secrets.get", json!({"key":"other"})),
        serde_json::Value::Null
    );
    assert_eq!(
        files_containing(root.path(), "first-token"),
        Vec::<PathBuf>::new()
    );

    secrets.forget(Scope::Extension("first")).unwrap();
    assert_eq!(
        call("first", "secrets.get", json!({"key":"token"})),
        serde_json::Value::Null
    );
    assert_eq!(
        call("second", "secrets.get", json!({"key":"token"})),
        json!("second-token")
    );
    assert_eq!(vault.entries.lock().unwrap().len(), 1);
}

#[test]
fn deleting_a_secret_removes_it_from_the_keyring_and_from_uninstall_cleanup() {
    let root = tempfile::tempdir().unwrap();
    let vault = FakeVault::default();
    let secrets = Secrets::new(&root.path().join("Muxy"), Box::new(vault.clone()));
    secrets
        .call(
            "first",
            "secrets.set",
            &json!({"key":"token","value":"abc"}),
        )
        .unwrap();
    secrets
        .call("first", "secrets.delete", &json!({"key":"token"}))
        .unwrap();
    assert!(vault.entries.lock().unwrap().is_empty());
    assert_eq!(
        files_containing(root.path(), "token"),
        Vec::<PathBuf>::new()
    );
}

#[test]
fn a_secret_that_could_not_be_removed_on_uninstall_is_tried_again() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("Muxy");
    let vault = FakeVault::default();
    Secrets::new(&profile, Box::new(vault.clone()))
        .call(
            "first",
            "secrets.set",
            &json!({"key":"token","value":"abc"}),
        )
        .unwrap();

    let locked = FakeVault {
        failing_deletes: true,
        ..vault.clone()
    };
    assert!(
        Secrets::new(&profile, Box::new(locked))
            .forget(Scope::Extension("first"))
            .is_err()
    );
    assert_eq!(vault.entries.lock().unwrap().len(), 1);

    Secrets::new(&profile, Box::new(vault.clone()))
        .forget(Scope::Extension("first"))
        .unwrap();
    assert!(vault.entries.lock().unwrap().is_empty());
}

#[test]
fn without_a_keyring_secrets_fail_instead_of_landing_in_a_file() {
    let root = tempfile::tempdir().unwrap();
    let vault = FakeVault {
        unavailable: true,
        ..FakeVault::default()
    };
    let secrets = Secrets::new(&root.path().join("Muxy"), Box::new(vault));
    let error = secrets
        .call(
            "first",
            "secrets.set",
            &json!({"key":"token","value":"do-not-write-me"}),
        )
        .unwrap_err();
    assert!(error.contains("keyring"), "{error}");
    assert_eq!(
        files_containing(root.path(), "do-not-write-me"),
        Vec::<PathBuf>::new()
    );
    assert_eq!(
        files_containing(root.path(), "token"),
        Vec::<PathBuf>::new()
    );
    assert!(
        secrets
            .call("first", "secrets.get", &json!({"key":"token"}))
            .is_err()
    );
    secrets.forget(Scope::Extension("first")).unwrap();
}

#[test]
fn a_secret_saved_by_a_write_that_reported_failure_is_still_removed_on_uninstall() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("Muxy");
    let vault = FakeVault::default();
    let lost_reply = FakeVault {
        saving: Saving::LosesReply,
        ..vault.clone()
    };
    assert!(
        Secrets::new(&profile, Box::new(lost_reply))
            .call(
                "first",
                "secrets.set",
                &json!({"key":"token","value":"abc"})
            )
            .is_err()
    );
    assert_eq!(vault.entries.lock().unwrap().len(), 1);
    Secrets::new(&profile, Box::new(vault.clone()))
        .forget(Scope::Extension("first"))
        .unwrap();
    assert!(vault.entries.lock().unwrap().is_empty());
}

#[test]
fn a_save_the_keyring_declined_does_not_hold_up_uninstall() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("Muxy");
    let declining = FakeVault {
        saving: Saving::Declined,
        ..FakeVault::default()
    };
    assert!(
        Secrets::new(&profile, Box::new(declining))
            .call(
                "first",
                "secrets.set",
                &json!({"key":"token","value":"abc"})
            )
            .is_err()
    );
    let locked = FakeVault {
        failing_deletes: true,
        ..FakeVault::default()
    };
    Secrets::new(&profile, Box::new(locked))
        .forget(Scope::Extension("first"))
        .unwrap();
}

#[cfg(unix)]
#[test]
fn a_profile_reached_through_a_symlink_keeps_its_secrets() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir_all(root.path().join("a").join("Muxy")).unwrap();
    std::os::unix::fs::symlink(root.path().join("a"), root.path().join("b")).unwrap();
    let vault = FakeVault::default();
    Secrets::new(&root.path().join("a").join("Muxy"), Box::new(vault.clone()))
        .call(
            "first",
            "secrets.set",
            &json!({"key":"token","value":"abc"}),
        )
        .unwrap();
    assert_eq!(
        Secrets::new(&root.path().join("b").join("Muxy"), Box::new(vault))
            .call("first", "secrets.get", &json!({"key":"token"}))
            .unwrap(),
        json!("abc")
    );
}

#[test]
fn secrets_must_be_text_that_fits_the_windows_credential_limit() {
    let root = tempfile::tempdir().unwrap();
    let vault = FakeVault::default();
    let secrets = Secrets::new(&root.path().join("Muxy"), Box::new(vault.clone()));
    let set = |value| {
        secrets.call(
            "first",
            "secrets.set",
            &json!({"key":"token","value":value}),
        )
    };
    assert!(set(json!(42)).is_err());
    assert!(set(json!({"token":"abc"})).is_err());
    assert!(set(json!("x".repeat(MAX_SECRET_BYTES + 1))).is_err());
    assert!(vault.entries.lock().unwrap().is_empty());
    set(json!("x".repeat(MAX_SECRET_BYTES))).unwrap();
    for key in ["", "token\0.other", "line\nbreak"] {
        assert!(
            secrets
                .call("first", "secrets.set", &json!({"key":key,"value":"abc"}))
                .is_err(),
            "{key:?}"
        );
    }
}

#[test]
fn profiles_in_folders_with_the_same_name_keep_separate_secrets() {
    let root = tempfile::tempdir().unwrap();
    let vault = FakeVault::default();
    let one = Secrets::new(&root.path().join("a").join("Muxy"), Box::new(vault.clone()));
    let two = Secrets::new(&root.path().join("b").join("Muxy"), Box::new(vault.clone()));
    one.call(
        "first",
        "secrets.set",
        &json!({"key":"token","value":"one"}),
    )
    .unwrap();
    two.call(
        "first",
        "secrets.set",
        &json!({"key":"token","value":"two"}),
    )
    .unwrap();
    two.forget(Scope::Extension("first")).unwrap();
    assert_eq!(
        one.call("first", "secrets.get", &json!({"key":"token"}))
            .unwrap(),
        json!("one")
    );
}

#[test]
fn a_damaged_secret_index_names_its_file_and_uninstall_works_once_it_is_removed() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("Muxy");
    let vault = FakeVault::default();
    let secrets = Secrets::new(&profile, Box::new(vault.clone()));
    secrets
        .call(
            "first",
            "secrets.set",
            &json!({"key":"token","value":"abc"}),
        )
        .unwrap();
    let index = profile.join("secrets").join("extension").join("first.json");
    for garbage in ["{not json", r#"{"a":1}"#] {
        fs::write(&index, garbage).unwrap();
        let error = secrets.forget(Scope::Extension("first")).unwrap_err();
        assert!(error.contains("damaged"), "{error}");
        assert!(error.contains(&index.display().to_string()), "{error}");
        assert!(
            secrets
                .call("first", "secrets.delete", &json!({"key":"token"}))
                .is_err()
        );
        assert_eq!(vault.entries.lock().unwrap().len(), 1);
    }
    assert_eq!(
        secrets
            .call("first", "secrets.get", &json!({"key":"token"}))
            .unwrap(),
        json!("abc")
    );
    fs::remove_file(&index).unwrap();
    secrets.forget(Scope::Extension("first")).unwrap();
}

#[test]
fn an_extension_can_keep_at_most_a_hundred_secrets() {
    let root = tempfile::tempdir().unwrap();
    let secrets = Secrets::new(&root.path().join("Muxy"), Box::new(FakeVault::default()));
    let set = |key: String| secrets.call("first", "secrets.set", &json!({"key":key,"value":"abc"}));
    for number in 1..=100 {
        set(format!("key{number}")).unwrap();
    }
    let error = set("key101".into()).unwrap_err();
    assert!(error.contains("at most 100"), "{error}");
    set("key1".into()).unwrap();
}

#[test]
fn secret_keys_may_be_up_to_256_characters() {
    let root = tempfile::tempdir().unwrap();
    let secrets = Secrets::new(&root.path().join("Muxy"), Box::new(FakeVault::default()));
    let set = |key: String| secrets.call("first", "secrets.set", &json!({"key":key,"value":"abc"}));
    set("é".repeat(256)).unwrap();
    assert!(set("é".repeat(257)).is_err());
}

#[cfg(unix)]
#[test]
fn the_secret_index_is_private_and_holds_only_names() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("Muxy");
    Secrets::new(&profile, Box::new(FakeVault::default()))
        .call(
            "first",
            "secrets.set",
            &json!({"key":"token","value":"hunter2"}),
        )
        .unwrap();
    let index = profile.join("secrets").join("extension").join("first.json");
    assert_eq!(
        fs::metadata(&index).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(fs::read_to_string(&index).unwrap(), r#"["token"]"#);
    assert_eq!(
        files_containing(root.path(), "hunter2"),
        Vec::<PathBuf>::new()
    );
}
