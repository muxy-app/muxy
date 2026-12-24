use muxy_app_core::settings::{PanelLayout, Settings};
use muxy_app_core::{AppState, PanelSize, ProjectId, ServerId};
use muxy_core::capability::{Capability, Feature};
use muxy_ui::panel::PanelId;
use muxy_ui::runtime::{self, Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use serde_json::json;

use super::{AppModel, panel_id};
use crate::model::tests::{launch, redraw, saved_state, stub_boot};

fn open_demo_panel(
    view: &Entity<AppModel>,
    kind: &str,
    mode: &str,
    cx: &mut VisualTestContext,
) -> PanelId {
    view.update_in(cx, |model, window, cx| {
        cx.set_global(muxy_ui::testing::native::NativeFixtures);
        model
            .capabilities
            .set(Feature::ExtensionWebviews, Capability::Supported);
        model.register_demo_panels();
        let args = json!({"panelID": kind, "options": {"mode": mode}});
        model
            .panel_operation("foundation", "panels.open", &args, window, cx)
            .expect("open");
    });
    redraw(cx);
    panel_id("foundation", kind, None)
}

fn drag(cx: &mut VisualTestContext, selector: &'static str, x: f32, y: f32) {
    redraw(cx);
    let start = cx.debug_bounds(selector).expect(selector).center();
    let end = start + runtime::point(px(x), px(y));
    cx.simulate_mouse_down(start, runtime::MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, Some(runtime::MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(end, runtime::MouseButton::Left, Modifiers::none());
    redraw(cx);
}

fn page_size(view: &Entity<AppModel>, id: &PanelId, cx: &mut VisualTestContext) -> [f32; 2] {
    redraw(cx);
    view.read_with(cx, |model, cx| {
        let page = model.webviews.panels[id].surface.view.read(cx);
        let size = page.native.visible_bounds().expect("shown").size;
        [f32::from(size.width), f32::from(size.height)]
    })
}

fn select(view: &Entity<AppModel>, project: ProjectId, cx: &mut VisualTestContext) {
    view.update(cx, |model, cx| model.select_project(project, cx));
    cx.run_until_parked();
}

fn sizing_fixture() -> (AppState, [ProjectId; 3], tempfile::TempDir) {
    let (mut state, root, [worktree, ..], directory) =
        crate::model::tests::worktrees::pruning_fixture();
    let other = state
        .add_project(ServerId::local(), crate::test_support::directory())
        .expect("second project");
    state.select_project(root).expect("root");
    (state, [root, worktree, other], directory)
}

#[muxy_ui::test]
fn each_worktree_and_project_keeps_its_own_docked_sizes(cx: &mut TestAppContext) {
    for (kind, mode, axis) in [
        ("right", "pinned", 0),
        ("right", "floating", 0),
        ("bottom", "pinned", 1),
        ("bottom", "floating", 1),
    ] {
        let (state, [root, worktree, other], _directory) = sizing_fixture();
        let (boot, _work) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        let id = open_demo_panel(&view, kind, mode, cx);
        let default = page_size(&view, &id, cx)[axis];
        let resize = |by: f32, cx: &mut VisualTestContext| {
            let (selector, x, y) = if axis == 0 {
                ("panel-resize-webview:foundation:right", -by, 0.0)
            } else {
                ("panel-resize-webview:foundation:bottom", 0.0, -by)
            };
            drag(cx, selector, x, y);
            page_size(&view, &id, cx)[axis]
        };
        let wide = resize(90.0, cx);
        assert!((wide - default - 90.0).abs() < 1.0, "{kind} {mode}: {wide}");
        select(&view, worktree, cx);
        let shown = page_size(&view, &id, cx)[axis];
        assert!((shown - default).abs() < 1.0, "{kind} {mode}: {shown}");
        let narrow = resize(-40.0, cx);
        select(&view, other, cx);
        open_demo_panel(&view, kind, mode, cx);
        let shown = page_size(&view, &id, cx)[axis];
        assert!((shown - default).abs() < 1.0, "{kind} {mode}: {shown}");

        select(&view, root, cx);
        assert!((page_size(&view, &id, cx)[axis] - wide).abs() < 1.0);
        let saved = view.update(cx, saved_state);

        let (boot, _work) = stub_boot(saved);
        let (view, cx) = launch(boot, cx);
        open_demo_panel(&view, kind, mode, cx);
        assert!((page_size(&view, &id, cx)[axis] - wide).abs() < 1.0);
        select(&view, worktree, cx);
        assert!((page_size(&view, &id, cx)[axis] - narrow).abs() < 1.0);
    }
}

#[muxy_ui::test]
fn a_detached_panel_takes_the_size_of_the_worktree_on_screen(cx: &mut TestAppContext) {
    let (state, [root, worktree, other], _directory) = sizing_fixture();
    let (boot, _work) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.save_panel_layout(
            "foundation",
            "right",
            PanelLayout {
                detached: None,
                frame: Some([60.0, 60.0, 420.0, 300.0]),
            },
            cx,
        );
    });
    let id = open_demo_panel(&view, "right", "detached", cx);
    let frame = |view: &Entity<AppModel>, cx: &mut VisualTestContext| {
        redraw(cx);
        view.update_in(cx, |model, window, _| {
            let (frame, _) = model.detached_webview_geometry(&id, window).expect("shown");
            frame.to_array().map(f32::round)
        })
    };
    let corner = "detached-webview:foundation:right-resize-bottom-right";
    assert_eq!(frame(&view, cx), [60.0, 60.0, 420.0, 300.0]);
    drag(cx, corner, 100.0, 80.0);
    assert_eq!(frame(&view, cx), [60.0, 60.0, 520.0, 380.0]);

    select(&view, worktree, cx);
    assert_eq!(frame(&view, cx), [60.0, 60.0, 420.0, 300.0]);
    drag(cx, corner, -100.0, -80.0);
    select(&view, other, cx);
    assert_eq!(frame(&view, cx), [60.0, 60.0, 420.0, 300.0]);
    select(&view, root, cx);
    assert_eq!(frame(&view, cx), [60.0, 60.0, 520.0, 380.0]);

    let (saved, settings) = view.update(cx, |model, cx| {
        let settings = Settings::load(&model.path.with_file_name("settings.toml"));
        (saved_state(model, cx), settings.expect("settings"))
    });
    assert_eq!(
        settings.panel_layout("foundation", "right").frame,
        Some([60.0, 60.0, 420.0, 300.0]),
        "an older version still finds the size it saved"
    );
    let (mut boot, _work) = stub_boot(saved);
    boot.settings = settings;
    let (view, cx) = launch(boot, cx);
    open_demo_panel(&view, "right", "detached", cx);
    assert_eq!(frame(&view, cx), [60.0, 60.0, 520.0, 380.0]);
    select(&view, worktree, cx);
    assert_eq!(frame(&view, cx), [60.0, 60.0, 320.0, 220.0]);
}

#[muxy_ui::test]
fn a_small_window_limits_a_panel_without_losing_its_saved_size(cx: &mut TestAppContext) {
    let (mut state, [root, ..], _directory) = sizing_fixture();
    let wide = PanelSize {
        right: Some(700.0),
        ..PanelSize::default()
    };
    let large = PanelSize {
        detached: Some([900.0, 600.0]),
        ..PanelSize::default()
    };
    let sizes = state.panel_sizes_mut(root).expect("root");
    sizes.set("foundation", "right", wide);
    sizes.set("foundation", "bottom", large);
    let (boot, _work) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(700.0), px(500.0)));
    let docked = open_demo_panel(&view, "right", "pinned", cx);
    let detached = open_demo_panel(&view, "bottom", "detached", cx);
    assert!(page_size(&view, &docked, cx)[0] < 600.0);
    drag(cx, "panel-resize-webview:foundation:right", 0.0, 0.0);
    view.update_in(cx, |model, window, cx| {
        let start = runtime::point(px(10.0), px(10.0));
        model.begin_floating_drag(&detached, None, start, window, cx);
        model.move_floating_drag(start, window, cx);
        model.finish_floating_drag(cx);
        let (frame, _) = model
            .detached_webview_geometry(&detached, window)
            .expect("shown");
        assert_eq!([frame.width, frame.height], [700.0, 500.0]);
    });

    cx.simulate_resize(size(px(1600.0), px(1000.0)));
    redraw(cx);
    assert!((page_size(&view, &docked, cx)[0] - 700.0).abs() < 1.0);
    view.update_in(cx, |model, window, cx| {
        let (frame, _) = model
            .detached_webview_geometry(&detached, window)
            .expect("shown");
        assert_eq!([frame.width, frame.height], [900.0, 600.0]);
        let saved = saved_state(model, cx);
        let sizes = &saved.project(root).expect("root").panel_sizes;
        assert_eq!(sizes.get("foundation", "right"), wide);
        assert_eq!(sizes.get("foundation", "bottom"), large);
    });
}

