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

fn scan(pattern: &regex::Regex, runs: &[Run], row: u64) -> Vec<SearchMatch> {
    let mut text = String::new();
    let mut columns = Vec::new();
    for (range, value) in cells(runs) {
        text.push_str(value);
        columns.extend(std::iter::repeat_n(range, value.len()));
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

impl Find {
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
        let actual = self.pattern.as_ref().map(|p| scan(p, runs, row));
        self.matches[start..]
            .iter()
            .take_while(|m| m.row == row)
            .enumerate()
            .filter_map(|(i, &m)| {
                let valid = if let Some(matches) = &actual {
                    matches.contains(&m)
                } else {
                    let text: String = cells(runs)
                        .take_while(|(c, _)| c.start < m.end)
                        .filter(|(c, _)| c.end > m.start)
                        .map(|(_, s)| s)
                        .collect();
                    if self.options.case_sensitive {
                        text.contains(&self.edit.text)
                    } else {
                        let fold =
                            |s: &str| s.chars().flat_map(char::to_lowercase).collect::<String>();
                        fold(&text).contains(&fold(&self.edit.text))
                    }
                };
                valid.then_some((m, self.current == start + i))
            })
            .collect()
    }

    fn regex_page(&mut self, page: HistoryPage) -> SearchPage {
        let total_rows = page.total_rows;
        let mut matches = Vec::new();
        if let Some(pattern) = &self.pattern {
            if let Some(screen) = page.screen {
                for row in screen.rows.iter().rev() {
                    matches.extend(scan(pattern, &row.runs, total_rows + u64::from(row.index)));
                }
            }
            for row in page.rows.iter().rev() {
                self.remaining = self.remaining.saturating_sub(1);
                matches.extend(scan(pattern, &row.runs, self.remaining));
            }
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
        self.error = None;
    }

    fn accept(&mut self, first: bool, result: Reply<SearchPage>) -> Option<HistoryCursor> {
        self.pending = None;
        match result {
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
    pub(crate) fn find_bar(&self, id: PaneId, k: &Kit) -> Option<El> {
        let f = self.pane_runtime.get(&id)?.find.as_ref()?;
        let keys = [Id::FindPrevious, Id::FindNext, Id::TerminalCloseFind].map(|key| {
            self.settings
                .keymap
                .binding(key.name())
                .map_or("", |k| k.as_str())
        });
        Some(
            FindBar {
                key: format!("find-{id}"),
                name: &tr!("Find in terminal…"),
                counter: f.counter(),
                options: Some(f.options),
                shortcuts: keys,
            }
            .build(
                k,
                &f.edit,
                move |d: &mut Desktop| {
                    &mut d
                        .model
                        .pane_runtime
                        .entry(id)
                        .or_default()
                        .find
                        .get_or_insert_with(Default::default)
                        .edit
                },
                move |d, event, tx| {
                    if !matches!(event, FindEvent::Close) {
                        tx.focus(format!("find-{id}"), false);
                    }
                    dispatch(d, Msg::Find(id, event), tx);
                },
            ),
        )
    }

    pub(super) fn open_find(&mut self, id: PaneId, out: &mut Effects) {
        if let Some(p) = self.pane_runtime.get_mut(&id).filter(|p| p.scrollable()) {
            let edit = &mut p.find.get_or_insert_with(Default::default).edit;
            edit.set_selection(0, edit.text.len());
            out.extend([Effect::FocusFind(id), Effect::RedrawShared]);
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
        f.pattern = None;
        if f.options.regex {
            match regex::RegexBuilder::new(&f.edit.text)
                .case_insensitive(!f.options.case_sensitive)
                .build()
            {
                Ok(re) => f.pattern = Some(re),
                Err(e) => {
                    f.error = Some(e.to_string());
                    return;
                }
            }
        }
        self.search(id, HistoryCursor(0), out);
    }

    pub(super) fn refresh_find(&mut self, id: PaneId, out: &mut Effects) {
        let Some(p) = self.pane_runtime.get_mut(&id) else {
            return;
        };
        let Some(f) = p.find.as_mut().filter(|f| f.refresh) else {
            return;
        };
        f.refresh = false;
        if p.scroll.view.is_some() {
            return;
        }
        if f.pending.is_some() {
            return p.schedule_find(id, out);
        }
        if f.error.is_none() {
            f.reset();
            f.retry = false;
            f.reveal = false;
            out.extend([Effect::RedrawShared, Effect::Rows(id, Damage::All)]);
            self.search(id, HistoryCursor(0), out);
        }
    }

    fn search(&mut self, id: PaneId, before: HistoryCursor, out: &mut Effects) {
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
        let Some(f) = &mut p.find else { return };
        let request = HistoryRequest::new(before);
        f.pending = Some(request);
        out.push(owner.epoch(server).send(if f.options.regex {
            Work::History {
                pane: id,
                session,
                channel,
                request,
            }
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
        }));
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
        let pending = pane.find.as_mut().and_then(|f| Some((f.pending?, f)));
        let (f, first, result) = match (update, pending) {
            (
                Update::Search {
                    request, result, ..
                },
                Some((r, f)),
            ) if !f.options.regex && request.token == r.token => (f, r.before.0 == 0, result),
            (
                Update::History {
                    request, result, ..
                },
                Some((r, f)),
            ) if f.options.regex && request == r => {
                let first = r.before.0 == 0;
                let result = result.map(|page| {
                    if first {
                        f.remaining = page.total_rows;
                    }
                    f.regex_page(page)
                });
                (f, first, result)
            }
            (
                Update::History {
                    request, result, ..
                },
                _,
            ) => return self.history(server, id, request, result, out),
            _ => return,
        };
        let next = f.accept(first, result);
        let reveal = !f.matches.is_empty() && std::mem::take(&mut f.reveal);
        if let Some(next) = next {
            self.search(id, next, out);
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

#[cfg(test)]
#[allow(clippy::expect_used, reason = "Test pattern")]
#[test]
fn regex_uses_cell_boundaries_and_newest_first_order() {
    let pattern = regex::Regex::new("界|a[0-9]").expect("valid regex");
    let run = |text: &str, width| Run {
        text: text.into(),
        width,
        style: muxy_protocol::Style::default(),
    };
    let hits = scan(&pattern, &[run("界", 2), run(" A1 a2", 6)], 42);
    assert_eq!(
        hits.iter().map(|m| m.start..m.end).collect::<Vec<_>>(),
        [6..8, 0..2]
    );
}
