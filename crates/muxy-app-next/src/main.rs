mod desktop;
mod state;
#[cfg(any(test, feature = "tooling"))]
mod test_support;
mod view;

use std::process::ExitCode;
use std::time::{Duration, Instant};

use desktop::Desktop;
use muxy_desktop_core::boot::Boot;
use muxy_desktop_core::{askpass, proxy};
use muxy_ui_next::DEFAULT_WINDOW_SIZE;
use rune::{App, AppSpec, KeyboardDispatch};
use state::{
    messages::{Msg, SessionCmd},
    timers::Clock,
    window::Win,
};

fn main() -> Result<ExitCode, String> {
    let mut args = std::env::args_os().skip(1);
    if let Some(socket) = std::env::var_os(askpass::SOCKET) {
        let prompt = args.next().unwrap_or_default();
        return Ok(askpass::run(&socket, &prompt.to_string_lossy()));
    }
    if args.next().is_some_and(|arg| arg == proxy::TUNNEL) {
        return Ok(proxy::run_tunnel(args));
    }
    run().map(|()| ExitCode::SUCCESS)
}

fn app(size: (f32, f32)) -> App<Desktop> {
    let title = muxy_core::release::Channel::current().app_name();
    let mut spec = AppSpec::without_init(title, size, view::view);
    spec.poll = Some(desktop::poll);
    App::new(spec)
        .keyboard_dispatch(KeyboardDispatch::Immediate)
        .on_focus(desktop::on_focus)
        .on_placement(desktop::on_placement)
        .on_quit_request(|d, tx| {
            desktop::dispatch(d, Msg::Session(Win::Main, SessionCmd::Quit), tx);
            rune::QuitResponse::Defer
        })
        .on_quit(desktop::on_quit)
}

fn run() -> Result<(), String> {
    let (width, height) = DEFAULT_WINDOW_SIZE;
    let app = app((width.into(), height.into()));
    let handle = app.handle();
    let headless = rune::is_headless();
    #[cfg(feature = "tooling")]
    if headless && std::env::var_os("MUXY_DIR").is_none() {
        let boot = test_support::empty_boot().map_err(|error| error.to_string())?;
        return app
            .init(move || Desktop::new(boot, Clock::Manual(Duration::ZERO), None))
            .try_run();
    }
    let boot = Boot::load().map_err(|error| error.to_string())?;
    app.init(move || {
        let clock = if headless {
            Clock::Manual(Duration::ZERO)
        } else {
            Clock::Running(Instant::now())
        };
        Desktop::new(boot, clock, Some(handle))
    })
    .try_run()
}
