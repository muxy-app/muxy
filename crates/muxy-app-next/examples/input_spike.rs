#[allow(
    dead_code,
    reason = "This spike adds its own focus and IME to the shared pane"
)]
#[path = "grid_spike/drawing.rs"]
mod drawing;
#[cfg(feature = "tooling")]
#[path = "input_spike/headless.rs"]
mod headless;

use std::cell::Cell as Counter;
use std::collections::VecDeque;
use std::io::Write;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use drawing::{Cell, Pane, Placement};
use muxy_client::RunGrid;
use muxy_core::shortcuts::ShortcutId::{NewTab, PreviousProject};
use muxy_protocol::{Cursor, KeyAction, KeyModifiers, SavedScreen, Size};
use muxy_terminal::Terminal;
use muxy_terminal::pty::{Pty, PtyEvent, SpawnRequest};
use rune::{
    App, AppSpec, Color, Cx, El, FontSmoothing, FrameStage, Ime, ImePurpose, Key, KeyEvent,
    KeyboardDispatch, Keymap, OptionAsAlt, StageBoundary, Tx, el, row, text,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SIZE: Size = Size { cols: 84, rows: 22 };

struct Session {
    pty: Pty,
    terminal: Terminal,
    pending: VecDeque<Vec<u8>>,
    received: Vec<u8>,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.pty.kill();
        let _ = self.pty.wait();
    }
}

impl Session {
    fn open(hidden: bool) -> Result<(Self, Receiver<PtyEvent>)> {
        let mode = if hidden { "\x1b[?25l" } else { "\x1b[?25h" };
        let pty = Pty::spawn(SpawnRequest {
            program: "/bin/sh".into(),
            args: vec![
                "-c".into(),
                format!("stty raw -echo && printf '{mode}' && exec /bin/cat").into(),
            ],
            cwd: std::env::current_dir()?,
            env: vec![],
            remove: vec![],
            size: SIZE.into(),
        })?;
        let mut session = Self {
            pty,
            terminal: Terminal::new(SIZE, 0)?,
            pending: VecDeque::new(),
            received: Vec::new(),
        };
        let (send, recv) = mpsc::channel();
        session.pty.start_reader(send)?;
        let mut ready = Vec::new();
        while ready.len() < mode.len() {
            let PtyEvent::Output(bytes) = recv.recv_timeout(Duration::from_secs(3))? else {
                return Err("PTY closed during startup".into());
            };
            ready.extend_from_slice(&bytes);
        }
        if ready != mode.as_bytes() {
            return Err(format!("Unexpected PTY startup {ready:?}").into());
        }
        session.terminal.feed(&ready);
        Ok((session, recv))
    }

    fn screen(&mut self) -> Result<RunGrid> {
        let cursor = self.terminal.cursor()?;
        let mut grid = RunGrid::from_saved(SavedScreen {
            size: SIZE,
            cursor,
            rows: self.terminal.screen()?,
            graphics: self.terminal.graphics()?,
            reason: None,
        });
        grid.cursor = cursor;
        Ok(grid)
    }

    fn echo(&mut self, bytes: &[u8]) -> Result<()> {
        self.received.extend_from_slice(bytes);
        while let Some(sent) = self.pending.front() {
            if self.received.len() < sent.len() {
                break;
            }
            if !self.received.starts_with(sent) {
                return Err("PTY echo differs from the submitted bytes".into());
            }
            self.received.drain(..sent.len());
            let mut label = String::from_utf8_lossy(sent)
                .chars()
                .flat_map(char::escape_debug)
                .take(10)
                .collect::<String>();
            for chunk in sent.chunks(19) {
                let hex = chunk
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                self.terminal
                    .feed(format!("\x1b[20;1H\n  \x1b[36m{label}\x1b[0m\x1b[25G{hex}").as_bytes());
                label.clear();
            }
            self.pending.pop_front();
        }
        self.terminal.feed(b"\x1b[7;12H");
        Ok(())
    }
}

struct State {
    session: Session,
    pane: Pane,
    cursor: Cursor,
    cell: Cell,
    option: OptionAsAlt,
    marked: String,
    offset: usize,
    tabs: u32,
    projects: u32,
    views: Counter<usize>,
    input_start: Rc<Counter<Option<Instant>>>,
    samples: Vec<Duration>,
    live: bool,
}

impl State {
    fn refresh(&mut self) -> Result<()> {
        let grid = self.session.screen()?;
        self.cursor = grid.cursor;
        self.pane.update(&grid);
        Ok(())
    }

