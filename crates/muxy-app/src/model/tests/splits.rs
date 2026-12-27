use super::*;
use crate::views::workspace::{SplitLeft, SplitUp};
use muxy_app_core::Direction;
use muxy_protocol::ChannelId;
use muxy_ui::runtime;

fn split_state() -> (AppState, TabId, [PaneId; 3]) {
    let mut state = state_with_project();
    let tab = state.open_terminal_tab(project_id(&state)).expect("tab");
    let first = first_project(&state).tabs[0].panes[0].id;
    let second = state.split_pane(first, Direction::Right).expect("split");
    let third = state.split_pane(second, Direction::Down).expect("split");
    for (index, pane) in [first, second, third].into_iter().enumerate() {
        state
            .set_pane_session(pane, SessionId::new(100 + index as u64))
            .expect("session");
    }
    (state, tab, [first, second, third])
}

#[muxy_ui::test]
fn zoom_and_tab_switch_detach_only_hidden_leaves_and_restore_all(cx: &mut TestAppContext) {
    let (state, first_tab, panes) = split_state();
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        assert_eq!(model.grids.len(), 3);
        attach_panes(model, &panes, cx);
        let _ = requests.try_iter().collect::<Vec<_>>();
        model.toggle_zoom_pane(cx);
        assert_eq!(model.visible_panes(), [panes[2]]);
        assert_eq!(model.grids.len(), 1);
        let detached: Vec<_> = requests
            .try_iter()
            .filter_map(|(_, work)| match work {
                Work::Detach(channel) => Some(channel),
                _ => None,
            })
            .collect();
        assert_eq!(detached.len(), 2);
        assert!(detached.contains(&ChannelId(1)) && detached.contains(&ChannelId(2)));
        model.toggle_zoom_pane(cx);
        assert_eq!(model.grids.len(), 3);
        assert_eq!(
            model
                .terminal(&panes[2])
                .expect("terminal")
                .view
                .read(cx)
                .channel(),
            Some(ChannelId(3))
        );
        for pane in &panes {
            model
                .terminal(pane)
                .expect("terminal")
                .view
                .update(cx, |pane, cx| {
                    pane.set_viewport(Size { cols: 30, rows: 12 }, cx);
                });
        }
        model.ensure_visible(cx);
        let attached: Vec<_> = requests
            .try_iter()
            .filter_map(|(_, work)| match work {
                Work::Attach { pane, session, .. } => Some((pane, session)),
                _ => None,
            })
            .collect();
        assert_eq!(attached.len(), 2);
        for pane in &panes[..2] {
            let session = model.state.pane_session(*pane).map(|(_, session)| session);
            assert!(attached.contains(&(*pane, session)));
        }
        attach_panes(model, &panes, cx);
        let _ = requests.try_iter().collect::<Vec<_>>();
        model.new_tab(cx);
        assert_eq!(model.grids.len(), 1);
        assert_eq!(
            requests
                .try_iter()
                .filter(|(_, work)| matches!(work, Work::Detach(_)))
                .count(),
            3
        );
        model.select_tab(first_tab, cx);
        assert_eq!(model.grids.len(), 3);
        assert_eq!(model.active_pane(), Some(panes[2]));
    });
}

#[muxy_ui::test]
fn equalize_splits_evens_resized_panes_from_the_shortcut_and_the_terminal_menu(
    cx: &mut TestAppContext,
) {
    let (state, tab, panes) = split_state();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1000.0), px(600.0)));
    let resize = |model: &mut AppModel, cx: &mut Context<AppModel>| {
        model.state.set_ratio(tab, &[], 0.8).expect("ratio");
        model
            .state
            .set_ratio(tab, &[muxy_app_core::Branch::Second], 0.2)
            .expect("ratio");
        model.save_split_resize(cx);
    };
    let assert_even_and_saved = |model: &AppModel| {
        assert_eq!(
            first_project(&model.state).tabs[0].layout.rects(),
            [
                (panes[0], [0.0, 0.0, 0.5, 1.0]),
                (panes[1], [0.5, 0.0, 0.5, 0.5]),
                (panes[2], [0.5, 0.5, 0.5, 0.5]),
            ]
        );
        assert_eq!(model.active_pane(), Some(panes[2]));
        assert_eq!(store::load(&model.path).expect("saved"), model.state);
    };
    view.update(cx, |model, cx| resize(model, cx));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-ctrl-="
    } else {
        "ctrl-alt-="
    });
    view.read_with(cx, |model, _| assert_even_and_saved(model));

    view.update(cx, |model, cx| {
        resize(model, cx);
        model.terminal_menu(panes[0], runtime::point(px(100.0), px(100.0)), cx);
    });
    cx.run_until_parked();
    click(cx, "menu-label-Equalize Splits");
    view.read_with(cx, |model, _| assert_even_and_saved(model));
}

