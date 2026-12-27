use std::cell::RefCell;

use super::*;
use serde_json::{Value, json};

fn call(
    view: &Entity<AppModel>,
    cx: &mut VisualTestContext,
    verb: &str,
    args: &Value,
) -> Result<Value, String> {
    let args = args.as_object().cloned().unwrap_or_default();
    let reply = view.update_in(cx, |model, window, cx| {
        model.browser_call(verb, &args, window, cx)
    });
    let result = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&result);
    cx.update(|_, cx| {
        cx.spawn(async move |_| {
            *slot.borrow_mut() = Some(reply.await);
        })
        .detach();
    });
    cx.run_until_parked();
    result.borrow_mut().take().expect("reply")
}

#[muxy_ui::test]
fn a_disabled_browser_opens_nothing_and_lists_nothing(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let (_, pane) = state
        .open_browser(home, muxy_app_core::browser::BrowserPane::default(), true)
        .expect("browser");
    let (mut boot, _requests) = stub_boot(state);
    boot.settings.browser.enabled = false;
    let (view, cx) = launch(boot, cx);
    view.update(cx, AppModel::new_browser_tab);
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(model.browser_panes().len(), 1);
        assert!(model.browser_view(pane).is_none());
        assert_eq!(
            model.browser_unavailable(pane).as_deref(),
            Some("Built-in browser is disabled")
        );
    });
    assert_eq!(call(&view, cx, "browser.list", &json!({})), Ok(json!([])));
    assert_eq!(
        call(&view, cx, "browser.open", &json!({})),
        Err("the built-in browser is disabled".into())
    );
}

#[test]
fn extension_arguments_are_named_like_the_cli_names_them() {
    use crate::model::browsers::automation::extension_args;
    let typed = extension_args(
        "browser.type",
        &json!({"tabId": "t", "args": ["#q", "muxy", {"submit": true}]}),
    );
    assert_eq!(
        Value::Object(typed),
        json!({"tabId": "t", "selector": "#q", "text": "muxy", "submit": true})
    );
    let wait = extension_args(
        "browser.wait",
        &json!({"tabId": "t", "args": [{"text": "Done", "timeoutMs": 50}]}),
    );
    assert_eq!(
        Value::Object(wait),
        json!({"tabId": "t", "text": "Done", "timeoutMs": 50})
    );
    let press = extension_args(
        "browser.press",
        &json!({"tabId": "t", "args": ["Enter", null]}),
    );
    assert_eq!(Value::Object(press), json!({"tabId": "t", "key": "Enter"}));
    let page = extension_args("browser.open", &json!({"url": "a.dev", "split": true}));
    assert_eq!(Value::Object(page), json!({"url": "a.dev", "split": true}));
}

#[cfg(target_os = "macos")]
#[muxy_ui::test]
fn the_whole_address_area_edits_and_a_menu_marks_its_button_until_it_closes(
    cx: &mut TestAppContext,
) {
    use muxy_ui::runtime::{Focusable, point, px};

    cx.update(|cx| cx.set_global(muxy_ui::testing::native::NativeFixtures));
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, AppModel::new_browser_tab);
    cx.run_until_parked();
    let browser = view.read_with(cx, |model, _| model.active_browser().expect("browser"));
    let editing = |cx: &mut VisualTestContext| {
        browser.update_in(cx, |browser, window, cx| {
            browser.address_focused_in(window, cx)
        })
    };
    browser.update_in(cx, |browser, window, cx| {
        browser.focus_handle(cx).focus(window, cx);
    });
    cx.run_until_parked();
    assert!(!editing(cx));

    let area = cx.debug_bounds("browser-address").expect("address");
    cx.simulate_click(area.origin + point(px(2.0), px(2.0)), Modifiers::none());
    cx.run_until_parked();
    assert!(editing(cx));

    let open = |cx: &mut VisualTestContext| browser.read_with(cx, |browser, _| browser.open_menu());
    click(cx, "browser-external");
    cx.run_until_parked();
    assert_eq!(open(cx), Some(crate::views::browser::Menu::External));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(open(cx), None);
}

