use std::collections::BTreeMap;
use std::sync::mpsc::Receiver;

use super::*;
use muxy_app_core::settings::{CustomCommand, RunIn};
use muxy_app_core::{Direction, PaneId};
use muxy_ui::runtime::{Entity, VisualTestContext};
use serde_json::Map;

use crate::model::tests::pump_until;

fn answer(replies: &Receiver<String>) -> Result<Value, String> {
    let reply: Value =
        serde_json::from_str(&replies.try_recv().expect("a reply")).expect("reply JSON");
    if reply["ok"] == true {
        Ok(reply["value"].clone())
    } else {
        Err(reply["error"].as_str().unwrap_or("").to_owned())
    }
}

fn send(
    view: &Entity<AppModel>,
    cx: &mut VisualTestContext,
    owner: &str,
    verb: &str,
    args: Value,
) -> Receiver<String> {
    view.update_in(cx, |model, window, cx| {
        let (reply, replies) = std::sync::mpsc::sync_channel(1);
        let call = Call {
            owner: owner.into(),
            epoch: model.extensions.epoch_for(owner),
            generation: model.servers.local.generation,
            project: model.state.current_project_id().expect("project"),
            verb: verb.into(),
            args,
            reply: Reply::Script(1, reply),
            approved: true,
        };
        model.dispatch_extension(call, window, cx);
        replies
    })
}

fn call(
    view: &Entity<AppModel>,
    cx: &mut VisualTestContext,
    verb: &str,
    args: Value,
) -> Result<Value, String> {
    answer(&send(view, cx, "tester", verb, args))
}

fn three_tabs() -> (AppState, [TabId; 3]) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let tabs = [0, 1, 2].map(|_| state.open_terminal_tab(home).expect("tab"));
    state.select_tab(home, tabs[0]).expect("select");
    (state, tabs)
}

fn sent_since(view: &Entity<AppModel>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |model, _| {
        std::mem::take(&mut *model.extensions.events.sent.borrow_mut())
    })
}

#[muxy_ui::test]
fn deleting_the_last_project_notifies_subscribers_but_required_home_rejects_consent(
    cx: &mut TestAppContext,
) {
    use crate::model::tests::state_with_home;
    use muxy_app_core::ServerId;
    for required in [true, false] {
        let mut state = state_with_home();
        let id = project_id(&state);
        let mut home = first_project(&state).descriptor();
        home.home = required;
        let page = muxy_protocol::CatalogPage {
            server: muxy_protocol::ServerIdentity::new(),
            home_directory: home.directory.clone(),
            revision: 1,
            projects: vec![home],
            next: None,
        };
        state
            .apply_catalog(ServerId::local(), &page)
            .expect("catalog");
        let (boot, _requests) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        let args = json!({"identifier":id.to_string()});
        view.update(cx, |model, cx| {
            model.sync_extension_events(cx);
            let (reply, _replies) = std::sync::mpsc::sync_channel(1);
            let request = model.consent_request(&Call {
                owner: "tester".into(),
                epoch: model.extensions.epoch_for("tester"),
                generation: model.servers.local.generation,
                project: id,
                verb: "projects.delete".into(),
                args: args.clone(),
                reply: Reply::Script(1, reply),
                approved: false,
            });
            if required {
                assert!(request.is_err());
            } else {
                assert!(matches!(request, Ok(Some(_))));
            }
        });
        sent_since(&view, cx);
        assert_eq!(call(&view, cx, "projects.delete", args).is_err(), required);
        view.update(cx, |model, cx| {
            assert_eq!(model.state.project(id).is_some(), required);
            model.sync_extension_events(cx);
            model.sync_extension_events(cx);
        });
        let changes = sent_since(&view, cx)
            .iter()
            .filter(|event| *event == "projects.changed")
            .count();
        assert_eq!(changes, usize::from(!required));
    }
}