#[muxy_ui::test]
fn split_left_and_up_open_the_new_pane_before_the_focused_one(cx: &mut TestAppContext) {
    let (state, _, panes) = split_state();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.dispatch_action(SplitLeft);
    cx.run_until_parked();
    let left = view.read_with(cx, |model, _| {
        let left = model.active_pane().expect("new pane");
        assert!(!panes.contains(&left));
        assert_eq!(model.state.neighbor(panes[2], Direction::Left), Some(left));
        left
    });
    cx.dispatch_action(SplitUp);
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        let up = model.active_pane().expect("new pane");
        assert_ne!(up, left);
        assert_eq!(model.state.neighbor(left, Direction::Up), Some(up));
        assert_eq!(model.state.neighbor(up, Direction::Down), Some(left));
    });
}

fn scroll_first_pane(
    model: &mut AppModel,
    panes: &[PaneId],
    rows: f32,
    cx: &mut Context<AppModel>,
) {
    let scrolled = model.terminal(&panes[0]).expect("terminal").view.clone();
    scrolled.update(cx, |pane, cx| {
        pane.set_viewport(attachment().terminal.grid.size, cx);
    });
    attach_panes(model, panes, cx);
    scrolled.update(cx, |pane, cx| {
        let grid = pane.grid.as_mut().expect("grid");
        grid.history = (0..10)
            .map(|index| muxy_protocol::Row {
                index,
                runs: vec![muxy_protocol::Run {
                    text: index.to_string(),
                    width: 1,
                    style: muxy_protocol::Style::default(),
                }],
            })
            .collect();
        grid.history_total = 10;
        pane.scroll_rows(rows, cx);
    });
}

#[muxy_ui::test]
fn a_hidden_tab_comes_back_scrolled_where_it_was_left(cx: &mut TestAppContext) {
    let (state, first_tab, panes) = split_state();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        let top_row = |model: &AppModel, pane: PaneId, cx: &runtime::App| {
            let pane = model.terminal(&pane).expect("terminal").view.read(cx);
            let grid = pane.displayed_grid().expect("grid");
            grid.content_row(pane.visible_start(grid))
                .expect("row")
                .to_vec()
        };
        scroll_first_pane(model, &panes, 4.0, cx);
        let left = top_row(model, panes[0], cx);
        assert_eq!(left[0].text, "6");
        model.new_tab(cx);
        assert_eq!(model.grids.len(), 1);
        model.select_tab(first_tab, cx);
        assert_eq!(top_row(model, panes[0], cx), left);
        attach_panes(model, &panes, cx);
        assert_eq!(top_row(model, panes[0], cx), left);
        assert_eq!(top_row(model, panes[1], cx)[0].text, "final marker");
        assert!(!model.has_saved_scroll());
    });
}

#[muxy_ui::test]
fn a_tab_hidden_just_above_the_bottom_comes_back_at_the_bottom(cx: &mut TestAppContext) {
    let (state, first_tab, panes) = split_state();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        scroll_first_pane(model, &panes, 0.25, cx);
        let pane = model.terminal(&panes[0]).expect("terminal").view.read(cx);
        assert!(pane.scroll.view.is_some());
        model.new_tab(cx);
        assert!(!model.has_saved_scroll());
        model.select_tab(first_tab, cx);
        attach_panes(model, &panes, cx);
        let pane = model.terminal(&panes[0]).expect("terminal").view.read(cx);
        assert!(pane.scroll.view.is_none());
    });
}

#[muxy_ui::test]
fn scroll_on_output_notices_output_attached_while_the_tab_was_hidden_again(
    cx: &mut TestAppContext,
) {
    let (state, first_tab, panes) = split_state();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        scroll_first_pane(model, &panes, 4.0, cx);
        model.terminal.options.scroll_on_output = true;
        model.new_tab(cx);
        let mut output = attachment();
        output.terminal.grid.rows[1] = output.terminal.grid.rows[0].clone();
        attach(model, panes[0], output.clone(), cx);
        model.select_tab(first_tab, cx);
        attach(model, panes[0], output, cx);
        let pane = model.terminal(&panes[0]).expect("terminal").view.read(cx);
        assert!(pane.channel().is_some());
        assert!(pane.scroll.view.is_none());
    });
}

