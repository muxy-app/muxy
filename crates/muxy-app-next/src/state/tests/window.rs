use super::*;
use crate::state::window::{
    Composer::{Closing, Floating, Loose},
    Overlay::{Marked, Unmarked},
    WindowUi,
};

#[test]
fn each_layer_hides_and_blocks_what_it_covers() {
    let mut ui = WindowUi::default();
    let answers = |ui: &WindowUi| {
        [
            ui.modal(),
            ui.hides_terminal_scroll(),
            ui.hides_webviews(),
            ui.hides_overlay_webviews(),
            ui.hides_spinners(),
            ui.blocks_pane_drag(),
        ]
    };
    assert_eq!(answers(&ui), [false; 6]);
    ui.overlay = Some(Marked);
    assert_eq!(answers(&ui), [true, true, true, false, false, true]);
    ui.overlay = Some(Unmarked);
    assert_eq!(answers(&ui), [true, true, true, false, true, true]);
    ui.overlay = None;
    ui.prompts
        .push_back((DialogId(1), crate::state::projects::Prompt::Close));
    assert_eq!(answers(&ui), [true, true, true, true, false, true]);
    ui.prompts.clear();
    ui.composer = Some(Floating);
    assert_eq!(answers(&ui), [false, true, true, false, true, true]);
    ui.composer = Some(Closing);
    assert_eq!(answers(&ui), [false, true, false, false, false, true]);
    ui.composer = Some(Loose);
    assert_eq!(answers(&ui), [false, true, false, false, false, false]);
}

#[test]
fn window_title_follows_the_active_tab_and_project() {
    let (mut state, a, b, _, pane) = two_projects();
    let tab = state.pane_tab(pane).expect("tab");
    state.rename_project(a, "blog").expect("rename first");
    state.rename_project(b, "infra").expect("rename second");
    let h = Harness::new(stub_boot(state));
    assert_eq!(h.desktop.model.window_title(), "Terminal — infra");
    let mut h = h.into_headless((900.0, 600.0), rune::Env::default());
    h.post(Msg::Tab(
        Win::Main,
        TabCmd::Title(tab, Some("deploy".into())),
    ));
    h.frame(Duration::ZERO);
    assert_eq!(h.rt.window_title(), Some("deploy — infra"));
    h.post(Msg::Project(Win::Main, ProjectCmd::Select(a)));
    h.frame(Duration::ZERO);
    assert_eq!(h.rt.window_title(), Some("Terminal — blog"));
}

#[test]
fn primary_window_saves_logical_bounds_for_relaunch() {
    let mut h =
        Harness::new(stub_boot(empty())).into_headless((960.0, 600.0), rune::Env::default());
    h.frame(Duration::ZERO);
    let mut placement = rune::WindowPlacement {
        position: (-2400, 60),
        content_size: (1920, 1200),
        scale: 2.0,
        ..Default::default()
    };
    h.rt.update(|d, tx| {
        crate::desktop::on_placement(d, placement, tx);
    });
    h.frame(Duration::from_millis(250));
    let path = &h.rt.state.runner.state_path;
    let saved = muxy_app_core::store::load(path)
        .expect("saved")
        .window()
        .bounds;
    let open = crate::launch(saved, [800.0, 500.0], None);
    assert_eq!(open.position, Some((-1200.0, 30.0)));
    assert_eq!(open.size, (960.0, 600.0));
    placement.position = (0, 0);
    for mode in [
        rune::WindowPlacement {
            minimized: true,
            ..placement
        },
        rune::WindowPlacement {
            maximized: true,
            ..placement
        },
        rune::WindowPlacement {
            full_screen: true,
            ..placement
        },
    ] {
        h.rt.update(|d, tx| {
            crate::desktop::on_placement(d, mode, tx);
        });
    }
    assert_eq!(h.rt.state.model.state.window().bounds, saved);
}

#[test]
fn unrepresentable_bounds_use_the_display_limited_default() {
    let screen = rune::Display {
        id: None,
        name: None,
        position: (0, 0),
        size: (2000, 1600),
        scale: 2.0,
        primary: true,
    };
    let bounds = muxy_app_core::WindowBounds {
        x: f64::MAX,
        y: 0.0,
        width: 1100.0,
        height: 900.0,
    };
    let open = crate::launch(Some(bounds), [1200.0, 600.0], Some(&screen));
    assert_eq!(open.position, None);
    assert_eq!(open.size, (900.0, 600.0));
    let saved = crate::launch(
        Some(muxy_app_core::WindowBounds { x: 0.0, ..bounds }),
        [1200.0, 600.0],
        Some(&screen),
    );
    assert_eq!(saved.size, (1100.0, 900.0));
}

