use std::io::Write;

use objc2::MainThreadOnly;
use objc2_app_kit::{
    NSApplication, NSView, NSWindow, NSWindowButton, NSWindowStyleMask, NSWorkspace,
};
use rune::raw_window_handle::RawWindowHandle;
use rune::{
    App, AppSpec, Color, Cx, DisplayTarget, El, Key, OverlayHandle, OverlayInput, OverlayOptions,
    OverlayPlacement, OverlaySpec, Phase, TextStyle, Titlebar, WindowHandle, col, row, text,
};

pub(super) const BAR: Titlebar = Titlebar::new(32.0).traffic_lights(9.0, 9.0);

fn native(handle: &WindowHandle, inspect: impl FnOnce(&NSWindow)) {
    let result = handle.with_raw_handle(|raw| {
        let RawWindowHandle::AppKit(raw) = raw.as_raw() else {
            return None;
        };
        let view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
        inspect(&*view.window()?);
        Some(())
    });
    if !matches!(result, Ok(Some(()))) {
        let _ = writeln!(std::io::stderr(), "Missing NSWindow {result:?}");
    }
}

pub(super) fn probe(handle: &WindowHandle, stage: &str) {
    native(handle, |window| {
        let front = NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .and_then(|app| app.bundleIdentifier())
            .map(|name| name.to_string());
        let frame = window.frame();
        let lights = [
            NSWindowButton::CloseButton,
            NSWindowButton::MiniaturizeButton,
            NSWindowButton::ZoomButton,
        ]
        .map(|kind| {
            window.standardWindowButton(kind).map(|button| {
                let rect = button.convertRect_toView(button.bounds(), None);
                (
                    rect.origin.x,
                    frame.size.height - rect.origin.y - rect.size.height,
                )
            })
        });
        let mask = window.styleMask();
        let _ = writeln!(
            std::io::stdout(),
            "{stage} front={front:?} active={} visible={} panel={} key={} main={} canMain={} transparent={} edited={} full={} lights={lights:?} frame={frame:?}",
            NSApplication::sharedApplication(window.mtm()).isActive(),
            window.isVisible(),
            mask.contains(NSWindowStyleMask::NonactivatingPanel),
            window.isKeyWindow(),
            window.isMainWindow(),
            window.canBecomeMainWindow(),
            window.titlebarAppearsTransparent(),
            window.isDocumentEdited(),
            mask.contains(NSWindowStyleMask::FullScreen)
        );
    });
}

#[derive(Default)]
pub(super) struct State {
    window: Option<WindowHandle>,
    ghost: Option<OverlayHandle<()>>,
}

pub(super) fn title(label: &str) -> El {
    row()
        .w_full()
        .h(BAR.height())
        .px(84.0)
        .center_y()
        .window_drag()
        .fill(Color::srgb(0x24_36_51))
        .child(
            text(label.to_owned())
                .font(TextStyle::new(13.0, 600.0))
                .color(Color::WHITE),
        )
}

fn view(_: &State, cx: &mut Cx<State>) -> El {
    let (width, height) = cx.window_size();
    col()
        .w_full()
        .h_full()
        .instant_changes()
        .fill(Color::srgb(0x10_17_24))
        .child(title("Muxy    /    Workspace"))
        .child(
            col()
                .grow(1.0)
                .w_full()
                .center()
                .gap(20.0)
                .child(text(format!("{width:.0} × {height:.0} pt")).color(Color::WHITE))
                .child(
                    row()
                        .key("pane")
                        .size(180.0, 46.0)
                        .center()
                        .radius(8.0)
                        .fill(Color::srgb(0x28_56_a6))
                        .child(text("Drag terminal").color(Color::WHITE))
                        .on_drag(|state: &mut State, drag, _| {
                            if let Some(ghost) = &state.ghost {
                                match drag.phase {
                                    Phase::Down => ghost.show(),
                                    Phase::Move => {}
                                    Phase::Up => ghost.hide(),
                                }
                                let _ = writeln!(
                                    std::io::stdout(),
                                    "drag {:?} {:?}",
                                    drag.phase,
                                    drag.screen_point()
                                );
                            }
                        }),
                )
                .child(
                    text("R   Resize       F   Full screen       P   Inspect")
                        .color(Color::srgb(0xb3_c7_e5)),
                ),
        )
}

pub(super) fn app() -> App<State> {
    let mut spec = AppSpec::new("Muxy chrome", (620.0, 360.0), State::default, view);
    spec.min_size = Some((380.0, 220.0));
    spec.on_key = Some(|state, event, tx| {
        match &event.key {
            Key::Text(s) if s == "r" => tx.resize_window_instant((780.0, 460.0)),
            Key::Text(s) if s == "f" => tx.toggle_full_screen(),
            Key::Text(s) if s == "p" => {
                if let Some(window) = &state.window {
                    probe(window, "inspect");
                }
            }
            Key::Text(s) if s == "g" => {
                if let Some(ghost) = &state.ghost {
                    ghost.show();
                }
            }
            Key::Escape => tx.quit(),
            _ => return false,
        }
        true
    });
    let mut app = App::new(spec).titlebar(BAR).logical_position((90.0, 100.0));
    let ghost = app.overlay(
        OverlaySpec::new("ghost", (156.0, 40.0), |(), _| {
            row()
                .w_full()
                .h_full()
                .center()
                .radius(8.0)
                .fill(Color::srgb(0x74_e2_ac))
                .child(text("Terminal  1").color(Color::srgb(0x10_17_24)))
        })
        .options(OverlayOptions {
            placement: Some(OverlayPlacement::FollowPointer {
                offset: (16.0, 16.0),
            }),
            display: DisplayTarget::UnderPointer,
            follow_pointer: true,
            input: OverlayInput::None,
            ..OverlayOptions::default()
        }),
        (),
    );
    let handle = app.handle();
    app.init(move || State {
        ghost: Some(ghost),
        ..State::default()
    })
    .on_window(move |window| {
        probe(window, "created");
        native(window, |w| w.setDocumentEdited(true));
        let window = window.clone();
        handle.update(move |state, _| state.window = Some(window));
    })
    .on_placement(|_, placement, _| {
        let _ = writeln!(std::io::stdout(), "placement {placement:?}");
        false
    })
    .on_displays(|event, displays| {
        let _ = writeln!(
            std::io::stdout(),
            "display {event:?} count={}",
            displays.len()
        );
    })
}
