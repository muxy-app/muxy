use muxy_app_core::{AppState, PaneId};
use muxy_client::{AttachedTerminal, RunGrid};
use muxy_desktop_core::boot::Work;
use muxy_protocol::{ChannelId, ExitReason, ForegroundProcess, MetadataEvent, ServerPath, Size};

use super::input::Keyboard;
use super::messages::Damage;
use super::{Effect, Effects, Epoch, Pending, Quitting, Request, S, Win};
use crate::terminal::Frame;

#[derive(Default)]
pub(super) struct PaneRuntime {
    pub completed: bool,
    pub screen: Option<Screen>,
    pub window: Option<Win>,
    pub viewport: Option<Frame>,
    pub session_size: Option<Size>,
    pub blink: Option<bool>,
    pub retained: bool,
    pub exit: Option<Result<Option<ExitReason>, ()>>,
    pub zoom: Option<f32>,
    pub title: String,
    pub process: Option<ForegroundProcess>,
    pub directory: Option<ServerPath>,
    pub server_input: bool,
    pub keyboard: Keyboard,
    pub mouse: super::mouse::Mouse,
    pub history_before: Option<u64>,
    pub bar: super::scrollbar::Bar,
    pub glide: Option<super::scrollbar::Glide>,
    pub selection: Option<muxy_app_core::selection::Selection>,
    pub selection_rows: Vec<Option<muxy_app_core::selection::SelectedRow>>,
    pub drag: Option<super::selection::Drag>,
    pub link: Option<super::links::Hover>,
    pub find: Option<Box<super::find::Find>>,
    pub images: Option<Box<super::images::Images>>,
    pub scroll: super::scroll::Scroll,
    pub modes: Option<muxy_protocol::InputModes>,
}

pub(super) enum Screen {
    Live(Epoch, AttachedTerminal),
    Snapshot(RunGrid),
}

impl Screen {
    pub(super) fn grid(&self) -> &RunGrid {
        match self {
            Screen::Live(_, terminal) => &terminal.grid,
            Screen::Snapshot(grid) => grid,
        }
    }
}

impl PaneRuntime {
    pub(super) fn grid(&self) -> Option<&RunGrid> {
        self.screen.as_ref().map(Screen::grid)
    }

    pub(super) fn live(&self) -> Option<(Epoch, ChannelId)> {
        match &self.screen {
            Some(Screen::Live(owner, t)) => Some((*owner, t.channel())),
            _ => None,
        }
    }

    pub(super) fn freeze(&mut self) {
        self.stop_drag();
        self.keyboard = Keyboard::default();
        self.screen = self.screen.take().map(|screen| {
            Screen::Snapshot(match screen {
                Screen::Live(_, terminal) => terminal.grid,
                Screen::Snapshot(grid) => grid,
            })
        });
    }
}

