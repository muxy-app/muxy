#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod commands;
#[cfg(windows)]
#[allow(unsafe_code, reason = "Attaching to the console of the caller")]
mod console;
mod desktop;
mod launch;
#[cfg(test)]
mod localization_tests;
#[path = "../../muxy-app/src/navigation.rs"]
mod navigation;
#[path = "../../muxy-app/src/prompt.rs"]
#[allow(clippy::expect_used, reason = "Shared prompt regression tests")]
mod prompt;
#[cfg(windows)]
#[allow(unsafe_code, reason = "Shared per-user toast registration")]
#[path = "../../muxy-ui/src/registry.rs"]
pub mod registry;
mod state;
mod terminal;
#[cfg(any(test, feature = "tooling"))]
mod test_support;
mod view;

use std::process::ExitCode;
use std::time::{Duration, Instant};

use desktop::Desktop;
use muxy_app_core::{
    AppState, WindowBounds,
    settings::{Settings, TerminalSettings},
};
use muxy_core::tr;
use muxy_desktop_core::boot::Boot;
use muxy_desktop_core::{askpass, proxy};
use muxy_ui_next::theme::{MIN_WINDOW_SIZE, Metrics};
use rune::{App, AppSpec, Display, KeyboardDispatch, WindowOptions, WindowSpec};
use state::{
    messages::{Msg, SessionCmd},
    timers::Clock,
    window::Win,
};

fn main() -> Result<ExitCode, String> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next().unwrap_or_default();
    if first == "--build-info" {
        #[cfg(windows)]
        console::attach();
        return Ok(
            match serde_json::to_writer(
                std::io::stdout().lock(),
                &muxy_protocol::BuildInfo::current(),
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::FAILURE,
            },
        );
    }
    if first == proxy::TUNNEL {
        return Ok(proxy::run_tunnel(args));
    }
    #[cfg(target_os = "macos")]
    if first == muxy_client::local::host::FLAG {
        return Ok(muxy_client::local::host::run(args));
    }
    if let Some(socket) = std::env::var_os(askpass::SOCKET) {
        return Ok(askpass::run(&socket, &first.to_string_lossy()));
    }
    run().map(|()| ExitCode::SUCCESS)
}

struct Launch {
    size: (f32, f32),
    position: Option<(f64, f64)>,
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "Rune uses f32 logical sizes"
)]
fn launch(bounds: Option<WindowBounds>, default: [f32; 2], limit: Option<&Display>) -> Launch {
    let [mut width, mut height] = default;
    let mut position = None;
    if let Some(b) = bounds
        && [b.x, b.y, b.width, b.height]
            .into_iter()
            .all(|v| v.abs() <= f64::from(f32::MAX))
        && b.width > 0.0
        && b.height > 0.0
    {
        width = b.width as f32;
        height = b.height as f32;
        position = Some((b.x, b.y));
    } else if commands::wayland_session() {
        let inset = Metrics::new(1.).space_10();
        width -= inset * 2.;
        height -= inset * 2.;
    } else if let Some(display) = limit {
        let cap = |pixels| (f64::from(pixels) * 0.9 / display.scale) as f32;
        width = width.min(cap(display.size.0));
        height = height.min(cap(display.size.1));
    }
    Launch {
        size: (width.max(MIN_WINDOW_SIZE.0), height.max(MIN_WINDOW_SIZE.1)),
        position,
    }
}

