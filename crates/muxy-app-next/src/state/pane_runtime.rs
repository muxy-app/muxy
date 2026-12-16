use muxy_app_core::PaneId;
use muxy_client::{AttachedTerminal, RunGrid};
use muxy_desktop_core::boot::Work;
use muxy_protocol::{ChannelId, ExitReason, ForegroundProcess, MetadataEvent, ServerPath, Size};

use super::{Effect, Epoch, Pending, Quitting, Request, S};

#[derive(Default)]
pub(super) struct PaneRuntime {
    pub completed: bool,
    pub screen: Option<Screen>,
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

impl S {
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
        effects: &mut Vec<Effect>,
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
            effects.push(epoch.send(work));
        }
    }

    pub(super) fn viewport(&mut self, id: PaneId, size: Size, effects: &mut Vec<Effect>) {
        if !self.visible_panes().contains(&id) {
            return;
        }
        let r = self.pane_runtime.entry(id).or_default();
        if r.viewport.replace(size) == Some(size) {
            return;
        }
        if let Some(Screen::Live(_, t)) = &mut r.screen {
            t.grid.resize(size);
            self.write(id, |c, _| Some(Work::Resize(c, size)), effects);
        } else {
            self.request_attach(id, size, effects);
        }
    }

    pub(super) fn sync_screens(&mut self, effects: &mut Vec<Effect>) {
        let visible = self.visible_panes();
        self.pane_runtime.retain(|&id, r| {
            if !visible.contains(&id) {
                if let Some((epoch, channel)) = r.live() {
                    effects.push(epoch.send(Work::Detach(channel)));
                    r.freeze();
                }
                r.exit = None;
                r.viewport = None;
            }
            self.state.pane(id).is_some()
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
                    effects.push(owner.send(Work::ReadSaved { pane, session }));
                }
            } else if r.live().is_none()
                && let Some(size) = r.viewport
            {
                effects.push(Effect::attach(pane, size));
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
        effects: &mut Vec<Effect>,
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
            MetadataEvent::ClipboardWrite(text) => return copy(text, effects),
            _ => return,
        }
        if let Some(directory) = &pane.directory {
            let title = muxy_app_core::title::derive(&pane.title, pane.process.as_ref(), directory);
            let _ = self.state.set_pane_title(id, title);
            effects.push(Effect::RedrawShared);
        }
    }
}

pub(super) fn copy(text: String, effects: &mut Vec<Effect>) {
    if !text.is_empty() && text.len() <= muxy_protocol::MAX_CLIPBOARD_TEXT {
        effects.push(Effect::Copy(text));
    }
}
