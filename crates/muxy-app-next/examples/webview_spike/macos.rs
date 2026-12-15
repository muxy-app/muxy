use std::ptr::{self, NonNull};
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSApplication, NSCursor, NSEvent, NSEventMask, NSEventModifierFlags, NSView};
use objc2_foundation::{NSRect, NSString};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rune::{
    Align, AppSpec, Color, Cursor, Cx, El, MenuItem, NativeView, Side, TextStyle, col, el, row,
    text,
};

const SIZE: (f32, f32) = (720.0, 480.0);

#[derive(Default)]
enum Overlay {
    #[default]
    None,
    Popover,
    Modal,
}

#[derive(Default)]
struct State {
    slot: NativeView,
    overlay: Overlay,
    tabs: u32,
    cursor: &'static str,
}

fn attach(slot: &NativeView) -> Result<Retained<WKWebView>, String> {
    let main = MainThreadMarker::new().ok_or("WebKit requires the main thread")?;
    let handle = slot.window_handle().map_err(|error| error.to_string())?;
    let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
        return Err("Missing AppKit host".into());
    };
    unsafe {
        let host = raw.ns_view.cast::<NSView>().as_ref();
        let config = WKWebViewConfiguration::new(main);
        let page =
            WKWebView::initWithFrame_configuration(WKWebView::alloc(main), NSRect::ZERO, &config);
        host.addSubview(&page);
        page.loadHTMLString_baseURL(&NSString::from_str(super::PAGE), None);
        Ok(page)
    }
}

fn new_tab(state: &mut State, _: &mut rune::Tx) {
    state.tabs += 1;
}

fn route(page: &WKWebView, handle: &rune::AppHandle<State>, event: &NSEvent) -> bool {
    let mask = NSEventModifierFlags::Command
        | NSEventModifierFlags::Shift
        | NSEventModifierFlags::Control
        | NSEventModifierFlags::Option;
    if event.modifierFlags() & mask != NSEventModifierFlags::Command
        || page.isHiddenOrHasHiddenAncestor()
    {
        return false;
    }
    let Some(window) = page.window() else {
        return false;
    };
    if !window.isKeyWindow()
        || event.window(page.mtm()).as_ref() != Some(&window)
        || !window.firstResponder().is_some_and(|r| {
            r.downcast_ref::<NSView>()
                .is_some_and(|v| v.isDescendantOf(page))
        })
    {
        return false;
    }
    let action = match event
        .charactersIgnoringModifiers()
        .as_deref()
        .map(ToString::to_string)
        .as_deref()
    {
        Some("t") => {
            handle.update(new_tab);
            return true;
        }
        Some("a") => sel!(selectAll:),
        Some("c") => sel!(copy:),
        Some("v") => sel!(paste:),
        _ => return false,
    };
    unsafe {
        NSApplication::sharedApplication(page.mtm()).sendAction_to_from(action, Some(page), None)
    }
}

fn cursor() -> &'static str {
    let current = NSCursor::currentCursor();
    if current == NSCursor::IBeamCursor() {
        "I-beam"
    } else if current == NSCursor::pointingHandCursor() {
        "Hand"
    } else if current == NSCursor::arrowCursor() {
        "Arrow"
    } else {
        "Other"
    }
}

fn button(label: &'static str, action: fn(&mut State)) -> El {
    row()
        .key(label)
        .role("button")
        .label(label)
        .h(36.0)
        .px(16.0)
        .center()
        .radius(7.0)
        .fill(Color::srgb(0x28_56_a6))
        .hover(Color::WHITE.alpha(0.13))
        .cursor(Cursor::Pointer)
        .child(text(label).color(Color::WHITE))
        .on_press(action)
}

fn close(state: &mut State) {
    state.overlay = Overlay::None;
}

