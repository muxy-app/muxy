mod api;
mod hidden_worktrees;
mod marketplaces;
mod pages;
mod project_icons;
mod rail;
pub(super) mod secrets;

use super::*;
use crate::model::tests::{first_project, launch, project_id, state_with_project, stub_boot};
use muxy_app_core::{AppState, TabId};
use muxy_ui::runtime::TestAppContext;

#[muxy_ui::test]
fn a_script_whose_engine_stops_no_longer_counts_as_running(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let (script, _engine) =
        muxy_desktop_core::javascript::Script::start(String::new()).expect("script");
    let (events, receiver) = async_channel::bounded(1);
    view.update(cx, |model, cx| {
        let script = model.follow_script("stopped".into(), None, script, receiver, cx);
        model.extensions.backgrounds.insert(
            "stopped".into(),
            background::Background {
                script,
                version: "1.0.0".into(),
            },
        );
    });
    drop(events);
    crate::model::tests::pump_until(cx, |cx| {
        view.read_with(cx, |model, _| model.extensions.scripts.is_empty())
    });
    view.read_with(cx, |model, _| assert!(!model.background_running("stopped")));
}

#[muxy_ui::test]
fn a_call_without_its_permission_or_against_a_deny_rule_is_refused(cx: &mut TestAppContext) {
    use muxy_app_core::extensions::{Choice, Extension, Grants, Manifest};
    let (boot, _requests) = stub_boot(state_with_project());
    let profile = tempfile::tempdir().expect("profile");
    let (view, cx) = launch(boot, cx);
    cx.run_until_parked();
    view.update_in(cx, |model, window, cx| {
        let mut engines = Vec::new();
        let mut calls =
            [("reader", "files:read"), ("writer", "files:write")].map(|(name, grant)| {
                let manifest: Manifest =
                    serde_json::from_value(json!({"permissions": [grant]})).expect("manifest");
                let registry = &mut model.extensions.registry;
                registry.extensions.insert(
                    name.into(),
                    Extension {
                        name: name.into(),
                        version: "1.0.0".into(),
                        directory: profile.path().into(),
                        manifest,
                    },
                );
                registry.set_enabled(name, true).expect("enabled");
                let (script, _) =
                    muxy_desktop_core::javascript::Script::start(String::new()).expect("script");
                let (engine, events) = async_channel::bounded(1);
                engines.push(engine);
                let script = model.follow_script(name.into(), None, script, events, cx);
                let (reply, replies) = std::sync::mpsc::sync_channel(1);
                let call = Call {
                    owner: name.into(),
                    epoch: model.extensions.epoch_for(name),
                    generation: model.servers.local.generation,
                    project: project_id(&model.state),
                    verb: "files.write".into(),
                    args: json!({"path": "notes.txt", "content": "x"}),
                    reply: Reply::Script(script, reply),
                    approved: false,
                };
                (Some(call), replies)
            });
        let writer = calls[1].0.as_ref().expect("call");
        let request = model.consent_request(writer).expect("valid").expect("asks");
        let mut grants = Grants::load(profile.path()).expect("grants");
        grants
            .remember("writer", &request, Choice::DenyAndRemember)
            .expect("remembered");
        model.extensions.grants = Ok(grants);
        for ((call, replies), error) in calls.iter_mut().zip([
            "permission denied (files:write)",
            "user denied consent for files.write",
        ]) {
            model.extension_call(call.take().expect("call"), window, cx);
            let reply = replies.try_recv().expect("an answer without a prompt");
            let reply: Value = serde_json::from_str(&reply).expect("reply");
            assert_eq!(
                (&reply["ok"], &reply["error"]),
                (&json!(false), &json!(error))
            );
        }
    });
}