#[muxy_ui::test]
fn closing_one_pane_discards_only_its_session_and_last_closes_tab(cx: &mut TestAppContext) {
    let (state, _, panes) = split_state();
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        attach_panes(model, &panes, cx);
        let _ = requests.try_iter().collect::<Vec<_>>();
        model.close_pane(panes[1], cx);
        acknowledge_close(model, cx);
        assert_eq!(first_project(&model.state).tabs[0].panes.len(), 2);
        assert_eq!(model.active_pane(), Some(panes[2]));
        assert_eq!(
            model.state.pending_discards(ServerId::local()),
            [SessionId::new(101).expect("session")]
        );
        let discarded: Vec<_> = requests
            .try_iter()
            .filter_map(|(_, work)| match work {
                Work::Discard(session, _) => Some(session),
                _ => None,
            })
            .collect();
        assert_eq!(discarded, model.state.pending_discards(ServerId::local()));
        let loaded = store::load(&model.path).expect("saved");
        assert_eq!(
            first_project(&loaded).tabs[0].layout.leaves(),
            [panes[0], panes[2]]
        );
        model.close_pane(panes[2], cx);
        acknowledge_close(model, cx);
        assert_eq!(model.active_pane(), Some(panes[0]));
        model.close_pane(panes[0], cx);
        acknowledge_close(model, cx);
        assert_eq!(first_project(&model.state).tabs, []);
        assert!(model.grids.is_empty());
    });
}

#[muxy_ui::test]
fn closing_tab_checks_every_hidden_pane_and_cancel_keeps_all(cx: &mut TestAppContext) {
    let (state, tab, panes) = split_state();
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        attach_panes(model, &panes, cx);
        model.toggle_zoom_pane(cx);
        model.close_tab(tab, cx);
        assert!(requests.try_iter().any(|(_, work)| matches!(work, Work::CheckClose { session, .. } if Some(session) == SessionId::new(100))));
        model.receive_close_checked(model.pending_close.expect("close check"), SessionId::new(100).expect("session"), Ok(None), cx);
        assert!(requests.try_iter().any(|(_, work)| matches!(work, Work::CheckClose { session, .. } if Some(session) == SessionId::new(101))));
        model.receive_close_checked(model.pending_close.expect("close check"), SessionId::new(101).expect("session"), Ok(Some(muxy_protocol::ForegroundProcess { name: "vim".into(), is_shell: false })), cx);
        assert!(requests.try_iter().any(|(_, work)| matches!(work, Work::CheckClose { session, .. } if Some(session) == SessionId::new(102))));
        model.receive_close_checked(model.pending_close.expect("close check"), SessionId::new(102).expect("session"), Ok(None), cx);
        assert!(model.pending_close.is_none());
    });
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(first_project(&model.state).tabs[0].panes.len(), 3);
        assert_eq!(model.state.pending_discards(ServerId::local()), []);
    });
}

const REPORTED: &str = if cfg!(windows) { r"C:\Temp" } else { "/tmp" };

#[muxy_ui::test]
fn split_directory_inherits_only_when_configured_and_falls_back_to_project(
    cx: &mut TestAppContext,
) {
    use muxy_app_core::settings::NewPaneDirectory::{Current, Project};
    for (setting, reported, inherit) in [
        (Project, REPORTED.as_bytes(), false),
        (Current, REPORTED.as_bytes(), true),
        (Current, b"".as_slice(), false),
        (Current, b"relative".as_slice(), false),
    ] {
        let mut state = state_with_project();
        state.open_terminal_tab(project_id(&state)).expect("tab");
        let original = first_project(&state).tabs[0].panes[0].id;
        state
            .set_pane_session(original, SessionId::new(100))
            .expect("session");
        let (mut boot, requests) = stub_boot(state);
        boot.settings.panes.new_pane_directory = setting;
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            model.servers.local.connection = ConnectionState::Ready;
            let mut data = attachment();
            data.directory = muxy_protocol::ServerPath(reported.to_vec());
            attach(model, original, data, cx);
            let _ = requests.try_iter().collect::<Vec<_>>();
            model.split_pane(Direction::Right, cx);
            model.finish_saves(cx);
            let new = model.active_pane().expect("split");
            let directory = requests
                .try_iter()
                .find_map(|(_, work)| match work {
                    Work::Attach {
                        pane,
                        directory,
                        session: None,
                        ..
                    } if pane == new => Some(directory),
                    _ => None,
                })
                .expect("creation request");
            assert_eq!(
                directory,
                if inherit {
                    PathBuf::from(REPORTED)
                } else {
                    model
                        .state
                        .current_project()
                        .expect("project")
                        .directory
                        .clone()
                }
            );
            model.close_pane(new, cx);
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Attached {
                        pane: new,
                        session: SessionId::new(101).expect("session"),
                        attachment: attachment(),
                        created: true,
                    },
                ),
                cx,
            );
            assert!(
                model
                    .state
                    .pending_discards(ServerId::local())
                    .contains(&SessionId::new(101).expect("session"))
            );
            assert_eq!(model.state.starting_proxy(new), None);
            let mut after_close = model.state.clone();
            let folder = after_close.prepare_creation(new, std::path::Path::new("/closed"));
            assert_eq!(folder.0, b"/closed");
        });
    }
}