#[muxy_ui::test]
fn extensions_rename_color_pin_and_move_any_tab(cx: &mut TestAppContext) {
    let (state, [a, b, c]) = three_tabs();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let order = |view: &Entity<AppModel>, cx: &mut VisualTestContext| {
        view.read_with(cx, |model, _| {
            first_project(&model.state)
                .tabs
                .iter()
                .map(|tab| tab.id)
                .collect::<Vec<_>>()
        })
    };
    let tab = |id: TabId| json!(id.to_string());

    assert_eq!(
        call(
            &view,
            cx,
            "tabs.rename",
            json!({"tabId": tab(a), "title": " Logs "})
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        call(
            &view,
            cx,
            "tabs.setColor",
            json!({"tabId": tab(b), "color": "blue"})
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        call(
            &view,
            cx,
            "tabs.pin",
            json!({"tabId": tab(c), "pinned": true})
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        call(
            &view,
            cx,
            "tabs.pin",
            json!({"tabId": tab(c), "pinned": true})
        ),
        Ok(Value::Null)
    );
    assert_eq!(order(&view, cx), [c, a, b]);

    let listed = call(&view, cx, "tabs.list", json!({})).expect("list");
    let entry = |id: TabId| {
        listed
            .as_array()
            .and_then(|tabs| tabs.iter().find(|entry| entry["id"] == tab(id)))
            .cloned()
            .expect("listed tab")
    };
    assert_eq!(entry(a)["customTitle"], "Logs");
    assert_eq!(
        entry(b)["color"],
        muxy_app_core::PROJECT_COLORS[8].1.to_lowercase()
    );
    assert_eq!(entry(c)["isPinned"], true);
    assert_eq!(entry(a)["paneIDs"].as_array().map(Vec::len), Some(1));

    assert_eq!(
        call(&view, cx, "tabs.move", json!({"tabId": tab(b), "index": 1})),
        Ok(Value::Null)
    );
    assert_eq!(order(&view, cx), [c, b, a]);
    assert_eq!(
        call(&view, cx, "tabs.move", json!({"tabId": tab(b), "index": 0})),
        Ok(Value::Null)
    );
    assert_eq!(order(&view, cx), [c, b, a], "pinned tabs stay first");

    assert_eq!(
        call(
            &view,
            cx,
            "tabs.rename",
            json!({"tabId": tab(a), "title": null})
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        call(
            &view,
            cx,
            "tabs.setColor",
            json!({"tabId": tab(b), "color": null})
        ),
        Ok(Value::Null)
    );
    view.read_with(cx, |model, _| {
        assert!(model.tab(a).is_some_and(|tab| tab.custom_title.is_none()));
        assert!(model.tab(b).is_some_and(|tab| tab.color.is_none()));
    });
}

#[muxy_ui::test]
fn tab_controls_reject_bad_input_and_leave_tabs_alone(cx: &mut TestAppContext) {
    let (state, [a, ..]) = three_tabs();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let tab = |id: TabId| json!(id.to_string());
    let before = view.read_with(cx, |model, _| model.state.clone());
    assert_eq!(
        call(
            &view,
            cx,
            "tabs.rename",
            json!({"tabId": "nope", "title": "x"})
        ),
        Err("tab not found nope".into())
    );
    assert_eq!(
        call(
            &view,
            cx,
            "tabs.setColor",
            json!({"tabId": tab(a), "color": "plaid"})
        ),
        Err("unknown color 'plaid'".into())
    );
    assert_eq!(
        call(&view, cx, "tabs.move", json!({"tabId": tab(a), "index": 9})),
        Err("index 9 is out of range".into())
    );
    assert_eq!(
        call(
            &view,
            cx,
            "tabs.close",
            json!({"tabId": tab(a), "scope": "everything"})
        ),
        Err("invalid scope 'everything'".into())
    );
    assert_eq!(
        call(&view, cx, "tabs.dock", json!({"tabId": tab(a)})),
        Err("the tab is in the main window".into())
    );
    view.read_with(cx, |model, _| assert_eq!(model.state, before));
}

#[muxy_ui::test]
fn extensions_open_a_tab_beside_another(cx: &mut TestAppContext) {
    let (state, [a, b, _]) = three_tabs();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let created = call(
        &view,
        cx,
        "tabs.new",
        json!({"beside": a.to_string(), "side": "right"}),
    )
    .expect("new tab");
    view.read_with(cx, |model, _| {
        let tabs: Vec<_> = first_project(&model.state)
            .tabs
            .iter()
            .map(|tab| tab.id.to_string())
            .collect();
        assert_eq!(tabs[1], created.as_str().unwrap_or(""));
        assert_eq!(tabs[2], b.to_string());
    });
    assert_eq!(
        call(
            &view,
            cx,
            "tabs.new",
            json!({"beside": a.to_string(), "side": "above"})
        ),
        Err("invalid side 'above'".into())
    );
}

#[muxy_ui::test]
fn extensions_zoom_focus_and_check_panes(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let tab = state.open_terminal_tab(home).expect("tab");
    let first = state.window().active_pane.expect("pane");
    let second = state.split_pane(first, Direction::Right).expect("split");
    state.select_tab(home, tab).expect("select");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let pane = |id: PaneId| json!({"paneID": id.to_string()});
    let zoomed = |view: &Entity<AppModel>, cx: &mut VisualTestContext| {
        view.read_with(cx, |model, _| model.tab(tab).and_then(|tab| tab.zoomed))
    };

    assert_eq!(call(&view, cx, "panes.focus", pane(first)), Ok(Value::Null));
    view.read_with(cx, |model, _| assert_eq!(model.active_pane(), Some(first)));

    let mut args = pane(second);
    args["zoomed"] = json!(true);
    assert_eq!(call(&view, cx, "panes.zoom", args.clone()), Ok(Value::Null));
    assert_eq!(zoomed(&view, cx), Some(second));
    assert_eq!(call(&view, cx, "panes.zoom", args), Ok(Value::Null));
    assert_eq!(
        zoomed(&view, cx),
        Some(second),
        "zooming twice keeps the zoom"
    );
    let mut args = pane(first);
    args["zoomed"] = json!(true);
    assert_eq!(call(&view, cx, "panes.zoom", args), Ok(Value::Null));
    assert_eq!(
        zoomed(&view, cx),
        Some(first),
        "zoom moves to the pane asked for"
    );
    assert_eq!(call(&view, cx, "panes.zoom", pane(first)), Ok(Value::Null));
    assert_eq!(zoomed(&view, cx), None, "without `zoomed` it toggles");
    let mut args = pane(second);
    args["zoomed"] = json!(false);
    assert_eq!(call(&view, cx, "panes.zoom", args), Ok(Value::Null));
    assert_eq!(zoomed(&view, cx), None);

    let listed = call(&view, cx, "panes.list", json!({})).expect("list");
    let entry = listed
        .as_array()
        .and_then(|panes| panes.iter().find(|entry| entry["id"] == second.to_string()))
        .cloned()
        .expect("listed pane");
    assert_eq!(entry["tabID"], tab.to_string());
    assert_eq!(entry["worktreeID"], home.to_string());

    assert_eq!(
        call(&view, cx, "panes.equalize", pane(first)),
        Ok(Value::Null)
    );
    assert_eq!(
        call(&view, cx, "panes.detach", pane(first)),
        Err("the terminal cannot be detached".into())
    );
    assert_eq!(
        call(
            &view,
            cx,
            "panes.split",
            json!({"paneID": first.to_string(), "direction": "sideways"})
        ),
        Err("invalid direction 'sideways'".into())
    );
    let mut args = pane(first);
    args["scope"] = json!("everywhere");
    assert_eq!(
        call(&view, cx, "panes.float", args),
        Err("invalid scope 'everywhere'".into())
    );
    assert_eq!(
        call(&view, cx, "panes.focus", json!({"paneID": "nope"})),
        Err("pane not found nope".into())
    );
    assert_eq!(
        call(
            &view,
            cx,
            "agents.focus",
            json!({"paneID": PaneId::new().to_string()})
        )
        .map_err(|error| error.starts_with("pane not found")),
        Err(true)
    );
}

#[muxy_ui::test]
fn extensions_sort_and_restore_projects(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    assert_eq!(
        call(
            &view,
            cx,
            "projects.sort",
            json!({"order": "nameDescending"})
        ),
        Ok(Value::Null)
    );
    view.read_with(cx, |model, _| {
        assert_eq!(
            model.appearance.sidebar_project_order,
            muxy_app_core::settings::ProjectOrder::NameDescending
        );
    });
    assert_eq!(
        call(&view, cx, "projects.sort", json!({"order": "size"})),
        Err("invalid order 'size'".into())
    );
    assert_eq!(
        call(&view, cx, "projects.removed", json!({})),
        Ok(json!([]))
    );
    assert_eq!(
        call(&view, cx, "projects.restore", json!({"index": 0})),
        Err("no removed project at that index".into())
    );
    assert_eq!(
        call(
            &view,
            cx,
            "projects.reveal",
            json!({"identifier": "nowhere"})
        ),
        Err("project not found nowhere".into())
    );
    assert_eq!(call(&view, cx, "projects.next", json!({})), Ok(Value::Null));
}

#[muxy_ui::test]
fn extensions_drive_the_window_and_report_it(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("a tab");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, AppModel::sync_extension_events);
    sent_since(&view, cx);

    let shown = call(&view, cx, "ui.state", json!({})).expect("state")["sidebar"] == true;
    assert_eq!(
        call(&view, cx, "ui.setSidebar", json!({"visible": !shown})),
        Ok(Value::Null)
    );
    let state = call(&view, cx, "ui.state", json!({})).expect("state");
    assert_eq!(state["sidebar"], !shown);
    assert!(sent_since(&view, cx).contains(&"ui.changed".to_owned()));

    assert_eq!(
        call(&view, cx, "ui.setSidebar", json!({"visible": false})),
        Ok(Value::Null)
    );
    view.read_with(cx, |model, _| assert!(!model.appearance.sidebar_expanded));
    assert_eq!(
        call(&view, cx, "ui.openSettings", json!({"section": "secrets"})),
        Err("unknown settings section 'secrets'".into())
    );
    assert_eq!(call(&view, cx, "ui.back", json!({})), Ok(json!(false)));
}

#[muxy_ui::test]
fn extensions_show_and_hide_an_auto_hiding_sidebar(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.appearance.sidebar_expanded = true;
        model.appearance.sidebar_auto_hide = true;
        cx.notify();
    });
    cx.run_until_parked();
    let state = call(&view, cx, "ui.state", json!({})).expect("state");
    assert_eq!(
        state["sidebar"], false,
        "an auto-hiding sidebar starts hidden"
    );

    assert_eq!(
        call(&view, cx, "ui.setSidebar", json!({"visible": true})),
        Ok(Value::Null)
    );
    view.read_with(cx, |model, _| {
        assert!(model.sidebar_peek_open());
        assert!(model.appearance.sidebar_auto_hide);
    });
    let state = call(&view, cx, "ui.state", json!({})).expect("state");
    assert_eq!(state["sidebar"], true);

    assert_eq!(
        call(&view, cx, "ui.setSidebar", json!({"visible": true})),
        Ok(Value::Null)
    );
    assert!(view.read_with(cx, |model, _| model.sidebar_peek_open()));
    assert_eq!(
        call(&view, cx, "ui.setSidebar", json!({"visible": false})),
        Ok(Value::Null)
    );
    view.read_with(cx, |model, _| {
        assert!(!model.sidebar_peek_open());
        assert!(model.appearance.sidebar_expanded);
    });
}

#[muxy_ui::test]
fn extensions_cannot_run_a_command_that_leads_nowhere(cx: &mut TestAppContext) {
    let (state, _) = three_tabs();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let next = |cx: &mut VisualTestContext| {
        let listed = call(&view, cx, "commands.list", json!({})).expect("list");
        let enabled = listed
            .as_array()
            .into_iter()
            .flatten()
            .find(|command| command["id"] == "next_tab")
            .expect("next tab")["enabled"]
            .clone();
        let run = call(&view, cx, "commands.run", json!({"id": "next_tab"}));
        (enabled, run.is_ok())
    };
    assert_eq!(next(cx), (json!(true), true));
    view.update(cx, |model, _| {
        let project = first_project(&model.state);
        let (id, tabs) = (project.id, project.tabs.iter().map(|tab| tab.id));
        for tab in tabs.skip(1).collect::<Vec<_>>() {
            model.state.close_tab(id, tab).expect("close");
        }
    });
    assert_eq!(next(cx), (json!(false), false));
}

#[muxy_ui::test]
fn extensions_list_and_run_built_in_commands_but_never_quit(cx: &mut TestAppContext) {
    let (state, _) = three_tabs();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let listed = call(&view, cx, "commands.list", json!({})).expect("list");
    let ids: Vec<_> = listed
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|command| command["id"].as_str())
        .collect();
    assert!(ids.contains(&"new_tab"), "{ids:?}");
    assert!(
        ids.contains(&"show_welcome_tour"),
        "commands without a shortcut are listed"
    );
    for reserved in [
        "quit",
        "end_all_sessions_and_quit",
        "install_command_line_tool",
        "toggle_full_screen",
        "browser_copy_url",
    ] {
        assert!(!ids.contains(&reserved), "{reserved}");
        assert_eq!(
            call(&view, cx, "commands.run", json!({"id": reserved})),
            Err(format!("command not found {reserved}"))
        );
    }

    let count = |view: &Entity<AppModel>, cx: &mut VisualTestContext| {
        view.read_with(cx, |model, _| first_project(&model.state).tabs.len())
    };
    let before = count(&view, cx);
    assert_eq!(
        call(&view, cx, "commands.run", json!({"id": "new_tab"})),
        Ok(Value::Null)
    );
    assert_eq!(count(&view, cx), before + 1);
    assert_eq!(
        call(&view, cx, "commands.run", json!({"id": "command.missing"})),
        Err("command not found command.missing".into())
    );
    assert_eq!(
        call(&view, cx, "commands.other", json!({"id": "new_tab"})),
        Err("unsupported extension API: commands.other".into())
    );
    assert_eq!(count(&view, cx), before + 1);
}