#[muxy_ui::test]
fn a_size_the_extension_asks_for_wins_over_the_saved_one(cx: &mut TestAppContext) {
    let (mut state, [root, _, other], _directory) = sizing_fixture();
    for project in [root, other] {
        let sizes = state.panel_sizes_mut(project).expect("project");
        let size = PanelSize {
            detached: Some([900.0, 600.0]),
            ..PanelSize::default()
        };
        sizes.set("foundation", "right", size);
    }
    let (boot, _work) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let id = open_demo_panel(&view, "right", "detached", cx);
    let request = |options: serde_json::Value, cx: &mut VisualTestContext| {
        view.update_in(cx, |model, window, cx| {
            let args = json!({"panelID": "right", "options": options});
            model
                .panel_operation("foundation", "panels.open", &args, window, cx)
                .expect("open");
        });
        redraw(cx);
        view.read_with(cx, |model, _| {
            let frame = model.webviews.panels[&id].frame;
            [frame.width, frame.height]
        })
    };
    cx.simulate_resize(size(px(700.0), px(500.0)));
    redraw(cx);
    assert_eq!(request(json!({"frame": {"x": 5}}), cx), [900.0, 600.0]);
    let shown = json!({"frame": {"width": 700, "height": 500}});
    assert_eq!(request(shown, cx), [700.0, 500.0]);
    request(json!({"scope": "project"}), cx);

    view.update(cx, |model, cx| model.select_project(other, cx));
    assert_eq!(
        request(json!({"frame": {"width": 500, "height": 400}}), cx),
        [500.0, 400.0]
    );
}