#[muxy_ui::test]
fn exec_consent_preflight_validates_sync_and_async_commands(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.read_with(cx, |model, _| {
        assert_eq!(model.extensions.next, 0);
        for verb in ["exec", "exec.start"] {
            let (reply, _replies) = std::sync::mpsc::sync_channel(1);
            let mut call = Call {
                owner: "files".into(),
                epoch: model.extensions.epoch_for("files"),
                generation: model.servers.local.generation,
                project: project_id(&model.state),
                verb: verb.into(),
                args: Value::Null,
                reply: Reply::Script(1, reply),
                approved: false,
            };
            for args in [
                json!({"argv": ["perl", "-e", "exec @ARGV", "--", "git", "ls-files", "-z"]}),
                json!({
                    "id": "1",
                    "argv": ["sh", "-c", "grep -rnF -f - -- . | head -n 120"],
                    "stdin": "test\n",
                    "timeoutMs": 350,
                }),
                json!({"shell": "git ls-files"}),
                json!({"argv": ["git", "show", "HEAD:src/main.rs"]}),
                json!({"argv": ["git", "show", "HEAD:src/main.rs"], "cwd": "/repo/worktree"}),
            ] {
                call.args = args;
                let expected = Request::for_call(&call.owner, verb, &call.args, "")
                    .expect("exec requires consent");
                assert_eq!(
                    model.consent_request(&call),
                    Ok(Some(expected)),
                    "{verb}: {}",
                    call.args
                );
                assert!(calls::exec_request(&call, 0).is_err());
                let request = calls::exec_request(&call, 42).expect("allocated exec request");
                assert_eq!(request.job, 42);
                assert_eq!(request.project, call.project);
                assert_eq!(
                    request.cwd,
                    call.args["cwd"]
                        .as_str()
                        .map(|path| { muxy_protocol::ServerPath::from(path) })
                );
                assert_eq!(request.env["MUXY_EXTENSION_ID"], "files");
            }
            for args in [
                json!({}),
                json!({"argv": []}),
                json!({"argv": [""]}),
                json!({"argv": ["git"], "shell": "git ls-files"}),
                json!({"argv": ["git", 1]}),
                json!({"argv": ["git"], "env": {"INVALID=KEY": "value"}}),
            ] {
                call.args = args;
                assert!(
                    model.consent_request(&call).is_err(),
                    "{verb} must reject invalid arguments before consent: {}",
                    call.args
                );
            }
            let null = "exec failed to launch: arguments and environment cannot contain null bytes";
            for (args, error) in [
                (json!({"argv": ["git", "\u{0}"]}), null),
                (json!({"shell": "git\u{0}"}), null),
                (json!({"argv": ["git"], "env": {"KEY": "a\u{0}b"}}), null),
                (json!({"argv": ["git"], "env": {"K\u{0}EY": "value"}}), null),
                (
                    json!({"argv": ["git"], "cwd": "/repo\u{0}"}),
                    "exec: cwd cannot contain null bytes",
                ),
            ] {
                call.args = args;
                assert_eq!(
                    model.consent_request(&call),
                    Err(error.into()),
                    "{verb}: {}",
                    call.args
                );
            }
        }
        assert_eq!(model.extensions.next, 0);
        assert!(model.extensions.jobs.is_empty());
    });
}

#[muxy_ui::test]
fn a_finished_script_cancels_its_commands_without_a_frame(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update_in(cx, |model, window, cx| {
        let registry = &mut model.extensions.registry;
        registry.extensions.insert(
            "files".into(),
            muxy_app_core::extensions::Extension {
                name: "files".into(),
                version: "1.0.0".into(),
                directory: crate::test_support::project_directory(),
                manifest: muxy_app_core::extensions::Manifest::default(),
            },
        );
        registry.set_enabled("files", true).expect("enabled");
        let (reply, _replies) = std::sync::mpsc::sync_channel(4);
        let home = project_id(&model.state);
        let call = Call {
            owner: "files".into(),
            epoch: model.extensions.epoch_for("files"),
            generation: model.project_generation(home),
            project: home,
            verb: "exec.start".into(),
            args: json!({"id": "1", "argv": ["sleep", "60"]}),
            reply: Reply::Script(7, reply),
            approved: true,
        };
        model.extensions.jobs.insert(
            (call.reply.key(), "1".into()),
            Job {
                id: 1,
                call: call.clone(),
            },
        );
        model.dispatch_extension(
            Call {
                verb: "script.finished".into(),
                args: Value::Null,
                ..call
            },
            window,
            cx,
        );
        assert!(model.extensions.jobs.is_empty());
    });
}