#[muxy_ui::test]
fn running_a_custom_command_asks_first(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, _| {
        model.settings.commands.push(CustomCommand {
            id: "deploy".into(),
            ..CustomCommand::new("Deploy".into(), "make deploy".into())
        });
        let (reply, _replies) = std::sync::mpsc::sync_channel(1);
        let mut call = Call {
            owner: "tester".into(),
            epoch: 0,
            generation: model.servers.local.generation,
            project: project_id(&model.state),
            verb: "commands.run".into(),
            args: json!({"id": "command.deploy"}),
            reply: Reply::Script(1, reply),
            approved: false,
        };
        let request = model.consent_request(&call).expect("valid").expect("asks");
        assert_eq!(
            request.gate,
            muxy_app_core::extensions::Gate::TabsRunCommand
        );
        assert_eq!(request.pattern, "command:make deploy");
        call.args = json!({"id": "command.missing"});
        assert_eq!(
            model
                .consent_request(&call)
                .map(|request| request.is_some()),
            Err("command not found command.missing".into())
        );
        call.args = json!({"id": "command.deploy", "command": "rm -rf /"});
        let bound = model.bind_custom_command(call.clone());
        assert_eq!(
            bound.args["command"], "make deploy",
            "the call's own text is replaced"
        );
        call.args = json!({"id": "new_tab"});
        assert!(matches!(model.consent_request(&call), Ok(None)));
        call.verb = "composer.submit".into();
        assert_eq!(
            model
                .consent_request(&call)
                .map(|request| request.is_some()),
            Err("the composer is closed".into())
        );
    });
    assert_eq!(
        call(
            &view,
            cx,
            "commands.run",
            json!({"id": "command.deploy", "command": "make deploy-old"})
        ),
        Err("command command.deploy changed; run it again".into())
    );
}

