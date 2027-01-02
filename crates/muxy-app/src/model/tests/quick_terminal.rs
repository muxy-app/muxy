use super::*;
use crate::model::quick_terminal::{QuickClose, panel_shortcut, stored_shortcut};

#[test]
fn keypad_enter_keeps_its_physical_code_and_conflicts_with_the_native_binding_after_reload() {
    use muxy_app_core::settings::{Keymap, QuickTerminalSettings, Settings};
    use muxy_core::shortcuts::ShortcutId;
    use muxy_ui::drop_down_panel::{
        DropDownPanelShortcut,
        keys::{COMMAND, KeyCombo, OPTION, SHIFT},
        platform,
    };

    let captured = DropDownPanelShortcut::KeyCombo {
        key_combo: KeyCombo::new("return", COMMAND | OPTION | SHIFT),
        virtual_key_code: 76,
    };
    let directory = tempfile::tempdir().expect("settings directory");
    let path = directory.path().join("settings.toml");
    QuickTerminalSettings {
        enabled: true,
        shortcut: stored_shortcut(captured.clone()),
        ..QuickTerminalSettings::default()
    }
    .save(&path)
    .expect("save");
    let quick = Settings::load(&path).expect("load").quick_terminal;
    assert_eq!(
        platform::canonicalize(&panel_shortcut(&quick.shortcut)),
        Some(captured)
    );
    let native = if cfg!(target_os = "macos") {
        "cmd-alt-shift-enter"
    } else {
        "ctrl-alt-shift-enter"
    };
    let keymap = Keymap::default()
        .with_binding(
            ShortcutId::NewTab.name(),
            Some(native.parse().expect("chord")),
        )
        .expect("bind");
    assert!(AppModel::quick_keymap_conflict(&keymap, &quick).is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_recordings_preserve_the_virtual_key_codes_used_by_imported_shortcuts() {
    use muxy_core::quick_terminal::{QuickTerminalShortcut, keys};
    use muxy_ui::drop_down_panel::{ShortcutRecordingEvent, start_shortcut_recording};

    let (recorder, events) = start_shortcut_recording().expect("recorder");
    for key in (0..=127).filter_map(keys::legacy_key_for_virtual_key_code) {
        let combo = keys::KeyCombo::new(key, keys::CONTROL | keys::OPTION);
        recorder.record(&Keystroke {
            key: key.into(),
            key_char: None,
            modifiers: Modifiers {
                control: true,
                alt: true,
                ..Modifiers::default()
            },
        });
        let ShortcutRecordingEvent::Captured(captured) = events.try_recv().expect("event") else {
            panic!("failed to record {key}");
        };
        assert_eq!(
            stored_shortcut(captured),
            QuickTerminalShortcut::KeyCombo {
                key_combo: combo,
                virtual_key_code: keys::legacy_virtual_key_code(key).expect("key code"),
            }
        );
    }
}

#[cfg(target_os = "macos")]
#[muxy_ui::test]
fn toggling_twice_while_opening_leaves_one_hidden_panel(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_home());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.settings.quick_terminal.enabled = true;
        model.toggle_quick_terminal(cx);
        assert_eq!(model.quick.opening, Some(true));
        model.toggle_quick_terminal(cx);
        assert_eq!(model.quick.opening, Some(false));
    });
    cx.run_until_parked();
    view.read_with(cx, |model, cx| {
        assert!(model.quick.panel.is_some());
        assert!(model.error.is_none(), "{:?}", model.error);
        assert!(!model.quick.visible);
        assert_eq!(cx.windows().len(), 2);
    });
}

#[muxy_ui::test]
fn quick_terminal_uses_home_without_changing_workspace_and_reattaches_after_hide(
    cx: &mut TestAppContext,
) {
    let (boot, requests) = stub_boot(state_with_home());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        model.new_tab(cx);
        let window = model.state.window().clone();
        let quick = model.state.ensure_quick_terminal();
        model.quick.visible = true;
        model.sync_visible(cx);
        model.start_attach(quick, Size { cols: 100, rows: 30 }, cx);
        model.finish_saves(cx);
        let work: Vec<_> = drain_work(&requests);
        assert!(work.iter().any(|work| matches!(work, Work::Attach { pane, session: None, directory, .. } if *pane == quick && *directory == home_project(&model.state).directory)));
        assert_eq!(model.state.window(), &window);
        assert!(!model.visible_panes().contains(&quick));
        let session = SessionId::new(701).expect("session");
        model.state.set_pane_session(quick, Some(session)).expect("session");
        model.pending.remove(&quick);
        model.quick.visible = false;
        model.sync_visible(cx);
        assert!(!model.grids.contains_key(&quick));
        assert_eq!(model.state.pane_session(quick), Some((ServerId::local(), session)));
        assert!(!requests.try_iter().any(|(_, work)| matches!(work, Work::Discard(_, _))));
        model.quick.visible = true;
        model.sync_visible(cx);
        model.start_attach(quick, Size { cols: 100, rows: 30 }, cx);
        assert!(requests.try_iter().any(|(_, work)| matches!(work, Work::Attach { pane, session: Some(id), .. } if pane == quick && id == session)));
        assert_eq!(model.state.window(), &window);
    });
}

