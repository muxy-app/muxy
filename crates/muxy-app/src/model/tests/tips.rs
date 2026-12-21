use std::time::Duration;

use muxy_ui::runtime::{TestAppContext, VisualTestContext};

use super::*;
use crate::model::banners::TOAST_TRANSITION;
use crate::model::tips::{FIRST_TIP_DELAY, TIP_INTERVAL};

fn open(cx: &mut TestAppContext) -> (Entity<AppModel>, &mut VisualTestContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (view, cx)
}

fn advance(cx: &mut VisualTestContext, by: Duration) {
    cx.executor().advance_clock(by);
    cx.run_until_parked();
}

fn tip_on_screen(view: &Entity<AppModel>, cx: &VisualTestContext) -> bool {
    view.read_with(cx, |model, _| model.tips.toast.is_some())
}

#[muxy_ui::test]
fn got_it_hides_the_tip_and_another_comes_later(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    assert!(!tip_on_screen(&view, cx));
    advance(cx, FIRST_TIP_DELAY);
    let first = view.read_with(cx, |model, _| model.tips.current());
    click(cx, "tip-got-it");
    advance(cx, TOAST_TRANSITION);
    assert!(!tip_on_screen(&view, cx));
    assert!(view.read_with(cx, |model, _| model.appearance.tips_visible));
    advance(cx, TIP_INTERVAL);
    assert!(tip_on_screen(&view, cx));
    assert_ne!(view.read_with(cx, |model, _| model.tips.current()), first);
}

#[muxy_ui::test]
fn dont_show_tips_stops_them_and_says_where_to_turn_them_back_on(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    advance(cx, FIRST_TIP_DELAY);
    click(cx, "tip-turn-off");
    view.read_with(cx, |model, _| {
        assert!(!model.appearance.tips_visible);
        assert_eq!(model.notice.as_deref(), Some("Tips turned off"));
    });
    advance(cx, TOAST_TRANSITION);
    assert!(!tip_on_screen(&view, cx));
    advance(cx, TIP_INTERVAL);
    assert!(!tip_on_screen(&view, cx));
}

#[muxy_ui::test]
fn clicking_a_notice_keeps_a_newer_one_that_has_not_been_drawn(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |model, cx| model.show_notice("Copied".into(), cx));
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        model.show_notice("Saved".into(), cx);
        model.dismiss_notice(cx);
    });
    advance(cx, TOAST_TRANSITION);
    view.read_with(cx, |model, _| {
        assert_eq!(model.notice.as_deref(), Some("Saved"));
        assert_eq!(
            model
                .notice_toast
                .as_ref()
                .map(|toast| toast.message.as_str()),
            Some("Saved")
        );
    });
}
