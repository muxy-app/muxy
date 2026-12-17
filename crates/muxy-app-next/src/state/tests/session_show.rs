use std::thread;

use super::*;
use crate::test_support::Headless;
use muxy_app_core::browser::api;
use rune::{Env, Key, KeyEvent, Mods};
use serde_json::{Value, json};

fn listening(h: Harness) -> Headless {
    let mut h = h.into_headless((900.0, 600.0), Env::default());
    h.frame(Duration::ZERO);
    h.listen();
    h
}

impl Headless {
    fn call(&mut self, verb: &str, args: &Value) -> Result<Value, String> {
        let path = self.rt.state.runner.state_path.with_file_name(api::SOCKET);
        let request = api::Request::new(verb, args.as_object().expect("arguments").clone());
        let client = thread::spawn(move || api::call(&path, &request, Duration::from_secs(5)));
        while !client.is_finished() {
            self.frame(Duration::ZERO);
            thread::yield_now();
        }
        client
            .join()
            .expect("client")
            .map_err(|error| error.to_string())
    }

    fn show(
        &mut self,
        project: ProjectId,
        session: u64,
        background: bool,
    ) -> Result<Value, String> {
        self.call("session.show", &json!({
            "project": project.to_string(), "session": session.to_string(), "background": background
        }))
    }

    fn layout(&self) -> &AppState {
        &self.rt.state.model.state
    }
}

#[test]
fn show_persists_one_tab_and_reselects_it_without_raising_the_window() {
    let (state, first) = terminal();
    let project = state.current_project_id().expect("home");
    let mut h = listening(ready(state, &[42]));
    let result = h.show(project, 7, false).expect("opened");
    let pane = active(h.layout());
    assert_eq!(h.layout().pane_session(pane), Some((LOCAL, session(7))));
    assert_eq!(result, json!(pane.to_string()));
    h.post(Msg::Tab(
        Win::Main,
        TabCmd::Select(h.layout().pane_tab(first).expect("first tab")),
    ));
    h.frame(Duration::ZERO);
    assert_eq!(active(h.layout()), first);
    assert_eq!(h.show(project, 7, false), Ok(result));
    assert_eq!(h.layout().project(project).expect("project").tabs.len(), 2);
    let saved = muxy_app_core::store::load(&h.rt.state.runner.state_path).expect("saved");
    assert_eq!(active(&saved), pane);
    assert_eq!(h.rt.state.runner.raises, 0);
}

#[test]
fn show_reveals_the_workspace_for_new_and_existing_sessions() {
    let (mut state, project, other, ..) = two_projects();
    let work = state.create_workspace("Work").expect("work");
    state
        .set_workspace_member(work, project, true)
        .expect("member");
    let away = state.create_workspace("Away").expect("away");
    state
        .set_workspace_member(away, other, true)
        .expect("member");
    acknowledge(&mut state);
    let mut h = listening(ready(state, &[]));
    for _ in 0..2 {
        let state = &mut h.rt.state.model.state;
        state.select_project(other).expect("switch");
        state.select_workspace(Some(away)).expect("switch");
        h.show(project, 7, false).expect("show");
        assert_eq!(h.layout().current_project_id(), Some(project));
        assert_eq!(h.layout().window().workspace, Some(work));
    }
}

#[test]
fn missing_session_during_attach_removes_the_new_tab() {
    let (mut h, project) = home();
    h.identify(vec![]);
    let mut h = listening(h);
    h.show(project, 7, false).expect("show");
    let pane = active(h.layout());
    h.post(Msg::ingress(
        LOCAL,
        1,
        Update::AttachFailed {
            pane,
            session: Some(session(7)),
            created: false,
            error: rejected(ErrorCode::UnknownSession),
        },
    ));
    h.frame(Duration::ZERO);
    assert_eq!(h.layout().project(project).expect("project").tabs, []);
}

#[test]
fn show_rejects_early_invalid_and_unsaved_requests() {
    let (h, project) = home();
    let mut h = listening(h);
    assert_eq!(h.show(project, 7, false), Err(api::NOT_READY.into()));
    let mut catalog = page(1, 1);
    catalog
        .projects
        .push(h.layout().project(project).expect("home").descriptor());
    h.post(Msg::ingress(LOCAL, 1, Update::Connected(vec![])));
    h.post(Msg::ingress(LOCAL, 1, Update::Catalog(Ok(catalog))));
    h.frame(Duration::ZERO);
    assert_eq!(
        h.show(ProjectId::new(), 7, false),
        Err(api::NOT_READY.into())
    );
    assert_eq!(h.show(project, 0, false), Err("invalid session ID".into()));
    h.rt.state.runner.fail_next_save = true;
    assert_eq!(h.show(project, 7, false), Err("could not save tabs".into()));
    assert_eq!(h.layout().project(project).expect("project").tabs, []);
    h.show(project, 7, false).expect("retry");
}

#[test]
fn background_show_preserves_active_pane_and_each_projects_selection() {
    let (state, first) = terminal();
    let home = state.current_project_id().expect("home");
    let mut state = state;
    let other = state.add_project(LOCAL, directory()).expect("other");
    state.select_project(home).expect("home");
    acknowledge(&mut state);
    let mut h = listening(ready(state, &[42]));
    let pane = h.show(other, 7, true).expect("show");
    let selected = h.layout().window().selected_tab[&other];
    assert_eq!(h.show(other, 7, true), Ok(pane));
    h.show(other, 8, true).expect("second");
    h.show(home, 9, true).expect("current");
    assert_eq!(h.layout().project(other).expect("other").tabs.len(), 2);
    assert_eq!(h.layout().project(home).expect("home").tabs.len(), 2);
    assert_eq!(h.layout().window().selected_tab[&other], selected);
    assert_eq!(h.layout().current_project_id(), Some(home));
    assert_eq!(active(h.layout()), first);
    assert_eq!(h.rt.state.runner.raises, 0);
}