#[muxy_ui::test]
fn a_panes_record_ends_with_the_pane_or_when_it_has_nothing_to_keep(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let first_tab = state.open_terminal_tab(project_id(&state)).expect("tab");
    let hidden = first_project(&state).tabs[0].panes[0].id;
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.set_pane_completed(hidden, true);
        model.set_pane_zoom(hidden, Some(20.0));
        assert_eq!(model.pane_runtime.len(), 1);
        model.set_pane_completed(hidden, false);
        model.set_pane_zoom(hidden, None);
        assert!(model.pane_runtime.is_empty());

        model.set_pane_zoom(hidden, Some(20.0));
        let home = project_id(&model.state);
        model.state.close_tab(home, first_tab).expect("close");
        model.sync_visible(cx);
        assert!(model.pane_runtime.is_empty());
    });
}

#[muxy_ui::test]
fn every_pane_has_a_header_whose_buttons_act_on_that_pane(cx: &mut TestAppContext) {
    let (state, _, panes) = split_state();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| attach_panes(model, &panes, cx));
    cx.run_until_parked();
    for pane in panes {
        for part in [
            "header",
            "split-right",
            "split-down",
            "float",
            "maximize",
            "close",
        ] {
            assert!(
                cx.debug_bounds(format!("pane-{part}-{pane}").leak())
                    .is_some(),
                "{part} of {pane}"
            );
        }
    }
    view.read_with(cx, |model, _| {
        assert_eq!(model.active_pane(), Some(panes[2]));
    });

    click(cx, format!("pane-split-right-{}", panes[0]).leak());
    let added = view.read_with(cx, |model, _| {
        let added = model.active_pane().expect("active pane");
        assert!(!panes.contains(&added));
        assert_eq!(first_project(&model.state).tabs[0].panes.len(), 4);
        assert_eq!(
            model.state.neighbor(panes[0], Direction::Right),
            Some(added)
        );
        added
    });

    click(cx, format!("pane-maximize-{}", panes[1]).leak());
    view.read_with(cx, |model, _| {
        assert_eq!(first_project(&model.state).tabs[0].zoomed, Some(panes[1]));
        assert_eq!(model.active_pane(), Some(panes[1]));
    });
    click(cx, format!("pane-restore-{}", panes[1]).leak());
    view.read_with(cx, |model, _| {
        assert_eq!(first_project(&model.state).tabs[0].zoomed, None);
    });

    click(cx, format!("pane-close-{}", panes[0]).leak());
    view.update(cx, acknowledge_close);
    view.read_with(cx, |model, _| {
        assert_eq!(
            first_project(&model.state).tabs[0].layout.leaves(),
            [added, panes[1], panes[2]]
        );
    });
}

fn shown(cx: &mut VisualTestContext, part: &str, pane: PaneId) -> bool {
    cx.debug_bounds(format!("pane-{part}-{pane}").leak())
        .is_some()
}

#[muxy_ui::test]
fn a_lone_pane_keeps_its_header_without_the_maximize_button(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let pane = first_project(&state).tabs[0].panes[0].id;
    let (boot, _requests) = stub_boot(state);
    let (_view, cx) = launch(boot, cx);
    assert!(shown(cx, "header", pane));
    assert!(shown(cx, "split-right", pane));
    assert!(shown(cx, "close", pane));
    assert!(!shown(cx, "maximize", pane));
    assert!(!shown(cx, "detach", pane));
    assert!(!shown(cx, "dim", pane));
}

#[muxy_ui::test]
fn closing_a_pane_from_its_header_keeps_focus_on_the_active_pane(cx: &mut TestAppContext) {
    let (state, _, panes) = split_state();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| attach_panes(model, &panes, cx));
    cx.run_until_parked();
    for (pane, dimmed) in [(panes[0], true), (panes[1], true), (panes[2], false)] {
        assert_eq!(shown(cx, "dim", pane), dimmed, "{pane}");
    }
    assert!(
        cx.debug_bounds("maximize-pane").is_none(),
        "the title bar leaves maximizing to the pane headers"
    );
    click(cx, format!("pane-close-{}", panes[0]).leak());
    view.update(cx, acknowledge_close);
    view.read_with(cx, |model, _| {
        assert_eq!(
            first_project(&model.state).tabs[0].layout.leaves(),
            [panes[1], panes[2]]
        );
        assert_eq!(model.active_pane(), Some(panes[2]));
    });
}

