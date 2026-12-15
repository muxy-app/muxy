use muxy_ui_next::DEFAULT_WINDOW_SIZE;
use rune::{App, AppSpec, el};

fn main() -> Result<(), String> {
    let (width, height) = DEFAULT_WINDOW_SIZE;
    let size = (width.into(), height.into());
    let app = App::new(AppSpec::new("Muxy", size, || (), |(), _| el()));

    #[cfg(debug_assertions)]
    {
        let mut args = std::env::args_os().skip(1);
        if args.any(|arg| arg == "--snap") {
            let path = args.next().ok_or("--snap requires a PNG path")?;
            return snapshot(app, size, std::path::Path::new(&path));
        }
    }

    app.try_run()
}

#[cfg(debug_assertions)]
fn snapshot(app: App<()>, size: (f32, f32), path: &std::path::Path) -> Result<(), String> {
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer, write_png};

    const SCALE: u16 = 2;
    let (width, height) = DEFAULT_WINDOW_SIZE;
    let width = u32::from(width) * u32::from(SCALE);
    let height = u32::from(height) * u32::from(SCALE);
    let mut runtime = app.headless_runtime(size, rune::Env::new(true, SCALE.into()));
    runtime.frame(0.0);

    let gpu = Gpu::try_new(Gpu::instance(), None)?;
    let mut renderer = Renderer::try_new(&gpu.device, OFFSCREEN_FORMAT)?;
    let target = Offscreen::new(&gpu.device, width, height);
    renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut runtime);
    write_png(path, width, height, &target.read(&gpu.device)).map_err(|error| error.to_string())
}
