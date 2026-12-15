use std::io::Write;
use std::path::Path;
use std::sync::mpsc::Receiver;

use muxy_client::{Client, ClientEvent};
use muxy_protocol::{ChannelId, SessionId};
use rune::{
    AppHandle, AppSpec, Color, Cx, El, FontSmoothing, FrameOutcome, Titlebar, el, row, text,
};

use super::{Cell, Panel, Result, grid_side};

const SIZE: (f32, f32) = (1120.0, 660.0);
const BAR: Titlebar = Titlebar::new(32.0).traffic_lights(9.0, 9.0);

struct Window {
    panels: Vec<Panel>,
    side: u16,
}

impl Window {
    fn view(&self, cx: &mut Cx<Self>) -> El {
        let (width, height) = cx.window_size();
        let w = width / f32::from(self.side);
        let h = (height - BAR.height()) / f32::from(self.side);
        let mut root = el()
            .size(width, height)
            .instant_changes()
            .fill(Color::srgb(0x24_36_51))
            .child(
                row()
                    .size(width, BAR.height())
                    .center()
                    .window_drag()
                    .child(text("Muxy  /  Rune grid").color(Color::WHITE)),
            );
        for (i, panel) in (0_u16..).zip(&self.panels) {
            let (pw, ph) = panel.pane.size();
            let x = f32::from(i % self.side) * w;
            let y = f32::from(i / self.side) * h + BAR.height();
            let region = panel
                .pane
                .region
                .view(format!("pane-{i}"), move |s: &Self, _| {
                    s.panels[usize::from(i)].pane.draw()
                });
            root = root.child(
                el().absolute(x, y)
                    .size(w - 1.0, h - 1.0)
                    .center()
                    .fill(Color::srgb(0x10_17_24))
                    .child(region.size(pw, ph)),
            );
        }
        root
    }

    fn run(self, source: Option<(Client, Receiver<ClientEvent>)>) -> Result<()> {
        let app = AppSpec::without_init("Grid spike", SIZE, Self::view)
            .with_state(self)
            .titlebar(BAR)
            .font_smoothing(FontSmoothing::Off)
            .on_frame_encoded(|frame| {
                if frame.outcome() == FrameOutcome::Drawn
                    && let (Some(update), Some(encode)) = (frame.update_ms(), frame.encode_ms())
                {
                    let _ = writeln!(std::io::stdout(), "frame {} {update} {encode}", frame.seq());
                }
            });
        if let Some((client, events)) = source {
            let handle = app.handle();
            std::thread::spawn(move || receive(&handle, &client, events));
        }
        app.try_run()?;
        Ok(())
    }
}

fn receive(handle: &AppHandle<Window>, client: &Client, events: Receiver<ClientEvent>) {
    let mut channels: Vec<ChannelId> = Vec::new();
    for event in events {
        match event {
            ClientEvent::Attached {
                attachment,
                session,
                ..
            } => {
                channels.push(attachment.terminal.channel());
                let grid = attachment.terminal.grid;
                let _ = writeln!(
                    std::io::stdout(),
                    "session {} {} {}",
                    session.get(),
                    grid.size.cols,
                    grid.size.rows
                );
                handle.update(move |state, _| {
                    let cell = Cell::new(11.0, 2.0, 0.0);
                    state.panels.push(Panel::from_grid(grid, cell));
                });
            }
            ClientEvent::Frame { channel, frame } => {
                let Some(i) = channels.iter().position(|&id| id == channel) else {
                    break;
                };
                let client = client.clone();
                handle.update_if(move |state, tx| {
                    state.panels[i].apply(&frame);
                    if client.ack(channel, frame.seq).is_err() {
                        tx.quit();
                    }
                    false
                });
            }
            ClientEvent::Disconnected | ClientEvent::SessionEnded { .. } => break,
            _ => {}
        }
    }
    handle.quit();
}

pub(super) fn run() -> Result<()> {
    let mut args = std::env::args().skip(2);
    let socket = args.next().ok_or("use window SOCKET SESSION_ID ...")?;
    let side = grid_side(args.len())?;
    let client = Client::connect(Path::new(&socket))?;
    let events = client.events().ok_or("no session events")?;
    for id in args {
        let session = SessionId::new(id.parse()?).ok_or("invalid session ID")?;
        client.attach_without_resize(session.get(), session)?;
    }
    Window {
        panels: Vec::new(),
        side,
    }
    .run(Some((client, events)))
}

#[cfg(feature = "tooling")]
pub(super) fn preview() -> Result<()> {
    let grid = crate::fixtures::sample()?;
    let cell = Cell::new(11.0, 2.0, 0.0);
    let panels = (0..4)
        .map(|_| Panel::from_grid(grid.clone(), cell))
        .collect();
    Window { panels, side: 2 }.run(None)
}
