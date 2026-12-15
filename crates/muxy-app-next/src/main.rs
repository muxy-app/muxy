use muxy_ui_next::DEFAULT_WINDOW_SIZE;
use rune::{App, AppSpec, el};

fn main() -> Result<(), String> {
    let (width, height) = DEFAULT_WINDOW_SIZE;
    let size = (width.into(), height.into());
    App::new(AppSpec::new("Muxy", size, || (), |(), _| el())).try_run()
}