#[muxy_ui::test]
fn a_pinned_tabs_last_pane_offers_no_close(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let tab = state.open_terminal_tab(project_id(&state)).expect("tab");
    state.toggle_tab_pin(tab).expect("pin");
    let pane = first_project(&state).tabs[0].panes[0].id;
    let (boot, _requests) = stub_boot(state);
    let (_view, cx) = launch(boot, cx);
    assert!(shown(cx, "split-right", pane));
    assert!(!shown(cx, "close", pane));
}

#[muxy_ui::test]
fn a_pane_running_an_agent_shows_the_agents_icon_in_its_header(cx: &mut TestAppContext) {
    use muxy_protocol::{ActivitySnapshot, AgentActivity, AgentProvider, AgentState};
    let mut state = state_with_project();
    let home = project_id(&state);
    state.open_terminal_tab(home).expect("tab");
    let agent = state.window().active_pane.expect("pane");
    let shell = state.split_pane(agent, Direction::Right).expect("split");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        let local = ServerId::local();
        model.servers.local.connection = ConnectionState::Ready;
        for (index, pane) in [agent, shell].into_iter().enumerate() {
            let session = SessionId::new(index as u64 + 1).expect("session");
            model.receive_attached(local, pane, session, attachment(), true, cx);
        }
        model.servers.local.activity.loaded = true;
        model.receive_activity(
            local,
            Ok(ActivitySnapshot {
                agents: vec![AgentActivity {
                    session: SessionId::new(1).expect("session"),
                    project: home,
                    provider: AgentProvider::OpenCode,
                    state: AgentState::Idle,
                    title: None,
                }],
                ..ActivitySnapshot::default()
            }),
            cx,
        );
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds(format!("pane-provider-{agent}-OpenCode").leak())
            .is_some()
    );
    assert!(
        cx.debug_bounds(format!("pane-provider-{shell}-OpenCode").leak())
            .is_none()
    );
}

#[muxy_ui::test]
fn a_pane_header_names_the_shell_while_its_tab_keeps_its_title(cx: &mut TestAppContext) {
    use muxy_protocol::MetadataEvent;
    let (state, tab, panes) = split_state();
    let pane = panes[0];
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let report = |event: MetadataEvent, cx: &mut VisualTestContext| {
        view.update(cx, |model, cx| {
            let terminal = model.terminal(&pane).expect("terminal").view.clone();
            terminal.update(cx, |terminal, cx| terminal.metadata(event, cx));
        });
        cx.run_until_parked();
    };
    let tab_title = |cx: &mut VisualTestContext| {
        view.update(cx, |model, cx| {
            let tab = model.tab(tab).expect("tab");
            model.webview_title(tab, cx).to_owned()
        })
    };
    view.update(cx, |model, cx| {
        attach_panes(model, &panes, cx);
        model.focus_pane(pane, cx);
    });
    report(MetadataEvent::Directory("/home/dev/muxy".into()), cx);
    assert!(
        cx.debug_bounds(format!("pane-title-{pane}-sh").leak())
            .is_some()
    );
    let before = tab_title(cx);
    assert_eq!(before, "muxy");

    report(
        MetadataEvent::ForegroundProcess {
            name: "-zsh".into(),
            is_shell: true,
        },
        cx,
    );
    assert!(
        cx.debug_bounds(format!("pane-title-{pane}-zsh").leak())
            .is_some()
    );
    assert_eq!(tab_title(cx), before);
}

#[muxy_ui::test]
fn a_pane_header_shows_its_folder_unless_the_title_already_does(cx: &mut TestAppContext) {
    use muxy_protocol::MetadataEvent;
    let (state, _, panes) = split_state();
    let pane = panes[0];
    let home = muxy_core::paths::home_dir()
        .expect("home directory")
        .to_string_lossy()
        .into_owned();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let report = |event: MetadataEvent, cx: &mut VisualTestContext| {
        view.update(cx, |model, cx| {
            let terminal = model.terminal(&pane).expect("terminal").view.clone();
            terminal.update(cx, |terminal, cx| terminal.metadata(event, cx));
        });
        cx.run_until_parked();
    };
    let directory = |name: &str, cx: &mut VisualTestContext| {
        cx.debug_bounds(format!("pane-directory-{pane}-{name}").leak())
            .is_some()
    };
    view.update(cx, |model, cx| attach_panes(model, &panes, cx));
    report(
        MetadataEvent::ForegroundProcess {
            name: "-zsh".into(),
            is_shell: true,
        },
        cx,
    );
    report(
        MetadataEvent::Directory(format!("{home}/muxy/crates").into()),
        cx,
    );
    assert!(
        cx.debug_bounds(format!("pane-title-{pane}-zsh").leak())
            .is_some()
    );
    let separator = std::path::MAIN_SEPARATOR;
    assert!(directory(&format!("~{separator}muxy{separator}crates"), cx));

    let titles = [
        (format!("~{separator}muxy"), "muxy"),
        (format!("dev@host: ~{separator}api"), "api"),
    ];
    for (title, folder) in &titles {
        let title = title.as_str();
        report(MetadataEvent::Title(title.into()), cx);
        report(
            MetadataEvent::Directory(format!("{home}/{folder}").into()),
            cx,
        );
        assert!(
            cx.debug_bounds(format!("pane-title-{pane}-{title}").leak())
                .is_some()
        );
        assert!(!directory(&format!("~{separator}{folder}"), cx), "{title}");
    }
}