fn typed_input(requests: &Receiver<(u64, crate::boot::Work)>) -> Vec<(u32, Vec<u8>)> {
    crate::model::tests::drain_work(requests)
        .into_iter()
        .filter_map(|work| match work {
            crate::boot::Work::Input(channel, bytes) => Some((channel.0, bytes)),
            _ => None,
        })
        .collect()
}

#[muxy_ui::test]
fn an_approval_to_type_a_command_covers_only_what_the_prompt_described(cx: &mut TestAppContext) {
    use crate::model::tests::attach_panes;
    use muxy_app_core::extensions::Gate;

    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let other = state.window().active_pane.expect("pane");
    let focused = state.split_pane(other, Direction::Right).expect("split");
    for (id, pane) in (1..).zip([other, focused]) {
        state
            .set_pane_session(pane, muxy_protocol::SessionId::new(id))
            .expect("session");
    }
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| attach_panes(model, &[other, focused], cx));
    cx.run_until_parked();
    let typed_command = CustomCommand {
        id: "voice".into(),
        run_in: RunIn::CurrentTerminal,
        press_enter: false,
        ..CustomCommand::new("Voice".into(), "/voice call".into())
    };
    let approve = |command: &CustomCommand, cx: &mut VisualTestContext| {
        view.update(cx, |model, _| {
            model.settings.commands = vec![command.clone()];
            let (reply, _replies) = std::sync::mpsc::sync_channel(1);
            let call = model.bind_custom_command(Call {
                owner: "tester".into(),
                epoch: 0,
                generation: model.servers.local.generation,
                project: project_id(&model.state),
                verb: "commands.run".into(),
                args: json!({
                    "id": "command.voice",
                    "runIn": "new_tab",
                    "pressEnter": true,
                    "paneID": other.to_string(),
                }),
                reply: Reply::Script(1, reply),
                approved: false,
            });
            let request = model.consent_request(&call).expect("valid").expect("asks");
            (call.args, request)
        })
    };
    let (approved, request) = approve(&typed_command, cx);
    let pressing_enter = CustomCommand {
        press_enter: true,
        ..typed_command.clone()
    };
    let (_, enter_request) = approve(&pressing_enter, cx);
    assert_eq!(request.gate, Gate::PanesSend);
    assert_eq!(enter_request.gate, Gate::PanesSend);
    assert_ne!(
        request.pattern, enter_request.pattern,
        "remembering the text alone does not allow Enter"
    );
    assert!(
        request
            .details
            .iter()
            .any(|line| line.contains(&focused.to_string())),
        "the prompt names the focused terminal: {:?}",
        request.details
    );

    let new_tab = CustomCommand {
        run_in: RunIn::NewTab,
        ..typed_command.clone()
    };
    for changed in [pressing_enter, new_tab] {
        view.update(cx, |model, _| model.settings.commands = vec![changed]);
        assert_eq!(
            call(&view, cx, "commands.run", approved.clone()),
            Err("command command.voice changed; run it again".into())
        );
    }

    view.update(cx, |model, cx| {
        model.settings.commands = vec![typed_command];
        model.focus_pane(other, cx);
        assert_eq!(model.active_pane(), Some(other));
    });
    let mut closed = approved.clone();
    closed["paneID"] = json!(PaneId::new().to_string());
    assert_eq!(
        call(&view, cx, "commands.run", closed),
        Err("command command.voice is not available now".into())
    );
    assert_eq!(call(&view, cx, "commands.run", approved), Ok(Value::Null));
    cx.run_until_parked();
    assert_eq!(
        typed_input(&requests),
        [(2, b"/voice call".to_vec())],
        "only the approved text reaches the terminal the prompt named"
    );
}