#[test]
fn reload_changes_live_shortcuts_and_invalid_terminal_settings_keep_the_last_map() {
    let (state, _) = terminal();
    let mut h = listening(ready(state, &[42]));
    let path = h.rt.state.runner.state_path.clone();
    std::fs::write(
        path.with_file_name("settings.toml"),
        "[keymap]\nnew_tab = 'ctrl-alt-y'\n",
    )
    .expect("keys");
    assert_eq!(
        h.call("settings.reload", &json!({})),
        Ok(json!({"reloaded":true}))
    );
    let press = |h: &mut Headless| {
        let old = active(h.layout());
        h.key(KeyEvent {
            key: Key::Command('y'),
            mods: Mods::CTRL | Mods::ALT,
        });
        h.frame(Duration::ZERO);
        assert_ne!(active(h.layout()), old);
    };
    press(&mut h);
    std::fs::write(path.with_file_name("settings.toml"), "").expect("reset");
    std::fs::write(path.with_file_name("terminal.toml"), "keybindings = [").expect("broken");
    assert!(h.call("settings.reload", &json!({})).is_err());
    press(&mut h);
    assert_eq!(
        h.call("extension.list", &json!({})),
        Ok(json!({"extensions":[],"load_errors":[]}))
    );
    assert_eq!(h.call("browser.list", &json!({})), Ok(json!([])));
    assert_eq!(
        h.call("other", &json!({})),
        Err("unknown command other".into())
    );
}

#[test]
fn disabled_browser_rejects_control_and_hides_restored_tabs() {
    let (mut state, _) = terminal();
    let project = state.current_project_id().expect("project");
    state
        .open_browser(
            project,
            muxy_app_core::browser::BrowserPane::default(),
            true,
        )
        .expect("tab");
    let mut h = ready(state, &[42]);
    h.desktop.model.settings.browser.enabled = false;
    let mut h = listening(h);
    let before = h.layout().clone();
    chrome::command(&mut h, muxy_core::shortcuts::ShortcutId::NewBrowserTab);
    assert_eq!(h.call("browser.list", &json!({})), Ok(json!([])));
    assert!(h.call("browser.open", &json!({})).is_err());
    assert_eq!(h.layout().projects(), before.projects());
    assert_eq!(h.layout().window(), before.window());
    #[cfg(not(windows))]
    assert_eq!(h.rt.native_views().len(), 0);
}

#[cfg(not(windows))]
#[test]
fn browser_socket_only_publishes_saved_tabs_and_profiles() {
    let (state, first) = terminal();
    let mut h = listening(ready(state, &[42]));
    let before = h.layout().clone();
    let open = json!({"split":true,"url":"one.test","profile":"Work"});
    assert!(h.call("browser.open", &open).is_err());
    let profiles = h.rt.state.model.profiles().expect("profiles");
    let work = profiles.create("Work").expect("profile");
    h.rt.state.runner.fail_next_save = true;
    assert!(h.call("browser.open", &open).is_err());
    assert_eq!(h.layout().projects(), before.projects());
    assert_eq!(h.layout().window(), before.window());
    let tab = h.call("browser.open", &open).expect("split");
    let pane = active(h.layout());
    assert_eq!(h.layout().pane_tab(first), h.layout().pane_tab(pane));
    assert_eq!(tab, json!(pane.to_string()));
    assert_eq!(
        h.layout().browser(pane).expect("pane").profile,
        Some(work.id().to_string())
    );
    h.call(
        "browser.navigate",
        &json!({"tabId":tab,"url":"localhost:8000"}),
    )
    .expect("navigate");
    assert_eq!(
        h.call("browser.list", &json!({})).expect("list")[0]["url"],
        "http://localhost:8000"
    );
    assert_eq!(
        h.call(
            "browser.waitForNavigation",
            &json!({"tabId":tab,"timeoutMs":10})
        ),
        Ok(Value::Null)
    );
    h.call("browser.close", &json!({"tabId":tab}))
        .expect("close");
    assert_eq!(h.call("browser.list", &json!({})), Ok(json!([])));
    assert_eq!(active(h.layout()), first);
}

#[cfg(target_os = "macos")]
#[test]
fn browser_profile_deletion_pins_the_current_default_and_protects_it() {
    let mut h = listening(ready(terminal().0, &[42]));
    let profiles = h.rt.state.model.profiles().expect("profiles");
    let work = profiles.create("Work").expect("work");
    let default = h.rt.state.model.profile(None).expect("default").id();
    h.call("browser.open", &json!({"profile":"Work","url":"one.test"}))
        .expect("open");
    let pane = active(h.layout());
    for id in [default, work.id()] {
        h.post(super::super::messages::change(move |_, out| {
            out.push(super::super::Effect::Profile(id, true));
        }));
        h.frame(Duration::ZERO);
    }
    assert!(profiles.get(default).is_ok());
    assert!(profiles.get(work.id()).is_err());
    assert_eq!(
        h.layout().browser(pane).expect("pane").profile,
        Some(default.to_string())
    );
}

