use std::cell::Cell;
use std::io::Write;
use std::time::Duration;

use muxy_client::RunGrid;
use muxy_protocol::{Cursor, CursorShape, Run, SavedScreen, Size, Style};
use rune::{
    App, AppSpec, Color, Cx, El, FrameStage, FrameStageEvent, Key, SharedWindowSpec, StageBoundary,
    WindowOptions, col, text,
};

use super::drawing::{self, Pane, Placement};
use super::macos::{BAR, title};

const SIZE: (f32, f32) = (388.0, 262.0);
const GRID: Size = Size { cols: 46, rows: 10 };

thread_local! {
    static ROOT_TICK: Cell<Option<u32>> = const { Cell::new(None) };
}

fn meter() -> impl FnMut(&FrameStageEvent) + Send {
    let mut start = None;
    move |event| {
        if event.stage() != FrameStage::View {
            return;
        }
        if event.boundary() == StageBoundary::Begin {
            ROOT_TICK.set(None);
            start = Some(event.at());
        } else if let (Some(begin), Some(tick)) = (start.take(), ROOT_TICK.take()) {
            let ns = event.at().duration_since(begin).as_nanos();
            let _ = writeln!(
                std::io::stdout(),
                "view {} {} {tick} {ns}",
                event.window().unwrap_or("main"),
                event.seq().unwrap_or_default()
            );
        }
    }
}

struct State {
    tick: u32,
    screen: RunGrid,
    pane: Pane,
}

impl State {
    fn new() -> Self {
        let mut screen = RunGrid::from_saved(SavedScreen {
            size: GRID,
            rows: Vec::new(),
            cursor: Cursor {
                shape: CursorShape::Bar,
                row: 0,
                col: 0,
                visible: false,
            },
            graphics: muxy_protocol::Graphics::default(),
            reason: None,
        });
        screen.rows.resize(usize::from(GRID.rows), Vec::new());
        let pane = Pane::new(&screen, drawing::Cell::new(12.0, 2.0, 0.0), None, |_| {
            Placement::Tracked
        });
        let mut state = Self {
            tick: 0,
            screen,
            pane,
        };
        state.advance();
        state
    }

    fn advance(&mut self) {
        self.tick += 1;
        for (row, line) in self.screen.rows.iter_mut().zip(0..u32::from(GRID.rows)) {
            let n = self.tick * u32::from(GRID.rows) + line;
            *row = vec![Run {
                text: format!("{n:06}  processing batch {n:06}  [ok]"),
                width: 37,
                style: Style::default(),
            }];
        }
        self.pane.update(&self.screen);
    }

    fn view(&self, cx: &mut Cx<Self>) -> El {
        ROOT_TICK.set(Some(self.tick));
        let key = cx.window_key().unwrap_or("main");
        let body = col().w_full().grow(1.0).center();
        let (heading, content) = if key == "main" {
            (
                "Terminal   /   Stream".to_owned(),
                body.child(self.pane.draw()),
            )
        } else {
            (
                format!("Terminal   /   {key}"),
                body.child(text("$  ▏").color(Color::srgb(0x74_e2_ac))),
            )
        };
        col()
            .instant_changes()
            .w_full()
            .h_full()
            .fill(Color::srgb(0x10_17_24))
            .child(title(&heading))
            .child(content)
    }
}

pub(super) fn run() -> Result<(), String> {
    let options = WindowOptions::default().min_size((320.0, 200.0));
    let mut spec = AppSpec::new("Muxy stream", SIZE, State::new, State::view);
    spec.on_key = Some(|_, event, tx| {
        if event.key == Key::Escape {
            tx.quit();
            return true;
        }
        false
    });
    let mut app = App::new(spec)
        .window_options(options.clone())
        .titlebar(BAR)
        .logical_position((32.0, 72.0))
        .on_frame_stage(meter());
    for (key, position) in [
        ("Idle 1", (446.0, 72.0)),
        ("Idle 2", (860.0, 72.0)),
        ("Idle 3", (32.0, 368.0)),
        ("Idle 4", (446.0, 368.0)),
    ] {
        app.shared_window(
            SharedWindowSpec::new(key, key, SIZE, State::view)
                .options(options.clone())
                .titlebar(BAR)
                .logical_position(position)
                .open_inactive()
                .on_frame_stage(meter()),
        );
    }
    let handle = app.handle();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        for local in [false, true] {
            for _ in 0..330 {
                std::thread::sleep(Duration::from_millis(40));
                handle.update(move |state, tx| {
                    state.advance();
                    if local {
                        tx.local_only();
                    }
                });
            }
        }
        std::thread::sleep(Duration::from_millis(500));
        handle.update(|state, _| state.advance());
        std::thread::sleep(Duration::from_secs(2));
        handle.quit();
    });
    app.try_run()
}
