#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod commands;
#[cfg(windows)]
#[allow(unsafe_code, reason = "Attaching to the console of the caller")]
mod console;
mod desktop;
mod state;
#[cfg(any(test, feature = "tooling"))]
mod test_support;
mod view;

use std::process::ExitCode;
use std::time::{Duration, Instant};

use desktop::Desktop;
use muxy_app_core::{
    AppState, WindowBounds,
    settings::{Settings, TerminalBindings},
};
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
    bindings: &TerminalBindings,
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
    let app = App::new(spec)
        .window_options(
            WindowOptions::default()
                .transparent(!cfg!(windows))
                .min_size(MIN_WINDOW_SIZE),
        )
        .titlebar(metrics.titlebar(1.0))
        .keymap(commands::keymap::build(settings, bindings))
        .keyboard_dispatch(KeyboardDispatch::Immediate)
        .on_focus(desktop::on_focus)
        .on_placement(desktop::on_placement)
        .on_quit_request(|d, tx| {
            desktop::dispatch(d, Msg::Session(Win::Main, SessionCmd::Quit), tx);
            rune::QuitResponse::Defer
        })
        .on_quit(desktop::on_quit);
    let app = commands::menu::install(app, &settings.keymap);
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
        return app(&boot.state, &boot.settings, &boot.terminal.keybindings, &[])
            .init(move || Desktop::new(boot, Clock::Manual(Duration::ZERO), None))
            .try_run();
    }
    let boot = Boot::load().map_err(|error| error.to_string())?;
    rune::try_run_windows_with(rune::RunOptions::default(), move |displays| {
        let app = app(
            &boot.state,
            &boot.settings,
            &boot.terminal.keybindings,
            displays,
        );
        let handle = app.handle();
        let app = app.init(move || {
            let clock = if headless {
                Clock::Manual(Duration::ZERO)
            } else {
                Clock::Running(Instant::now())
            };
            Desktop::new(boot, clock, Some(handle))
        });
        [WindowSpec::from_app(desktop::MAIN, app)]
    })
}