#[muxy_ui::test]
fn rendering_sends_no_extension_events(cx: &mut TestAppContext) {
    use muxy_ui::runtime::Render;
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update_in(cx, |model, window, cx| {
        model.flush_extension_events(window, cx);
        let home = project_id(&model.state);
        model.state.open_terminal_tab(home).expect("tab");
        model.extensions.events.sent.borrow_mut().clear();
        let _ = model.render(window, cx);
        let _ = model.render(window, cx);
        assert!(model.extensions.events.sent.borrow().is_empty());
        model.flush_extension_events(window, cx);
        let sent = model.extensions.events.sent.take();
        assert_eq!(
            sent.iter().filter(|event| *event == "tab.created").count(),
            1
        );
        model.flush_extension_events(window, cx);
        assert!(model.extensions.events.sent.borrow().is_empty());
    });
}

#[muxy_ui::test]
fn a_terminal_tab_that_cannot_open_leaves_nothing_behind(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let directory = tempfile::tempdir().expect("directory");
    view.update(cx, |model, cx| {
        let before = model.state.clone();
        let args = json!({"kind": "terminal", "command": "echo hi"});

        let outside = json!({"kind": "terminal", "directory": "../../../../../../../../nope"});
        assert!(model.extension_open_tab(&outside, cx).is_err());
        assert_eq!(model.state, before);

        let path = std::mem::replace(&mut model.path, directory.path().to_path_buf());
        assert_eq!(
            model.extension_open_tab(&args, cx),
            Err("Could not save tabs".to_owned())
        );
        assert_eq!(model.state, before);

        model.path = path;
        let tab = model.extension_open_tab(&args, cx).expect("opened");
        assert_eq!(
            model.active_tab().map(|tab| json!(tab.to_string())),
            Some(tab)
        );
    });
}

#[muxy_ui::test]
fn extensions_split_tabs_into_groups(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let [a, b, c] = [0, 1, 2].map(|index| {
        let tab = state.open_terminal_tab(home).expect("tab");
        let pane = state.window().active_pane.expect("pane");
        state
            .set_pane_session(pane, muxy_protocol::SessionId::new(300 + index))
            .expect("session");
        tab
    });
    state.select_tab(home, a).expect("select");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let split = |tab: TabId, beside: TabId, edge: &str| json!({"tabId": tab.to_string(), "besideId": beside.to_string(), "edge": edge});
    let groups = |model: &AppModel| {
        first_project(&model.state)
            .groups()
            .map_or_else(Vec::new, |groups| {
                groups
                    .layout()
                    .leaves()
                    .into_iter()
                    .filter_map(|id| groups.group(id))
                    .map(|group| group.tabs().to_vec())
                    .collect::<Vec<_>>()
            })
    };
    view.update(cx, |model, cx| {
        assert_eq!(
            model.extension_split_tab(&split(c, a, "right"), cx),
            Ok(Value::Null)
        );
        assert_eq!(groups(model), [vec![a, b], vec![c]]);
        assert_eq!(model.active_tab(), Some(c));

        assert_eq!(
            model.extension_split_tab(&split(b, c, "down"), cx),
            Ok(Value::Null)
        );
        assert_eq!(groups(model), [vec![a], vec![c], vec![b]]);

        let before = model.state.clone();
        assert_eq!(
            model.extension_split_tab(&split(a, c, "diagonal"), cx),
            Err("invalid edge 'diagonal'".into())
        );
        assert_eq!(
            model.extension_split_tab(&json!({"tabId": "nope", "besideId": a.to_string()}), cx),
            Err("tab not found nope".into())
        );
        assert!(model.extension_split_tab(&split(a, a, "left"), cx).is_err());
        assert_eq!(model.state, before);
        assert!(model.error.is_none(), "{:?}", model.error);
    });
}

#[muxy_ui::test]
fn a_call_that_waits_for_the_user_says_so(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update_in(cx, |model, window, cx| {
        let (reply, _replies) = std::sync::mpsc::sync_channel(1);
        let call = Call {
            owner: "tester".into(),
            epoch: model.extensions.epoch_for("tester"),
            generation: model.servers.local.generation,
            project: project_id(&model.state),
            verb: "exec".into(),
            args: json!({"argv": ["git", "status"]}),
            reply: Reply::Script(1, reply),
            approved: false,
        };
        let request = model
            .consent_request(&call)
            .expect("valid")
            .expect("exec asks");
        assert_eq!(model.waiting_prompts("tester"), 0);
        model.gate(call, request, window, cx);
        let log: Vec<_> = model.extensions.logs.tail("tester").collect();
        assert!(
            log.iter()
                .any(|line| line.contains("exec is waiting for the user to allow it")),
            "{log:?}"
        );
    });
}