#[muxy_ui::test]
fn extensions_read_and_change_preferences(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, AppModel::sync_extension_events);
    sent_since(&view, cx);

    assert_eq!(
        call(
            &view,
            cx,
            "preferences.set",
            json!({"key": "tips", "value": false})
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        call(
            &view,
            cx,
            "preferences.set",
            json!({"key": "interfaceSize", "value": "huge"})
        ),
        Ok(Value::Null)
    );
    let values = call(&view, cx, "preferences.get", json!({})).expect("preferences");
    assert_eq!(values["tips"], false);
    assert_eq!(values["interfaceSize"], "huge");
    assert!(sent_since(&view, cx).contains(&"preferences.changed".to_owned()));

    for (key, value, error) in [
        ("tips", json!("no"), "tips must be true or false"),
        (
            "interfaceSize",
            json!("tiny"),
            "invalid interface size 'tiny'",
        ),
        (
            "theme.dark",
            json!("No Such Theme"),
            "unknown theme 'No Such Theme'",
        ),
        ("shell", json!("/bin/sh"), "unknown preference 'shell'"),
    ] {
        assert_eq!(
            call(
                &view,
                cx,
                "preferences.set",
                json!({"key": key, "value": value})
            ),
            Err(error.into())
        );
    }
    let themes = call(&view, cx, "preferences.themes", json!({})).expect("themes");
    let first = themes[0]["name"].as_str().expect("a theme").to_owned();
    assert_eq!(
        call(
            &view,
            cx,
            "preferences.set",
            json!({"key": "theme.light", "value": first})
        ),
        Ok(Value::Null)
    );
    view.read_with(cx, |model, _| {
        assert_eq!(model.appearance.light_theme, first);
    });
}

