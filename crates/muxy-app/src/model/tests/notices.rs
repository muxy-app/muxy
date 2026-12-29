use std::time::Duration;

use muxy_ui::runtime::{Modifiers, TestAppContext, VisualTestContext, point, px};

use super::*;
use crate::model::banners::TOAST_TRANSITION;
use crate::model::tests::support::{connect_local, local};
use crate::views::overlays::Overlay;
use crate::views::project_editor::Field;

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

fn visible_error(view: &Entity<AppModel>, cx: &VisualTestContext) -> Option<String> {
    view.read_with(cx, |model, _| model.visible_error().map(str::to_owned))
}

fn notice(view: &Entity<AppModel>, cx: &VisualTestContext) -> Option<String> {
    view.read_with(cx, |model, _| model.notice.clone())
}

#[muxy_ui::test]
fn a_second_error_does_not_replace_the_first(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |model, cx| {
        model.fail("first".into(), cx);
        model.fail("second".into(), cx);
    });
    assert_eq!(visible_error(&view, cx).as_deref(), Some("second"));
    view.update(cx, AppModel::dismiss_problem);
    assert_eq!(visible_error(&view, cx).as_deref(), Some("first"));
    view.update(cx, AppModel::dismiss_problem);
    assert_eq!(visible_error(&view, cx), None);
}

#[muxy_ui::test]
fn many_errors_do_not_push_out_a_warning(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |model, cx| {
        model.keep_warning("fresh list".into(), None, cx);
        for number in 0..20 {
            model.fail(format!("error {number}"), cx);
        }
        assert!(model.problems().count() < 20);
        assert!(
            model
                .problems()
                .any(|problem| problem.title == "fresh list")
        );
    });
}

#[muxy_ui::test]
fn reconnecting_clears_what_the_outage_reported_and_keeps_the_rest(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        model.fail("link".into(), cx);
        let generation = model.generation(ServerId::local());
        model.receive(
            local(generation, Update::ConnectFailed("offline".into(), None)),
            cx,
        );
        model.fail("disconnected".into(), cx);
        model.connect(cx);
        connect_local(model, cx);
    });
    assert_eq!(visible_error(&view, cx).as_deref(), Some("link"));
    view.update(cx, AppModel::dismiss_problem);
    assert_eq!(visible_error(&view, cx), None);
}

#[muxy_ui::test]
fn a_theme_error_goes_once_its_files_are_fixed(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let themes = view.read_with(cx, |model, _| model.path.with_file_name("themes"));
    std::fs::create_dir_all(&themes).expect("themes");
    for name in ["First", "Second"] {
        std::fs::write(themes.join(name), "").expect("theme");
    }
    view.update(cx, AppModel::reload_themes);
    assert!(visible_error(&view, cx).is_some());
    for name in ["First", "Second"] {
        std::fs::remove_file(themes.join(name)).expect("remove");
        view.update(cx, AppModel::reload_themes);
    }
    assert_eq!(visible_error(&view, cx), None);
}

#[muxy_ui::test]
fn a_long_notice_stays_long_enough_to_read(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let long = "Wait until the other computer has finished. ".repeat(3);
    view.update(cx, |model, cx| model.show_notice(long.clone(), cx));
    cx.run_until_parked();
    advance(cx, Duration::from_secs(4));
    assert_eq!(notice(&view, cx), Some(long));
    advance(cx, Duration::from_secs(30));
    assert_eq!(notice(&view, cx), None);
}

#[muxy_ui::test]
fn a_notice_stays_while_the_pointer_is_on_it(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |model, cx| model.show_notice("Saved".into(), cx));
    cx.run_until_parked();
    advance(cx, Duration::from_secs(1));
    let toast = cx.debug_bounds("workspace-toast").expect("toast");
    cx.simulate_mouse_move(toast.center(), None, Modifiers::default());
    advance(cx, Duration::from_secs(30));
    assert_eq!(notice(&view, cx).as_deref(), Some("Saved"));
    cx.simulate_mouse_move(point(px(1.0), px(1.0)), None, Modifiers::default());
    advance(cx, Duration::from_secs(30));
    assert_eq!(notice(&view, cx), None);
}

