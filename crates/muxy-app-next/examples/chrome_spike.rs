#[cfg(target_os = "macos")]
#[path = "chrome_spike/macos.rs"]
#[allow(unsafe_code, reason = "Borrow Rune's AppKit view on the main thread")]
mod macos;

#[cfg(target_os = "macos")]
#[path = "grid_spike/drawing.rs"]
#[allow(
    dead_code,
    reason = "Use only the tracked terminal pane for this spike"
)]
mod drawing;

#[cfg(target_os = "macos")]
#[path = "chrome_spike/shared.rs"]
mod shared;

#[cfg(target_os = "linux")]
#[path = "chrome_spike/x11.rs"]
mod x11;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn panel() -> Result<(), String> {
    use rune::{App, AppSpec, Color, Key, TextStyle, WindowOptions, col, text};
    use std::time::Duration;

    let mut spec = AppSpec::new("Quick Terminal", (620.0, 172.0), String::new, |line, _| {
        col()
            .instant_changes()
            .w_full()
            .h_full()
            .fill(Color::srgb(0x10_17_24))
            .px(24.0)
            .py(24.0)
            .gap(20.0)
            .child(text("Quick Terminal").color(Color::srgb(0x74_e2_ac)))
            .child(
                text(format!("$ {line}▏"))
                    .font(TextStyle::new(18.0, 400.0))
                    .color(Color::WHITE),
            )
    });
    spec.on_key = Some(|line, event, tx| {
        match &event.key {
            Key::Text(s) => line.push_str(s),
            Key::Escape => tx.quit(),
            _ => return false,
        }
        true
    });
    let app = App::new(spec)
        .window_options(
            WindowOptions::default()
                .borderless(true)
                .visible(false)
                .min_size((320.0, 120.0)),
        )
        .logical_position((330.0, 40.0))
        .keep_running();
    #[cfg(target_os = "macos")]
    let app = app.accessory().macos_window(
        rune::MacWindowOptions::default()
            .nonactivating_panel(true)
            .level(25),
    );
    let handle = app.handle();
    app.on_window(move |window| {
        #[cfg(target_os = "linux")]
        if let Err(error) = x11::configure(window) {
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "{error}");
            handle.quit();
            return;
        }
        let app = handle.clone();
        #[cfg(target_os = "macos")]
        let window = window.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(4));
            #[cfg(target_os = "macos")]
            {
                let before = window.clone();
                app.update(move |_, _| macos::probe(&before, "before"));
                std::thread::sleep(Duration::from_millis(500));
            }
            app.open();
            #[cfg(target_os = "macos")]
            for _ in 0..3 {
                std::thread::sleep(Duration::from_secs(2));
                let after = window.clone();
                app.update(move |_, _| macos::probe(&after, "open"));
            }
        });
    })
    .try_run()
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() -> Result<(), String> {
    match std::env::args().nth(1).as_deref() {
        Some("panel") => panel(),
        #[cfg(target_os = "macos")]
        Some("shared") => shared::run(),
        #[cfg(target_os = "macos")]
        Some("window") => macos::app().try_run(),
        #[cfg(all(target_os = "macos", feature = "tooling"))]
        Some("--snap") => macos::app().try_run(),
        _ => Err(
            "Use panel in X11 or macOS, window or shared in macOS, or --snap with tooling".into(),
        ),
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() {}
