use super::*;
use gpui::{
    Context, Entity, FocusHandle, InteractiveElement, IntoElement, Render, TestAppContext, div, rgb,
};

fn style() -> Style {
    Style::new(
        Rc::new(Theme::from_scheme(&ColorScheme::default())),
        Metrics::new(1.0),
    )
}

struct Host {
    focus: FocusHandle,
}

impl Host {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
        }
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().track_focus(&self.focus)
    }
}

fn active(window: &Window, cx: &App) -> Entity<view::Dialog> {
    cx.global::<Dialogs>().active[&window.window_handle().window_id()]
        .upgrade()
        .expect("live prompt")
}

#[gpui::test]
fn cancelling_a_confirmation_cannot_confirm_or_dismiss_its_successor(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, cx| Host::new(cx));
    let answers = Rc::new(RefCell::new(Vec::new()));
    let first = cx.update(|window, cx| {
        let answers = answers.clone();
        confirm(
            window,
            cx,
            "Delete",
            "Delete data?",
            "Delete",
            None,
            ConfirmRole::Normal,
            &style(),
            move |answer| answers.borrow_mut().push(answer),
        )
        .expect("first prompt")
    });
    drop(first);
    cx.update(|window, cx| {
        active(window, cx).update(cx, |view, cx| view.finish(Some(ACCEPT), cx));
    });
    cx.run_until_parked();
    assert_eq!(*answers.borrow(), [ConfirmationResponse::Cancelled]);
    let second = cx.update(|window, cx| {
        let answers = answers.clone();
        confirm(
            window,
            cx,
            "Delete",
            "Delete other data?",
            "Delete",
            None,
            ConfirmRole::Normal,
            &style(),
            move |answer| answers.borrow_mut().push(answer),
        )
        .expect("second prompt")
    });
    cx.update(|window, cx| {
        active(window, cx).update(cx, |view, cx| view.finish(Some(ACCEPT), cx));
    });
    let third = cx.update(|window, cx| {
        confirm(
            window,
            cx,
            "Leave",
            "Leave session?",
            "Leave",
            None,
            ConfirmRole::Normal,
            &style(),
            |_| {},
        )
        .expect("third prompt")
    });
    drop(second);
    cx.run_until_parked();
    cx.update(|window, cx| assert!(active(window, cx).read(cx).pending()));
    assert_eq!(
        *answers.borrow(),
        [
            ConfirmationResponse::Cancelled,
            ConfirmationResponse::Confirmed {
                dont_ask_again: false
            }
        ]
    );
    drop(third);
}

#[gpui::test]
fn cancellation_releases_the_prompt_before_delivering_its_answer(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, cx| Host::new(cx));
    let successor = Rc::new(RefCell::new(None));
    let first = cx.update(|window, cx| {
        let window_handle = window.window_handle();
        let mut async_cx = cx.to_async();
        let successor = successor.clone();
        consent(
            window,
            cx,
            "Permission",
            "Execute a command?",
            "Block extension",
            &style(),
            move |answer| {
                assert_eq!(answer, ConsentResponse::Cancel);
                let next = window_handle
                    .update(&mut async_cx, |_, window, cx| {
                        consent(
                            window,
                            cx,
                            "Permission",
                            "Read files?",
                            "Block extension",
                            &style(),
                            |_| {},
                        )
                        .expect("next pending request")
                    })
                    .expect("live window");
                *successor.borrow_mut() = Some(next);
            },
        )
        .expect("first prompt")
    });
    drop(first);
    cx.run_until_parked();
    assert!(successor.borrow().is_some());
    cx.update(|window, cx| assert!(active(window, cx).read(cx).pending()));
    drop(successor.borrow_mut().take());
    cx.run_until_parked();
}