fn panel(title: &'static str, action: &'static str) -> El {
    col()
        .key(title)
        .w(240.0)
        .padding(20.0)
        .gap(16.0)
        .radius(12.0)
        .fill(Color::srgb(0x19_26_3c))
        .child(
            text(title)
                .font(TextStyle::new(18.0, 600.0))
                .color(Color::WHITE),
        )
        .child(button(action, close))
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let ink = Color::srgb(0x19_26_3c);
    let cursor = if state.cursor.is_empty() {
        "Offline"
    } else {
        state.cursor
    };
    let root = col()
        .instant_changes()
        .w_full()
        .h_full()
        .fill(Color::WHITE)
        .child(
            row()
                .w_full()
                .h(68.0)
                .px(92.0)
                .gap(18.0)
                .center_y()
                .child(button("Popover", |s| s.overlay = Overlay::Popover))
                .child(button("Modal", |s| s.overlay = Overlay::Modal))
                .child(text(format!("Cmd-T    {}", state.tabs)).color(ink))
                .child(text(format!("AppKit cursor    {cursor}")).color(ink)),
        )
        .child(
            el().key("page")
                .w_full()
                .grow(1.0)
                .fill(Color::srgb(0xe7_f2_ef))
                .native_view(&state.slot),
        );
    match state.overlay {
        Overlay::None => root,
        Overlay::Popover => root.child(panel("Rune popover", "Dismiss").anchored(
            "Popover",
            Side::Bottom,
            Align::Start,
            32.0,
        )),
        Overlay::Modal => root.child(
            col()
                .key("shade")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .center()
                .fill(Color::BLACK.alpha(0.35))
                .child(panel("Rune modal", "Return to page").modal(true, close)),
        ),
    }
}

fn spec() -> AppSpec<State> {
    AppSpec::new("Muxy web view", SIZE, State::default, view)
}

pub(super) fn run() -> Result<(), String> {
    let mut spec = spec();
    match std::env::args().nth(1).as_deref() {
        #[cfg(feature = "tooling")]
        Some("--snap") => return rune::App::new(spec).try_run(),
        Some("window") => {}
        _ => return Err("Use window in a guest or --snap with tooling".into()),
    }
    spec.poll = Some(|state, _, tx| {
        tx.wake_after(Duration::from_millis(100));
        let next = cursor();
        std::mem::replace(&mut state.cursor, next) != next
    });
    let mut state = State::default();
    let page = attach(&state.slot)?;
    state.cursor = cursor();
    let shortcut = "cmd+t".parse().map_err(|_| "Invalid shortcut")?;
    let app = spec.with_state(state).standard_menus().menu_item(
        MenuItem::new("New tab", new_tab)
            .menu("File")
            .key_equivalent(shortcut),
    );
    if std::env::args().nth(2).as_deref() != Some("route") {
        return app.try_run();
    }
    let handle = app.handle();
    let monitor = RcBlock::new(move |event: NonNull<NSEvent>| {
        if route(&page, &handle, unsafe { event.as_ref() }) {
            ptr::null_mut()
        } else {
            event.as_ptr()
        }
    });
    let token = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &monitor)
    }
    .ok_or("Could not monitor local keys")?;
    let result = app.try_run();
    unsafe { NSEvent::removeMonitor(&token) };
    result
}

#[test]
fn overlay_cuts_out_the_host_and_modal_restores_the_same_slot() {
    let mut rt = rune::App::new(spec()).headless_runtime(SIZE, rune::Env::default());
    rt.frame(0.0);
    let slot = rt.state.slot.id();
    let draw = |rt: &rune::Runtime<State>| {
        rt.native_views()
            .iter()
            .find(|draw| draw.view_id == slot)
            .map(|draw| draw.occluders.len())
    };
    assert_eq!(draw(&rt), Some(0));
    for label in ["Popover", "Dismiss", "Modal", "Return to page"] {
        rt.click_by_role("button", label);
        rt.frame(0.0);
        match label {
            "Popover" => assert!(draw(&rt).is_some_and(|count| count > 0)),
            "Modal" => assert_eq!(draw(&rt), None),
            _ => assert_eq!(draw(&rt), Some(0)),
        }
    }
}