#[cfg(not(windows))]
#[test]
fn browser_missing_project_leaves_no_page() {
    let mut h = listening(ready(terminal().0, &[42]));
    let state = &mut h.rt.state.model.state;
    let dir = tempfile::tempdir().expect("tempdir");
    let project = state
        .add_project(LOCAL, dir.path().to_owned())
        .expect("project");
    drop(dir);
    state.refresh_project_statuses();
    assert_eq!(
        state.project(project).expect("project").status(),
        muxy_app_core::ProjectStatus::Missing
    );
    let before = h.layout().clone();
    assert!(
        h.call("browser.open", &json!({"project":project.to_string()}))
            .is_err()
    );
    assert_eq!(h.layout().projects(), before.projects());
    assert_eq!(h.layout().window(), before.window());
    h.post(super::super::messages::change(move |_, out| {
        super::super::transact(out, super::super::Then::Changed, move |s| {
            let descriptor = muxy_app_core::webview::WebviewDescriptor {
                owner: "owner".into(),
                kind: "kind".into(),
                data: Value::Null,
            };
            s.open_webview(project, descriptor, "Title", false)
                .map(drop)
        });
    }));
    h.frame(Duration::ZERO);
    assert_eq!(h.layout().projects(), before.projects());
    assert_eq!(h.layout().window(), before.window());
}

#[cfg(not(windows))]
#[test]
#[ignore = "Requires MUXY_TEST_CLI pointing at the built CLI"]
fn browser_cli_round_trip() {
    let mut h = listening(ready(terminal().0, &[42]));
    let mut run = |args: &[&str]| {
        let mut cmd =
            std::process::Command::new(std::env::var_os("MUXY_TEST_CLI").expect("built CLI"));
        cmd.env(
            "MUXY_DIR",
            h.rt.state.runner.state_path.parent().expect("profile"),
        )
        .env("SSH_TTY", "test")
        .arg("browser")
        .args(args);
        let client = thread::spawn(move || cmd.output().expect("run CLI"));
        while !client.is_finished() {
            h.frame(Duration::ZERO);
            thread::yield_now();
        }
        let output = client.join().expect("CLI");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .expect("output")
            .trim()
            .to_owned()
    };
    let id = run(&["open", "one.test"]);
    run(&["navigate", &id, "two.test"]);
    let list = run(&["list", "--json"]);
    let list: Value = serde_json::from_str(&list).expect("list");
    assert_eq!(list[0]["tabId"], id);
    assert_eq!(list[0]["url"], "https://two.test");
    run(&["close", &id]);
    assert_eq!(run(&["list", "--json"]), "[]");
}

#[test]
fn extension_reload_preserves_running_package_and_rejects_identity_changes() {
    let mut h = listening(ready(terminal().0, &[42]));
    let dir = h.rt.state.runner.state_path.with_file_name("dev");
    std::fs::create_dir(&dir).expect("extension fixture");
    let file = dir.join("package.json");
    let write = |name: &str, v: &str| {
        std::fs::write(
            &file,
            json!({"name":name,"version":v,"muxy":{}}).to_string(),
        )
        .expect("extension fixture");
    };
    write("hello", "1.0.0");
    let load = json!({"path":dir});
    let key = json!({"name":"hello"});
    assert_eq!(h.call("extension.load", &load), Ok(key.clone()));
    assert_eq!(
        h.call("extension.status", &key).expect("extension fixture")["enabled"],
        false
    );
    h.call("extension.enable", &key).expect("extension fixture");
    std::fs::write(&file, "{").expect("extension fixture");
    assert!(h.call("extension.reload", &key).is_err());
    write("other", "2.0.0");
    assert!(h.call("extension.load", &load).is_err());
    assert!(h.call("extension.reload", &key).is_err());
    assert_eq!(
        h.call("extension.status", &key).expect("extension fixture")["version"],
        "1.0.0"
    );
    write("hello", "3.0.0");
    h.call("extension.load", &load).expect("extension fixture");
    let current = h.call("extension.status", &key).expect("extension fixture");
    assert_eq!(current["enabled"], true);
    assert_eq!(current["version"], "3.0.0");
    assert!(h.call("extension.uninstall", &key).is_err());
    h.call("extension.unload", &key).expect("extension fixture");
    assert!(file.exists() && h.call("extension.status", &key).is_err());
}