#[muxy_ui::test]
fn extensions_use_the_clipboard_and_open_only_web_links(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    assert_eq!(
        call(&view, cx, "clipboard.writeText", json!({"text": "copied"})),
        Ok(Value::Null)
    );
    assert_eq!(
        call(&view, cx, "clipboard.readText", json!({})),
        Ok(json!("copied"))
    );
    for url in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "https://example.com/a b",
        "",
    ] {
        assert_eq!(
            call(&view, cx, "app.openExternal", json!({"url": url})),
            Err("only http and https URLs can be opened".into()),
            "{url}"
        );
    }
    let info = call(&view, cx, "app.info", json!({})).expect("info");
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
    assert!(info["theme"]["colorScheme"].is_string());
}

#[muxy_ui::test]
fn extensions_edit_the_composer_draft(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    assert_eq!(
        call(&view, cx, "composer.submit", json!({})),
        Err("the composer is closed".into())
    );
    assert_eq!(
        call(&view, cx, "composer.setDraft", json!({"text": "hello"})),
        Ok(Value::Null)
    );
    view.read_with(cx, |model, _| assert!(model.composer.view.is_some()));
    assert_eq!(
        call(&view, cx, "composer.getDraft", json!({})),
        Ok(json!("hello"))
    );
    assert_eq!(
        call(&view, cx, "composer.close", json!({})),
        Ok(Value::Null)
    );
    view.read_with(cx, |model, _| assert!(model.composer.view.is_none()));
}

