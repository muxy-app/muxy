#![cfg(not(windows))]

use super::*;

#[muxy_ui::test]
fn popovers_mark_the_area_they_cover(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    view.update_in(cx, |model, window, cx| {
        model.toggle_remote_popover(window, cx);
    });
    cx.run_until_parked();
    let popover = cx
        .debug_bounds("remote-servers-popover")
        .expect("remote servers popover");
    let covers = view.update(cx, |model, _| model.webviews.occlusions.borrow().clone());
    assert!(
        covers
            .iter()
            .any(|(owner, cover)| owner.is_none() && cover.bounds == popover),
        "{covers:?} should cover {popover:?}"
    );
}

#[muxy_ui::test]
fn closing_a_submenu_restores_native_page_input_only_under_that_level(cx: &mut TestAppContext) {
    use crate::views::menu::{Command, Item};
    use muxy_ui::runtime::point;

    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let covers = view.update_in(cx, |model, window, cx| {
        let project = project_id(&model.state);
        let action = Item::action("Copy", Command::CopyPath(project));
        let menu = Item::submenu("Actions", vec![action]);
        let viewport = window.viewport_size();
        model.open_menu(
            vec![menu],
            point(viewport.width, viewport.height / 2.0),
            window,
            cx,
        );
        model.webviews.occlusions.clone()
    });
    let covered = |at| {
        covers
            .borrow()
            .iter()
            .any(|(owner, cover)| owner.is_none() && cover.bounds.contains(&at))
    };
    cx.run_until_parked();
    cx.simulate_keystrokes("down right");
    let parent = cx.debug_bounds("menu-item-0").expect("parent").center();
    let child = cx
        .debug_bounds("menu-item-1-0")
        .expect("submenu action")
        .center();
    assert!(covered(parent) && covered(child));

    cx.simulate_keystrokes("escape");
    assert!(covered(parent));
    assert!(!covered(child));

    cx.simulate_keystrokes("escape");
    assert!(!covered(parent));
}