#[muxy_ui::test]
fn quick_terminal_disable_queues_cleanup_offline_and_preserves_preferences(
    cx: &mut TestAppContext,
) {
    let (boot, requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        let pane = model.state.ensure_quick_terminal();
        let session = SessionId::new(702).expect("session");
        model
            .state
            .set_pane_session(pane, Some(session))
            .expect("session");
        let mut settings = model.settings.quick_terminal.clone();
        settings.enabled = false;
        settings.width = 900;
        model.apply_quick_settings(settings, cx).expect("disable");
        assert!(model.state.quick_terminal().is_none());
        let restored = saved_state(model, cx);
        assert!(
            restored
                .pending_discards(ServerId::local())
                .contains(&session)
        );
        assert_eq!(model.settings.quick_terminal.width, 900);
        assert!(
            !requests
                .try_iter()
                .any(|(_, work)| matches!(work, Work::Discard(_, _)))
        );
        connect_local(model, cx);
        assert!(
            requests
                .try_iter()
                .any(|(_, work)| matches!(work, Work::Discard(id, _) if id == session))
        );
    });
}

fn close_quick_terminal_running(
    model: &mut AppModel,
    requests: &std::sync::mpsc::Receiver<(u64, Work)>,
    name: &str,
    cx: &mut Context<AppModel>,
) {
    let (_, session) = model
        .state
        .quick_terminal()
        .and_then(|pane| model.state.pane_session(pane.id))
        .expect("session");
    model.request_close_quick_terminal(cx);
    let Some(QuickClose::Checking(check)) = model.quick.closing else {
        panic!("the close was not checked");
    };
    assert!(requests.try_iter().any(|(_, work)| matches!(
        work,
        Work::CheckClose { check: sent, session: asked, .. } if sent == check && asked == session
    )));
    let result = Ok(Some(muxy_protocol::ForegroundProcess {
        name: name.into(),
        is_shell: name == "zsh",
    }));
    let checked = Update::CloseChecked {
        check,
        session,
        result,
    };
    model.receive(local(model.servers.local.generation, checked), cx);
}

#[muxy_ui::test]
fn quick_terminal_close_prompts_only_for_commands_it_alone_shows(cx: &mut TestAppContext) {
    let (boot, requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        let session = SessionId::new(702).expect("session");
        let pane = model.state.ensure_quick_terminal();
        model
            .state
            .set_pane_session(pane, Some(session))
            .expect("session");

        close_quick_terminal_running(model, &requests, "sleep", cx);
        assert!(model.state.quick_terminal().is_some());
        assert_eq!(model.quick.closing, Some(QuickClose::Confirming));

        model.quick.closing = None;
        close_quick_terminal_running(model, &requests, "zsh", cx);
        assert!(model.state.quick_terminal().is_none());
        assert!(model.quick.closing.is_none());

        let pane = model.state.ensure_quick_terminal();
        model
            .state
            .set_pane_session(pane, Some(session))
            .expect("session");
        model
            .state
            .open_terminal_tab(project_id(&model.state))
            .expect("tab");
        let tab_pane = first_project(&model.state).tabs[0].panes[0].id;
        model
            .state
            .set_pane_session(tab_pane, Some(session))
            .expect("session");
        model.request_close_quick_terminal(cx);
        assert!(model.state.quick_terminal().is_none());
        assert!(
            !requests
                .try_iter()
                .any(|(_, work)| matches!(work, Work::CheckClose { .. }))
        );
    });
}

#[muxy_ui::test]
fn quick_terminal_pin_is_saved_and_survives_reopening(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        let saved = |model: &AppModel| {
            muxy_app_core::settings::Settings::load(&model.path.with_file_name("settings.toml"))
                .expect("settings")
                .quick_terminal
                .pinned
        };
        assert!(!model.settings.quick_terminal.pinned);
        model.toggle_quick_terminal_pin(cx);
        assert!(model.settings.quick_terminal.pinned);
        assert!(saved(model));
        model.hide_quick_terminal(false, cx);
        assert!(model.settings.quick_terminal.pinned);
        model.toggle_quick_terminal_pin(cx);
        assert!(!saved(model));
    });
}