#[muxy_ui::test]
fn pinning_a_tab_sends_tab_updated(cx: &mut TestAppContext) {
    let (state, [a, ..]) = three_tabs();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, AppModel::sync_extension_events);
    sent_since(&view, cx);
    assert_eq!(
        call(&view, cx, "tabs.pin", json!({"tabId": a.to_string()})),
        Ok(Value::Null)
    );
    assert_eq!(sent_since(&view, cx), ["tab.updated"]);
}

#[muxy_ui::test]
fn extensions_read_and_change_their_own_settings(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let directory = view.read_with(cx, |model, _| model.extensions.registry.directory());
    let root = directory.join("greeter");
    std::fs::create_dir_all(&root).expect("directory");
    std::fs::write(
        root.join("package.json"),
        json!({
            "name": "greeter",
            "version": "1.0.0",
            "muxy": {
                "events": ["settings.changed"],
                "settings": [
                    {"key": "greeting", "title": "Greeting", "type": "string", "defaultValue": "Hello"},
                    {"key": "loud", "title": "Shout", "type": "bool"}
                ]
            },
        })
        .to_string(),
    )
    .expect("package");
    view.update(cx, AppModel::refresh_installed_extensions);
    pump_until(cx, |cx| {
        view.read_with(cx, |model, _| {
            model.extensions.registry.extensions.contains_key("greeter")
        })
    });
    let enabled = view.update(cx, |model, cx| {
        model.set_extension_enabled("greeter", true, cx)
    });
    cx.foreground_executor()
        .block_test(enabled)
        .expect("enabled");
    pump_until(cx, |cx| {
        view.read_with(cx, |model, _| {
            model.extensions.registry.enabled("greeter").is_some()
        })
    });
    let mut ask = |verb: &str, args: Value| {
        let replies = send(&view, cx, "greeter", verb, args);
        let mut reply = None;
        pump_until(cx, |_| {
            reply = replies.try_recv().ok();
            reply.is_some()
        });
        let reply: Value = serde_json::from_str(&reply.unwrap_or_default()).expect("reply");
        if reply["ok"] == true {
            Ok(reply["value"].clone())
        } else {
            Err(reply["error"].as_str().unwrap_or("").to_owned())
        }
    };

    assert_eq!(
        ask("settings.get", json!({"key": "greeting"})),
        Ok(json!("Hello"))
    );
    assert_eq!(
        ask("settings.all", json!({})),
        Ok(json!({"greeting": "Hello", "loud": null}))
    );
    assert_eq!(
        ask("settings.set", json!({"key": "greeting", "value": "Hi"})),
        Ok(Value::Null)
    );
    assert_eq!(
        ask("settings.get", json!({"key": "greeting"})),
        Ok(json!("Hi"))
    );
    assert_eq!(
        ask("settings.set", json!({"key": "loud", "value": "yes"})),
        Err("setting 'loud' has another type".into())
    );
    assert_eq!(
        ask("settings.get", json!({"key": "secret"})),
        Err("setting 'secret' not declared in manifest".into())
    );
    assert_eq!(
        ask("settings.reset", json!({"key": "greeting"})),
        Ok(Value::Null)
    );
    assert_eq!(
        ask("settings.get", json!({"key": "greeting"})),
        Ok(json!("Hello"))
    );
    assert!(sent_since(&view, cx).contains(&"settings.changed".to_owned()));
}

