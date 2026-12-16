use muxy_app_core::{PaneId, terminal::HistoryRequest};
use muxy_client::{ClientError, RunGrid};
use muxy_desktop_core::boot::Work;
use muxy_protocol::{ErrorCode, HistoryCursor, HistoryPage};

use super::{Effect, Effects, PaneRuntime, Reply, S, Screen, messages::Damage};

#[derive(Default)]
pub(super) struct Scroll {
    pub view: Option<RunGrid>,
    pub offset: f64,
    pub wanted: f64,
    pub pending: Option<HistoryRequest>,
    restarted: bool,
    pub prompt: Option<(Prompt, usize)>,
    pub output: Option<(isize, isize)>,
}

#[derive(Clone, Copy)]
pub(super) enum Prompt {
    Previous,
    Next,
    Output(Option<isize>),
}

#[allow(clippy::cast_precision_loss)]
pub(super) fn maximum(grid: &RunGrid, height: usize) -> f64 {
    (grid.history_total as f64 + grid.rows.len() as f64 - height as f64).max(0.0)
}

impl Scroll {
    pub(super) fn reattach(&mut self, previous: Option<&RunGrid>, screen: &Screen, follow: bool) {
        if let Screen::Live(_, t) = screen
            && self.view.as_ref().is_some_and(|v| v.size == t.grid.size)
            && (!follow
                || previous.is_some_and(|g| {
                    g.rows == t.grid.rows
                        && g.cursor == t.grid.cursor
                        && g.history_total == t.grid.history_total
                }))
        {
            self.pending = None;
            self.restarted = false;
            self.prompt = None;
        } else {
            *self = Self::default();
        }
    }

    pub(super) fn move_to(&mut self, live: &RunGrid, rows: f64) {
        self.prompt = None;
        self.output = None;
        if rows <= 0.0 {
            *self = Self::default();
            return;
        }
        self.freeze(live);
        self.wanted = rows;
    }

    pub(super) fn cancel_prompt(&mut self) {
        self.prompt = None;
        self.output = None;
    }

    fn freeze(&mut self, live: &RunGrid) {
        if self.pending.is_none() {
            self.restarted = false;
        }
        self.view.get_or_insert_with(|| {
            let mut view = live.clone();
            if !view.history_fresh {
                view.clear_history();
            }
            view
        });
    }

    pub(super) fn jump(&mut self, live: &RunGrid, operation: Prompt, anchor: usize) {
        let grid = self.view.as_ref().unwrap_or(live);
        self.prompt = Some((operation, grid.history.len() + grid.rows.len() - anchor));
        self.output = None;
        self.freeze(live);
    }

    #[allow(clippy::cast_precision_loss)]
    pub(super) fn resolve(&mut self, height: usize) -> Option<HistoryCursor> {
        let view = self.view.as_ref()?;
        if !view.history_fresh {
            return Some(HistoryCursor(0));
        }
        let count = view.history.len() + view.rows.len();
        let loaded = count.saturating_sub(height);
        if let Some((operation, distance)) = self.prompt {
            let row = count
                .checked_sub(distance)
                .and_then(|anchor| match operation {
                    Prompt::Previous | Prompt::Output(None) => {
                        view.prompts.range(..anchor).next_back()
                    }
                    Prompt::Next => view.prompts.range(anchor + 1..).next(),
                    Prompt::Output(Some(_)) => view.prompts.range(..=anchor).next_back(),
                })
                .copied();
            if row.is_none() && !matches!(operation, Prompt::Next) && view.history_cursor.is_some()
            {
                return view.history_cursor;
            }
            self.prompt = None;
            match (operation, row) {
                (Prompt::Output(_), Some(start)) => {
                    let end = view
                        .prompts
                        .range(start + 1..)
                        .next()
                        .copied()
                        .unwrap_or(view.history.len() + usize::from(view.cursor.row) + 1);
                    if end > start + 1 {
                        let above = isize::try_from(view.history.len()).ok()?;
                        self.output = Some((
                            isize::try_from(start + 1).ok()? - above,
                            isize::try_from(end - 1).ok()? - above,
                        ));
                        return None;
                    }
                }
                (_, Some(row)) => self.wanted = loaded.saturating_sub(row) as f64,
                (Prompt::Next, None) => self.wanted = 0.0,
                _ => {}
            }
        }
        self.wanted = self.wanted.min(maximum(view, height));
        self.offset = self.wanted.min(loaded as f64);
        if view.history_cursor.is_none() {
            self.wanted = self.offset;
        }
        if self.wanted == 0.0 {
            *self = Self::default();
            return None;
        }
        if self.offset >= loaded as f64 {
            view.history_cursor
        } else {
            None
        }
    }

    pub(super) fn receive(&mut self, before: HistoryCursor, result: Reply<HistoryPage>) -> bool {
        let Some(view) = &mut self.view else {
            return false;
        };
        match result {
            Ok(page) if before.0 == 0 => {
                if self.prompt.is_some()
                    && !(view.history_total == page.total_rows
                        && page.screen.as_ref().is_some_and(|s| {
                            s.size == view.size
                                && s.cursor == view.cursor
                                && s.rows.iter().map(|r| &r.runs).eq(&view.rows)
                        }))
                {
                    self.prompt = None;
                }
                view.replace_history(page);
            }
            Ok(page) => view.fetch_older(page),
            Err(ClientError::Server(e))
                if e.code == ErrorCode::StaleHistoryCursor && before.0 != 0 && !self.restarted =>
            {
                self.restarted = true;
                self.prompt = None;
                view.clear_history();
                self.offset = 0.0;
            }
            Err(_) => {
                self.prompt = None;
                if before.0 == 0 {
                    *self = Self::default();
                }
                return false;
            }
        }
        true
    }
}