#[muxy_ui::test]
fn removing_the_cached_owner_does_not_discard_a_moved_quick_terminal(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let old = project_id(&state);
    let quick = state.prepare_quick_terminal().expect("quick");
    let id = SessionId::new(719).expect("session");
    state.set_pane_session(quick, Some(id)).expect("session");
    let new = state.ensure_home_project(ServerId::local()).expect("Home");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        assert!(model.remove_project_confirmed(old, cx));
        let saved = store::load(&model.path).expect("saved deletion");
        assert_eq!(saved.pending_discards(ServerId::local()), []);
        assert_eq!(saved.pane_session(quick), Some((ServerId::local(), id)));
        assert!(saved.pane_project(quick).is_none());
        let live = SessionInfo {
            id,
            project: new,
            directory: local_home_directory(),
        };
        model.receive(local(1, Update::Connected(vec![live])), cx);
        acknowledge_catalog(model, cx);
        assert_eq!(model.state.pane_project(quick).map(|p| p.id), Some(new));
        assert!(
            !requests
                .try_iter()
                .any(|(_, work)| matches!(work, Work::Discard(session, _) if session == id))
        );
    });
}

#[muxy_ui::test]
fn quick_terminal_follows_its_session_when_a_live_catalog_loses_the_owner(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let pane = state.prepare_quick_terminal().expect("quick");
    let id = SessionId::new(718).expect("session");
    state.set_pane_session(pane, Some(id)).expect("session");
    let mut info = SessionInfo {
        id,
        project: project_id(&state),
        directory: local_home_directory(),
    };
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.receive(local(1, Update::Connected(vec![info.clone()])), cx);
        acknowledge_catalog(model, cx);
        let new = muxy_protocol::ProjectDescriptor::new(local_home_directory(), []);
        info.project = new.id;
        let mut catalog = muxy_protocol::CatalogPage {
            server: muxy_protocol::ServerIdentity::from_u128(1),
            revision: 2,
            home_directory: local_home_directory(),
            projects: vec![new],
            next: None,
        };
        for owner in [Some(info), None] {
            model.receive(local(1, Update::Catalog(Ok(catalog.clone()))), cx);
            assert!(
                requests
                    .try_iter()
                    .any(|(_, work)| matches!(work, Work::LocateSession(session) if session == id))
            );
            let expected = owner.as_ref().map(|session| session.project);
            model.receive(
                local(
                    1,
                    Update::SessionLocated {
                        session: id,
                        result: Ok(owner),
                    },
                ),
                cx,
            );
            assert_eq!(model.state.pane_project(pane).map(|p| p.id), expected);
            assert_eq!(model.state.quick_terminal().is_some(), expected.is_some());
            catalog.projects.clear();
            catalog.revision += 1;
        }
        assert_eq!(model.state.pending_discards(ServerId::local()), []);
    });
}

#[muxy_ui::test]
fn quick_terminal_closes_without_discarding_when_its_session_ends(cx: &mut TestAppContext) {
    let (boot, requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        let pane = model.state.ensure_quick_terminal();
        let stale = SessionId::new(703).expect("session");
        model
            .state
            .set_pane_session(pane, Some(stale))
            .expect("session");
        connect_local(model, cx);
        model.receive(
            local(
                1,
                Update::EndReason {
                    pane,
                    session: stale,
                    result: Ok(ended_screen(ExitReason::Exited(0))),
                },
            ),
            cx,
        );
        assert!(model.state.quick_terminal().is_none());

        let pane = model.state.ensure_quick_terminal();
        let ended = SessionId::new(704).expect("session");
        model
            .state
            .set_pane_session(pane, Some(ended))
            .expect("session");
        model.receive(
            (
                ServerId::local(),
                1,
                Update::Event(ClientEvent::SessionEnded {
                    session: ended,
                    reason: ExitReason::Ended,
                }),
            ),
            cx,
        );
        assert!(model.state.quick_terminal().is_none());

        let pane = model.state.ensure_quick_terminal();
        let missing = SessionId::new(705).expect("session");
        model
            .state
            .set_pane_session(pane, Some(missing))
            .expect("session");
        model.receive(
            (
                ServerId::local(),
                1,
                Update::AttachFailed {
                    pane,
                    session: Some(missing),
                    created: false,
                    error: missing_session_error(),
                },
            ),
            cx,
        );
        model.receive(
            (
                ServerId::local(),
                1,
                Update::EndReason {
                    pane,
                    session: missing,
                    result: Ok(ended_screen(ExitReason::Exited(0))),
                },
            ),
            cx,
        );
        assert!(model.state.quick_terminal().is_none());
        assert_eq!(model.state.pending_discards(ServerId::local()), []);
        assert!(
            !requests
                .try_iter()
                .any(|(_, work)| matches!(work, Work::Discard(_, _)))
        );
    });
}