#[muxy_ui::test]
fn a_narrow_pane_header_cuts_its_folder_before_its_title(cx: &mut TestAppContext) {
    use muxy_protocol::MetadataEvent;
    let (state, _, panes) = split_state();
    let pane = panes[0];
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| attach_panes(model, &panes, cx));
    let folder = format!("/srv/{}", "deep/".repeat(40));
    let folder = folder.trim_end_matches('/').to_owned();
    for event in [
        MetadataEvent::ForegroundProcess {
            name: "a-long-running-program-name".into(),
            is_shell: false,
        },
        MetadataEvent::Directory(folder.clone().into()),
    ] {
        view.update(cx, |model, cx| {
            let terminal = model.terminal(&pane).expect("terminal").view.clone();
            terminal.update(cx, |terminal, cx| terminal.metadata(event, cx));
        });
    }
    cx.run_until_parked();
    let title = |cx: &mut VisualTestContext| {
        cx.debug_bounds(format!("pane-title-{pane}-a-long-running-program-name").leak())
            .expect("title")
            .size
            .width
    };
    let directory = |cx: &mut VisualTestContext| {
        cx.debug_bounds(format!("pane-directory-{pane}-{folder}").leak())
            .expect("folder")
            .size
            .width
    };
    let wide = title(cx);
    let wide_directory = directory(cx);
    cx.simulate_resize(size(px(700.0), px(800.0)));
    cx.run_until_parked();
    assert_eq!(title(cx), wide);
    assert!(directory(cx) < wide_directory);
}

#[muxy_ui::test]
fn with_pane_headers_off_panes_have_no_header_but_stay_dimmed(cx: &mut TestAppContext) {
    let (state, _, panes) = split_state();
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.appearance.pane_headers = false;
    let (_view, cx) = launch(boot, cx);
    for pane in panes {
        assert!(!shown(cx, "header", pane), "{pane}");
        assert!(!shown(cx, "split-right", pane), "{pane}");
    }
    assert!(shown(cx, "dim", panes[0]));
    assert!(!shown(cx, "dim", panes[2]));
    assert!(cx.debug_bounds("maximize-pane").is_some());
}

#[muxy_ui::test]
fn the_pane_headers_setting_is_saved(cx: &mut TestAppContext) {
    let (state, _, _) = split_state();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        assert!(model.appearance.pane_headers);
        model.change_preference(crate::model::preferences::Change::PaneHeaders(false), cx);
        assert!(!model.appearance.pane_headers);
        let saved =
            muxy_app_core::settings::Settings::load(&model.path.with_file_name("settings.toml"))
                .expect("settings");
        assert!(!saved.appearance.pane_headers);
    });
}

#[muxy_ui::test]
fn a_narrow_pane_keeps_close_and_more_inside_it(cx: &mut TestAppContext) {
    let (mut state, tab, panes) = split_state();
    state.set_ratio(tab, &[], 0.15).expect("ratio");
    state.focus_pane(panes[0]).expect("focus");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1000.0), px(600.0)));
    view.update(cx, |model, cx| attach_panes(model, &panes, cx));
    cx.run_until_parked();
    let pane = cx
        .debug_bounds(format!("pane-{}", panes[0]).leak())
        .expect("pane");
    assert!(pane.size.width < px(200.0), "{pane:?}");
    for part in ["more", "close"] {
        let button = cx
            .debug_bounds(format!("pane-{part}-{}", panes[0]).leak())
            .expect(part);
        assert!(
            button.left() >= pane.left() && button.right() <= pane.right(),
            "{part} {button:?} outside {pane:?}"
        );
    }
    view.update(cx, |model, cx| {
        model.state.set_ratio(tab, &[], 0.07).expect("ratio");
        cx.notify();
    });
    cx.simulate_resize(size(px(900.0), px(600.0)));
    cx.run_until_parked();
    let narrow = cx
        .debug_bounds(format!("pane-{}", panes[0]).leak())
        .expect("pane");
    let close = cx
        .debug_bounds(format!("pane-close-{}", panes[0]).leak())
        .expect("close");
    assert!(close.right() <= narrow.right(), "{close:?} in {narrow:?}");
    assert!(!shown(cx, "split-right", panes[0]));
}