#[cfg(target_os = "macos")]
#[muxy_ui::test]
fn suggestions_open_by_key_or_press_and_escape_leaves_the_page_alone(cx: &mut TestAppContext) {
    use muxy_ui::runtime::{point, px};

    cx.update(|cx| cx.set_global(muxy_ui::testing::native::NativeFixtures));
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, AppModel::new_browser_tab);
    cx.run_until_parked();
    let browser = view.read_with(cx, |model, _| model.active_browser().expect("browser"));
    let suggest = |cx: &mut VisualTestContext| {
        browser.update_in(cx, |browser, window, cx| {
            browser.fixture_suggestions(window, cx);
        });
        cx.run_until_parked();
        browser.update_in(cx, |browser, window, cx| {
            browser.fixture_suggestions(window, cx);
        });
        cx.run_until_parked();
    };
    let state = |cx: &mut VisualTestContext| {
        browser.update_in(cx, |browser, window, cx| {
            (
                browser.address_url().to_owned(),
                browser.suggesting(),
                browser.address_focused_in(window, cx),
            )
        })
    };

    suggest(cx);
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    let settings = "https://docs.example.org/settings".to_owned();
    assert_eq!(state(cx), (settings.clone(), false, false));

    suggest(cx);
    let list = cx.debug_bounds("browser-suggestions").expect("suggestions");
    let first = list.origin + point(px(40.0), px(16.0));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(state(cx), (settings, false, true));

    suggest(cx);
    cx.simulate_click(first, Modifiers::none());
    cx.run_until_parked();
    let guide = "https://docs.example.org/guide".to_owned();
    assert_eq!(state(cx), (guide.clone(), false, false));

    suggest(cx);
    cx.simulate_mouse_move(first, None, Modifiers::none());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        state(cx).0,
        guide,
        "Return takes the suggestion the pointer lights"
    );

    suggest(cx);
    cx.simulate_mouse_move(first, None, Modifiers::none());
    cx.simulate_mouse_move(point(px(1.0), px(1.0)), None, Modifiers::none());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        !state(cx).0.starts_with("https://docs.example.org/"),
        "with no suggestion lit, Return takes what was typed"
    );
}

#[cfg(target_os = "macos")]
#[muxy_ui::test]
fn an_address_that_failed_to_load_stays_in_the_field_to_be_corrected(cx: &mut TestAppContext) {
    use crate::views::browser::BrowserView;
    use muxy_ui::browser::polybrowser::BrowserEvent;
    use muxy_ui::runtime::Focusable;

    cx.update(|cx| cx.set_global(muxy_ui::testing::native::NativeFixtures));
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, AppModel::new_browser_tab);
    cx.run_until_parked();
    let browser = view.read_with(cx, |model, _| model.active_browser().expect("browser"));
    let leave = |cx: &mut VisualTestContext| {
        browser.update_in(cx, |browser, window, cx| {
            browser.focus_handle(cx).focus(window, cx);
        });
        cx.run_until_parked();
    };
    let shown = |cx: &mut VisualTestContext| {
        browser.read_with(cx, |browser, cx| browser.address_text(cx).to_owned())
    };
    leave(cx);
    browser.update(cx, |browser, cx| {
        browser.fixture_event(
            BrowserEvent::UrlChanged {
                url: "https://docs.example.org/".into(),
            },
            cx,
        );
        browser.fixture_event(
            BrowserEvent::LoadFailed {
                url: "https://docs.exmaple.org/".into(),
                error: "A server with the specified hostname could not be found.".into(),
            },
            cx,
        );
    });
    assert_eq!(shown(cx), "https://docs.exmaple.org/");

    browser.update_in(cx, BrowserView::focus_address);
    cx.run_until_parked();
    leave(cx);
    assert_eq!(shown(cx), "https://docs.exmaple.org/");
}
