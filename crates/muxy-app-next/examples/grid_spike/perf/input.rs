use std::io::Write;

use muxy_protocol::ScreenFrame;
use muxy_terminal::Terminal;
use rune::{AppSpec, Color, Cx, El, FontSmoothing, Ime, Key, KeyEvent, Tx, el, text};

use super::{Cell, FPS, Panel, Result, SCALE, SIZE, stream};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Event {
    Typing,
    Focus,
    Preedit,
}

struct Input {
    panels: [Panel; 2],
    cell: Cell,
    event: Event,
    outside: bool,
    active: usize,
    echo: Option<ScreenFrame>,
    preedit: String,
}

impl Input {
    fn view(&self, _: &mut Cx<Self>) -> El {
        let (w, h) = self.panels[0].pane.size();
        let mut root = el().size(w * 2.0, h).instant_changes();
        for (i, panel) in self.panels.iter().enumerate() {
            let region = panel
                .pane
                .region
                .view(format!("grid-{i}"), move |s: &Self, _| {
                    let mut pane = s.panels[i].pane.draw();
                    if s.active == i {
                        pane = pane.border(1.0, Color::srgb(0x74_e2_ac));
                        if s.event == Event::Preedit {
                            let (x, y) = s.cursor();
                            pane = pane.child(
                                text(s.preedit.clone())
                                    .key("preedit")
                                    .absolute(x, y)
                                    .font(s.cell.style)
                                    .color(Color::WHITE),
                            );
                        }
                    }
                    if !s.outside {
                        pane = s.attach(pane, i);
                    }
                    pane
                })
                .size(w, h);
            let mut host = el()
                .size(w, h)
                .absolute(if i == 0 { 0.0 } else { w }, 0.0)
                .child(region);
            if self.outside {
                host = self.attach(host, i);
            }
            root = root.child(host);
        }
        root
    }

    fn cursor(&self) -> (f32, f32) {
        let cursor = self.panels[self.active].grid.cursor;
        (
            f32::from(cursor.col) * self.cell.width,
            f32::from(cursor.row) * self.cell.height,
        )
    }

    fn attach(&self, mut host: El, i: usize) -> El {
        if self.event == Event::Preedit && self.active == i {
            let (x, y) = self.cursor();
            host = host.child(el().absolute(x, y).size(1.0, self.cell.height).ime_cursor());
        }
        host.key(format!("focus-{i}")).focusable(true)
    }

    fn key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if matches!(ev.key, Key::Text(_))
            && let Some(frame) = self.echo.take()
        {
            self.panels[self.active].apply(&frame);
            tx.live_only();
            return true;
        }
        false
    }

    fn ime(&mut self, ev: &Ime, tx: &mut Tx) -> bool {
        if let Ime::Preedit(value, ..) = ev {
            self.preedit.clone_from(value);
            self.panels[self.active].pane.region.invalidate();
            tx.live_only();
            return true;
        }
        false
    }
}

fn measure(event: Event, outside: bool) -> Result<()> {
    let cell = Cell::new(11.0, SCALE, 0.0);
    let mut terminal = Terminal::new(SIZE, 0)?;
    terminal.feed(b"\r\n  $ ");
    let mut first = Panel::new(&mut terminal, cell)?;
    first.apply(&stream::frame(&mut terminal, 0)?);
    let (w, h) = first.pane.size();
    let size = (w * 2.0, h);
    let state = Input {
        panels: [first, Panel::new(&mut terminal, cell)?],
        cell,
        event,
        outside,
        active: 0,
        echo: None,
        preedit: String::new(),
    };
    let mut spec = AppSpec::without_init("Input", size, Input::view);
    spec.on_key = Some(Input::key);
    let app = spec
        .with_state(state)
        .font_smoothing(FontSmoothing::Off)
        .on_ime(Input::ime);
    let mut rt = app.headless_runtime(size, rune::Env::new(true, SCALE));
    rt.frame(0.0);
    rt.update(|_, tx| tx.focus("focus-0", false));
    rt.frame(0.0);
    let before = rt.retained_stats();
    let rebuilds = rt.stats.rebuilds;
    let commits = rt.stats.commits;
    let mut reasons = std::collections::BTreeMap::new();
    for tick in 1..=100 {
        let previous = rt.retained_stats();
        let value = if tick % 2 == 0 { "にほん" } else { "にほ" };
        match event {
            Event::Typing => {
                terminal.feed(b"x");
                let echo = stream::frame(&mut terminal, tick)?;
                if echo.rows.len() != 1 {
                    return Err("typing should change one row".into());
                }
                rt.state.echo = Some(echo);
                rt.key(KeyEvent::from(Key::Text("x".into())));
            }
            Event::Focus => {
                rt.update_retained(|s, tx| {
                    s.active = tick % 2;
                    tx.focus(format!("focus-{}", s.active), false);
                    for panel in &s.panels {
                        panel.pane.region.invalidate();
                    }
                });
            }
            Event::Preedit => rt.ime(Ime::Preedit(value.into(), None, Vec::new())),
        }
        rt.frame(1.0 / FPS);
        let expected = format!("focus-{}", rt.state.active);
        if rt.presented_focus_key() != Some(&expected)
            || rt.state.echo.is_some()
            || (event == Event::Preedit
                && (rt.state.preedit != value
                    || rt.ime_area().is_none()
                    || rt.find("preedit").is_none()))
        {
            return Err(format!(
                "lost {event:?} at {tick}: {:?}, {:?}",
                rt.presented_focus_key(),
                rt.ime_area()
            )
            .into());
        }
        let current = rt.retained_stats();
        if current.fallbacks > previous.fallbacks {
            *reasons
                .entry(format!("{:?}", current.last_fallback))
                .or_insert(0) += current.fallbacks - previous.fallbacks;
        }
    }
    let after = rt.retained_stats();
    writeln!(
        std::io::stdout(),
        "{event:?} outside={outside} commits={} splices={} regions={} rebuilds={} fallbacks={} {reasons:?}",
        rt.stats.commits - commits,
        after.splices - before.splices,
        after.regions_rebuilt - before.regions_rebuilt,
        rt.stats.rebuilds - rebuilds,
        after.fallbacks - before.fallbacks
    )?;
    Ok(())
}

pub(super) fn run() -> Result<()> {
    for event in [Event::Typing, Event::Focus, Event::Preedit] {
        measure(event, false)?;
        measure(event, true)?;
    }
    Ok(())
}