pub(super) fn host(state: &AppState, id: PaneId) -> Option<Win> {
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
        pane.keyboard = Keyboard::default();
        pane.clear_selection();
        pane.link = None;
        pane.mouse = super::mouse::Mouse::default();
        pane.modes = None;
        pane.history_before = None;
        pane.glide = None;
        pane.bar = super::scrollbar::Bar::default();
        pane.scroll.reattach(
            pane.screen.as_ref().map(Screen::grid),
            &screen,
            self.terminal.options.scroll_on_output,
        );
        pane.images = None;
        pane.screen = Some(screen);
        pane.window = host(&self.state, id);
        if let Some(f) = &mut pane.find {
            f.reset();
        }
        pane.schedule_find(id, out);
        self.resolve_scroll(id, out);
    }

    pub(super) fn size(&self, pane: PaneId) -> Size {
        self.frame(pane)
            .map_or(Size { cols: 80, rows: 24 }, |f| f.size)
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

    pub(crate) fn live_grid(&self, id: PaneId) -> Option<&RunGrid> {
        let pane = self.pane_runtime.get(&id)?;
        pane.live()?;
        pane.grid()
    }

    pub(super) fn expire_bell(&mut self, id: PaneId, out: &mut Effects) {
        self.bells.remove(&id);
        out.push(Effect::RedrawShared);
    }

    pub(super) fn blink_cursor(&self, out: &mut Effects) {
        if self.blink.is_some() {
            self.cursor_opacity.set(1.0 - self.cursor_opacity.get());
            out.push(Effect::Timer(
                super::TimerKey::Cursor,
                Some(muxy_ui_next::theme::terminal::BLINK),
            ));
        }
    }

    pub(super) fn sync_blink(&mut self, out: &mut Effects) {
        let target = self
            .windows
            .get(&Win::Main)
            .and_then(super::WindowUi::focused_pane)
            .and_then(|id| {
                if self.scrolled(id) {
                    return None;
                }
                let grid = self.live_grid(id)?;
                let c = grid.cursor;
                let enabled = self.pane_runtime[&id]
                    .blink
                    .or(self.terminal.options.cursor_blink)
                    .unwrap_or(true);
                (enabled && c.visible && c.row < grid.size.rows && c.col < grid.size.cols)
                    .then_some((id, c))
            });
        if target != self.blink {
            self.blink = target;
            self.cursor_opacity.set(1.0);
            out.push(Effect::Timer(
                super::TimerKey::Cursor,
                target.map(|_| muxy_ui_next::theme::terminal::BLINK),
            ));
        }
    }

    pub(crate) fn header_text(&self, pane: &muxy_app_core::Pane) -> (String, Option<String>) {
        use muxy_app_core::title::{derive_for_header, directory_for_header};

        let Some(p) = self.pane_runtime.get(&pane.id) else {
            return (pane.title.clone(), None);
        };
        let Some(dir) = &p.directory else {
            return (pane.title.clone(), None);
        };
        let title = if p.process.is_some() || !p.title.trim().is_empty() {
            derive_for_header(&p.title, p.process.as_ref(), dir)
        } else {
            pane.title.clone()
        };
        let folder = directory_for_header(dir, self.state.pane_home(pane.id).as_deref())
            .filter(|s| !title.ends_with(s));
        (title, folder)
    }

    pub(crate) fn frame(&self, id: PaneId) -> Option<Frame> {
        self.pane_runtime.get(&id)?.viewport
    }

    pub(crate) fn font_size(&self, id: PaneId) -> f32 {
        self.pane_runtime
            .get(&id)
            .and_then(|r| r.zoom)
            .unwrap_or(self.terminal.font_size)
    }

    pub(super) fn viewport(&mut self, id: PaneId, frame: Frame, out: &mut Effects) {
        if !self.visible_panes().contains(&id) {
            return;
        }
        let r = self.pane_runtime.entry(id).or_default();
        let old = r.viewport.replace(frame);
        let resized = old.is_none_or(|f| f.size != frame.size);
        if r.live().is_some() {
            if resized {
                self.resize(id, frame.size, out);
            }
            if old.is_none_or(|f| f.cell != frame.cell) {
                self.write(id, |c, _| Some(Work::CellSize(c, frame.cell)), out);
            }
        } else if resized && matches!(r.exit, Some(Ok(_))) {
            self.resolve_scroll(id, out);
        } else if resized {
            out.extend(self.request_attach(id, frame.size));
        }
    }

    pub(super) fn reclaim_size(&mut self, id: PaneId, out: &mut Effects) {
        if let Some(r) = self.pane_runtime.get(&id)
            && !r.retained
            && let Some(frame) = r.viewport
            && r.session_size.is_some_and(|s| s != frame.size)
        {
            self.resize(id, frame.size, out);
        }
    }

    fn resize(&mut self, id: PaneId, size: Size, out: &mut Effects) {
        if let Some(r) = self.pane_runtime.get_mut(&id)
            && let Some(Screen::Live(_, t)) = &mut r.screen
        {
            r.session_size = Some(size);
            r.history_before = None;
            r.glide = None;
            r.scroll = super::scroll::Scroll::default();
            t.grid.resize(size);
            r.sync_images(id, self.frame_time, out);
            r.validate_selection();
            out.push(Effect::Rows(id, Damage::All));
            self.write(id, |c, _| Some(Work::Resize(c, size)), out);
        }
    }

    pub(super) fn sync_screens(&mut self, out: &mut Effects) {
        let visible = self.visible_panes();
        for win in self.windows.keys().copied().collect::<Vec<_>>() {
            if let Some(id) = self.windows[&win]
                .focused_pane()
                .filter(|id| !visible.contains(id))
            {
                self.focus_input(win, id, false, out);
            }
        }
        self.pane_runtime.retain(|&id, r| {
            if !visible.contains(&id) {
                if let Some((epoch, channel)) = r.live() {
                    out.push(epoch.send(Work::Detach(channel)));
                    r.freeze();
                }
                if r.scroll.wanted < 1.0 {
                    r.scroll = super::scroll::Scroll::default();
                }
                r.exit = None;
                if r.window != Some(Win::Quick) {
                    r.viewport = None;
                }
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
                && let Some(frame) = r.viewport
            {
                out.push(Effect::attach(pane, frame.size));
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
        let reporting = self.terminal.options.mouse_reporting;
        let Some((id, pane)) = self.channel(epoch, channel) else {
            return;
        };
        let Some(Screen::Live(_, terminal)) = &mut pane.screen else {
            return;
        };
        match event {
            MetadataEvent::CursorBlinking(enabled) => {
                pane.blink = Some(enabled);
                return;
            }
            MetadataEvent::Title(title) => pane.title = title,
            MetadataEvent::Directory(directory) => {
                pane.directory = Some(directory);
                if pane.link.take().is_some() {
                    out.push(Effect::Rows(id, Damage::Rows(vec![])));
                }
            }
            MetadataEvent::ForegroundProcess { name, is_shell } => {
                pane.process = Some(ForegroundProcess { name, is_shell });
            }
            MetadataEvent::ScreenPrompts { seq, rows } => {
                return terminal.grid.screen_prompts(seq, rows);
            }
            MetadataEvent::Links { seq, rows } => return terminal.grid.links.replace(seq, rows),
            MetadataEvent::History { total_rows } => {
                pane.history_before
                    .get_or_insert(terminal.grid.history_total);
                terminal.grid.history_total = total_rows;
                terminal.grid.history_fresh = false;
                return;
            }
            MetadataEvent::ClipboardWrite(text) => return copy(text, out),
            MetadataEvent::InputModes(modes) => {
                let previous = pane.modes.replace(modes);
                if previous != Some(modes) {
                    pane.mouse.modes_changed(modes.mouse_tracking);
                }
                let reset = reporting
                    && previous.is_some_and(|old| !old.mouse_tracking && !old.alternate_scroll)
                    && (modes.mouse_tracking || modes.alternate_scroll);
                if reset {
                    pane.clear_selection();
                    pane.bar = super::scrollbar::Bar::default();
                    out.push(Effect::Rows(id, Damage::Rows(Vec::new())));
                    self.bottom(id, out);
                }
                return;
            }
            MetadataEvent::Bell => {
                self.bells.insert(id);
                let expiry = std::time::Duration::from_millis(1250);
                out.push(Effect::Timer(super::TimerKey::Bell(id), Some(expiry)));
                out.push(Effect::RedrawShared);
                return;
            }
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