#[muxy_ui::test]
fn a_pointer_on_a_leaving_notice_does_not_hold_the_next_one(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |model, cx| model.show_notice("Saved".into(), cx));
    cx.run_until_parked();
    let toast = cx.debug_bounds("workspace-toast").expect("toast");
    view.update(cx, AppModel::dismiss_notice);
    cx.run_until_parked();
    cx.simulate_mouse_move(toast.center(), None, Modifiers::default());
    advance(cx, TOAST_TRANSITION);
    cx.simulate_mouse_move(point(px(1.0), px(1.0)), None, Modifiers::default());
    view.update(cx, |model, cx| model.show_notice("Copied".into(), cx));
    cx.run_until_parked();
    advance(cx, Duration::from_secs(30));
    assert_eq!(notice(&view, cx), None);
}

#[muxy_ui::test]
fn a_pairing_that_fails_after_its_form_closed_is_an_error(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |model, cx| {
        model.finish_pair_form(None, Err(String::from("the code has expired").into()), cx);
    });
    assert_eq!(
        visible_error(&view, cx).as_deref(),
        Some("the code has expired")
    );
}

#[muxy_ui::test]
fn copying_an_error_takes_all_of_it(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let detail = "! [rejected] main -> main (fetch first)\n".repeat(40);
    view.update(cx, |model, cx| {
        model.fail_detail("Could not push".into(), &detail, cx);
    });
    cx.run_until_parked();
    let copy = cx
        .debug_bounds("copy-workspace-toast")
        .expect("copy button");
    cx.simulate_click(copy.center(), Modifiers::default());
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()),
        Some(format!("Could not push\n{}", detail.trim()))
    );
}

#[muxy_ui::test]
fn the_dismiss_shortcut_closes_one_message_at_a_time(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let keys = muxy_core::shortcuts::ShortcutId::DismissNotice
        .definition()
        .keys[0];
    view.update(cx, |model, cx| {
        model.show_notice("Saved".into(), cx);
        model.fail("broken".into(), cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes(keys);
    assert_eq!(visible_error(&view, cx), None);
    assert_eq!(notice(&view, cx).as_deref(), Some("Saved"));
    cx.simulate_keystrokes(keys);
    assert_eq!(notice(&view, cx), None);
}

#[cfg(not(target_os = "macos"))]
#[muxy_ui::test]
fn the_dismiss_shortcut_reaches_the_shell_when_nothing_is_shown(cx: &mut TestAppContext) {
    let (boot, requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        connect_local(model, cx);
        model.new_tab(cx);
        let pane = model.active_pane().expect("pane");
        let attached = Update::Attached {
            pane,
            session: SessionId::new(42).expect("ID"),
            attachment: attachment(),
            created: true,
        };
        model.receive(local(1, attached), cx);
        assert!(!model.has_toast());
    });
    cx.run_until_parked();
    requests.try_iter().for_each(drop);
    cx.simulate_keystrokes("ctrl-shift-backspace");
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::Input(..)))
    );
}

#[muxy_ui::test]
fn a_refused_rename_is_reported_only_in_its_form(cx: &mut TestAppContext) {
    let mut state = AppState::bootstrap().expect("state");
    let project = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.update(|window, _| window.activate_window());
    view.update_in(cx, |model, window, cx| {
        let at = point(px(0.0), px(0.0));
        model.open_project_editor(project, Field::Name, at, window, cx);
    });
    cx.run_until_parked();
    for _ in 0..2 {
        cx.simulate_keystrokes("backspace enter");
        cx.run_until_parked();
        view.read_with(cx, |model, _| {
            let Some(Overlay::ProjectEditor(editor)) = &model.overlay else {
                panic!("the form closed");
            };
            assert!(editor.error.is_some());
            assert_eq!(model.problems().count(), 0);
        });
    }
}

#[muxy_ui::test]
fn a_form_reports_a_repeated_failure_and_leaves_the_earlier_one_standing(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |model, cx| {
        model.fail("disk full".into(), cx);
        let earlier = model.earlier_errors();
        model.fail("disk full".into(), cx);
        assert_eq!(
            model.take_error_raised_since(&earlier).as_deref(),
            Some("disk full")
        );
        assert!(model.problems().any(|problem| problem.title == "disk full"));
    });
}
