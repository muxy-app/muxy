mod input;
mod stream;
mod window;

use std::io::Write;
use std::path::Path;

use muxy_client::RunGrid;
use muxy_protocol::{SavedScreen, ScreenFrame};
use muxy_terminal::Terminal;
use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use rune::{AppHandle, AppSpec, Color, Cx, El, FontSmoothing, Spring, el, text};

use super::{Cell, Pane, Placement, Result};
use stream::{FRAMES, SIZE, Stream};

const FPS: f64 = 120.0;
const SCALE: f32 = 1.0;
const WARMUP: usize = 60;
const MINUTE: usize = 7200;

struct Panel {
    grid: RunGrid,
    pane: Pane,
}

impl Panel {
    fn new(terminal: &mut Terminal, cell: Cell) -> Result<Self> {
        let grid = RunGrid::from_saved(SavedScreen {
            size: SIZE,
            cursor: terminal.cursor()?,
            rows: terminal.screen()?,
            graphics: terminal.graphics()?,
            reason: None,
        });
        Ok(Self::from_grid(grid, cell))
    }

    fn from_grid(grid: RunGrid, cell: Cell) -> Self {
        let pane = Pane::new(&grid, cell, None, |_| Placement::Tracked);
        Self { grid, pane }
    }

    fn apply(&mut self, frame: &ScreenFrame) {
        self.grid.apply(frame);
        self.pane.update(&self.grid);
    }
}

struct Workspace {
    panels: Vec<Panel>,
    side: u16,
    overlay: Option<bool>,
}

impl Workspace {
    fn view(&self, _: &mut Cx<Self>) -> El {
        let (w, h) = self.panels[0].pane.size();
        let side = f32::from(self.side);
        let mut root = el().size(w * side, h * side).instant_changes();
        for (i, panel) in (0..).zip(&self.panels) {
            let region = panel
                .pane
                .region
                .view(format!("pane-{i}"), move |s: &Self, _| {
                    s.panels[usize::from(i)].pane.draw()
                });
            root = root.child(
                region
                    .size(w, h)
                    .absolute(f32::from(i % self.side) * w, f32::from(i / self.side) * h),
            );
        }
        if let Some(down) = self.overlay {
            root = root.child(
                rune::col()
                    .key("overlay")
                    .absolute(w - 160.0, h - 48.0)
                    .size(320.0, 96.0)
                    .animated_changes()
                    .offset(0.0, if down { 120.0 } else { -120.0 })
                    .offset_motion(Spring::new(0.55, 0.18))
                    .fill(Color::srgb(0x24_34_4e))
                    .radius(12.0)
                    .padding(20.0)
                    .gap(8.0)
                    .child(text("Workspace checks").color(Color::WHITE))
                    .child(text("4 terminals running").color(Color::srgb(0x74_e2_ac))),
            );
        }
        root
    }
}

struct Bench {
    terminals: Vec<Terminal>,
    stream: Stream,
    handle: AppHandle<Workspace>,
    stepper: HeadlessStepper<Workspace>,
    animate: bool,
}

impl Bench {
    fn new(name: &str, count: usize) -> Result<Self> {
        let overlay = matches!(name, "still" | "motion");
        if overlay && count != 4 {
            return Err("use 4 panes for the panel comparison".into());
        }
        let side = grid_side(count)?;
        let cell = Cell::new(11.0, SCALE, 0.0);
        let mut terminals = (0..count)
            .map(|_| Terminal::new(SIZE, 0))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let panels = terminals
            .iter_mut()
            .map(|t| Panel::new(t, cell))
            .collect::<Result<Vec<_>>>()?;
        let (w, h) = panels[0].pane.size();
        let viewport = (w * f32::from(side), h * f32::from(side));
        let state = Workspace {
            panels,
            side,
            overlay: overlay.then_some(false),
        };
        let app = AppSpec::without_init("Grid spike", viewport, Workspace::view)
            .with_state(state)
            .font_smoothing(FontSmoothing::Off);
        let handle = app.handle();
        let config = HeadlessStepperConfig::default()
            .scale(SCALE)
            .fps(FPS)
            .gpu_timestamps(false);
        let mut stepper = app.headless_stepper(config)?;
        stepper.step_frame()?;
        if stepper.runtime().retained_stats().mounted != count {
            return Err("not all pane regions mounted".into());
        }
        Ok(Self {
            terminals,
            stream: Stream::new(name)?,
            handle,
            stepper,
            animate: name == "motion",
        })
    }

    fn step(&mut self, tick: usize) -> Result<[f64; 7]> {
        let updates = self.stream.frames(&mut self.terminals, tick)?;
        let reverse = self.animate && tick.is_multiple_of(30);
        self.handle.update_if(move |s, tx| {
            for (panel, frame) in s.panels.iter_mut().zip(updates) {
                panel.apply(&frame);
            }
            if reverse && let Some(down) = &mut s.overlay {
                *down = !*down;
                tx.animated();
                return true;
            }
            false
        });
        let before = self.stepper.runtime().stats.commits;
        rune::take_frame_phases();
        let cpu = rune::thread_cpu_ms();
        let frame = self.stepper.step_frame()?;
        let cpu = rune::thread_cpu_ms() - cpu;
        let phases = rune::take_frame_phases();
        if self.stepper.runtime().stats.commits != before + 1 || frame.instance_count == 0 {
            return Err(format!(
                "expected one grid commit on tick {tick}, got {:?}",
                self.stepper.runtime().retained_stats()
            )
            .into());
        }
        Ok([
            frame.update_ms + frame.encode_ms,
            frame.update_ms,
            phases[2],
            phases[4],
            frame.encode_ms,
            cpu,
            phases[3],
        ])
    }

