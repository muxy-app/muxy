use std::time::Duration;

use muxy_app_core::settings::SidebarCollapsedStyle;
use muxy_ui::runtime::{
    Bounds, Modifiers, MouseButton, MouseExitEvent, Pixels, Point, TestAppContext,
    VisualTestContext, point, px,
};

use super::*;
use crate::model::sidebar_peek::{DWELL, GRACE, SLIDE};
use crate::views::workspace::{ToggleSidebar, ToggleStatusBar};

const EDGE: Point<Pixels> = point(px(15.0), px(400.0));
const AWAY: Point<Pixels> = point(px(800.0), px(400.0));
const INSIDE: Point<Pixels> = point(px(30.0), px(400.0));

#[derive(Clone, Copy)]
struct Sidebar {
    expanded: bool,
    collapsed: SidebarCollapsedStyle,
    auto_hide: bool,
}

const FLOATING: Sidebar = Sidebar {
    expanded: true,
    collapsed: SidebarCollapsedStyle::Icons,
    auto_hide: true,
};

fn open(sidebar: Sidebar, cx: &mut TestAppContext) -> (Entity<AppModel>, &mut VisualTestContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    open_boot(boot, sidebar, cx)
}

fn open_boot(
    mut boot: Boot,
    sidebar: Sidebar,
    cx: &mut TestAppContext,
) -> (Entity<AppModel>, &mut VisualTestContext) {
    boot.settings.appearance.sidebar_expanded = sidebar.expanded;
    boot.settings.appearance.sidebar_collapsed_style = sidebar.collapsed;
    boot.settings.appearance.sidebar_auto_hide = sidebar.auto_hide;
    let (view, cx) = launch(boot, cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (view, cx)
}

fn hover(cx: &mut VisualTestContext, position: Point<Pixels>) {
    cx.simulate_mouse_move(position, None, Modifiers::none());
}

fn wait(cx: &mut VisualTestContext, by: Duration) {
    let step = Duration::from_millis(10);
    let mut left = by;
    while !left.is_zero() {
        let tick = left.min(step);
        cx.executor().advance_clock(tick);
        cx.run_until_parked();
        left -= tick;
    }
    redraw(cx);
}

fn peeking(view: &Entity<AppModel>, cx: &VisualTestContext) -> bool {
    view.read_with(cx, |model, _| model.sidebar_peeking())
}

fn island(cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    cx.debug_bounds("sidebar-island")
}

fn content_left(cx: &mut VisualTestContext) -> Pixels {
    cx.debug_bounds("workspace-content")
        .expect("workspace content")
        .origin
        .x
}

fn reveal(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    hover(cx, EDGE);
    wait(cx, DWELL + SLIDE);
    island(cx).expect("the sidebar slides in")
}

#[muxy_ui::test]
fn an_auto_hiding_expanded_sidebar_floats_in_from_near_the_edge(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    let left = content_left(cx);
    assert_eq!(left, px(0.0), "nothing is docked while the sidebar hides");
    assert!(island(cx).is_none());
    assert!(cx.debug_bounds("workspace-sidebar").is_none());

    hover(cx, EDGE);
    wait(cx, DWELL / 2);
    assert!(!peeking(&view, cx), "the pointer must rest before it opens");

    wait(cx, DWELL + SLIDE);
    let card = island(cx).expect("island");
    let natural = view.read_with(cx, |model, _| px(model.sidebar_natural_width()));
    assert!(
        card.origin.x > px(0.0),
        "the island floats off the window edge"
    );
    assert!(
        card.size.width >= natural,
        "the island has the expanded width"
    );
    assert_eq!(content_left(cx), left, "the content does not move");
}

#[muxy_ui::test]
fn webview_coverage_follows_the_sidebar_as_it_slides_in_and_out(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    view.read_with(cx, |model, _| {
        let edge = model.sidebar_peek.edge.get().expect("hover target");
        let near_edge = point(edge.left() + px(1.0), edge.center().y);
        let regions = model.webviews.occlusions.borrow();
        assert!(
            regions
                .iter()
                .any(|(_, cover)| cover.pointer_only && cover.bounds.contains(&near_edge)),
            "native pages pass edge input to the sidebar"
        );
        assert!(
            regions
                .iter()
                .all(|(_, cover)| cover.pointer_only || !cover.bounds.contains(&near_edge)),
            "the hover target leaves the underlying page visible"
        );
    });

    for _ in 0..2 {
        cx.dispatch_action(ToggleSidebar);
        wait(cx, SLIDE / 2);
        let card = island(cx).expect("sidebar in motion");
        let offset = card.size.width / 4.0;
        view.read_with(cx, |model, _| {
            let regions = model.webviews.occlusions.borrow();
            let covered = |x| {
                regions.iter().any(|(_, cover)| {
                    !cover.pointer_only && cover.bounds.contains(&point(x, card.center().y))
                })
            };
            assert!(
                covered(card.right() - offset),
                "the sidebar covers the page"
            );
            assert!(
                !covered(card.right() + offset),
                "the page stays visible beyond the moving sidebar"
            );
        });
        wait(cx, SLIDE / 2);
    }
}

#[muxy_ui::test]
fn an_auto_hiding_icon_sidebar_floats_as_a_narrow_column(cx: &mut TestAppContext) {
    let (view, cx) = open(
        Sidebar {
            expanded: false,
            ..FLOATING
        },
        cx,
    );
    assert_eq!(content_left(cx), px(0.0), "the icon column is not docked");
    let card = reveal(cx);
    let (collapsed, expanded) = view.read_with(cx, |model, _| {
        (
            model.metrics.sidebar_collapsed_width(),
            model.metrics.sidebar_expanded_width(),
        )
    });
    assert!(card.size.width >= collapsed && card.size.width < expanded);
    assert_eq!(content_left(cx), px(0.0));
}

#[muxy_ui::test]
fn sidebars_that_are_docked_or_hidden_never_float(cx: &mut TestAppContext) {
    let docked = Sidebar {
        auto_hide: false,
        ..FLOATING
    };
    let hidden = Sidebar {
        expanded: false,
        collapsed: SidebarCollapsedStyle::Hidden,
        auto_hide: true,
    };
    for sidebar in [docked, hidden] {
        let (view, cx) = open(sidebar, cx);
        hover(cx, EDGE);
        wait(cx, DWELL + SLIDE);
        assert!(!peeking(&view, cx));
        assert!(island(cx).is_none());
    }
}

#[muxy_ui::test]
fn a_quick_pass_along_the_edge_does_not_open_the_sidebar(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    hover(cx, EDGE);
    wait(cx, DWELL / 2);
    hover(cx, AWAY);
    wait(cx, DWELL * 4);
    assert!(!peeking(&view, cx));
    assert!(island(cx).is_none());
}

#[muxy_ui::test]
fn leaving_slides_the_island_away_after_a_grace_period(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    let shown = reveal(cx);

    hover(cx, AWAY);
    wait(cx, GRACE / 2);
    assert_eq!(
        island(cx),
        Some(shown),
        "a brief exit keeps the island in place"
    );
    hover(cx, INSIDE);
    wait(cx, GRACE * 2);
    assert_eq!(island(cx), Some(shown), "coming back cancels the hide");

    hover(cx, AWAY);
    wait(cx, GRACE + SLIDE / 2);
    let sliding = island(cx).expect("sliding island");
    assert!(
        sliding.origin.x < shown.origin.x,
        "the island slides out to the left"
    );
    wait(cx, SLIDE);
    assert!(!peeking(&view, cx));
}

#[muxy_ui::test]
fn the_pointer_leaving_the_window_hides_the_island(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    reveal(cx);
    cx.simulate_event(MouseExitEvent {
        position: point(px(-4.0), px(400.0)),
        pressed_button: None,
        modifiers: Modifiers::none(),
    });
    wait(cx, GRACE + SLIDE);
    assert!(!peeking(&view, cx));
}

#[muxy_ui::test]
fn a_filter_opened_while_the_island_was_leaving_lets_it_go_again(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    reveal(cx);
    hover(cx, AWAY);
    view.update_in(cx, AppModel::open_sidebar_filter);
    wait(cx, GRACE + SLIDE * 2);
    assert!(peeking(&view, cx));
    view.update(cx, AppModel::close_sidebar_filter);
    wait(cx, GRACE + SLIDE * 2);
    assert!(!peeking(&view, cx));

    view.update(cx, AppModel::toggle_sidebar_peek);
    view.update_in(cx, AppModel::open_sidebar_filter);
    view.update(cx, AppModel::close_sidebar_filter);
    wait(cx, GRACE + SLIDE * 2);
    assert!(peeking(&view, cx), "it was opened to stay");
}

#[muxy_ui::test]
fn an_open_menu_holds_the_island_until_it_closes(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    reveal(cx);
    click(cx, "sidebar-host-filter");
    assert!(view.read_with(cx, |model, _| model.overlay.is_some()));

    hover(cx, AWAY);
    wait(cx, GRACE * 4);
    assert!(peeking(&view, cx), "the island stays under its menu");

    view.update(cx, AppModel::dismiss_overlay);
    wait(cx, GRACE * 2 + SLIDE);
    assert!(!peeking(&view, cx), "it leaves once the menu closes");
}

#[muxy_ui::test]
fn a_held_button_keeps_the_island_until_it_is_released(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    reveal(cx);
    cx.simulate_mouse_move(AWAY, MouseButton::Left, Modifiers::none());
    wait(cx, GRACE * 4);
    assert!(peeking(&view, cx), "a drag keeps the island open");

    cx.simulate_mouse_up(AWAY, MouseButton::Left, Modifiers::none());
    wait(cx, GRACE * 2 + SLIDE);
    assert!(
        !peeking(&view, cx),
        "releasing ends the hold without another move"
    );
}

#[muxy_ui::test]
fn an_inactive_window_neither_keeps_nor_opens_the_island(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    reveal(cx);
    cx.deactivate_window();
    wait(cx, SLIDE);
    assert!(!peeking(&view, cx), "switching away hides the island");

    hover(cx, AWAY);
    hover(cx, EDGE);
    wait(cx, DWELL + SLIDE);
    assert!(
        !peeking(&view, cx),
        "the edge of a background window does not open it"
    );
}

#[muxy_ui::test]
fn toggle_sidebar_shows_and_hides_the_island_without_ending_auto_hide(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    hover(cx, AWAY);

    cx.dispatch_action(ToggleSidebar);
    wait(cx, GRACE * 4);
    assert!(
        peeking(&view, cx),
        "the island stays while the pointer is elsewhere"
    );
    assert!(island(cx).is_some());
    view.read_with(cx, |model, _| {
        assert!(model.appearance.sidebar_auto_hide);
        assert!(model.appearance.sidebar_expanded);
    });
    assert_eq!(content_left(cx), px(0.0), "showing it does not dock it");

    cx.dispatch_action(ToggleSidebar);
    wait(cx, SLIDE * 2);
    assert!(!peeking(&view, cx));
    view.read_with(cx, |model, _| {
        assert!(model.appearance.sidebar_auto_hide);
        assert!(model.appearance.sidebar_expanded);
    });
}

#[muxy_ui::test]
fn entering_a_keyboard_opened_sidebar_from_within_reach_restores_auto_hide(
    cx: &mut TestAppContext,
) {
    let (view, cx) = open(FLOATING, cx);
    hover(cx, INSIDE);
    cx.dispatch_action(ToggleSidebar);
    wait(cx, SLIDE);
    assert!(peeking(&view, cx));
    hover(cx, point(px(70.), INSIDE.y));
    hover(cx, AWAY);
    wait(cx, GRACE / 2);
    assert!(view.read_with(cx, |model, _| model.sidebar_peek_open()));
    wait(cx, GRACE / 2 + SLIDE);
    assert!(!peeking(&view, cx));
}

#[muxy_ui::test]
fn an_edge_move_after_keyboard_dismissal_starts_a_fresh_dwell(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    cx.dispatch_action(crate::views::workspace::ToggleCommandPalette);
    wait(cx, DWELL);
    assert!(view.read_with(cx, |model, _| model.coverage().modal()));
    hover(cx, EDGE);
    wait(cx, DWELL + SLIDE);
    assert!(!peeking(&view, cx));
    cx.simulate_keystrokes("escape");
    wait(cx, DWELL + SLIDE);
    assert!(!view.read_with(cx, |model, _| model.coverage().modal()));
    assert!(!peeking(&view, cx));
    hover(cx, EDGE + point(px(1.), px(0.)));
    wait(cx, DWELL / 2);
    assert!(!peeking(&view, cx));
    wait(cx, DWELL / 2 + SLIDE);
    assert!(peeking(&view, cx));
    hover(cx, AWAY);
    wait(cx, GRACE + SLIDE);
    assert!(!peeking(&view, cx));
}

#[muxy_ui::test]
fn edge_dwell_uses_the_current_modal_before_redraw(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    hover(cx, AWAY);
    cx.update(|window, cx| {
        view.update(cx, |model, cx| model.toggle_command_palette(window, cx));
        assert!(view.read(cx).coverage().modal());
        window.simulate_mouse_move(EDGE, cx);
    });
    wait(cx, DWELL + SLIDE);
    assert!(!peeking(&view, cx));
    cx.update(|window, cx| {
        view.update(cx, |model, cx| model.toggle_command_palette(window, cx));
        assert!(!view.read(cx).coverage().modal());
        window.simulate_mouse_move(EDGE + point(px(1.), px(0.)), cx);
    });
    wait(cx, DWELL / 2);
    assert!(!peeking(&view, cx));
    wait(cx, DWELL / 2 + SLIDE);
    assert!(peeking(&view, cx));
}

#[muxy_ui::test]
fn moving_along_the_edge_after_explicit_dismissal_restarts_dwell(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    hover(cx, EDGE);
    wait(cx, DWELL + SLIDE);
    assert!(peeking(&view, cx));
    cx.dispatch_action(ToggleSidebar);
    wait(cx, SLIDE * 2);
    assert!(!peeking(&view, cx));
    hover(cx, point(EDGE.x, px(200.)));
    wait(cx, DWELL / 2);
    assert!(!peeking(&view, cx));
    wait(cx, DWELL / 2 + SLIDE);
    assert!(peeking(&view, cx));
}

#[muxy_ui::test]
fn leaving_after_hiding_the_status_bar_during_grace_closes_the_island(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    hover(cx, EDGE);
    wait(cx, DWELL + SLIDE);
    assert!(peeking(&view, cx));
    let status = cx.update(|window, cx| {
        let model = view.read(cx);
        assert!(model.appearance.status_bar_visible);
        let width = px(model.sidebar_natural_width()) + model.metrics.spacing4() * 2.;
        point(
            window.pixel_snap(width) - px(1.),
            window.viewport_size().height - model.metrics.status_bar_height() / 2.,
        )
    });
    hover(cx, status);
    wait(cx, GRACE / 2);
    cx.dispatch_action(ToggleStatusBar);
    wait(cx, GRACE + SLIDE);
    assert!(view.read_with(cx, |model, _| {
        !model.appearance.status_bar_visible && model.sidebar_peek_open()
    }));
    hover(cx, point(AWAY.x, status.y));
    wait(cx, GRACE / 2);
    assert!(view.read_with(cx, |model, _| model.sidebar_peek_open()));
    wait(cx, GRACE / 2 + SLIDE);
    assert!(!peeking(&view, cx));
}

#[muxy_ui::test]
fn leaving_at_the_snapped_reach_boundary_dismisses_the_island(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    cx.simulate_scale_factor_change(1.);
    view.update(cx, |model, cx| {
        model.appearance.interface_size = muxy_app_core::settings::InterfaceSize::Large;
        model.refresh_theme(cx);
    });
    wait(cx, DWELL);
    hover(cx, EDGE);
    wait(cx, DWELL + SLIDE);
    assert!(view.read_with(cx, |model, _| model.sidebar_peek_open()));
    let width = view.read_with(cx, |model, _| {
        px(model.sidebar_natural_width()) + model.metrics.spacing4() * 2.
    });
    let boundary = cx.update(|window, _| window.pixel_snap(width));
    hover(cx, point(boundary - px(1.), EDGE.y));
    wait(cx, GRACE + SLIDE);
    assert!(peeking(&view, cx));
    hover(cx, point(boundary, EDGE.y));
    wait(cx, GRACE + SLIDE);
    assert!(!peeking(&view, cx));
}

#[muxy_ui::test]
fn clicking_the_content_hides_an_island_opened_with_toggle_sidebar(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    hover(cx, AWAY);
    cx.dispatch_action(ToggleSidebar);
    wait(cx, SLIDE);
    assert!(peeking(&view, cx));

    cx.simulate_click(AWAY, Modifiers::none());
    wait(cx, SLIDE * 2);
    assert!(!peeking(&view, cx));
}

#[muxy_ui::test]
fn toggle_sidebar_on_a_hidden_collapsed_sidebar_expands_it_into_the_island(
    cx: &mut TestAppContext,
) {
    let (view, cx) = open(
        Sidebar {
            expanded: false,
            collapsed: SidebarCollapsedStyle::Hidden,
            auto_hide: true,
        },
        cx,
    );
    hover(cx, AWAY);
    cx.dispatch_action(ToggleSidebar);
    wait(cx, SLIDE);
    assert!(view.read_with(cx, |model, _| model.appearance.sidebar_expanded));
    assert!(peeking(&view, cx));
    assert!(view.read_with(cx, |model, _| model.sidebar_wide()));
}

pub(super) fn with_extension_sidebar() -> (Boot, tempfile::TempDir) {
    let root = tempfile::tempdir().expect("directory");
    let directory = root.path().join("extensions/workspace-nav");
    std::fs::create_dir_all(&directory).expect("extension");
    std::fs::write(directory.join("index.html"), "<!doctype html>").expect("page");
    std::fs::write(
        directory.join("package.json"),
        serde_json::json!({
            "name": "workspace-nav",
            "version": "0.1.0",
            "muxy": { "sidebar": { "id": "main", "entry": "index.html" } }
        })
        .to_string(),
    )
    .expect("manifest");
    muxy_app_core::extensions::Registry::load(root.path())
        .set_enabled("workspace-nav", true)
        .expect("enabled");
    let (mut boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    boot.state_path = root.path().join("state.json");
    boot.settings.appearance.extension_sidebar = "workspace-nav".into();
    (boot, root)
}

#[muxy_ui::test]
fn an_extension_sidebar_is_shown_only_while_the_island_is(cx: &mut TestAppContext) {
    let (boot, _root) = with_extension_sidebar();
    let (view, cx) = open_boot(boot, FLOATING, cx);
    let shown = |cx: &VisualTestContext| {
        view.read_with(cx, |model, _| {
            model.extension_sidebar_active() && model.extension_sidebar_shown()
        })
    };
    assert!(view.read_with(cx, |model, _| model.extension_sidebar_active()));
    assert!(!shown(cx));

    reveal(cx);
    assert!(shown(cx), "the island presents the extension's webview");

    hover(cx, AWAY);
    wait(cx, GRACE + SLIDE * 2);
    assert!(!shown(cx));
}

#[muxy_ui::test]
fn the_island_stays_clear_of_a_visible_status_bar(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    assert!(view.read_with(cx, |model, _| model.appearance.status_bar_visible));
    let status = cx.debug_bounds("project-status-bar").expect("status bar");

    hover(cx, point(EDGE.x, status.center().y));
    wait(cx, DWELL + SLIDE);
    assert!(
        !peeking(&view, cx),
        "the status bar's edge does not open it"
    );

    let card = reveal(cx);
    assert!(
        card.bottom() < status.top(),
        "the island ends above the status bar"
    );
}

#[muxy_ui::test]
fn the_window_losing_hover_hides_the_island(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    reveal(cx);
    view.update(cx, |model, cx| {
        model.note_window_hover(true, cx);
        model.note_window_hover(false, cx);
    });
    wait(cx, GRACE + SLIDE);
    assert!(!peeking(&view, cx));
}

#[muxy_ui::test]
fn hiding_with_toggle_sidebar_is_not_undone_by_a_small_move(cx: &mut TestAppContext) {
    let (view, cx) = open(FLOATING, cx);
    reveal(cx);
    hover(cx, INSIDE);
    cx.dispatch_action(ToggleSidebar);
    wait(cx, SLIDE / 4);
    hover(cx, point(INSIDE.x + px(40.0), INSIDE.y));
    wait(cx, SLIDE * 2);
    assert!(!peeking(&view, cx));
}

#[muxy_ui::test]
fn shell_drag_dwell_reveals_project_drop_targets_during_a_pane_grab(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let project = project_id(&state);
    let left = state.open_terminal_tab(project).expect("left");
    let right = state.open_terminal_tab(project).expect("right");
    let pane = state.window().active_pane.expect("right pane");
    state
        .split_tab(right, left, Direction::Right)
        .expect("groups");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = open_boot(boot, FLOATING, cx);
    let from = view.read_with(cx, |model, _| {
        model
            .layout_drag
            .geometry
            .get(right)
            .expect("right group")
            .0
            .center()
    });
    cx.simulate_mouse_down(
        from,
        MouseButton::Left,
        Modifiers {
            platform: true,
            ..Default::default()
        },
    );
    cx.run_until_parked();
    cx.simulate_mouse_move(EDGE, MouseButton::Left, Modifiers::none());
    wait(cx, DWELL + SLIDE);
    view.read_with(cx, |model, _| {
        assert_eq!(
            model.move_drag.lifted(),
            Some(crate::views::move_drag::Moving::Pane(pane))
        );
        assert!(model.sidebar_peek_open());
    });
    cx.simulate_keystrokes("escape");
}
