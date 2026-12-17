use muxy_app_core::{
    PaneId,
    selection::cells,
    terminal::{HistoryRequest, SearchRequest},
};
use muxy_client::{ClientError, RunGrid};
use muxy_core::{shortcuts::ShortcutId as Id, tr};
use muxy_desktop_core::boot::{Update, Work};
use muxy_protocol::{
    ErrorCode, HistoryCursor, HistoryPage, Run, SearchMatch, SearchPage, SearchSource,
};
use muxy_ui_next::{FindBar, FindEvent, FindOptions, Kit};
use rune::{El, TextEdit};

use super::{Effect, Effects, Msg, PaneRuntime, Reply, S, TimerKey, Win, messages::Damage};
use crate::desktop::{Desktop, dispatch};

#[derive(Default)]
pub(crate) struct Find {
    edit: TextEdit,
    options: FindOptions,
    pattern: Option<regex::Regex>,
    matches: Vec<SearchMatch>,
    current: usize,
    total: u64,
    remaining: u64,
    pending: Option<HistoryRequest>,
    retry: bool,
    refresh: bool,
    reveal: bool,
    error: Option<String>,
}

impl Find {
    fn scan(&self, runs: &[Run], row: u64) -> Vec<SearchMatch> {
        let Some(pattern) = &self.pattern else {
            return vec![];
        };
        let fold = !self.options.regex && !self.options.case_sensitive;
        let mut text = String::new();
        let mut columns = Vec::new();
        for (range, value) in cells(runs) {
            if fold {
                text.extend(value.chars().flat_map(char::to_lowercase));
            } else {
                text.push_str(value);
            }
            columns.resize(text.len(), range);
        }
        let mut found = Vec::new();
        for m in pattern.find_iter(&text).filter(|m| !m.is_empty()) {
            let start = columns[m.start()].start;
            let end = columns[m.end() - 1].end;
            if start < end && found.last().is_none_or(|f: &SearchMatch| f.start != start) {
                found.push(SearchMatch { row, start, end });
            }
        }
        found.reverse();
        found
    }

    pub(crate) fn highlights(&self, grid: &RunGrid, index: usize) -> Vec<(SearchMatch, bool)> {
        if self.total != grid.history_total {
            return vec![];
        }
        let row = self.total.saturating_sub(grid.history.len() as u64) + index as u64;
        let start = self.matches.partition_point(|m| m.row > row);
        if self.matches.get(start).is_none_or(|m| m.row != row) {
            return vec![];
        }
        let runs = grid.content_row(index).unwrap_or_default();
        let mut current = self.scan(runs, row).into_iter().peekable();
        self.matches[start..]
            .iter()
            .take_while(|m| m.row == row)
            .enumerate()
            .filter_map(|(i, &m)| {
                while current.peek().is_some_and(|v| v.start > m.start) {
                    current.next();
                }
                (current.peek() == Some(&m)).then_some((m, self.current == start + i))
            })
            .collect()
    }

    fn regex_page(
        &mut self,
        page: HistoryPage,
        first: bool,
        screen: Option<&super::Screen>,
    ) -> SearchPage {
        let total_rows = page.total_rows;
        let mut matches = Vec::new();
        if first {
            self.remaining = total_rows;
            if let Some(screen) = page.screen {
                for row in screen.rows.iter().rev() {
                    matches.extend(self.scan(&row.runs, total_rows + u64::from(row.index)));
                }
            } else if let Some(super::Screen::Snapshot(grid)) = screen {
                for (i, runs) in grid.rows.iter().enumerate().rev() {
                    matches.extend(self.scan(runs, total_rows + i as u64));
                }
            }
        }
        for row in page.rows.iter().rev() {
            self.remaining = self.remaining.saturating_sub(1);
            matches.extend(self.scan(&row.runs, self.remaining));
        }
        SearchPage {
            matches,
            total_rows,
            next: page.next,
            scanned_rows: page.rows.len() as u64,
        }
    }

    fn counter(&self) -> String {
        if let Some(error) = &self.error {
            return error.clone();
        }
        let n = self.matches.len();
        let i = (self.current + 1).min(n);
        if self.pending.is_some() {
            tr!("%lld of %lld…", i, n).into()
        } else {
            tr!("%lld of %lld", i, n).into()
        }
    }

    pub(super) fn reset(&mut self) {
        self.matches.clear();
        self.pending = None;
        self.current = 0;
    }