#[muxy_ui::test]
fn only_terminal_panes_get_a_header(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    state
        .show_settings_tab(Some(project_id(&state)), "Settings")
        .expect("settings");
    let settings = state.window().active_pane.expect("settings pane");
    let terminal = state.split_pane(settings, Direction::Right).expect("split");
    let (boot, _requests) = stub_boot(state);
    let (_view, cx) = launch(boot, cx);
    assert!(shown(cx, "header", terminal));
    assert!(!shown(cx, "header", settings));
}

fn attach_reporting(
    model: &mut AppModel,
    pane: PaneId,
    reported: &[u8],
    cx: &mut Context<AppModel>,
) {
    let mut data = attachment();
    data.directory = muxy_protocol::ServerPath(reported.to_vec());
    attach(model, pane, data, cx);
}

fn absolute(name: &str) -> Vec<u8> {
    if cfg!(windows) {
        format!("C:\\{name}").into_bytes()
    } else {
        format!("/{name}").into_bytes()
    }
}

fn starts_in(model: &AppModel, pane: PaneId) -> Vec<u8> {
    model
        .state
        .clone()
        .prepare_creation(pane, std::path::Path::new("/fallback"))
        .0
}

#[muxy_ui::test]
fn new_tabs_start_in_the_focused_panes_directory_only_when_configured_and_in_its_project(
    cx: &mut TestAppContext,
) {
    use muxy_app_core::settings::NewPaneDirectory;
    let other_folder = tempfile::tempdir().expect("folder");
    let tmp = absolute("tmp");
    for (setting, reported, inherit) in [
        (NewPaneDirectory::Project, tmp.as_slice(), false),
        (NewPaneDirectory::Current, tmp.as_slice(), true),
        (NewPaneDirectory::Current, b"".as_slice(), false),
    ] {
        let mut state = state_with_project();
        let other = state
            .add_project(ServerId::local(), other_folder.path().to_owned())
            .expect("project");
        state.select_project(project_id(&state)).expect("home");
        let anchor = state.open_terminal_tab(project_id(&state)).expect("tab");
        let original = first_project(&state).tabs[0].panes[0].id;
        state
            .set_pane_session(original, SessionId::new(100))
            .expect("session");
        let (mut boot, _requests) = stub_boot(state);
        boot.settings.panes.new_pane_directory = setting;
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            model.servers.local.connection = ConnectionState::Ready;
            let expected: &[u8] = if inherit { &tmp } else { b"/fallback" };

            attach_reporting(model, original, reported, cx);
            model.new_tab(cx);
            let pane = model.active_pane().expect("new tab");
            assert_ne!(pane, original);
            assert_eq!(starts_in(model, pane), expected);

            model.select_tab(anchor, cx);
            attach_reporting(model, original, reported, cx);
            assert_eq!(model.active_pane(), Some(original));
            model.new_tab_adjacent(anchor, muxy_app_core::TabSide::Right, cx);
            let pane = model.active_pane().expect("adjacent tab");
            assert_eq!(starts_in(model, pane), expected);

            model.select_tab(anchor, cx);
            attach_reporting(model, original, reported, cx);
            model.new_tab_in(other, cx);
            let pane = model.active_pane().expect("other project's tab");
            assert_eq!(starts_in(model, pane), b"/fallback");
        });
    }
}

#[muxy_ui::test]
fn a_new_tab_from_a_tab_window_starts_in_that_windows_pane_directory(cx: &mut TestAppContext) {
    use crate::model::tab_windows::Surface;
    let mut state = state_with_project();
    let home = project_id(&state);
    state.open_terminal_tab(home).expect("tab");
    let main = first_project(&state).tabs[0].panes[0].id;
    let detached = state.open_terminal_tab(home).expect("tab");
    let pane = first_project(&state).tabs[1].panes[0].id;
    state
        .set_pane_session(main, SessionId::new(100))
        .expect("session");
    state
        .set_pane_session(pane, SessionId::new(101))
        .expect("session");
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.panes.new_pane_directory = muxy_app_core::settings::NewPaneDirectory::Current;
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.move_tab_to_window(detached, None, None, cx);
    });
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        for (pane, directory) in [(main, absolute("main")), (pane, absolute("detached"))] {
            let mut data = attachment();
            data.directory = muxy_protocol::ServerPath(directory);
            attach(model, pane, data, cx);
        }
        let id = model.state.tab_windows().next().expect("window").2.id;
        model.enter_surface(Surface::Tab(id));
        assert_eq!(model.active_pane(), Some(pane));
        model.new_tab(cx);
        let opened = model.state.window().active_pane.expect("new tab");
        assert_ne!(opened, main);
        assert_eq!(starts_in(model, opened), absolute("detached"));
    });
}