fn app(
    state: &AppState,
    settings: &Settings,
    terminal: &TerminalSettings,
    displays: &[Display],
) -> App<Desktop> {
    let limit = displays
        .iter()
        .find(|display| cfg!(windows) && display.primary);
    let Launch { size, position } =
        launch(state.window().bounds, settings.window.default_size, limit);
    let metrics = Metrics::new(settings.appearance.interface_size.multiplier());
    let title = muxy_core::release::Channel::current().app_name();
    let mut spec = AppSpec::without_init(title, size, view::view);
    spec.poll = Some(desktop::poll);
    #[cfg(target_os = "linux")]
    {
        spec.families.0 = muxy_ui_next::theme::INTERFACE_FONTS;
    }
    #[cfg(target_os = "macos")]
    {
        spec.on_key = Some(state::input::modifier);
    }
    let app = App::new(spec)
        .window_options(
            WindowOptions::default()
                .transparent(terminal::transparent(terminal))
                .min_size(MIN_WINDOW_SIZE),
        )
        .titlebar(metrics.titlebar(1.0))
        .font_smoothing(terminal::smoothing(terminal))
        .keymap(commands::keymap::build(settings, &terminal.keybindings))
        .keyboard_dispatch(KeyboardDispatch::Immediate)
        .on_ime(state::input::ime)
        .on_focus(desktop::on_focus)
        .on_modifiers(state::shortcut_hints::modifiers)
        .on_placement(desktop::on_placement)
        .on_quit_request(|d, tx| {
            desktop::dispatch(d, Msg::Session(Win::Main, SessionCmd::Quit), tx);
            rune::QuitResponse::Defer
        })
        .on_quit(desktop::on_quit);
    #[cfg(target_os = "macos")]
    let app = state::window::frame::watch(app.modifier_keys());
    let mut app = muxy_ui_next::in_window_popup_menus(app, |d, request, tx| {
        d.model
            .windows
            .entry(Win::key(tx.window_key()))
            .or_default()
            .popup = Some(request);
    });
    let handle = app.handle();
    app = app.on_window(state::window::parent(Win::Main, Some(handle.clone())));
    #[cfg(unix)]
    if !rune::is_headless()
        && commands::backends().supports(muxy_core::capability::Feature::QuickTerminal)
    {
        app.shared_window(state::quick::spec(handle.clone(), &settings.quick_terminal));
    }
    for (_, tab, w) in state.tab_windows().filter(|w| !w.2.is_floating()) {
        app.shared_window(view::tab_window::spec(
            state,
            tab,
            w,
            settings,
            Some(handle.clone()),
        ));
    }
    let app = launch::install(commands::menu::install(app, &settings.keymap));
    #[cfg(feature = "grid-profile")]
    let app = if std::env::var_os("MUXY_FRAME_LOG").is_some() {
        app.on_frame_encoded(|frame| {
            use std::io::Write;
            if frame.outcome() == rune::FrameOutcome::Drawn
                && let (Some(update), Some(encode)) = (frame.update_ms(), frame.encode_ms())
            {
                let _ = writeln!(std::io::stdout(), "frame {} {update} {encode}", frame.seq());
            }
        })
    } else {
        app
    };
    #[cfg(target_os = "linux")]
    let app = app.app_id(muxy_core::release::Channel::current().bundle_identifier());
    match position {
        Some(origin) => app.logical_position(origin),
        None => app.centered(),
    }
}

fn run() -> Result<(), String> {
    let headless = rune::is_headless();
    #[cfg(feature = "tooling")]
    if headless && std::env::var_os("MUXY_DIR").is_none() {
        let boot = test_support::tooling_boot().map_err(|error| error.to_string())?;
        return app(&boot.state, &boot.settings, &boot.terminal, &[])
            .init(move || Desktop::new(boot, Clock::Manual(Duration::ZERO), None))
            .try_run();
    }
    #[cfg(target_os = "macos")]
    if !headless && !launch::claim()? {
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    let _lease = muxy_core::executable::current_path()
        .and_then(|path| muxy_client::local::bundle::acquire_runtime(&path))
        .map_err(|e| e.to_string())?;
    #[cfg(any(target_os = "linux", windows))]
    let (opened, urls) = async_channel::unbounded();
    #[cfg(any(target_os = "linux", windows))]
    let _instance = if headless {
        None
    } else {
        let arguments = std::env::args_os().skip(1);
        #[cfg(windows)]
        let arguments = arguments.filter(|arg| arg != state::alerts::windows::ACTIVATION_ARGUMENT);
        let instance =
            muxy_desktop_core::instance::claim(arguments, &opened).map_err(|e| e.to_string())?;
        if instance.is_some()
            || cfg!(windows)
            || std::env::var_os("XDG_ACTIVATION_TOKEN").is_some()
            || std::env::var_os("DESKTOP_STARTUP_ID").is_some()
        {
            let _ = launch::claim()?;
        }
        if instance.is_none() {
            return Ok(());
        }
        instance
    };
    #[cfg(windows)]
    if !headless {
        state::alerts::windows::identify_process();
        let _ = registry::register_url_scheme();
    }
    let boot = Boot::load().map_err(|error| error.to_string())?;
    rune::try_run_windows_with(rune::RunOptions::default(), move |displays| {
        let app = app(&boot.state, &boot.settings, &boot.terminal, displays);
        #[cfg(target_os = "macos")]
        let (app, ghost) = {
            let mut app = app;
            let ghost = view::move_drag::ghost(&mut app, &boot.settings.appearance);
            (app, ghost)
        };
        let handle = app.handle();
        let app = app.init(move || {
            let clock = if headless {
                Clock::Manual(Duration::ZERO)
            } else {
                Clock::Running(Instant::now())
            };
            let mut d = Desktop::new(boot, clock, Some(handle.clone()));
            #[cfg(target_os = "macos")]
            {
                d.ghost = Some(ghost);
            }
            if headless {
                return d;
            }
            d.runner.listen(handle.clone());
            d.model.start_alerts(handle.clone());
            #[cfg(any(target_os = "linux", windows))]
            {
                d.runner.launches = Some(desktop::Bridge::start(urls, handle, |urls| {
                    launch::opened(&urls)
                }));
            }
            #[cfg(target_os = "macos")]
            {
                let args: Vec<_> = std::env::args_os()
                    .skip(1)
                    .map(std::path::PathBuf::from)
                    .collect();
                if !args.is_empty() {
                    desktop::post(&handle, Msg::Open(None, args));
                }
            }
            d
        });
        [WindowSpec::from_app(desktop::MAIN, app)]
    })
}