#[cfg(not(windows))]
#[test]
#[ignore = "Requires MUXY_TEST_CLI pointing at the built CLI"]
fn extension_cli_round_trip() {
    let mut h = listening(ready(terminal().0, &[42]));
    let dir = h.rt.state.runner.state_path.with_file_name("source");
    std::fs::create_dir(&dir).expect("extension fixture");
    let file = dir.join("package.json");
    std::fs::write(&file, r#"{"name":"hello","version":"1.0.0","muxy":{"events":["settings.changed"],"commands":[{"id":"ping","title":"Ping"}]}}"#)
        .expect("extension fixture");
    let mut run = |args: &[&str]| {
        let mut cmd = std::process::Command::new(
            std::env::var_os("MUXY_TEST_CLI").expect("extension fixture"),
        );
        cmd.env_clear()
            .env("HOME", &dir)
            .env("MUXY_DIR", dir.parent().expect("extension fixture"))
            .env("SSH_TTY", "test")
            .arg("extension")
            .args(args);
        let client = thread::spawn(move || cmd.output().expect("extension fixture"));
        while !client.is_finished() {
            h.frame(Duration::ZERO);
            thread::sleep(Duration::from_millis(1));
        }
        let out = client.join().expect("extension fixture");
        assert!(
            out.status.success(),
            "{args:?} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).expect("extension fixture")
    };
    assert_eq!(
        run(&["load", dir.to_str().expect("extension fixture")]).trim(),
        "hello"
    );
    assert!(run(&["list"]).contains("disabled\tunpacked"));
    run(&["enable", "hello"]);
    run(&["reload", "hello"]);
    assert!(run(&["status", "hello"]).contains("enabled"));
    run(&["run", "hello", "ping"]);
    run(&["emit", "hello", "settings.changed", r#"{"key":"hi"}"#]);
    #[cfg(not(windows))]
    assert_eq!(run(&["pages", "hello", "--json"]).trim(), "[]");
    run(&["logs", "hello", "--lines", "1"]);
    run(&["disable", "hello"]);
    run(&["unload", "hello"]);
    assert!(!run(&["list"]).contains("hello") && file.exists());
}

#[test]
fn extension_store_rejects_replaced_sources_and_disables_new_permissions() {
    use muxy_app_core::extensions::Marketplace;
    let mut h = ready(terminal().0, &[42]);
    let s = &mut h.desktop.model;
    let directory = s.extensions.directory();
    std::fs::create_dir_all(&directory).expect("registry");
    let stage = |version: &str, permissions: Vec<&str>| {
        let dir = tempfile::tempdir_in(&directory).expect("stage");
        let p = dir.path().join("package");
        std::fs::create_dir(&p).expect("package");
        std::fs::write(
            p.join("package.json"),
            json!({"name":"reader","version":version,"muxy":{"permissions":permissions}})
                .to_string(),
        )
        .expect("manifest");
        dir
    };
    let other = Marketplace::parse("test/market").expect("marketplace");
    s.extensions
        .add_marketplace(other.clone())
        .expect("additional source");
    s.install_package(&stage("1.0.0", vec![]), "reader", &other, None)
        .expect("install");
    assert!(s.extensions.enabled("reader").is_none());
    s.extensions.set_enabled("reader", true).expect("enable");
    let old = s.extensions.extensions["reader"].clone();
    let next = stage("1.1.0", vec!["commands:exec"]);
    assert!(
        s.install_package(&next, "reader", &Marketplace::official(), Some(&old))
            .is_err()
    );
    assert_eq!(
        s.extensions.enabled("reader").expect("unchanged").version,
        "1.0.0"
    );
    s.install_package(&next, "reader", &other, Some(&old))
        .expect("upgrade");
    assert!(s.extensions.enabled("reader").is_none());
    assert_eq!(s.extensions.source("reader"), other);
    let update = stage("1.2.0", vec![]);
    assert!(
        s.install_package(&update, "reader", &other, Some(&old))
            .is_err()
    );
    s.extensions.set_enabled("reader", true).expect("enable");
    let current = s.extensions.extensions["reader"].clone();
    s.install_package(&update, "reader", &other, Some(&current))
        .expect("fewer permissions");
    assert_eq!(
        s.extensions
            .enabled("reader")
            .expect("still enabled")
            .version,
        "1.2.0"
    );
    let mut out = vec![];
    s.check_market(&mut out);
    assert!(!out.is_empty());
    out.clear();
    s.check_market(&mut out);
    assert!(out.is_empty());
    let names = [("reader".to_owned(), other)];
    let versions = || {
        Ok(std::collections::BTreeMap::from([(
            "reader".into(),
            "1.3.0".into(),
        )]))
    };
    s.market_result(&names, versions(), &mut out);
    assert_eq!(s.extension_updates, 1);
    s.market_result(&names, Err("offline".into()), &mut out);
    assert_eq!(s.extension_updates, 1);
    out.clear();
    s.check_market(&mut out);
    assert!(!out.is_empty());
    s.market_result(
        &[("reader".into(), Marketplace::official())],
        versions(),
        &mut out,
    );
    assert_eq!(s.extension_updates, 0);
    s.manage("remove", "reader", &mut out).expect("remove");
    s.market_result(&names, versions(), &mut out);
    assert_eq!(s.extension_updates, 0);
}

#[cfg(not(windows))]
fn running_extension(source: &str) -> Headless {
    let mut h = listening(ready(terminal().0, &[42]));
    let dir = h.rt.state.runner.state_path.with_file_name("notes");
    std::fs::create_dir(&dir).expect("folder");
    let manifest = json!({"name":"notes","version":"1.0.0","muxy":{
        "permissions":["panels:write","storage:read","storage:write","commands:exec","commands:read","commands:run","tabs:write","tabs:read","panes:read","panes:write","projects:read","projects:write"],
        "railItems":[{"id":"create","icon":"star","command":"new","visible":false}],
        "commands":[{"id":"new","title":"New note"}],
        "background":"background.js",
        "tabTypes":[{"id":"reader","title":"Reader","entry":"note.html"}],
        "events":["settings.changed","panel.opened","panel.closed"],
        "settings":[{"key":"greeting","title":"Greeting","type":"string","defaultValue":"hello"}],
        "panels":[{"id":"note","entry":"note.html","mode":"detached"},{"id":"dock","entry":"note.html","mode":"pinned"}]
    }});
    for (file, text) in [
        ("background.js", source),
        ("note.html", "<body>Notes</body>"),
        ("package.json", &manifest.to_string()),
    ] {
        std::fs::write(dir.join(file), text).expect("resource");
    }
    h.call("extension.load", &json!({"path":dir}))
        .expect("load");
    h.call("extension.enable", &json!({"name":"notes"}))
        .expect("enable");
    h
}
#[cfg(not(windows))]
fn wait_extension(h: &mut Headless, done: impl Fn(&crate::state::S) -> bool) {
    for _ in 0..300 {
        h.frame(Duration::ZERO);
        if done(&h.rt.state.model) {
            return;
        }
        thread::sleep(Duration::from_millis(5));
    }
    panic!(
        "extension did not respond: {:?}",
        h.call("extension.status", &json!({"name":"notes"}))
    );
}

#[cfg(not(windows))]
#[test]
fn extension_background_restores_instances_and_expires_consent() {
    let mut h = running_extension(
        r"
        const show=id=>muxy.panels.open('note',{id},{instance:id});
        for (const id of muxy.storage.keys()) show(id);
        muxy.events.subscribe('command.new',()=>{
            for(const id of ['one','two']){muxy.storage.set(id,true);show(id);}
            muxy.exec(['echo','pending']);
        });
        console.log('listening');
    ",
    );
    let name = json!({"name":"notes"});
    wait_extension(&mut h, |s| {
        s.tail("notes", 10).to_string().contains("listening")
    });
    h.call("extension.run", &json!({"name":"notes","command":"new"}))
        .expect("command");
    wait_extension(&mut h, |s| {
        s.host.views.len() == 2
            && s.tail("notes", 10)
                .to_string()
                .contains("waiting for permission")
    });
    let status = h.call("extension.status", &name).expect("waiting");
    assert_eq!(status["waiting_prompts"], 1);
    assert!(status["log"].to_string().contains("waiting for permission"));
    let old: Vec<_> = h.rt.state.model.host.views.keys().copied().collect();
    h.call("extension.reload", &name).expect("restart");
    wait_extension(&mut h, |s| s.host.views.len() == 2);
    let views = &h.rt.state.model.host.views;
    assert!(old.iter().all(|id| !views.contains_key(id)));
    for id in ["one", "two"] {
        assert!(
            views
                .values()
                .any(|v| v.instance.as_deref() == Some(id) && v.descriptor.data["id"] == id)
        );
    }
    assert_eq!(
        h.call("extension.status", &name).expect("restarted")["waiting_prompts"],
        0
    );
    h.call("extension.disable", &name).expect("disable");
    assert!(h.rt.state.model.host.views.is_empty());
    assert!(
        h.call("extension.run", &json!({"name":"notes","command":"new"}))
            .is_err()
    );
}
#[cfg(not(windows))]
#[test]
fn extension_modal_protects_unsaved_input_when_outside_dismissal_is_disabled() {
    let mut h = running_extension("muxy.panels.open('note');");
    wait_extension(&mut h, |s| !s.host.views.is_empty());
    let page = *h.rt.state.model.host.views.keys().next().expect("page");
    for dismiss in [false, true] {
        h.rt.update(|d, _| {
            let result = invoke_page(
                &mut d.model,
                page,
                "modal.openWebview",
                &json!({"entry":"note.html","dismissOnOutsideClick":dismiss}),
            );
            assert_eq!(result["ok"], true, "{result}");
        });
        h.frame(Duration::ZERO);
        let s = &h.rt.state.model;
        let modal = *s
            .host
            .views
            .iter()
            .find(|(_, v)| v.kind == "modal")
            .expect("child")
            .0;
        h.frame(Duration::from_millis(350));
        assert!(h.rt.find(&format!("extension-{modal}-scrim")).is_some());
        h.rt.pointer_down(120., 150.);
        h.rt.pointer_up(120., 150.);
        h.frame(Duration::from_millis(600));
        assert_eq!(h.rt.state.model.host.views.contains_key(&modal), !dismiss);
        if !dismiss {
            h.rt.update(|d, _| d.model.close_surface(modal, Value::Null, &mut vec![]));
            h.frame(Duration::ZERO);
            h.frame(Duration::from_millis(350));
        }
    }
}

#[cfg(not(windows))]
#[test]
fn extension_modal_belongs_to_its_opener_and_cancels_once() {
    let mut h = running_extension("");
    let s = &mut h.rt.state.model;
    let mut out = vec![];
    s.settings.appearance.agent_sessions_visible = true;
    s.panel_call(
        "notes",
        "panels.open",
        &json!({"panelID":"dock","options":{"scope":"project"}}),
        &mut out,
    )
    .expect("dock");
    assert!(!s.settings.appearance.agent_sessions_visible);
    let (&page, view) = s.host.views.first_key_value().expect("project panel");
    assert_eq!(view.project, s.state.current_project_id());
    let request = |s: &mut crate::state::S, page, verb: &str, args: Value| {
        let (sender, receiver) = std::sync::mpsc::channel();
        s.invoke(
            Some(page),
            None,
            &json!({"verb":verb,"args":args}).to_string(),
            Box::new(move |result| {
                sender
                    .send(serde_json::from_str::<Value>(&result).expect("json"))
                    .expect("reply");
            }),
            &mut vec![],
        );
        receiver
    };
    let open = request(s, page, "modal.openWebview", json!({"entry":"note.html"}))
        .try_recv()
        .expect("open");
    let args = open["value"].clone();
    let modal = *s
        .host
        .views
        .iter()
        .find(|(_, v)| v.kind == "modal")
        .expect("child")
        .0;
    assert_eq!(
        request(s, modal, "modal.awaitWebview", args.clone())
            .try_recv()
            .expect("wrong owner")["ok"],
        false
    );
    let answer = request(s, page, "modal.awaitWebview", args.clone());
    assert!(answer.try_recv().is_err());
    s.close_surface(modal, Value::Null, &mut out);
    assert_eq!(
        answer.try_recv().expect("cancel"),
        json!({"ok":true,"value":null})
    );
    assert_eq!(
        request(s, page, "modal.awaitWebview", args)
            .try_recv()
            .expect("already consumed")["ok"],
        false
    );
    s.displace_extension();
    assert!(s.host.views.is_empty());
}

#[cfg(not(windows))]
fn invoke_page(s: &mut crate::state::S, id: PaneId, verb: &str, args: &Value) -> Value {
    let (tx, rx) = std::sync::mpsc::channel();
    s.invoke(
        Some(id),
        None,
        &json!({"verb":verb,"args":args}).to_string(),
        Box::new(move |result| {
            tx.send(result).expect("reply");
        }),
        &mut vec![],
    );
    serde_json::from_str(&rx.try_recv().expect("synchronous response")).expect("json")
}

#[cfg(not(windows))]
#[test]
fn extension_rail_and_commands_obey_ownership_and_disable() {
    let mut h = running_extension("muxy.rail.show('create');muxy.panels.open('note');");
    wait_extension(&mut h, |s| !s.host.views.is_empty());
    let s = &mut h.rt.state.model;
    let id = *s.host.views.keys().next().expect("note");
    assert_eq!(s.items.len(), 1);
    let list = invoke_page(s, id, "commands.list", &json!({}));
    let commands = list["value"].as_array().expect("commands");
    assert!(commands.iter().any(|c| c["id"] == "new_tab"));
    for key in [
        "quit",
        "end_all_sessions_and_quit",
        "install_command_line_tool",
        "toggle_full_screen",
        "browser_copy_url",
    ] {
        assert!(!commands.iter().any(|c| c["id"] == key));
        assert_eq!(
            invoke_page(s, id, "commands.run", &json!({"id":key}))["ok"],
            false
        );
    }
    assert_eq!(
        invoke_page(s, id, "rail.set", &json!({"id":"missing","visible":false}))["ok"],
        false
    );
    assert_eq!(
        invoke_page(s, id, "rail.set", &json!({"id":"create","visible":false}))["ok"],
        true
    );
    assert!(s.items.is_empty());
    assert_eq!(
        invoke_page(s, id, "rail.set", &json!({"id":"create","visible":true}))["ok"],
        true
    );
    assert_eq!(s.items.len(), 1);
    assert_eq!(
        invoke_page(s, id, "files.read", &json!({"path":"secret"}))["ok"],
        false
    );
    assert_eq!(
        invoke_page(s, id, "tabs.pin", &json!({"tabId":"bad"}))["ok"],
        false
    );
    h.call("extension.disable", &json!({"name":"notes"}))
        .expect("disable");
    assert!(h.rt.state.model.items.is_empty());
    assert!(
        !h.rt.state.model.extensions.extensions["notes"]
            .manifest
            .rail_items[0]
            .visible
    );
    assert_eq!(
        invoke_page(&mut h.rt.state.model, id, "tabs.list", &json!({}))["ok"],
        false
    );
}

#[cfg(not(windows))]
#[test]
fn extension_close_veto_ignores_other_pages_and_stale_answers() {
    let mut h = running_extension("");
    let s = &mut h.rt.state.model;
    let mut out = vec![];
    for instance in ["one", "two"] {
        s.panel_call(
            "notes",
            "panels.open",
            &json!({"panelID":"note","options":{"instance":instance}}),
            &mut out,
        )
        .expect("panel");
    }
    let ids: Vec<_> = s.host.views.keys().copied().collect();
    s.host.ready.insert(ids[0]);
    let request = |s: &mut crate::state::S| {
        let mut out = vec![];
        s.request_surface_close(ids[0], &mut out);
        out.into_iter()
            .find_map(|e| match e {
                crate::state::Effect::Timer(crate::state::TimerKey::PageClose(id), Some(_)) => {
                    Some(id)
                }
                _ => None,
            })
            .expect("deadline")
    };
    let token = request(s);
    let veto = json!({"callID":token.to_string(),"prevent":true});
    let resolve = "lifecycle.resolveBeforeClose";
    assert_eq!(invoke_page(s, ids[1], resolve, &veto)["ok"], false);
    assert_eq!(invoke_page(s, ids[0], resolve, &veto)["ok"], true);
    s.resolve_close(token, false, &mut out);
    assert_eq!(s.host.views.len(), 2);
    let next = request(s);
    assert_eq!(invoke_page(s, ids[0], resolve, &veto)["ok"], false);
    s.resolve_close(next, false, &mut out);
    assert!(!s.host.views.contains_key(&ids[0]) && s.host.views.contains_key(&ids[1]));
}

#[test]
#[cfg(not(windows))]
fn extension_exec_requires_valid_arguments_and_the_same_connection() {
    use crate::state::{Msg, Win, messages::Answer, update};
    let mut h = running_extension("muxy.panels.open('note');");
    wait_extension(&mut h, |s| !s.host.views.is_empty());
    let s = &mut h.rt.state.model;
    let page = *s.host.views.keys().next().expect("panel");
    for args in [
        json!({"argv":[]}),
        json!({"argv":["x"],"shell":"x"}),
        json!({"argv":["x\0y"]}),
    ] {
        assert_eq!(invoke_page(s, page, "exec", &args)["ok"], false);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    s.invoke(
        Some(page),
        None,
        r#"{"verb":"exec","args":{"argv":["echo","yes"]}}"#,
        Box::new(move |result| {
            tx.send(result).expect("reply");
        }),
        &mut vec![],
    );
    assert!(rx.try_recv().is_err());
    let prompt = s.windows[&Win::Main]
        .prompts
        .iter()
        .next()
        .expect("prompt")
        .0;
    s.servers.get_mut(&LOCAL).expect("server").generation += 1;
    let effects = update(s, Msg::Answer(Win::Main, prompt, Answer::Confirm));
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, crate::state::Effect::Files(..)))
    );
    assert!(rx.try_recv().expect("answer").contains("expired"));
}

#[test]
#[cfg(not(windows))]
fn extension_scoped_instances_return_with_their_own_project() {
    let mut h = running_extension("");
    let s = &mut h.rt.state.model;
    let first = s.state.current_project_id().expect("project");
    let mut out = vec![];
    let args = json!({"panelID":"note","options":{"scope":"project","instance":"today"}});
    s.panel_call("notes", "panels.open", &args, &mut out)
        .expect("first");
    let page = *s.host.views.keys().next().expect("first note");
    let second = s
        .state
        .add_project(LOCAL, s.settings_path.with_file_name("notes"))
        .expect("project");
    s.state.select_project(second).expect("select");
    assert!(!s.host.views[&page].visible(s));
    s.panel_call("notes", "panels.open", &args, &mut out)
        .expect("second");
    assert_eq!(s.host.views.len(), 2);
    s.panel_call("notes", "panels.close", &args, &mut out)
        .expect("close current");
    s.state.select_project(first).expect("return");
    assert!(s.host.views[&page].visible(s));
    assert_eq!(s.host.views.len(), 1);
}

#[test]
#[cfg(not(windows))]
fn extension_settings_validate_values_and_deliver_changes() {
    let mut h = running_extension(
        "muxy.events.subscribe('settings.changed',e=>console.log('changed '+e.key));muxy.panels.open('note');",
    );
    wait_extension(&mut h, |s| !s.host.views.is_empty());
    let page = *h.rt.state.model.host.views.keys().next().expect("note");
    let s = &mut h.rt.state.model;
    assert_eq!(
        invoke_page(s, page, "settings.get", &json!({"key":"other"}))["ok"],
        false
    );
    assert_eq!(
        invoke_page(
            s,
            page,
            "settings.set",
            &json!({"key":"greeting","value":false})
        )["ok"],
        false
    );
    let mut out = vec![];
    s.invoke(
        Some(page),
        None,
        r#"{"verb":"settings.set","args":{"key":"greeting","value":"hi"}}"#,
        Box::new(|_| {}),
        &mut out,
    );
    assert_eq!(
        invoke_page(s, page, "settings.all", &json!({}))["value"]["greeting"],
        "hi"
    );
    wait_extension(&mut h, |s| {
        s.tail("notes", 10).to_string().contains("changed greeting")
    });
    let s = &mut h.rt.state.model;
    invoke_page(s, page, "settings.reset", &json!({"key":"greeting"}));
    assert_eq!(
        invoke_page(s, page, "settings.get", &json!({"key":"greeting"}))["value"],
        "hello"
    );
}

#[cfg(not(windows))]
fn panel_request(h: &mut Headless, verb: &str, args: &Value) -> Value {
    let (tx, rx) = std::sync::mpsc::channel();
    let page = *h.rt.state.model.host.views.keys().next().expect("panel");
    let payload = json!({"verb":verb,"args":args}).to_string();
    crate::desktop::post(
        h.rt.state.runner.handle.as_ref().expect("runtime"),
        crate::state::messages::change(move |s, out| {
            s.invoke(
                Some(page),
                None,
                &payload,
                Box::new(move |result| {
                    tx.send(result).expect("reply");
                }),
                out,
            );
        }),
    );
    for _ in 0..100 {
        h.frame(Duration::from_millis(10));
        if let Ok(result) = rx.try_recv() {
            return serde_json::from_str(&result).expect("response");
        }
        thread::sleep(Duration::from_millis(1));
    }
    panic!("no response to {verb}");
}

#[test]
#[cfg(not(windows))]
fn extension_tab_and_pane_controls_preserve_ids_and_reject_invalid_targets() {
    let mut h = running_extension("muxy.panels.open('note');");
    wait_extension(&mut h, |s| !s.host.views.is_empty());
    let first = panel_request(&mut h, "tabs.list", &json!({}))["value"][0].clone();
    let id = &first["id"];
    assert_eq!(
        panel_request(&mut h, "tabs.new", &json!({"beside":id,"side":"above"}))["ok"],
        false
    );
    let new = panel_request(&mut h, "tabs.new", &json!({"beside":id,"side":"left"}));
    assert_eq!(new["ok"], true, "{new}");
    let tabs = panel_request(&mut h, "tabs.list", &json!({}))["value"].clone();
    assert_eq!(tabs[0]["id"], new["value"]);
    assert_eq!(tabs[1]["id"], *id);
    for (verb, args) in [
        ("tabs.dock", json!({"tabId":id})),
        ("tabs.move", json!({"tabId":id,"index":42})),
        ("tabs.close", json!({"tabId":id,"scope":"all"})),
        ("panes.focus", json!({"paneID":"bad"})),
        ("projects.sort", json!({"order":"size"})),
        ("projects.restore", json!({"index":44})),
    ] {
        assert_eq!(panel_request(&mut h, verb, &args)["ok"], false, "{verb}");
    }
    panel_request(&mut h, "tabs.pin", &json!({"tabId":id}));
    panel_request(&mut h, "tabs.rename", &json!({"tabId":id,"title":"build"}));
    let tabs = panel_request(&mut h, "tabs.list", &json!({}))["value"].clone();
    assert_eq!(tabs[0]["id"], *id);
    assert_eq!(tabs[0]["customTitle"], "build");
    assert_eq!(tabs[0]["isPinned"], true);
    let pane = &first["paneIDs"][0];
    for _ in 0..2 {
        panel_request(&mut h, "panes.zoom", &json!({"paneID":pane,"zoomed":true}));
    }
    let project = h.rt.state.model.state.current_project().expect("project");
    assert_eq!(json!(project.tabs[0].zoomed), *pane);
    panel_request(&mut h, "projects.sort", &json!({"order":"nameDescending"}));
    assert_eq!(
        h.rt.state.model.settings.appearance.sidebar_project_order,
        muxy_app_core::settings::ProjectOrder::NameDescending
    );
}

#[test]
#[cfg(not(windows))]
fn extension_tab_preflight_and_singletons_do_not_leave_orphan_tabs() {
    let mut h = running_extension("muxy.panels.open('note');");
    wait_extension(&mut h, |s| !s.host.views.is_empty());
    let before = panel_request(&mut h, "tabs.list", &json!({}));
    for args in [
        json!({"kind":"terminal","directory":"../missing/child","command":"echo"}),
        json!({"kind":"extensionWebView","extension":{"id":"missing","tabType":"bad"}}),
    ] {
        assert_eq!(panel_request(&mut h, "tabs.open", &args)["ok"], false);
    }
    assert_eq!(panel_request(&mut h, "tabs.list", &json!({})), before);
    let args = json!({"kind":"extensionWebView","extension":{"id":"notes","tabType":"reader","singleton":true,"data":{"note":"read"}}});
    let opened = panel_request(&mut h, "tabs.open", &args);
    assert_eq!(opened["ok"], true, "{opened}");
    assert_eq!(panel_request(&mut h, "tabs.open", &args), opened);
    let list = panel_request(&mut h, "tabs.list", &json!({}));
    assert_eq!(list["value"].as_array().expect("tabs").len(), 2);
    assert_eq!(list["value"][1]["kind"], "extensionWebView");
    assert_eq!(list["value"][1]["id"], opened["value"]);
}

#[test]
#[cfg(not(windows))]
fn extension_remembered_denial_blocks_repeated_execution() {
    use crate::state::{Msg, Win, messages::Answer, update};
    let mut h = running_extension("muxy.panels.open('note');");
    wait_extension(&mut h, |s| !s.host.views.is_empty());
    let s = &mut h.rt.state.model;
    let page = *s.host.views.keys().next().expect("panel");
    let (tx, rx) = std::sync::mpsc::channel();
    let args = json!({"argv":["echo","review"]});
    s.invoke(
        Some(page),
        None,
        &json!({"verb":"exec","args":args}).to_string(),
        Box::new(move |result| {
            tx.send(result).expect("reply");
        }),
        &mut vec![],
    );
    let prompt = s.windows[&Win::Main]
        .prompts
        .iter()
        .next()
        .expect("prompt")
        .0;
    let effects = update(s, Msg::Answer(Win::Main, prompt, Answer::Update(3, false)));
    assert!(rx.try_recv().expect("denial").contains("permission denied"));
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, crate::state::Effect::Files(..)))
    );
    assert_eq!(
        invoke_page(s, page, "exec.start", &args)["error"],
        "permission denied"
    );
    assert!(s.windows[&Win::Main].prompts.is_empty());
}