#[muxy_ui::test]
fn quick_terminal_theme_overrides_the_app_and_gives_its_session_colors(cx: &mut TestAppContext) {
    let (boot, requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        let pane = model.state.ensure_quick_terminal();
        let session = SessionId::new(703).expect("session");
        model
            .state
            .set_pane_session(pane, Some(session))
            .expect("session");
        let sent = || {
            requests
                .try_iter()
                .filter_map(|(_, work)| match work {
                    Work::SessionColors(id, colors) => Some((id, colors)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let _ = sent();
        assert!(model.quick_theme().is_none());
        let app = model.palette.terminal_colors();
        let other = model.appearance.theme(!model.dark);
        let mut settings = model.settings.quick_terminal.clone();
        settings.set_theme(model.dark, Some(other.into()));
        model
            .apply_quick_settings(settings.clone(), cx)
            .expect("theme");
        let (_, palette) = model.quick_theme().expect("own theme");
        let colors = palette.terminal_colors();
        assert_ne!(colors, app);
        assert_eq!(model.palette.terminal_colors(), app);
        assert_eq!(sent(), [(session, Some(colors))]);
        model.refresh_quick_terminal(cx);
        assert_eq!(sent(), []);
        settings.set_theme(model.dark, None);
        model
            .apply_quick_settings(settings, cx)
            .expect("same as app");
        assert!(model.quick_theme().is_none());
        assert_eq!(sent(), [(session, None)]);
    });
}

#[muxy_ui::test]
fn quick_terminal_session_starts_and_attaches_with_its_theme(cx: &mut TestAppContext) {
    let (boot, requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        let mut settings = model.settings.quick_terminal.clone();
        let other = model.appearance.theme(!model.dark);
        settings.set_theme(model.dark, Some(other.into()));
        model.apply_quick_settings(settings, cx).expect("theme");
        let colors = model
            .quick_theme()
            .expect("own theme")
            .1
            .terminal_colors();
        let quick = model.state.ensure_quick_terminal();
        model.quick.visible = true;
        model.sync_visible(cx);
        model.start_attach(quick, Size { cols: 100, rows: 30 }, cx);
        model.finish_saves(cx);
        assert!(requests.try_iter().any(|(_, work)| matches!(
            work,
            Work::Attach { pane, session: None, colors: Some(sent), .. } if pane == quick && sent == colors
        )));
        let session = SessionId::new(704).expect("session");
        model.receive(
            (
                ServerId::local(),
                1,
                Update::Attached {
                    pane: quick,
                    session,
                    attachment: attachment(),
                    created: true,
                },
            ),
            cx,
        );
        assert!(requests.try_iter().any(|(_, work)| matches!(
            work,
            Work::SessionColors(id, Some(sent)) if id == session && sent == colors
        )));
    });
}

#[muxy_ui::test]
fn quick_terminal_takes_session_titles_and_marks_completions_only_while_hidden(
    cx: &mut TestAppContext,
) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        let quick = model.state.ensure_quick_terminal();
        let session = SessionId::new(703).expect("session");
        model
            .state
            .set_pane_session(quick, Some(session))
            .expect("session");

        let metadata = muxy_protocol::SessionMetadata {
            title: "cargo build".into(),
            directory: muxy_protocol::ServerPath(b"/tmp".to_vec()),
            process: None,
        };
        model.receive_session_metadata(ServerId::local(), session, &metadata, cx);
        assert_eq!(
            model.state.pane(quick).map(|pane| pane.title.as_str()),
            Some("cargo build")
        );

        let finished = |completed| muxy_protocol::SessionProgress {
            progress: None,
            completed,
        };
        model.quick.visible = true;
        model.receive_progress(ServerId::local(), session, finished(1), cx);
        assert!(!model.pane_completed(quick));
        model.quick.visible = false;
        model.receive_progress(ServerId::local(), session, finished(2), cx);
        assert!(model.pane_completed(quick));
    });
}

