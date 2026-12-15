use muxy_ui_next::DEFAULT_WINDOW_SIZE;
use rune::{App, AppSpec, el};

fn main() -> Result<(), String> {
    let title = muxy_core::release::Channel::current().app_name();
    let (width, height) = DEFAULT_WINDOW_SIZE;
    let size = (width.into(), height.into());
    App::new(AppSpec::new(title, size, || (), |(), _| el())).try_run()
}