    fn echo(&mut self, bytes: &[u8]) -> Result<()> {
        self.session.echo(bytes)?;
        self.refresh()
    }

    fn view(&self, _: &mut Cx<Self>) -> El {
        self.views.set(self.views.get() + 1);
        let (w, h) = self.pane.size();
        let (cw, ch) = (self.cell.width, self.cell.height);
        let x = f32::from(self.cursor.col) * cw;
        let y = f32::from(self.cursor.row) * ch;
        let style = self.cell.style.tracking(0.0);
        let ink = Color::srgb(0x74_e2_ac);
        let mut pane = self
            .pane
            .draw()
            .key("terminal")
            .focusable(true)
            .on_mount_any(|tx| tx.focus("terminal", false))
            .instant_changes()
            .on_key(Self::key)
            .child(
                text(format!(
                    "New tab   {}      Previous project   {}",
                    self.tabs, self.projects
                ))
                .absolute(2.0 * cw, 3.0 * ch)
                .font(style)
                .color(ink),
            );
        let mut line = row().absolute(x, y).h(ch);
        let mut anchor = el()
            .size(1.0, ch)
            .ime_cursor()
            .ime_purpose(ImePurpose::Terminal)
            .ime_option_as_alt_mode(self.option);
        if !self.marked.is_empty() {
            anchor = anchor.fill(ink);
        }
        let (prefix, suffix) = self
            .marked
            .split_at_checked(self.offset)
            .unwrap_or((&self.marked, ""));
        let underlined = |s: &str| {
            text(s.to_owned())
                .font(style)
                .color(Color::WHITE)
                .text_decoration(text::TextDecoration::underline(0..s.len()).color(ink))
        };
        if !prefix.is_empty() {
            line = line.child(underlined(prefix));
        }
        line = line.child(anchor);
        if !suffix.is_empty() {
            line = line.child(underlined(suffix));
        }
        pane = pane.child(line);
        el().size(w, h)
            .instant_changes()
            .key_context("WorkspaceTabs")
            .on_action_id(NewTab.name(), |state: &mut Self, _| {
                state.tabs += 1;
                true
            })
            .on_action_id(PreviousProject.name(), |state: &mut Self, _| {
                state.projects += 1;
                true
            })
            .child(pane)
    }

    fn write(&mut self, bytes: Vec<u8>, tx: &Tx) -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        self.session.pty.write(&bytes)?;
        if let Some(start) = tx.input_time().or(self.input_start.get()) {
            let elapsed = start.elapsed();
            if tx.input_time().is_some() {
                let _ = writeln!(
                    std::io::stdout(),
                    "native_ns={} bytes={bytes:02x?}",
                    elapsed.as_nanos()
                );
            }
            self.samples.push(elapsed);
        }
        self.session.pending.push_back(bytes);
        Ok(())
    }

    fn key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.marked.is_empty() || event.mods.logo {
            return false;
        }
        let (key, typed) = match &event.key {
            Key::Text(s) => (
                tx.key_base().map_or_else(|| s.clone(), |c| c.to_string()),
                s.clone(),
            ),
            Key::Command(c) if event.mods.ctrl => (c.to_string(), c.to_string()),
            Key::Enter => ("enter".into(), String::new()),
            Key::Escape => ("escape".into(), String::new()),
            Key::Backspace => ("backspace".into(), String::new()),
            Key::Left => ("left".into(), String::new()),
            Key::Right => ("right".into(), String::new()),
            _ => return false,
        };
        let mut mods = KeyModifiers::default();
        mods.set(KeyModifiers::CTRL, event.mods.ctrl);
        mods.set(KeyModifiers::SHIFT, event.mods.shift);
        mods.set(KeyModifiers::ALT, event.mods.alt);
        let meta =
            event.mods.alt && self.option != OptionAsAlt::None && typed.eq_ignore_ascii_case(&key);
        let mut consumed = KeyModifiers::default();
        consumed.set(KeyModifiers::ALT, event.mods.alt && !meta);
        consumed.set(KeyModifiers::SHIFT, event.mods.shift && !typed.is_empty());
        let input = muxy_protocol::KeyEvent {
            unshifted_codepoint: key
                .chars()
                .next()
                .filter(|_| key.chars().count() == 1)
                .map_or(0, u32::from),
            key,
            action: if tx.key_repeat() {
                KeyAction::Repeat
            } else {
                KeyAction::Press
            },
            modifiers: mods,
            consumed_modifiers: consumed,
            text: typed,
            option_as_alt: meta,
        };
        let result = self
            .session
            .terminal
            .encode_key(input)
            .map_err(Into::into)
            .and_then(|bytes| self.write(bytes, tx));
        if let Err(error) = result {
            let _ = writeln!(std::io::stderr(), "Key failed {error}");
            return false;
        }
        if self.live {
            tx.live_only();
        }
        true
    }

    fn ime(&mut self, ev: &Ime, tx: &mut Tx) -> bool {
        match ev {
            Ime::Preedit(s, selection, _) => {
                self.marked.clone_from(s);
                self.offset = selection.map_or(s.len(), |(start, _)| start);
            }
            Ime::Commit(s) => {
                self.marked.clear();
                if let Err(error) = self.write(s.as_bytes().to_vec(), tx) {
                    let _ = writeln!(std::io::stderr(), "Commit failed {error}");
                }
            }
            Ime::Disabled => self.marked.clear(),
            _ => return false,
        }
        true
    }
}

