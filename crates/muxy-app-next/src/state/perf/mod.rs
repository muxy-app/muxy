mod stream;

use std::io::Write;
use std::sync::mpsc;
use std::time::Duration;

use muxy_app_core::{Direction, ServerId};
use muxy_client::ClientEvent;
use muxy_desktop_core::boot::{Boot, Work};
use muxy_terminal::Terminal;
use rune::tooling::HeadlessStepperConfig;
use rune::{Key, KeyEvent};

use crate::desktop::{Desktop, post};
use crate::state::{Clock, Msg};
use stream::{SIZE, Stream};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[test]
#[ignore = "scripts/perf-next runs the release build with a private server and offscreen GPU"]
fn measure() -> Result<()> {
    let name = std::env::var("MUXY_PERF_SCENARIO")?;
    let side: u16 = std::env::var("MUXY_PERF_SIDE")?.parse()?;
    let samples: usize = std::env::var("MUXY_PERF_FRAMES")?.parse()?;
    let profile = std::path::PathBuf::from(std::env::var_os("MUXY_DIR").ok_or("missing profile")?);
    if cfg!(debug_assertions) || !profile.join("perf-next").is_file() {
        return Err("use scripts/perf-next".into());
    }
    let key = name == "key";
    let (mut bench, handle, channels, requests) = prepare(side, key)?;
    let stream = Stream::new(&name)?;
    let mut terminals = channels
        .iter()
        .map(|_| Terminal::new(SIZE, 0))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut out = std::io::BufWriter::new(std::fs::File::create(profile.join("samples"))?);
    let divider = (name == "divider")
        .then(|| begin_drag(&mut bench))
        .transpose()?;
    let warmup = 60;
    let rss = || procwatch::memory_usage().resident.ok_or("missing RSS");
    for tick in 0..warmup + samples {
        match name.as_str() {
            "idle" if tick >= warmup => {}
            "rebuild" if tick >= warmup => handle.update(|_, _| {}),
            _ => {
                if key {
                    handle.update(|_, tx| {
                        tx.send_key(KeyEvent::from(Key::Text("x".into())));
                        tx.live_only();
                    });
                }
                let updates = stream.frames(&mut terminals, tick)?;
                for (&(epoch, channel), frame) in channels.iter().zip(updates) {
                    post(
                        &handle,
                        Msg::Client(epoch, ClientEvent::Frame { channel, frame }),
                    );
                }
            }
        }
        let before = bench.runtime().stats.rebuilds;
        rune::take_frame_phases();
        let cpu = rune::thread_cpu_ms();
        let mut input_ms = 0.0;
        let drag = divider.as_ref().map(|(key, x, y, step)| {
            let offset =
                f32::from(u16::try_from(tick % 120).unwrap_or_default().abs_diff(60)) - 30.0;
            let position = x + offset * step;
            let start = std::time::Instant::now();
            bench.runtime_mut().pointer_move(position, *y);
            input_ms = start.elapsed().as_secs_f64() * 1000.0;
            (key, position)
        });
        let f = bench.step_frame()?;
        let cpu = rune::thread_cpu_ms() - cpu;
        let phases = rune::take_frame_phases();
        let acks = requests
            .try_iter()
            .filter(|(_, w)| matches!(w, Work::Ack(..)))
            .count();
        if tick == warmup - 1 {
            writeln!(out, "{}", rss()?)?;
        }
        if tick < warmup {
            continue;
        }
        let rt = bench.runtime();
        assert_eq!(rt.retained_stats().mounted, usize::from(side).pow(2));
        assert_ne!(f.instance_count, 0);
        let rebuilds = rt.stats.rebuilds - before;
        match name.as_str() {
            "idle" => {}
            "rebuild" => assert_ne!(rebuilds, 0),
            "divider" => {
                let (key, x) = drag.ok_or("no divider")?;
                let (actual, _) = rt.find(key).ok_or("lost divider")?;
                assert!((actual - x).abs() <= 1.0);
                assert_eq!(acks, 4);
            }
            _ => assert_eq!(acks, channels.len()),
        }
        writeln!(
            out,
            "{} {cpu} {} {} {} {} {} {rebuilds}",
            input_ms + f.update_ms + f.encode_ms,
            phases[2],
            phases[3],
            phases[4],
            f.encode_ms,
            rt.stats.shaped
        )?;
    }
    if let Some((_, x, y, _)) = divider {
        bench.runtime_mut().pointer_up(x, y);
    }
    writeln!(out, "{}", rss()?)?;
    out.flush()?;
    Ok(())
}