#[test]
fn changed_settings_reports_each_stored_value_that_differs() {
    let settings = |pairs: &[(&str, &str, Value)]| {
        let mut all: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
        for (owner, key, value) in pairs {
            all.entry((*owner).into())
                .or_default()
                .insert((*key).into(), value.clone());
        }
        all
    };
    let before = settings(&[
        ("a", "x", json!(1)),
        ("a", "y", json!(2)),
        ("b", "z", json!(true)),
    ]);
    let after = settings(&[
        ("a", "x", json!(1)),
        ("a", "y", json!(3)),
        ("c", "w", json!("new")),
    ]);
    assert_eq!(
        events::changed_settings(&before, &after),
        [
            ("a".to_owned(), "y".to_owned()),
            ("b".to_owned(), "z".to_owned()),
            ("c".to_owned(), "w".to_owned()),
        ]
    );
}

#[muxy_ui::test]
fn an_extension_can_move_a_tab_into_a_hidden_worktree(cx: &mut TestAppContext) {
    let (mut state, root, [hidden, ..], _directory) =
        crate::model::tests::worktrees::pruning_fixture();
    let moved = state.open_terminal_tab(root).expect("tab");
    state.select_project(root).expect("project");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.toggle_worktree_visibility(root, cx);
        assert!(!model.worktrees_visible(root));
    });
    let arguments = json!({"tabId": moved.to_string(), "destination": hidden.to_string()});
    assert_eq!(call(&view, cx, "tabs.move", arguments), Ok(Value::Null));
    let owner = view.read_with(cx, |model, _| model.tab_project(moved).map(|tab| tab.id));
    assert_eq!(owner, Some(hidden));
}