#[muxy_ui::test]
fn a_pane_header_meets_its_terminal_at_every_interface_size(cx: &mut TestAppContext) {
    use muxy_app_core::settings::InterfaceSize;
    for size in [
        InterfaceSize::Regular,
        InterfaceSize::Large,
        InterfaceSize::ExtraLarge,
        InterfaceSize::Huge,
    ] {
        let mut state = state_with_project();
        state.open_terminal_tab(project_id(&state)).expect("tab");
        let pane = first_project(&state).tabs[0].panes[0].id;
        let (mut boot, _) = stub_boot(state);
        boot.settings.appearance.interface_size = size;
        let (_, cx) = launch(boot, cx);
        let header = cx
            .debug_bounds(format!("pane-header-{pane}").leak())
            .expect("header");
        let terminal = cx.debug_bounds("terminal-pane").expect("terminal");
        assert_eq!(header.bottom(), terminal.top(), "{size:?}");
    }
}

#[muxy_ui::test]
fn dimming_an_unfocused_pane_leaves_its_header_alone(cx: &mut TestAppContext) {
    let (state, _, panes) = split_state();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| attach_panes(model, &panes, cx));
    cx.run_until_parked();
    let header = cx
        .debug_bounds(format!("pane-header-{}", panes[0]).leak())
        .expect("header");
    let dim = cx
        .debug_bounds(format!("pane-dim-{}", panes[0]).leak())
        .expect("dim");
    assert_eq!(dim.top(), header.bottom());
}

#[muxy_ui::test]
fn a_narrow_pane_keeps_its_name_and_moves_buttons_into_a_menu(cx: &mut TestAppContext) {
    let (state, tab, panes) = split_state();
    let pane = panes[0];
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1000.0), px(600.0)));
    view.update(cx, |model, cx| {
        attach_panes(model, &panes, cx);
        model.state.set_ratio(tab, &[], 0.2).expect("ratio");
        model.focus_pane(pane, cx);
        cx.notify();
    });
    redraw(cx);
    redraw(cx);
    let handle = cx
        .debug_bounds(format!("pane-handle-{pane}").leak())
        .expect("handle");
    let more = cx
        .debug_bounds(format!("pane-more-{pane}").leak())
        .expect("more");
    assert!(handle.right() <= more.left(), "{handle:?} {more:?}");
    assert!(shown(cx, "close", pane));
    assert!(!shown(cx, "split-right", pane));
    assert!(
        shown(cx, "split-right", panes[1]),
        "wide panes keep buttons"
    );
    assert!(!shown(cx, "more", panes[1]));

    click(cx, format!("pane-more-{pane}").leak());
    let labels = view.read_with(cx, |model, _| {
        let Some(Overlay::Menu(menu)) = &model.overlay else {
            panic!("menu");
        };
        menu.popup.items.len()
    });
    assert!(labels >= 2);
}

#[muxy_ui::test]
fn a_resized_pane_header_fits_its_buttons_in_the_first_frame(cx: &mut TestAppContext) {
    let (state, tab, panes) = split_state();
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1000.0), px(600.0)));
    view.update(cx, |model, cx| {
        attach_panes(model, &panes, cx);
        model.focus_pane(panes[0], cx);
    });
    muxy_ui::testing::accessibility_tree(cx);
    let labels = |window: &mut Window| {
        let tree = window.debug_a11y_tree_json().expect("accessibility tree");
        let tree: serde_json::Value = serde_json::from_str(&tree).expect("tree");
        let mut labels: Vec<_> = tree["nodes"]
            .as_object()
            .expect("nodes")
            .values()
            .filter_map(|node| node["aria"]["label"].as_str().map(str::to_owned))
            .collect();
        labels.sort();
        labels
    };
    let first = cx.update(|window, cx| {
        view.update(cx, |model, cx| {
            model.state.set_ratio(tab, &[], 0.2).expect("ratio");
            cx.notify();
        });
        window.refresh();
        window.draw(cx).clear(cx);
        labels(window)
    });
    redraw(cx);
    let settled = cx.update(|window, _| labels(window));
    assert!(settled.iter().any(|label| label == "More Actions"));
    assert_eq!(first, settled);
}