    pub(super) fn accept(
        &mut self,
        first: bool,
        reply: Reply<SearchPage>,
    ) -> Option<HistoryCursor> {
        self.pending = None;
        match reply {
            Ok(page) if first || self.total == page.total_rows => {
                self.total = page.total_rows;
                self.matches.extend(page.matches);
                return page.next;
            }
            Ok(_)
            | Err(ClientError::Server(muxy_protocol::ErrorReply {
                code: ErrorCode::StaleHistoryCursor,
                ..
            })) => {
                self.reset();
                if !std::mem::replace(&mut self.retry, true) {
                    return Some(HistoryCursor(0));
                }
                self.error = Some(tr!("Output changed; search again").into());
            }
            Err(error) => {
                self.reset();
                self.error = Some(error.to_string());
            }
        }
        None
    }
}

impl PaneRuntime {
    pub(super) fn schedule_find(&mut self, id: PaneId, out: &mut Effects) {
        if let Some(f) = &mut self.find
            && f.error.is_none()
            && !f.edit.text.is_empty()
            && !std::mem::replace(&mut f.refresh, true)
        {
            out.push(Effect::Timer(
                TimerKey::Find(id),
                Some(std::time::Duration::from_millis(250)),
            ));
        }
    }
}

impl S {
    pub(super) fn find_shortcuts(&self) -> [&str; 3] {
        [Id::FindPrevious, Id::FindNext, Id::TerminalCloseFind].map(|key| {
            self.settings
                .keymap
                .binding(key.name())
                .map_or("", |k| k.as_str())
        })
    }

    pub(crate) fn find_bar(&self, id: PaneId, k: &Kit) -> Option<El> {
        let f = self.pane_runtime.get(&id)?.find.as_ref()?;
        let bar = FindBar {
            key: format!("find-{id}"),
            name: &tr!("Find in terminal…"),
            counter: f.counter(),
            options: Some(f.options),
            shortcuts: self.find_shortcuts(),
        };
        Some(bar.build(
            k,
            &f.edit,
            move |d: &mut Desktop| d.model.find_edit(id),
            move |d, event, tx| {
                if !matches!(event, FindEvent::Close) {
                    tx.focus(format!("find-{id}"), false);
                }
                dispatch(d, Msg::Find(id, event), tx);
            },
        ))
    }

    fn find_edit(&mut self, id: PaneId) -> &mut TextEdit {
        let p = self.pane_runtime.entry(id).or_default();
        &mut p.find.get_or_insert_default().edit
    }

    pub(super) fn open_find(&mut self, id: PaneId, out: &mut Effects) {
        if self
            .pane_runtime
            .get(&id)
            .is_some_and(PaneRuntime::scrollable)
        {
            let edit = self.find_edit(id);
            edit.set_selection(0, edit.text.len());
            out.extend([
                Effect::FocusField(format!("find-{id}")),
                Effect::RedrawShared,
            ]);
        }
    }

    pub(super) fn find(&mut self, id: PaneId, event: FindEvent, out: &mut Effects) {
        let Some(p) = self.pane_runtime.get_mut(&id) else {
            return;
        };
        let Some(f) = &mut p.find else { return };
        out.extend([Effect::RedrawShared, Effect::Rows(id, Damage::All)]);
        match event {
            FindEvent::Close => {
                p.find = None;
                out.push(Effect::Focus(Win::Main, id));
                return;
            }
            FindEvent::Step(previous) => {
                let n = f.matches.len();
                if n > 0 {
                    f.current = (f.current + if previous { n - 1 } else { 1 }) % n;
                    self.reveal_match(id, out);
                }
                return;
            }
            FindEvent::Case => f.options.case_sensitive = !f.options.case_sensitive,
            FindEvent::Regex => f.options.regex = !f.options.regex,
            FindEvent::Change => {}
        }
        f.refresh = false;
        f.error = None;
        f.reveal = true;
        f.retry = false;
        f.reset();
        if f.edit.text.is_empty() {
            return;
        }
        if muxy_protocol::validate_search(&f.edit.text, 1).is_err() {
            f.error = Some(tr!("Query is too long").into());
            return;
        }
        let query = &f.edit.text;
        let pattern = if f.options.regex {
            regex::RegexBuilder::new(query)
                .case_insensitive(!f.options.case_sensitive)
                .build()
        } else if f.options.case_sensitive {
            regex::Regex::new(&regex::escape(query))
        } else {
            let folded: String = query.chars().flat_map(char::to_lowercase).collect();
            regex::Regex::new(&regex::escape(&folded))
        };
        match pattern {
            Ok(re) => f.pattern = Some(re),
            Err(e) => {
                f.error = Some(e.to_string());
                return;
            }
        }
        self.request_page(id, HistoryCursor(0), true, out);
    }