#[test]
#[cfg(not(windows))]
fn extension_panel_updates_return_the_state_of_the_calling_instance() {
    let mut h = running_extension(
        "muxy.panels.open('note',{}, {instance:'work'});muxy.panels.open('note',{}, {instance:'personal'});",
    );
    wait_extension(&mut h, |s| s.host.views.len() == 2);
    let s = &mut h.rt.state.model;
    let (&page, view) = s.host.views.first_key_value().expect("first");
    let name = view.instance.clone();
    let state = invoke_page(
        s,
        page,
        "panel.update",
        &json!({"options":{"title":"Private","movable":false,"resizable":false}}),
    );
    assert_eq!(state["value"]["title"], "Private");
    assert_eq!(state["value"]["instance"], json!(name));
    assert_eq!(state["value"]["movable"], false);
    assert_eq!(state["value"]["resizable"], false);
    let other = *s.host.views.keys().find(|&&id| id != page).expect("other");
    assert_ne!(s.panel_state(other).expect("state")["title"], "Private");
}

#[cfg(not(windows))]
#[test]
fn composer_and_extension_panels_replace_each_other_without_losing_the_draft() {
    let mut h = running_extension("");
    let s = &mut h.rt.state.model;
    let mut out = vec![];
    s.settings.composer.presentation = muxy_app_core::settings::ComposerPresentation::Panel;
    s.settings.composer.clear_on_close = false;
    let args = json!({"panelID":"dock","options":{"scope":"project"}});
    s.panel_call("notes", "panels.open", &args, &mut out)
        .expect("dock");
    let page = *s.host.views.keys().next().expect("panel");
    s.composer_api("composer.setDraft", &json!({"text":"pending"}), &mut out)
        .expect("draft");
    assert!(!s.host.views.contains_key(&page));
    assert!(s.composer.open());
    s.panel_call("notes", "panels.open", &args, &mut out)
        .expect("dock");
    assert!(!s.composer.open());
    assert_eq!(
        s.composer_api("composer.getDraft", &Value::Null, &mut out)
            .expect("read"),
        "pending"
    );
}