#[test]
fn restored_workspace_keeps_the_selected_tab_and_nested_session_splits() {
    let state = crate::test_support::restore_fixture().expect("restore");
    let space = state.active_workspace().expect("workspace");
    assert_eq!(space.projects.len(), 2);
    let name = space.name.clone();
    let project = state.current_project().expect("selection");
    let selected = state.window().selected_tab[&project.id];
    let other = project
        .tabs
        .iter()
        .find(|t| t.id != selected)
        .expect("other tab")
        .id;
    let second = state
        .projects()
        .iter()
        .find(|p| p.id != project.id)
        .expect("other project");
    let (next, third) = (second.id, second.tabs[0].id);
    let mut h = Harness::new(stub_boot(state)).into_headless((1200.0, 800.0), rune::Env::default());
    h.frame(Duration::ZERO);
    let tree = h.rt.accessibility_tree();
    let nodes = || tree.nodes.iter().map(|(_, n)| n);
    assert!(nodes().any(|n| n.label() == Some(&name)));
    let panes: Vec<_> = nodes()
        .filter(|n| n.author_id().is_some_and(|id| id.starts_with("pane-")))
        .collect();
    assert_eq!(panes.len(), 3);
    let pane = |title| {
        let node = panes
            .iter()
            .find(|n| n.label() == Some(title))
            .expect("restored session");
        let center = h.rt.find(node.author_id().expect("id")).expect("visible");
        (center, node.bounds().expect("pane bounds"))
    };
    let ((x, _), left) = pane("Editor");
    let ((right, y), top) = pane("Build");
    let ((lower_x, lower_y), bottom) = pane("Tests");
    assert!(x < right && x < lower_x && y < lower_y);
    assert!((left.width() / (left.width() + top.width()) - 0.6).abs() < 0.01);
    assert!((top.height() / (top.height() + bottom.height()) - 0.4).abs() < 0.01);
    for (action, expected) in [
        (Msg::Tab(Win::Main, TabCmd::Select(other)), other),
        (Msg::Project(Win::Main, ProjectCmd::Select(next)), third),
    ] {
        h.post(action);
        h.frame(Duration::ZERO);
        assert!(h.rt.find(&format!("tab-{expected}")).is_some());
        assert!(h.rt.find(&format!("tab-{selected}")).is_none());
    }
}

#[test]
fn window_drag_excludes_tabs_and_restored_panes() {
    let state = crate::test_support::restore_fixture().expect("restore");
    let mut h = Harness::new(stub_boot(state)).into_headless((900.0, 600.0), rune::Env::default());
    h.frame(Duration::ZERO);
    let selected = h.rt.state.model.main_tab().expect("selected").id;
    let (plus, top) = h.rt.find("tab-strip-new").expect("new tab");
    let tab = h.rt.find(&format!("tab-cell-{selected}")).expect("tab");
    let pane = h.rt.find("workspace-content").expect("content");
    for ((x, y), drag) in [
        ((plus.midpoint(900.0), top), true),
        (tab, false),
        (pane, false),
    ] {
        h.rt.pointer_move(x, y);
        h.rt.pointer_down(x, y);
        h.rt.pointer_move(x + 20.0, y);
        assert_eq!(
            h.rt.take_titlebar_action(),
            drag.then_some(rune::TitlebarAction::Drag)
        );
        assert!(h.rt.take_resize_action().is_none());
        h.rt.pointer_up(x + 20.0, y);
    }
}

#[test]
fn restored_sessions_are_running_even_when_excluded_from_the_available_list() {
    use muxy_protocol::SessionStatus;

    let (state, left, right) = split();
    let mut h = ready(state, &[42]);
    h.local(listing(h.current().id, 1, vec![]));
    assert_eq!(h.desktop.model.session_status(left), SessionStatus::Live);
    assert_eq!(
        h.desktop.model.session_status(right),
        SessionStatus::Starting
    );
}

#[test]
fn moving_between_scales_keeps_the_logical_frame_and_latest_origin() {
    let mut h = Harness::new(stub_boot(empty()));
    let mut tx = rune::Tx::default();
    let mut placement = rune::WindowPlacement {
        position: (-500, -250),
        content_size: (1250, 750),
        scale: 1.25,
        ..Default::default()
    };
    crate::desktop::on_placement(&mut h.desktop, placement, &mut tx);
    let first = h.state().window().bounds.expect("first display");
    placement.position = (120, 80);
    placement.content_size = (2000, 1200);
    placement.scale = 2.0;
    crate::desktop::on_placement(&mut h.desktop, placement, &mut tx);
    h.advance(Duration::from_secs(1));
    let second = h.saved().window().bounds.expect("second display");
    assert_eq!((second.width, second.height), (first.width, first.height));
    assert_eq!((second.x - first.x, second.y - first.y), (460.0, 240.0));
}

#[test]
fn undersized_saved_window_keeps_its_valid_dimension_and_position() {
    let bounds = muxy_app_core::WindowBounds {
        x: -300.0,
        y: 145.0,
        width: 1.0,
        height: 750.0,
    };
    let launch = crate::launch(Some(bounds), [900.0, 600.0], None);
    assert_eq!(launch.size, (muxy_ui_next::theme::MIN_WINDOW_SIZE.0, 750.0));
    assert_eq!(launch.position, Some((bounds.x, bounds.y)));
}

