use super::groups::{bounds, grouped};
use super::tab::tab_window;
use super::*;
use muxy_app_core::settings::SidebarCollapsedStyle;
use muxy_ui::runtime::Window;

use crate::views::workspace::{FilterSidebar, ShowServersPopover};

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

fn edits(view: &Entity<AppModel>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |model, _| {
        matches!(model.overlay, Some(Overlay::ServerForm(_)))
    })
}

fn menu_open(view: &Entity<AppModel>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |model, _| {
        matches!(model.overlay, Some(Overlay::Menu(_)))
    })
}

#[muxy_ui::test]
fn a_server_heading_opens_its_menu_from_the_sidebar_list(cx: &mut TestAppContext) {
    let remote = ServerId::new();
    let (view, cx, _, _) = tab_window(vec![grouped(remote, "box", None)], cx);
    view.update(cx, |model, cx| {
        connect_remote(model, remote, vec![], &[(ProjectId::new(), "api")], cx);
    });
    cx.run_until_parked();
    cx.dispatch_action(FilterSidebar);
    cx.run_until_parked();

    press(cx, "up up menu");
    assert!(menu_open(&view, cx));
    press(cx, "escape enter");
    assert!(menu_open(&view, cx), "the list keeps its row");
    press(cx, "e d i t enter");
    assert!(edits(&view, cx));
}

#[muxy_ui::test]
fn a_server_mark_in_the_collapsed_sidebar_opens_its_menu_beside_itself(cx: &mut TestAppContext) {
    let remote = ServerId::new();
    let (view, cx, _, _) = tab_window(vec![grouped(remote, "box", None)], cx);
    view.update(cx, |model, cx| {
        connect_remote(model, remote, vec![], &[(ProjectId::new(), "api")], cx);
        model.appearance.sidebar_collapsed_style = SidebarCollapsedStyle::Icons;
        model.appearance.sidebar_expanded = false;
        cx.notify();
    });
    cx.run_until_parked();
    let focused = (0..60).any(|_| {
        cx.update(Window::focus_next);
        cx.run_until_parked();
        muxy_ui::testing::accessibility_tree(cx)
            .iter()
            .any(|node| node["label"] == "box" && node["focused"] == true)
    });
    assert!(focused);

    press(cx, "enter");
    view.read_with(cx, |model, _| {
        let Some(Overlay::Menu(menu)) = &model.overlay else {
            panic!("no menu");
        };
        assert!(menu.popup.position.y > model.metrics.title_bar_height());
    });
}

#[muxy_ui::test]
fn the_servers_popover_opens_and_runs_a_server_menu_without_a_mouse(cx: &mut TestAppContext) {
    let remote = ServerId::new();
    let (view, cx, _, _) = tab_window(vec![grouped(remote, "box", Some("lab"))], cx);
    cx.dispatch_action(FilterSidebar);
    cx.run_until_parked();
    cx.dispatch_action(ShowServersPopover);
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert!(!model.sidebar_filter.is_open(), "its button is shown");
    });

    press(cx, "down shift-f10");
    assert!(menu_open(&view, cx));
    press(cx, "escape menu");
    assert!(menu_open(&view, cx), "the popover keeps its row");
    press(cx, "e d i t enter");
    assert!(edits(&view, cx));
}

#[muxy_ui::test]
fn a_popover_row_chosen_with_the_mouse_is_kept_behind_its_menu(cx: &mut TestAppContext) {
    let remote = ServerId::new();
    let (view, cx, _, _) = tab_window(vec![grouped(remote, "box", None)], cx);
    click(cx, "remote-servers-section");
    let row = bounds(cx, format!("remote-server-{remote}"));
    cx.simulate_mouse_move(row, None, Modifiers::none());
    press(cx, "menu escape");
    assert!(!menu_open(&view, cx));
    press(cx, "menu");
    assert!(menu_open(&view, cx));
}
