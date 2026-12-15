use std::io::Write;
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use muxy_terminal::pty::PtyEvent;
use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use rune::{Ime, Key, KeyEvent, KeyboardDispatch, Mods, OptionAsAlt};

use super::{Result, State, app};

type Stepper = HeadlessStepper<State>;

fn start(
    mode: KeyboardDispatch,
    live: bool,
    hidden: bool,
) -> Result<(Stepper, Receiver<PtyEvent>)> {
    let (app, recv) = app(mode, live, hidden, OptionAsAlt::None, 1.0)?;
    let config = HeadlessStepperConfig::default()
        .scale(1.0)
        .fps(60.0)
        .gpu_timestamps(false);
    let mut stepper = app.headless_stepper(config)?;
    stepper.step_frame()?;
    stepper.step_frame()?;
    Ok((stepper, recv))
}

fn snapshot(stepper: &mut Stepper, name: &str) -> Result<()> {
    let frame = stepper.read_rgba_buffer()?;
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.plans/rune-migration/state/shots/P01-4")
        .join(format!("{name}.png"));
    rune::render::write_png(&path, frame.width, frame.height, &frame.bytes)?;
    Ok(())
}

fn read_echo(recv: &Receiver<PtyEvent>, expected: &[u8]) -> Result<Vec<u8>> {
    let mut echo = vec![];
    while echo.len() < expected.len() {
        let PtyEvent::Output(bytes) = recv.recv_timeout(Duration::from_secs(3))? else {
            return Err("PTY closed before echo".into());
        };
        echo.extend_from_slice(&bytes);
    }
    assert_eq!(echo, expected);
    Ok(echo)
}

fn check() -> Result<()> {
    let (mut stepper, recv) = start(KeyboardDispatch::Immediate, true, true)?;
    let rt = stepper.runtime_mut();
    let (new_tab, previous) = if cfg!(target_os = "macos") {
        (
            (Key::Command('t'), Mods::CMD | Mods::LOGO),
            (Key::Text("[".into()), Mods::CTRL),
        )
    } else {
        (
            (Key::Command('t'), Mods::CTRL | Mods::CMD | Mods::SHIFT),
            (Key::Command('['), Mods::CTRL | Mods::CMD),
        )
    };
    for (key, mods) in [
        (Key::Text("a".into()), Mods::NONE),
        new_tab,
        previous,
        (Key::Text("b".into()), Mods::NONE),
    ] {
        rt.key(KeyEvent { key, mods });
    }
    stepper.step_frame()?;
    let state = stepper.state();
    assert_eq!((state.tabs, state.projects), (1, 1));
    assert_eq!(state.session.pending.len(), 2);
    let echo = read_echo(&recv, b"ab")?;
    stepper.update(move |state, _| assert!(state.echo(&echo).is_ok()));
    stepper.step_frame()?;
    snapshot(&mut stepper, "routing")?;
    let anchor = stepper.runtime().ime_area().ok_or("no IME anchor")?;
    assert!(!stepper.state().cursor.visible);
    let marked = "にほんごのにゅうりょくをためしています";
    stepper.runtime_mut().ime(Ime::Preedit(
        marked.into(),
        Some((marked.len(), marked.len())),
        vec![],
    ));
    stepper.step_frame()?;
    let area = stepper.runtime().ime_area().ok_or("lost IME anchor")?;
    assert!(area[0] > anchor[0] && (area[1] - anchor[1]).abs() < 0.1);
    stepper.runtime_mut().key(KeyEvent {
        key: Key::Enter,
        mods: Mods::NONE,
    });
    stepper.step_frame()?;
    assert!(stepper.state().session.pending.is_empty());
    snapshot(&mut stepper, "preedit")?;
    stepper.runtime_mut().ime(Ime::Commit("日本語".into()));
    stepper.step_frame()?;
    let echo = read_echo(&recv, "日本語".as_bytes())?;
    stepper.update(move |state, _| assert!(state.echo(&echo).is_ok()));
    stepper.step_frame()?;
    assert!(stepper.state().session.pending.is_empty());
    snapshot(&mut stepper, "commit")?;
    writeln!(
        std::io::stdout(),
        "actions=1,1 echo=ab,日本語 anchor={anchor:?} preedit={area:?}"
    )?;
    Ok(())
}

fn measure(mode: KeyboardDispatch, live: bool) -> Result<()> {
    const WARM: usize = 30;
    const N: usize = 300;
    let (mut stepper, recv) = start(mode, live, false)?;
    let key = KeyEvent {
        key: Key::Text("x".into()),
        mods: Mods::NONE,
    };
    stepper.runtime_mut().key(key.clone());
    stepper.step_frame()?;
    let mut views = 0;
    for i in 0..WARM + N {
        if i == WARM {
            views = stepper.state().views.get();
            stepper.state_mut().samples.clear();
        }
        stepper.runtime_mut().repeat_key(key.clone());
        if mode == KeyboardDispatch::Immediate {
            stepper.step_by(0.0)?;
        }
        stepper.step_frame()?;
        stepper.step_frame()?;
    }
    let views = stepper.state().views.get() - views;
    let state = stepper.state_mut();
    let echo = read_echo(&recv, &[b'x'; 1 + WARM + N])?;
    state.echo(&echo)?;
    assert!(state.session.pending.is_empty());
    assert_eq!(state.samples.len(), N);
    state.samples.sort_unstable();
    writeln!(
        std::io::stdout(),
        "{mode:?} live={live} views={views}/{N} input_to_write_ns p50={} p95={} p99={} echo={}",
        state.samples[N / 2].as_nanos(),
        state.samples[95 * N / 100].as_nanos(),
        state.samples[99 * N / 100].as_nanos(),
        echo.len()
    )?;
    Ok(())
}

pub(super) fn run() -> Result<()> {
    check()?;
    for mode in [KeyboardDispatch::default(), KeyboardDispatch::Immediate] {
        for live in [false, true] {
            measure(mode, live)?;
        }
    }
    Ok(())
}