#[muxy_ui::test]
fn a_size_given_without_a_project_is_saved(cx: &mut TestAppContext) {
    let (boot, _work) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    open_demo_panel(&view, "right", "detached", cx);
    drag(
        cx,
        "detached-webview:foundation:right-resize-bottom-right",
        100.0,
        80.0,
    );
    view.read_with(cx, |model, _| {
        assert!(model.state.current_project_id().is_none());
        let settings = Settings::load(&model.path.with_file_name("settings.toml"));
        let layout = settings
            .expect("settings")
            .panel_layout("foundation", "right");
        assert_eq!(layout.frame, Some([80.0, 80.0, 460.0, 340.0]));
    });
}

#[muxy_ui::test]
fn two_docked_panels_in_one_place_keep_their_own_sizes(cx: &mut TestAppContext) {
    for (position, axis) in [("right", 0), ("bottom", 1)] {
        let (state, [root, worktree, _], _directory) = sizing_fixture();
        let (boot, _work) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        let show = |view: &Entity<AppModel>,
                    kind: &str,
                    instance: Option<&str>,
                    cx: &mut VisualTestContext| {
            view.update_in(cx, |model, window, cx| {
                cx.set_global(muxy_ui::testing::native::NativeFixtures);
                model
                    .capabilities
                    .set(Feature::ExtensionWebviews, Capability::Supported);
                model.register_demo_panels();
                let options = json!({"mode": "pinned", "position": position});
                let args = json!({"panelID": kind, "instance": instance, "options": options});
                model
                    .panel_operation("foundation", "panels.open", &args, window, cx)
                    .expect("open");
            });
            page_size(view, &panel_id("foundation", kind, instance), cx)[axis].round()
        };
        let resize = |selector: &'static str, by: f32, cx: &mut VisualTestContext| {
            let (x, y) = if axis == 0 { (-by, 0.0) } else { (0.0, -by) };
            drag(cx, selector, x, y);
        };
        let first = "panel-resize-webview:foundation:right";
        let second = "panel-resize-webview:foundation:bottom";

        let default = show(&view, "right", None, cx);
        resize(first, 80.0, cx);
        assert_eq!(show(&view, "bottom", None, cx), default, "{position}");
        resize(second, 40.0, cx);
        assert_eq!(show(&view, "right", None, cx), default + 80.0);
        assert_eq!(show(&view, "right", Some("copy"), cx), default + 80.0);
        select(&view, worktree, cx);
        assert_eq!(show(&view, "right", None, cx), default);
        assert_eq!(show(&view, "bottom", None, cx), default);
        resize(second, -50.0, cx);

        let saved = view.update(cx, saved_state);
        let (boot, _work) = stub_boot(saved);
        let (view, cx) = launch(boot, cx);
        for (project, sizes) in [
            (root, [default + 80.0, default + 40.0]),
            (worktree, [default, default - 50.0]),
        ] {
            select(&view, project, cx);
            let shown = ["right", "bottom"].map(|kind| show(&view, kind, None, cx));
            assert_eq!(shown, sizes, "{position}");
        }
    }
}

#[muxy_ui::test]
fn a_resize_cut_short_by_a_project_switch_is_saved_where_it_began(cx: &mut TestAppContext) {
    let (state, [root, _, other], _directory) = sizing_fixture();
    let (boot, _work) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let id = open_demo_panel(&view, "right", "detached", cx);
    view.update_in(cx, |model, window, cx| {
        let args = json!({"panelID": "right", "options": {"scope": "project"}});
        model
            .panel_operation("foundation", "panels.update", &args, window, cx)
            .expect("scope");
        let start = runtime::point(px(10.0), px(10.0));
        let edges = Some(muxy_ui::floating::Edges::BOTTOM_RIGHT);
        model.begin_floating_drag(&id, edges, start, window, cx);
        let end = start + runtime::point(px(100.0), px(80.0));
        model.move_floating_drag(end, window, cx);
        model.select_project(other, cx);
    });
    redraw(cx);
    let saved = view.update(cx, |model, cx| {
        assert!(model.floating.drag.is_none());
        saved_state(model, cx)
    });
    let size = |project| {
        let project = saved.project(project).expect("project");
        project.panel_sizes.get("foundation", "right").detached
    };
    assert_eq!(size(root), Some([460.0, 340.0]));
    assert_eq!(size(other), None);
}