#[cfg(not(windows))]
#[test]
fn extension_panel_drag_restores_only_the_unnamed_frame() {
    let mut h = running_extension("");
    let open = |h: &mut Headless, options: Value| {
        h.rt.update(|d, _| {
            d.model
                .panel_call(
                    "notes",
                    "panels.open",
                    &json!({"panelID":"note","options":options}),
                    &mut vec![],
                )
                .expect("open");
        });
    };
    open(
        &mut h,
        json!({"frame":{"x":80,"y":80,"width":200,"height":120},
        "maxSize":{"width":230,"height":180},"clickThrough":true,"chrome":"none",
        "dragRegions":[{"x":30,"y":30,"width":60,"height":20}]}),
    );
    let page = *h.rt.state.model.host.views.keys().next().expect("page");
    let mut drag = |key: &str, dx, dy| {
        h.frame(Duration::from_millis(350));
        let (x, y) =
            h.rt.find(&format!("extension-{page}-{key}"))
                .expect("drag target");
        h.rt.pointer_down(x, y);
        h.frame(Duration::ZERO);
        h.rt.pointer_move(x + dx, y + dy);
        h.frame(Duration::from_millis(16));
        h.rt.pointer_up(x + dx, y + dy);
        h.frame(Duration::from_millis(350));
    };
    drag("drag-0", 40., 30.);
    drag("-1-0", -90., 0.);
    drag("1-1", 100., 100.);
    let state = &mut h.rt.state.model;
    let frame = state.panel_state(page).expect("state")["frame"].clone();
    assert_eq!(frame, json!({"x":90.,"y":110.,"width":230.,"height":180.}));
    state.host.views.remove(&page);
    open(&mut h, json!({}));
    open(&mut h, json!({"instance":"another"}));
    let model = &h.rt.state.model;
    for (&id, v) in &model.host.views {
        assert_eq!(
            model.panel_state(id).expect("state")["frame"] == frame,
            v.instance.is_none()
        );
    }
}