fn app(
    mode: KeyboardDispatch,
    live: bool,
    hidden: bool,
    option: OptionAsAlt,
    scale: f32,
) -> Result<(App<State>, Receiver<PtyEvent>)> {
    let (mut session, recv) = Session::open(hidden)?;
    let visibility = if hidden { "hidden" } else { "visible" };
    session.terminal.feed(format!(
        "\x1b[3;3H\x1b[36mMUXY   /   PTY INPUT\x1b[0m        Option as Alt   {option:?}       Cursor   {visibility}\x1b[7;3H\x1b[33mInput    \x1b[0m\x1b[9;3HPTY echo              Bytes in hex\x1b[11;20r\x1b[7;12H"
    ).as_bytes());
    let grid = session.screen()?;
    let cell = Cell::new(15.0, scale, 0.0);
    #[cfg(target_os = "linux")]
    let cell = {
        let style = cell
            .style
            .family(rune::Family::Named("DejaVu Sans Mono"))
            .tracking(0.0);
        let advance = text::advance("M", style);
        let width = (advance * scale).round() / scale;
        Cell {
            width,
            style: style.tracking(width - advance),
            ..cell
        }
    };
    let pane = Pane::new(&grid, cell, None, |_| Placement::Tracked);
    let size = pane.size();
    let input_start = Rc::new(Counter::new(None));
    let state = State {
        session,
        pane,
        cell,
        cursor: grid.cursor,
        option,
        marked: String::new(),
        offset: 0,
        tabs: 0,
        projects: 0,
        views: Counter::new(0),
        input_start: input_start.clone(),
        samples: vec![],
        live,
    };
    let mut keys = Keymap::new();
    for id in [NewTab, PreviousProject] {
        let binding = id.definition();
        keys = keys.bind_when(
            &binding.keys[0].replace('-', "+"),
            "WorkspaceTabs",
            binding.id,
        );
    }
    let app = AppSpec::without_init("Muxy input", size, State::view)
        .with_state(state)
        .keymap(keys)
        .keyboard_dispatch(mode)
        .on_ime(State::ime)
        .font_smoothing(FontSmoothing::Off)
        .on_frame_stage(move |ev| {
            if ev.stage() == FrameStage::Input {
                input_start.set((ev.boundary() == StageBoundary::Begin).then(|| ev.at()));
            }
        });
    Ok((app, recv))
}

fn window() -> Result<()> {
    let option = match std::env::var("SPIKE_ALT").as_deref() {
        Ok("left") => OptionAsAlt::Left,
        Ok("right") => OptionAsAlt::Right,
        _ => OptionAsAlt::None,
    };
    let hidden = std::env::var_os("SPIKE_HIDE").is_some();
    let (app, recv) = app(KeyboardDispatch::Immediate, true, hidden, option, 2.0)?;
    let handle = app.handle();
    std::thread::spawn(move || {
        while let Ok(PtyEvent::Output(bytes)) = recv.recv() {
            handle.update(move |state, _| {
                if let Err(error) = state.echo(&bytes) {
                    let _ = writeln!(std::io::stderr(), "Echo failed {error}");
                }
            });
        }
    });
    app.try_run()?;
    Ok(())
}

fn main() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        #[cfg(feature = "tooling")]
        Some("headless") => headless::run(),
        Some("window") => window(),
        _ => Err("choose headless (requires tooling) or window".into()),
    }
}
