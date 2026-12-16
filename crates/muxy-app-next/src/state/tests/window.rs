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