    pub(super) fn refresh_find(&mut self, id: PaneId, out: &mut Effects) {
        let Some(p) = self.pane_runtime.get_mut(&id) else {
            return;
        };
        let Some(f) = p.find.as_mut().filter(|f| f.refresh && f.error.is_none()) else {
            return;
        };
        f.refresh = false;
        if p.scroll.view.is_some() {
            return;
        }
        if f.pending.is_some() {
            return p.schedule_find(id, out);
        }
        f.reset();
        f.retry = false;
        f.reveal = false;
        out.extend([Effect::RedrawShared, Effect::Rows(id, Damage::All)]);
        self.request_page(id, HistoryCursor(0), true, out);
    }

    pub(super) fn request_page(
        &mut self,
        id: PaneId,
        before: HistoryCursor,
        search: bool,
        out: &mut Effects,
    ) {
        let Some((server, session)) = self.state.pane_session(id) else {
            return;
        };
        let Some(owner) = self.servers.get(&server).filter(|s| s.ready()) else {
            return;
        };
        let Some(p) = self.pane_runtime.get_mut(&id).filter(|p| p.scrollable()) else {
            return;
        };
        let channel = p.live().map(|(_, c)| c);
        let request = HistoryRequest::new(before);
        let history = Work::History {
            pane: id,
            session,
            channel,
            request,
        };
        let work = if search {
            let Some(f) = &mut p.find else { return };
            f.pending = Some(request);
            if f.options.regex {
                history
            } else {
                let source = channel.map_or(SearchSource::Saved(session), SearchSource::Live);
                let request = SearchRequest {
                    token: request.token,
                    before,
                    query: f.edit.text.clone(),
                    ignore_case: !f.options.case_sensitive,
                };
                Work::Search {
                    pane: id,
                    source,
                    request,
                }
            }
        } else {
            p.scroll.pending = Some(request);
            history
        };
        out.push(owner.epoch(server).send(work));
    }

    pub(super) fn page_reply(
        &mut self,
        server: muxy_app_core::ServerId,
        id: PaneId,
        update: Update,
        out: &mut Effects,
    ) {
        if self.state.pane_server(id) != Some(server) {
            return;
        }
        let Some(pane) = self.pane_runtime.get_mut(&id).filter(|p| p.scrollable()) else {
            return;
        };
        let update = match update {
            Update::History {
                request, result, ..
            } if pane.scroll.pending == Some(request) => {
                return self.history(id, request, result, out);
            }
            other => other,
        };
        let Some(f) = &mut pane.find else { return };
        let Some(pending) = f.pending else { return };
        let first = pending.before.0 == 0;
        let result = match update {
            Update::Search {
                request, result, ..
            } if !f.options.regex && request.token == pending.token => result,
            Update::History {
                request, result, ..
            } if f.options.regex && request == pending => {
                result.map(|page| f.regex_page(page, first, pane.screen.as_ref()))
            }
            _ => return,
        };
        let next = f.accept(first, result);
        let reveal = !f.matches.is_empty() && std::mem::take(&mut f.reveal);
        if let Some(next) = next {
            self.request_page(id, next, true, out);
        }
        out.extend([Effect::RedrawShared, Effect::Rows(id, Damage::All)]);
        if reveal {
            self.reveal_match(id, out);
        }
    }

    #[allow(clippy::cast_precision_loss)]
    fn reveal_match(&mut self, id: PaneId, out: &mut Effects) {
        let p = &self.pane_runtime[&id];
        let (Some(grid), Some(f)) = (p.displayed(), &p.find) else {
            return;
        };
        let row = f.matches[f.current].row;
        let height = p.height();
        let start = p.start(grid);
        if grid
            .search_content_row(row, f.total)
            .is_some_and(|i| (start..start + height).contains(&i))
        {
            return;
        }
        let offset = f
            .total
            .saturating_add(grid.rows.len() as u64)
            .saturating_sub(row)
            .saturating_sub(height as u64 / 2);
        if p.scroll.view.is_some()
            && p.grid()
                .is_some_and(|g| g.history_total == f.total && grid.history_total != f.total)
        {
            self.bottom(id, out);
        }
        self.scroll_to(id, offset as f64, out);
    }
}