#[test]
fn launch_explains_terminals_macos_ended_after_quit() {
    let mut fake = stub_boot(empty());
    fake.boot.stopped_in_background = true;
    let mut h = Harness::new(fake).into_headless((900.0, 600.0), rune::Env::default());
    h.frame(Duration::ZERO);
    assert!(h.rt.state.model.windows[&Win::Main].modal());
    h.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    h.frame(Duration::ZERO);
    assert!(!h.rt.state.model.windows[&Win::Main].modal());
}

#[test]
fn launch_stays_quiet_when_terminals_kept_running() {
    let h = Harness::new(stub_boot(empty()));
    assert!(!h.desktop.model.windows[&Win::Main].modal());
}

#[test]
fn queued_confirmations_coalesce_and_cancel_without_answering_the_next_question() {
    use crate::state::sidebar::Action;
    let mut h = ready(terminal().0, &[42]).into_headless((900.0, 600.0), rune::Env::default());
    h.rt.window_focus(true);
    for restart in [true, true, false, false] {
        h.post(Msg::Sidebar(Action::ConfirmServer(LOCAL, restart)));
    }
    h.frame(Duration::from_millis(350));
    let prompts = &h.rt.state.model.windows[&Win::Main].prompts;
    assert_eq!(prompts.len(), 2);
    let stale = prompts[0].0;
    h.key(rune::Key::Escape.into());
    h.frame(Duration::from_millis(350));
    h.post(Msg::Answer(Win::Main, stale, Answer::Confirm));
    h.frame(Duration::ZERO);
    assert!(!h.rt.state.model.servers[&LOCAL].stopping);
    h.key(rune::Key::Enter.into());
    h.frame(Duration::ZERO);
    assert!(!h.rt.state.model.windows[&Win::Main].modal());
    let sent = h.requests.borrow()[&LOCAL]
        .try_iter()
        .filter_map(|(_, work)| match work {
            Work::StopServer { restart } => Some(restart),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(sent, [false]);
}

#[cfg(target_os = "macos")]
#[test]
fn display_changes_recover_the_settled_frame_only_when_it_fits_again() {
    use crate::{desktop::on_placement, state::window::frame::changed};
    let mut h = Harness::new(stub_boot(empty()));
    let mut tx = rune::Tx::default();
    let external = rune::WindowPlacement {
        position: (-2100, 100),
        content_size: (1800, 1200),
        scale: 2.,
        ..Default::default()
    };
    let internal = rune::WindowPlacement {
        position: (0, 100),
        ..external
    };
    let main = [0., 0., 1440., 900.];
    let both = [main, [-1200., 0., 1200., 800.]];
    let wait = Duration::from_secs(1);
    on_placement(&mut h.desktop, external, &mut tx);
    h.advance(wait);
    let original = h.saved().window().bounds;
    on_placement(&mut h.desktop, internal, &mut tx);
    changed(&mut h.desktop, &[main], &mut tx);
    h.advance(wait);
    assert_ne!(h.state().window().bounds, original);
    changed(&mut h.desktop, &both, &mut tx);
    h.advance(wait / 2);
    changed(&mut h.desktop, &both, &mut tx);
    h.advance(wait / 2);
    assert_ne!(h.state().window().bounds, original);
    h.advance(wait);
    assert_eq!(h.state().window().bounds, original);
    h.advance(wait);
    assert_eq!(h.saved().window().bounds, original);
}

#[cfg(target_os = "macos")]
#[test]
fn full_screen_exit_recovers_a_programmatic_resize_without_overriding_later_moves() {
    use crate::desktop::on_placement;
    let mut h = Harness::new(stub_boot(empty()));
    let mut tx = rune::Tx::default();
    let launch = rune::WindowPlacement {
        position: (30, 50),
        content_size: (800, 500),
        display: Some(((0, 0), (1440, 900))),
        scale: 1.,
        ..Default::default()
    };
    let wait = Duration::from_secs(1);
    on_placement(&mut h.desktop, launch, &mut tx);
    on_placement(
        &mut h.desktop,
        rune::WindowPlacement {
            content_size: (980, 640),
            ..launch
        },
        &mut tx,
    );
    h.advance(wait);
    let resized = h.state().window().bounds;
    on_placement(
        &mut h.desktop,
        rune::WindowPlacement {
            full_screen: true,
            ..launch
        },
        &mut tx,
    );
    h.advance(wait);
    on_placement(&mut h.desktop, launch, &mut tx);
    h.advance(wait);
    assert_eq!(h.state().window().bounds, resized);
    on_placement(&mut h.desktop, launch, &mut tx);
    h.advance(wait);
    assert_ne!(h.state().window().bounds, resized);
}