fn prepare(side: u16, key: bool) -> Result<Window> {
    let (bench, handle, mut channels, requests) = window(side)?;
    if key {
        let model = &bench.runtime().state.model;
        let pane = model.active(super::Win::Main).ok_or("no active pane")?;
        let focus = format!("pane-{pane}");
        handle.update(move |_, tx| tx.focus(focus, false));
        channels.retain(|c| Some(*c) == model.pane_runtime[&pane].live());
        assert_eq!(channels.len(), 1);
    }
    Ok((bench, handle, channels, requests))
}

fn begin_drag(
    bench: &mut rune::tooling::HeadlessStepper<Desktop>,
) -> Result<(String, f32, f32, f32)> {
    let rt = bench.runtime_mut();
    let tab = rt.state.model.main_tab().ok_or("no tab")?.id;
    let key = format!("divider-tab-{tab}-[]");
    let (x, y) = rt.find(&key).ok_or("no divider")?;
    let container = format!("tab-{tab}");
    let width = rt
        .elements()
        .iter()
        .find(|e| e.key.as_ref() == Some(&container))
        .ok_or("missing tab")?
        .rect[2];
    rt.pointer_down(x, y);
    Ok((key, x, y, width / 300.0))
}

type Window = (
    rune::tooling::HeadlessStepper<Desktop>,
    rune::AppHandle<Desktop>,
    Vec<(super::Epoch, muxy_protocol::ChannelId)>,
    mpsc::Receiver<(u64, Work)>,
);

fn window(side: u16) -> Result<Window> {
    let mut boot = Boot::load().map_err(|e| e.to_string())?;
    let state = &mut boot.state;
    state.open_home_tab(ServerId::local())?;
    let first = state.window().active_pane.ok_or("no terminal")?;
    let mut panes = vec![first];
    for _ in 1..side {
        panes.push(state.split_pane(first, Direction::Right)?);
    }
    for i in 0..usize::from(side) {
        let mut pane = panes[i];
        for _ in 1..side {
            pane = state.split_pane(pane, Direction::Down)?;
            panes.push(pane);
        }
    }
    state.equalize_splits(first)?;
    let [width, height] = boot.settings.window.default_size;
    let app = crate::app(state, &boot.settings, &boot.terminal, &[]);
    let handle = app.handle();
    let desktop = Desktop::new(boot, Clock::Manual(Duration::ZERO), Some(handle.clone()));
    let config = HeadlessStepperConfig::default()
        .scale(1.0)
        .fps(120.0)
        .gpu_timestamps(false);
    let mut bench = app.with_state(desktop).headless_stepper(config)?;
    for _ in 0..3 {
        bench.step_frame()?;
    }
    let frame = bench
        .runtime()
        .state
        .model
        .frame(first)
        .ok_or("missing viewport")?;
    let options = &bench.runtime().state.model.terminal.options;
    let adjust = |want: u16, have: f32, cell: u16, padding: [f32; 2]| {
        let target = (f32::from(want) + 0.5) * f32::from(cell) + padding.iter().sum::<f32>();
        (target - have) * f32::from(side)
    };
    bench.resize(
        (
            width + adjust(SIZE.cols, frame.width, frame.cell.width, options.padding_x),
            height
                + adjust(
                    SIZE.rows,
                    frame.height,
                    frame.cell.height,
                    options.padding_y,
                ),
        ),
        1.0,
    )?;
    for _ in 0..500 {
        bench.step_frame()?;
        let rt = bench.runtime();
        if rt.retained_stats().mounted == panes.len()
            && panes
                .iter()
                .all(|&id| rt.state.model.live_grid(id).is_some_and(|g| g.size == SIZE))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let d = &mut bench.runtime_mut().state;
    let mut channels = vec![];
    for id in &panes {
        let pane = &d.model.pane_runtime[id];
        assert_eq!(
            pane.viewport.map(|f| f.size),
            Some(SIZE),
            "{id} {:?}",
            pane.viewport
        );
        assert_eq!(pane.grid().map(|g| g.size), Some(SIZE), "{id}");
        channels.push(pane.live().ok_or("no live terminal")?);
    }
    drop(d.runner.bridge.take());
    let (sink, requests) = mpsc::channel();
    if let Some(worker) = d.runner.senders.insert(ServerId::local(), sink) {
        worker.send((channels[0].0.generation, Work::Stop))?;
    }
    bench.step_frame()?;
    Ok((bench, handle, channels, requests))
}