#[muxy_ui::test]
fn quick_terminal_creates_home_when_no_local_projects_exist_and_reuses_existing_local_project(
    cx: &mut TestAppContext,
) {
    let (boot, requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        assert_eq!(model.state.projects(), []);
        let quick = model
            .prepare_quick_terminal_session(cx)
            .expect("quick terminal");
        let home = home_project(&model.state);
        assert_eq!(home.name, "Home");
        assert_eq!(model.state.projects().len(), 1);
        assert_eq!(
            model.state.pane_project(quick).map(|project| project.id),
            Some(home.id)
        );
        assert!(requests.try_iter().any(|(_, work)| matches!(
            work,
            Work::MutateProject(intent)
                if matches!(&intent.mutation, muxy_protocol::ProjectMutation::Create(project) if project.id == home.id)
        )));
    });

    let mut state = AppState::bootstrap().expect("state");
    let existing = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
    let operation = state.project_intents(ServerId::local())[0].operation;
    state
        .complete_project_intent(ServerId::local(), operation, true)
        .expect("acknowledged");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        let quick = model
            .prepare_quick_terminal_session(cx)
            .expect("quick terminal");
        assert_eq!(
            model.state.pane_project(quick).map(|project| project.id),
            Some(existing)
        );
        assert_eq!(model.state.projects().len(), 1);
        assert!(model.state.home_project(ServerId::local()).is_none());
        assert!(
            !requests
                .try_iter()
                .any(|(_, work)| matches!(work, Work::MutateProject(_)))
        );
    });
}

#[muxy_ui::test]
fn quick_terminal_creates_local_home_without_selecting_it_over_a_remote_tab(
    cx: &mut TestAppContext,
) {
    let remote = ServerId::new();
    let api = ProjectId::new();
    let mut state = AppState::bootstrap().expect("state");
    state
        .apply_catalog(remote, &servers::page(2, &[(api, "api")]))
        .expect("catalog");
    state.open_terminal_tab(api).expect("remote tab");
    let active = state.window().active_pane.expect("remote pane");
    let (boot, _requests, _remotes) = remote_boot(state, vec![servers::entry(remote, "remote")]);
    let path = boot.state_path.clone();
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        let quick = model
            .prepare_quick_terminal_session(cx)
            .expect("quick terminal");
        assert_eq!(
            model.state.pane_project(quick).map(|p| p.id),
            Some(home_project(&model.state).id)
        );
        assert_eq!(model.state.current_project_id(), Some(api));
        assert_eq!(model.state.window().active_pane, Some(active));
    });
    let saved = store::load(path).expect("saved");
    assert_eq!(saved.current_project_id(), Some(api));
    assert_eq!(saved.window().active_pane, Some(active));
}

#[muxy_ui::test]
fn quick_terminal_spawns_in_home(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let existing = project_id(&state);
    state.open_terminal_tab(existing).expect("tab");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        requests.try_iter().for_each(drop);

        let quick = model
            .prepare_quick_terminal_session(cx)
            .expect("quick terminal");
        assert!(model.state.home_project(ServerId::local()).is_none());
        assert_eq!(
            model.state.pane_project(quick).map(|project| project.id),
            Some(existing)
        );
        model.quick.visible = true;
        model.sync_visible(cx);
        model.start_attach(
            quick,
            Size {
                cols: 100,
                rows: 30,
            },
            cx,
        );
        model.finish_saves(cx);
        let home_dir = muxy_core::paths::home_dir().expect("home directory");
        assert!(requests.try_iter().any(|(_, work)| matches!(
            work,
            Work::Attach { pane, project, directory, session: None, .. }
                if pane == quick && project == existing && directory == home_dir
        )));
    });
}

#[muxy_ui::test]
fn quitting_right_after_moving_the_detached_panel_keeps_its_position(cx: &mut TestAppContext) {
    use muxy_app_core::settings::Settings;
    use muxy_ui::drop_down_panel::PanelPlacement;

    let (boot, _requests) = stub_boot(state_with_home());
    let (view, cx) = launch(boot, cx);
    let moved = PanelPlacement {
        x: 321,
        y: 123,
        width: 900,
        height: 600,
    };
    let saved = view.update(cx, |model, cx| {
        model.settings.quick_terminal.detached = true;
        model.quick.visible = true;
        model.quick_terminal_placed(moved, cx);
        model.save_before_exit(cx)
    });
    cx.spawn(|_| saved).detach();
    let stored = view.update(cx, |model, _| {
        Settings::load(&model.path.with_file_name("settings.toml"))
            .expect("saved settings")
            .quick_terminal
    });
    assert_eq!(
        (stored.x, stored.y, stored.width, stored.height),
        (321, 123, 900, 600)
    );
}