impl PaneRuntime {
    pub(super) fn displayed(&self) -> Option<&RunGrid> {
        self.scroll.view.as_ref().or_else(|| self.grid())
    }

    pub(super) fn height(&self) -> usize {
        usize::from(
            self.viewport
                .map_or_else(|| self.grid().map_or(0, |g| g.size.rows), |f| f.size.rows),
        )
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(super) fn start(&self, grid: &RunGrid) -> usize {
        if self.scroll.view.is_none() && self.live().is_some() {
            return grid.history.len();
        }
        (grid.history.len() + grid.rows.len())
            .saturating_sub(self.height())
            .saturating_sub(self.scroll.offset.ceil() as usize)
    }

    pub(super) fn scrollable(&self) -> bool {
        self.viewport.is_some() && (self.live().is_some() || matches!(self.exit, Some(Ok(_))))
    }
}

impl S {
    pub(crate) fn scrolled(&self, id: PaneId) -> bool {
        self.pane_runtime
            .get(&id)
            .is_some_and(|p| p.scroll.view.is_some())
    }

    pub(super) fn scroll_to(&mut self, id: PaneId, rows: f64, out: &mut Effects) {
        let Some(pane) = self.pane_runtime.get_mut(&id).filter(|p| p.scrollable()) else {
            return;
        };
        let Some(screen) = &pane.screen else { return };
        pane.glide = None;
        pane.scroll.move_to(screen.grid(), rows);
        pane.reveal(id, out);
        self.resolve_scroll(id, out);
    }

    pub(super) fn jump(&mut self, id: PaneId, operation: Prompt, out: &mut Effects) {
        let Some(pane) = self.pane_runtime.get_mut(&id).filter(|p| p.scrollable()) else {
            return;
        };
        let Some(grid) = pane.displayed() else { return };
        let anchor = match operation {
            Prompt::Output(row) => {
                if pane.live().is_none() {
                    return;
                }
                let Some(index) = grid
                    .history
                    .len()
                    .checked_add_signed(
                        row.unwrap_or_else(|| isize::try_from(grid.cursor.row).unwrap_or_default()),
                    )
                    .filter(|&i| i < grid.history.len() + grid.rows.len())
                else {
                    return;
                };
                index
            }
            _ => pane.start(grid),
        };
        if let Some(screen) = &pane.screen {
            pane.glide = None;
            pane.scroll.jump(screen.grid(), operation, anchor);
            pane.reveal(id, out);
            self.resolve_scroll(id, out);
        }
    }

    pub(super) fn bottom(&mut self, id: PaneId, out: &mut Effects) {
        if let Some(pane) = self.pane_runtime.get_mut(&id)
            && (pane.glide.take().is_some() || pane.scroll.view.is_some())
        {
            pane.scroll = Scroll::default();
            pane.validate_selection();
            out.push(Effect::Rows(id, Damage::All));
        }
    }

    pub(super) fn resolve_scroll(&mut self, id: PaneId, out: &mut Effects) {
        out.push(Effect::Rows(id, Damage::All));
        let Some(pane) = self.pane_runtime.get_mut(&id).filter(|p| p.scrollable()) else {
            return;
        };
        let before =
            if matches!(pane.exit, Some(Ok(_))) && pane.grid().is_some_and(|g| !g.history_fresh) {
                Some(HistoryCursor(0))
            } else {
                pane.scroll.resolve(pane.height())
            };
        if let Some((start, end)) = pane.scroll.output.take() {
            pane.select_lines(start, end);
            pane.reveal(id, out);
        }
        pane.validate_selection();
        if let Some(before) = before
            && pane.scroll.pending.is_none()
            && let Some((server, session)) = self.state.pane_session(id)
            && let Some(owner) = self.servers.get(&server).filter(|s| s.ready())
        {
            let request = HistoryRequest::new(before);
            pane.scroll.pending = Some(request);
            let channel = pane.live().map(|(_, c)| c);
            out.push(owner.epoch(server).send(Work::History {
                pane: id,
                session,
                channel,
                request,
            }));
        }
    }

    pub(super) fn history(
        &mut self,
        server: muxy_app_core::ServerId,
        id: PaneId,
        request: HistoryRequest,
        result: Reply<HistoryPage>,
        out: &mut Effects,
    ) {
        if self.state.pane_server(id) != Some(server) {
            return;
        }
        let Some(pane) = self
            .pane_runtime
            .get_mut(&id)
            .filter(|p| p.scrollable() && p.scroll.pending == Some(request))
        else {
            return;
        };
        pane.scroll.pending = None;
        if request.before.0 == 0
            && let Some(Screen::Snapshot(grid)) = &mut pane.screen
            && let Ok(page) = &result
        {
            grid.replace_history(page.clone());
        }
        if pane.scroll.receive(request.before, result) {
            self.resolve_scroll(id, out);
            self.extend_drag(id, out);
        } else {
            pane.stop_drag();
            pane.validate_selection();
            out.push(Effect::Rows(id, Damage::All));
        }
    }
}
