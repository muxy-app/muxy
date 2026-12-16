use muxy_app_core::{AppState, PaneId};
use muxy_client::{AttachedTerminal, RunGrid};
use muxy_desktop_core::boot::Work;
use muxy_protocol::{ChannelId, ExitReason, ForegroundProcess, MetadataEvent, ServerPath, Size};

use super::messages::Damage;
use super::{Effect, Effects, Epoch, Pending, Quitting, Request, S, Win};

#[derive(Default)]
pub(super) struct PaneRuntime {
    pub completed: bool,
    pub screen: Option<Screen>,
    pub window: Option<Win>,
    pub viewport: Option<Size>,
    pub retained: bool,
    pub exit: Option<Result<Option<ExitReason>, ()>>,
    #[allow(dead_code, reason = "Terminal font zoom survives hidden snapshots")]
    pub zoom: Option<f32>,
    pub title: String,
    pub process: Option<ForegroundProcess>,
    pub directory: Option<ServerPath>,
    pub server_input: bool,
}

pub(super) enum Screen {
    Live(Epoch, AttachedTerminal),
    Snapshot(RunGrid),
}

impl PaneRuntime {
    pub(super) fn grid(&self) -> Option<&RunGrid> {
        Some(match self.screen.as_ref()? {
            Screen::Live(_, terminal) => &terminal.grid,
            Screen::Snapshot(grid) => grid,
        })
    }

    pub(super) fn live(&self) -> Option<(Epoch, ChannelId)> {
        match &self.screen {
            Some(Screen::Live(owner, t)) => Some((*owner, t.channel())),
            _ => None,
        }
    }

    pub(super) fn freeze(&mut self) {
        self.screen = self.screen.take().map(|screen| {
            Screen::Snapshot(match screen {
                Screen::Live(_, terminal) => terminal.grid,
                Screen::Snapshot(grid) => grid,
            })
        });
    }
}

fn host(state: &AppState, id: PaneId) -> Option<Win> {
    Some(match state.placed_pane(id)?.tab {
        None => Win::Quick,
        Some(tab) => match &tab.window {
            Some(w) if !w.is_floating() => Win::Tab(w.id),
            _ => Win::Main,
        },
    })
}

impl S {
    pub(super) fn set_screen(&mut self, id: PaneId, screen: Screen, out: &mut Effects) {
        let pane = self.pane_runtime.entry(id).or_default();
        pane.screen = Some(screen);
        pane.window = host(&self.state, id);
        out.push(Effect::Rows(id, Damage::All));
    }

    pub(super) fn size(&self, pane: PaneId) -> Size {
        self.pane_runtime
            .get(&pane)
            .and_then(|r| r.viewport)
            .unwrap_or(Size { cols: 80, rows: 24 })
    }

    pub(super) fn write(
        &self,
        id: PaneId,
        work: impl FnOnce(ChannelId, bool) -> Option<Work>,
        out: &mut Effects,
    ) {
        if self.quitting == Quitting::Idle
            && let Some(runtime) = self.pane_runtime.get(&id)
            && !runtime.retained
            && let Some((epoch, channel)) = runtime.live()
            && self
                .servers
                .get(&epoch.server)
                .is_some_and(|s| s.ready() && s.generation == epoch.generation)
            && let Some(work) = work(channel, runtime.server_input)
        {
            out.push(epoch.send(work));
        }
    }

    pub(super) fn viewport(&mut self, id: PaneId, size: Size, out: &mut Effects) {
        if !self.visible_panes().contains(&id) {
            return;
        }
        let r = self.pane_runtime.entry(id).or_default();
        if r.viewport.replace(size) == Some(size) {
            return;
        }
        if let Some(Screen::Live(_, t)) = &mut r.screen {
            t.grid.resize(size);
            out.push(Effect::Rows(id, Damage::All));
            self.write(id, |c, _| Some(Work::Resize(c, size)), out);
        } else {
            out.extend(self.request_attach(id, size));
        }
    }

    pub(super) fn sync_screens(&mut self, out: &mut Effects) {
        let visible = self.visible_panes();
        self.pane_runtime.retain(|&id, r| {
            if !visible.contains(&id) {
                if let Some((epoch, channel)) = r.live() {
                    out.push(epoch.send(Work::Detach(channel)));
                    r.freeze();
                }
                r.exit = None;
                r.viewport = None;
            }
            let window = host(&self.state, id);
            if window != r.window && r.screen.is_some() {
                r.window = window;
                out.push(Effect::Rows(id, Damage::All));
            }
            window.is_some()
        });
        if self.quitting != Quitting::Idle {
            return;
        }
        for pane in visible {
            if self.pending.contains_key(&pane) {
                continue;
            }
            let Some(r) = self.pane_runtime.get(&pane) else {
                continue;
            };
            if r.retained {
                if r.exit.is_none()
                    && let Some((id, session)) = self.state.pane_session(pane)
                    && let Some(server) = self
                        .servers
                        .get(&id)
                        .filter(|s| s.ready() && s.catalog.restore.is_none())
                {
                    let owner = server.epoch(id);
                    self.pending
                        .insert(pane, Pending::new(owner, Request::Saved(session)));
                    out.push(owner.send(Work::ReadSaved { pane, session }));
                }
            } else if r.live().is_none()
                && let Some(size) = r.viewport
            {
                out.push(Effect::attach(pane, size));
            }
        }
    }

    pub(super) fn channel(
        &mut self,
        epoch: Epoch,
        channel: ChannelId,
    ) -> Option<(PaneId, &mut PaneRuntime)> {
        self.pane_runtime
            .iter_mut()
            .find_map(|(&id, pane)| (pane.live() == Some((epoch, channel))).then_some((id, pane)))
    }

    pub(super) fn metadata(
        &mut self,
        epoch: Epoch,
        channel: ChannelId,
        event: MetadataEvent,
        out: &mut Effects,
    ) {
        let Some((id, pane)) = self.channel(epoch, channel) else {
            return;
        };
        let Some(Screen::Live(_, terminal)) = &mut pane.screen else {
            return;
        };
        match event {
            MetadataEvent::Title(title) => pane.title = title,
            MetadataEvent::Directory(directory) => pane.directory = Some(directory),
            MetadataEvent::ForegroundProcess { name, is_shell } => {
                pane.process = Some(ForegroundProcess { name, is_shell });
            }
            MetadataEvent::ScreenPrompts { seq, rows } => {
                return terminal.grid.screen_prompts(seq, rows);
            }
            MetadataEvent::Links { seq, rows } => return terminal.grid.links.replace(seq, rows),
            MetadataEvent::History { total_rows } => {
                terminal.grid.history_total = total_rows;
                terminal.grid.history_fresh = false;
                return;
            }
            MetadataEvent::ClipboardWrite(text) => return copy(text, out),
            _ => return,
        }
        if let Some(directory) = &pane.directory {
            let title = muxy_app_core::title::derive(&pane.title, pane.process.as_ref(), directory);
            let _ = self.state.set_pane_title(id, title);
            out.push(Effect::RedrawShared);
        }
    }
}

pub(super) fn copy(text: String, out: &mut Effects) {
    if !text.is_empty() && text.len() <= muxy_protocol::MAX_CLIPBOARD_TEXT {
        out.push(Effect::Copy(text));
    }
}
