#[path = "grid_spike/drawing.rs"]
mod drawing;
#[path = "grid_spike/fixtures/mod.rs"]
mod fixtures;
#[cfg(feature = "grid-profile")]
#[path = "grid_spike/perf/mod.rs"]
mod perf;

use std::{error::Error, io::Write, path::Path};

use drawing::{Cell, Pane, Placement};
use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer, write_png};
use rune::{Env, FontSmoothing, Pixels, Runtime};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn frame(pane: Pane, cell: Cell) -> Runtime<Pane> {
    let size = pane.size();
    let mut rt = Runtime::new(pane, Pane::view, size, Env::new(true, cell.scale));
    rt.set_font_smoothing(FontSmoothing::Off);
    rt.frame(0.0);
    rt
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn snap(gpu: &Gpu, rt: &mut Runtime<Pane>, cell: Cell, name: &str) -> Result<()> {
    let (w, h) = rt.state.size();
    let (width, height) = ((w * cell.scale) as u32, (h * cell.scale) as u32);
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let target = Offscreen::new(&gpu.device, width, height);
    renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, rt);
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.plans/rune-migration/state/shots/P01-1")
        .join(format!("{name}-{}pt-{}x.png", cell.style.size, cell.scale));
    write_png(&path, width, height, &target.read(&gpu.device))?;
    Ok(())
}

fn sample(gpu: &Gpu, cell: Cell) -> Result<()> {
    let pixels = Pixels::new();
    pixels.set(2, 1, vec![12, 72, 94, 255, 18, 123, 108, 255]);
    let grid = fixtures::sample()?;
    let mut first = grid.clone();
    first.rows[usize::from(grid.cursor.row)].clear();
    let pane = Pane::new(&first, cell, Some((fixtures::IMAGE_ROW, pixels)), |_| {
        Placement::Tracked
    });
    let mut rt = frame(pane, cell);
    rt.state.update(&grid);
    rt.frame(0.0);
    snap(gpu, &mut rt, cell, "sample")
}

fn drift(cell: Cell, gpu: Option<&Gpu>) -> Result<()> {
    let grid = fixtures::ruler()?;
    let pane = Pane::new(&grid, cell, None, |row| match row {
        1 => Placement::Natural,
        3 => Placement::Pinned,
        _ => Placement::Tracked,
    });
    let mut rt = frame(pane, cell);
    let marks: Vec<_> = rt
        .instances()
        .iter()
        .filter(|i| i.fill.iter().all(|&c| c > 0.999))
        .map(|i| i.rect[0])
        .collect();
    if marks.len() != 60 {
        return Err(format!("expected 3 x 20 white markers, got {marks:?}").into());
    }
    let tracked_max = marks[20..40]
        .iter()
        .zip(&marks[40..])
        .map(|(x, reference)| (x - reference).abs())
        .fold(0.0, f32::max);
    writeln!(
        std::io::stdout(),
        "{}pt {}x cell={}px tracking={:.6}pt drift natural={}px tracked={}px max tracked={}px",
        cell.style.size,
        cell.scale,
        cell.width * cell.scale,
        cell.style.tracking,
        marks[19] - marks[59],
        marks[39] - marks[59],
        tracked_max
    )?;
    if let Some(gpu) = gpu {
        snap(gpu, &mut rt, cell, "ruler")?;
    }
    Ok(())
}

fn faces(gpu: &Gpu, cell: Cell) -> Result<()> {
    let grid = fixtures::faces()?;
    let pane = Pane::new(&grid, cell, None, |row| {
        if row > 0 && row.is_multiple_of(2) {
            Placement::Pinned
        } else {
            Placement::Spans
        }
    });
    let mut rt = frame(pane, cell);
    let count = |row: u16| {
        let height = cell.height * cell.scale;
        let top = f32::from(row) * height;
        rt.instances()
            .iter()
            .filter(|i| {
                let center = i.rect[1] + i.rect[3] / 2.0;
                (top..top + height).contains(&center) && i.rect[3] < 2.0 * height
            })
            .count()
    };
    for (row, sgr) in [(1, "1"), (3, "3"), (5, "1;3")] {
        let spans = count(row);
        let pinned = count(row + 1);
        writeln!(
            std::io::stdout(),
            "{}pt {}x SGR {sgr} instances spans={spans} cells={pinned}",
            cell.style.size,
            cell.scale
        )?;
    }
    snap(gpu, &mut rt, cell, "faces")
}

fn main() -> Result<()> {
    #[cfg(feature = "grid-profile")]
    if let Some(scenario) = std::env::args().nth(1) {
        return perf::run(&scenario);
    }
    let gpu = Gpu::try_new(Gpu::instance(), None)?;
    for size in 11_u16..=15 {
        for scale in [1.0, 2.0] {
            let cell = Cell::new(f32::from(size), scale, 0.0);
            let capture = matches!(size, 11 | 15);
            if capture {
                sample(&gpu, cell)?;
                faces(&gpu, cell)?;
            }
            drift(cell, capture.then_some(&gpu))?;
            drift(Cell::new(f32::from(size), scale, 1.0), None)?;
        }
    }
    Ok(())
}