#[gpui::test]
fn consent_dismissal_never_grants_permission_and_rejects_overlapping_prompts(
    cx: &mut TestAppContext,
) {
    let (_, cx) = cx.add_window_view(|_, cx| Host::new(cx));
    let answers = Rc::new(RefCell::new(Vec::new()));
    let prompt = cx.update(|window, cx| {
        let answers = answers.clone();
        consent(
            window,
            cx,
            "Permission",
            "Execute a command?",
            "Block extension",
            &style(),
            move |answer| answers.borrow_mut().push(answer),
        )
        .expect("consent prompt")
    });
    cx.update(|window, cx| {
        assert!(
            confirm(
                window,
                cx,
                "Other",
                "Other request",
                "Allow",
                None,
                ConfirmRole::Normal,
                &style(),
                |_| {}
            )
            .is_err()
        );
        active(window, cx).update(cx, view::Dialog::dismiss);
    });
    drop(prompt);
    cx.run_until_parked();
    assert_eq!(*answers.borrow(), [ConsentResponse::Cancel]);
}

#[gpui::test]
fn the_trust_button_asks_for_trust_unless_blocking_is_ticked(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, cx| Host::new(cx));
    let answers = Rc::new(RefCell::new(Vec::new()));
    for block in [false, true] {
        let prompt = cx.update(|window, cx| {
            let answers = answers.clone();
            consent(
                window,
                cx,
                "Permission",
                "Execute a command?",
                "Block extension",
                &style(),
                move |answer| answers.borrow_mut().push(answer),
            )
            .expect("consent prompt")
        });
        cx.update(|window, cx| {
            active(window, cx).update(cx, |dialog, cx| {
                if block {
                    dialog.tick(0);
                }
                assert_eq!(dialog.danger(), Some(4));
                dialog.finish(Some(4), cx);
            });
        });
        drop(prompt);
        cx.run_until_parked();
    }
    assert_eq!(
        *answers.borrow(),
        [ConsentResponse::Trust, ConsentResponse::Block]
    );
}

#[gpui::test]
fn a_confirmation_keeps_the_keyboard_when_the_window_refocuses_its_content(
    cx: &mut TestAppContext,
) {
    let (host, cx) = cx.add_window_view(|_, cx| Host::new(cx));
    let answers = Rc::new(RefCell::new(Vec::new()));
    let prompt = cx.update(|window, cx| {
        let answers = answers.clone();
        confirm(
            window,
            cx,
            "Close Pane?",
            "A process is still running.",
            "Close",
            None,
            ConfirmRole::Normal,
            &style(),
            move |answer| answers.borrow_mut().push(answer),
        )
        .expect("prompt")
    });
    cx.update(|window, cx| {
        let content = host.read(cx).focus.clone();
        window.focus(&content, cx);
    });
    cx.simulate_keystrokes("escape");
    assert_eq!(*answers.borrow(), [ConfirmationResponse::Cancelled]);
    drop(prompt);
}

#[gpui::test]
fn a_focused_cancel_button_overrides_the_default_without_leaving_the_dialog(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| crate::shortcuts::register(crate::shortcuts::defaults(), cx));
    let (_, cx) = cx.add_window_view(|_, cx| Host::new(cx));
    let answers = Rc::new(RefCell::new(Vec::new()));
    let prompt = cx.update(|window, cx| {
        let answers = answers.clone();
        confirm(
            window,
            cx,
            "Close Pane?",
            "A process is still running.",
            "Close",
            None,
            ConfirmRole::Normal,
            &style(),
            move |answer| answers.borrow_mut().push(answer),
        )
        .expect("prompt")
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("tab tab tab enter enter");
    cx.run_until_parked();
    assert_eq!(*answers.borrow(), [ConfirmationResponse::Cancelled]);
    drop(prompt);
}

#[gpui::test]
fn a_confirmation_takes_the_callers_theme_and_metrics(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, cx| Host::new(cx));
    let light = Rc::new(Theme::from_scheme(&ColorScheme {
        background: Some(rgb(0xff_ff_ff)),
        foreground: Some(rgb(0x1c_1c_1c)),
        ..ColorScheme::default()
    }));
    let metrics = Metrics::new(1.5);
    let look = Style::new(light, metrics);
    let prompt = cx.update(|window, cx| {
        confirm_with_checkbox(
            window,
            cx,
            "Software Update",
            "Install?",
            ["Update", "Not Now"],
            "Also restart the server",
            &look,
            |_| {},
        )
        .expect("prompt")
    });
    cx.update(|window, cx| {
        let (background, unit) = active(window, cx).read(cx).look();
        assert_eq!(background, look.theme.bg);
        assert_eq!(unit, metrics.scaled(1.0));
    });
    drop(prompt);
}