    fn snap(&mut self, name: &str) -> Result<()> {
        let image = self.stepper.read_rgba_buffer()?;
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.plans/rune-migration/state/shots/P01-2");
        std::fs::create_dir_all(&folder)?;
        rune::render::write_png(
            &folder.join(format!("{name}.png")),
            image.width,
            image.height,
            &image.bytes,
        )?;
        Ok(())
    }

    fn measure(&mut self, name: &str) -> Result<()> {
        let mut samples = Vec::with_capacity(FRAMES);
        let mut moving = 0;
        let mut position = self.stepper.runtime().find("overlay");
        let before = self.stepper.runtime().retained_stats();
        let rebuilds = self.stepper.runtime().stats.rebuilds;
        let mut shaped = 0;
        for tick in 0..FRAMES {
            samples.push(self.step(tick)?);
            shaped += self.stepper.runtime().stats.shaped;
            if position.is_some() {
                let next = self.stepper.runtime().find("overlay");
                moving += usize::from(next != position);
                position = next;
            }
        }
        let rt = self.stepper.runtime();
        if self.animate && moving < FRAMES / 2 {
            return Err(format!("panel only moved on {moving} frames").into());
        }
        let after = rt.retained_stats();
        let late = samples.iter().filter(|s| s[0] > 1000.0 / FPS).count();
        let text_ms = samples.iter().map(|s| s[6]).sum::<f64>();
        let mut summary = |i: usize| {
            samples.sort_unstable_by(|a, b| a[i].total_cmp(&b[i]));
            format!(
                "{:.4} / {:.4} / {:.4}",
                samples[FRAMES / 2 - 1][i],
                samples[FRAMES * 95 / 100 - 1][i],
                samples[FRAMES - 1][i]
            )
        };
        let mut out = std::io::stdout().lock();
        write!(out, "| {name} | {} |", self.terminals.len())?;
        for i in 0..6 {
            write!(out, " {} |", summary(i))?;
        }
        writeln!(out, " {late} |")?;
        writeln!(
            out,
            "text ms p50/p95/max={} total={text_ms:.4} shaped={shaped}",
            summary(6)
        )?;
        writeln!(
            out,
            "splices={} fallbacks={} rebuilds={} moving={moving} instances={}",
            after.splices - before.splices,
            after.fallbacks - before.fallbacks,
            rt.stats.rebuilds - rebuilds,
            rt.instances().len()
        )?;
        Ok(())
    }

    fn memory(&mut self) -> Result<()> {
        for tick in 0..=10 * MINUTE {
            if tick > 0 {
                self.step(tick + WARMUP - 1)?;
            }
            if tick.is_multiple_of(MINUTE) {
                let usage = procwatch::memory_usage();
                let rss = usage.resident.ok_or("no RSS reading")?;
                let gauges = procwatch::gauges();
                let mut out = std::io::stdout().lock();
                write!(
                    out,
                    "| {} | {} | {rss} |",
                    self.terminals.len(),
                    tick / MINUTE
                )?;
                for name in [
                    "rune.text.atlas",
                    "rune.text.layouts",
                    "rune.text.caches",
                    "rune.runtime.retained",
                    "rune.runtime.paint",
                ] {
                    let bytes = gauges
                        .iter()
                        .find(|g| g.0 == name)
                        .ok_or_else(|| format!("missing {name} in {gauges:?}"))?
                        .1;
                    write!(out, " {bytes} |")?;
                }
                writeln!(out)?;
            }
        }
        Ok(())
    }
}

fn grid_side(count: usize) -> Result<u16> {
    match count {
        1 => Ok(1),
        4 => Ok(2),
        9 => Ok(3),
        _ => Err("use 1, 4 or 9 panes".into()),
    }
}

pub(super) fn run(name: &str) -> Result<()> {
    if cfg!(debug_assertions) {
        return Err("use --release".into());
    }
    if name == "rebuilds" {
        return input::run();
    }
    if name == "window" {
        return window::run();
    }
    #[cfg(feature = "tooling")]
    if name == "--snap" {
        return window::preview();
    }
    let count = std::env::args()
        .nth(2)
        .ok_or("specify pane count")?
        .parse()?;
    let mut bench = Bench::new(name, count)?;
    for tick in FRAMES - WARMUP..FRAMES {
        bench.step(tick)?;
    }
    if std::env::args().nth(3).as_deref() == Some("snap") {
        bench.snap(name)
    } else if name == "memory" {
        bench.memory()
    } else {
        bench.measure(name)
    }
}