#[gpui::test]
fn a_choice_takes_the_parents_theme_and_reports_the_button_chosen(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, cx| Host::new(cx));
    let light = Rc::new(Theme::from_scheme(&ColorScheme {
        background: Some(rgb(0xff_ff_ff)),
        foreground: Some(rgb(0x1c_1c_1c)),
        ..ColorScheme::default()
    }));
    let answer = Rc::new(RefCell::new(None));
    cx.update(|window, cx| {
        let parent = Parent::new(
            window.window_handle(),
            Style::new(light.clone(), Metrics::new(1.0)),
        );
        let answer = answer.clone();
        cx.spawn(async move |cx| {
            let buttons = [
                "Update When Sessions End",
                "Update and End Sessions…",
                "Not Now",
            ];
            *answer.borrow_mut() =
                Some(choose(&parent, "Software Update", "Restart?", &buttons, cx).await);
        })
        .detach();
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        let dialog = active(window, cx);
        assert_eq!(dialog.read(cx).look().0, light.bg);
        dialog.update(cx, |dialog, cx| dialog.finish(Some(1), cx));
    });
    cx.run_until_parked();
    assert_eq!(
        answer.take().map(|answer| answer.expect("shown")),
        Some(Some(1))
    );
}

#[gpui::test]
fn a_long_dialog_keeps_its_buttons_in_a_short_window(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, cx| Host::new(cx));
    let window_height = gpui::px(400.0);
    cx.simulate_resize(gpui::size(gpui::px(800.0), window_height));
    let message = "A long line of dialog text.\n".repeat(200);
    let prompt = cx.update(|window, cx| {
        confirm_with_checkbox(
            window,
            cx,
            "Software Update",
            &message,
            ["Update", "Not Now"],
            "Also restart the server",
            &style(),
            |_| {},
        )
        .expect("prompt")
    });
    cx.run_until_parked();
    let buttons = cx.debug_bounds("dialog-buttons").expect("buttons");
    assert!(
        buttons.bottom() <= window_height,
        "the buttons end at {:?}, below the window's {window_height:?}",
        buttons.bottom(),
    );
    drop(prompt);
}

#[gpui::test]
fn return_ends_a_running_program_but_cancels_a_deletion_and_an_extension_request(
    cx: &mut TestAppContext,
) {
    let (_, cx) = cx.add_window_view(|_, cx| Host::new(cx));
    let answers = Rc::new(RefCell::new(Vec::new()));
    for role in [
        ConfirmRole::Destructive,
        ConfirmRole::DestructiveDefault,
        ConfirmRole::Normal,
    ] {
        let prompt = cx.update(|window, cx| {
            let answers = answers.clone();
            confirm(
                window,
                cx,
                "Delete Branch?",
                "Unmerged commits may become unreachable.",
                "Delete Branch",
                None,
                role,
                &style(),
                move |answer| answers.borrow_mut().push(answer),
            )
            .expect("prompt")
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        drop(prompt);
    }
    assert_eq!(
        *answers.borrow(),
        [
            ConfirmationResponse::Cancelled,
            ConfirmationResponse::Confirmed {
                dont_ask_again: false
            },
            ConfirmationResponse::Confirmed {
                dont_ask_again: false
            }
        ]
    );
    let consents = Rc::new(RefCell::new(Vec::new()));
    let prompt = cx.update(|window, cx| {
        let consents = consents.clone();
        consent(
            window,
            cx,
            "Permission",
            "Execute a command?",
            "Block extension",
            &style(),
            move |answer| consents.borrow_mut().push(answer),
        )
        .expect("consent prompt")
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    drop(prompt);
    assert_eq!(*consents.borrow(), [ConsentResponse::Cancel]);
}
