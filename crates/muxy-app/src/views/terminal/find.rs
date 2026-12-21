use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use muxy_app_core::terminal::SearchRequest;
use muxy_client::{ClientError, RunGrid};
use muxy_protocol::{ErrorCode, HistoryCursor, SearchMatch, SearchPage};
use muxy_ui::controls::{Glyph, IconButton};
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{
    self, AppContext, Context, Entity, Focusable, IntoElement, Subscription, Window, px,
};
use muxy_ui::shortcuts::key_for;
use muxy_ui::task::after;
use muxy_ui::text_input::{InputEvent, InputStyle, TextInput};
use muxy_ui::theme::{Metrics, Theme};
use muxy_ui::{Align, BorderWidth, Cursor, Sides, Space, Stack, Style, TextStyle};

use super::pane::{PaneEvent, PaneState, TerminalPane};
use crate::l10n::{tr, tr_key};
use crate::views::workspace::{FindNext, FindPrevious};

static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);
const REFRESH: Duration = Duration::from_millis(250);

#[derive(Debug, Default)]
pub(crate) struct Results {
    pub(crate) query: String,
    pub(crate) ignore_case: bool,
    pub(crate) matches: Vec<SearchMatch>,
    pub(crate) total_rows: u64,
    pub(crate) current: Option<usize>,
    pub(crate) loading_history: bool,
    pub(crate) error: Option<String>,
    pending: Option<SearchRequest>,
    restarted: bool,
}

impl Results {
    fn clear(&mut self) {
        self.matches.clear();
        self.current = None;
        self.pending = None;
        self.loading_history = false;
        self.error = None;
    }

    fn request(&mut self, before: HistoryCursor) -> SearchRequest {
        let request = SearchRequest {
            token: NEXT_REQUEST.fetch_add(1, Ordering::Relaxed),
            query: self.query.clone(),
            ignore_case: self.ignore_case,
            before,
        };
        self.pending = Some(request.clone());
        request
    }

    pub(crate) fn restart(&mut self) -> Option<SearchRequest> {
        self.clear();
        self.restarted = false;
        if self.query.is_empty() {
            return None;
        }
        if self.query.len() > 256 {
            self.error = Some(tr!("Query is too long").into());
            return None;
        }
        Some(self.request(HistoryCursor(0)))
    }

    pub(crate) fn receive(
        &mut self,
        request: &SearchRequest,
        result: Result<SearchPage, ClientError>,
    ) -> Option<SearchRequest> {
        if self.pending.as_ref() != Some(request) {
            return None;
        }
        self.pending = None;
        match result {
            Ok(page) => {
                if request.before.0 != 0 && page.total_rows != self.total_rows {
                    return self.stale();
                }
                self.total_rows = page.total_rows;
                self.matches.extend(page.matches);
                if self.current.is_none() && !self.matches.is_empty() {
                    self.current = Some(0);
                }
                page.next.map(|next| self.request(next))
            }
            Err(ClientError::Server(error)) if error.code == ErrorCode::StaleHistoryCursor => {
                self.stale()
            }
            Err(error) => {
                self.clear();
                self.error = Some(error.to_string());
                None
            }
        }
    }

    fn stale(&mut self) -> Option<SearchRequest> {
        self.clear();
        if self.restarted {
            self.error = Some(tr!("Output changed; search again").into());
            return None;
        }
        self.restarted = true;
        Some(self.request(HistoryCursor(0)))
    }

    pub(crate) fn step(&mut self, previous: bool) {
        let count = self.matches.len();
        if count == 0 {
            return;
        }
        self.current = Some(match (self.current, previous) {
            (None, _) => 0,
            (Some(0), true) => count - 1,
            (Some(index), true) => index - 1,
            (Some(index), false) => (index + 1) % count,
        });
    }

    pub(crate) fn counter(&self) -> String {
        if let Some(error) = &self.error {
            return error.clone();
        }
        if self.loading_history {
            return tr!("Loading…").into();
        }
        let current = self.current.map_or(0, |index| index + 1);
        let total = self.matches.len();
        if self.pending.is_some() {
            tr!("%lld of %lld…", current, total).into()
        } else {
            tr!("%lld of %lld", current, total).into()
        }
    }

    pub(crate) fn highlights(&self, grid: &RunGrid, index: usize) -> Vec<(SearchMatch, bool)> {
        if grid.history_total != self.total_rows {
            return Vec::new();
        }
        let Some(row) = self
            .total_rows
            .checked_sub(grid.history.len() as u64)
            .and_then(|first| first.checked_add(index as u64))
        else {
            return Vec::new();
        };
        let start = self.matches.partition_point(|found| found.row > row);
        if self.matches.get(start).is_none_or(|found| found.row != row) {
            return Vec::new();
        }
        let cells = super::selection::cells(grid.content_row(index).unwrap_or_default());
        let query = self.ignore_case.then(|| {
            self.query
                .chars()
                .flat_map(char::to_lowercase)
                .collect::<String>()
        });
        let mut text = String::new();
        self.matches[start..]
            .iter()
            .take_while(|found| found.row == row)
            .enumerate()
            .filter(|(_, found)| {
                let first = cells.partition_point(|(columns, _)| columns.end <= found.start);
                let parts = cells[first..]
                    .iter()
                    .take_while(|(columns, _)| columns.start < found.end)
                    .map(|(_, text)| *text);
                text.clear();
                if let Some(query) = &query {
                    text.extend(parts.flat_map(str::chars).flat_map(char::to_lowercase));
                    text.contains(query)
                } else {
                    text.extend(parts);
                    text.contains(&self.query)
                }
            })
            .map(|(offset, found)| (*found, self.current == Some(start + offset)))
            .collect()
    }
}

pub(crate) struct Find {
    pub(crate) input: Entity<TextInput>,
    pub(crate) results: Results,
    theme: Rc<Theme>,
    metrics: Metrics,
    reveal_first: bool,
    _subscription: Subscription,
}

impl TerminalPane {
    pub(crate) fn open_find(
        &mut self,
        theme: &Rc<Theme>,
        metrics: Metrics,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.grid.is_none()
            || matches!(self.state, PaneState::Connecting | PaneState::Disconnected)
        {
            return;
        }
        if let Some(find) = &self.find {
            find.input.update(cx, TextInput::select_all_text);
            find.input.focus_handle(cx).focus(window, cx);
            return;
        }
        let input = cx.new(|cx| {
            TextInput::new(InputStyle::compact(theme, &metrics), cx)
                .with_placeholder_key(tr_key!("Find in terminal…"))
                .with_accessible_label(tr_key!("Find in terminal…"))
                .with_key_context(crate::shortcuts::TERMINAL_SEARCH_INPUT)
        });
        let subscription =
            cx.subscribe_in(
                &input,
                window,
                |pane, input, event, window, cx| match event {
                    InputEvent::Changed => {
                        if let Some(find) = &mut pane.find {
                            input.read(cx).text().clone_into(&mut find.results.query);
                        }
                        pane.find_query_changed(cx);
                    }
                    InputEvent::Submitted => pane.step_find(false, cx),
                    InputEvent::Cancelled => pane.close_find(window, cx),
                },
            );
        input.focus_handle(cx).focus(window, cx);
        self.find = Some(Find {
            input,
            results: Results {
                ignore_case: true,
                ..Results::default()
            },
            theme: Rc::clone(theme),
            metrics,
            reveal_first: false,
            _subscription: subscription,
        });
        cx.notify();
    }

    pub(crate) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find = None;
        self.find_refresh = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn update_find_appearance(
        &mut self,
        theme: &Rc<Theme>,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) {
        if let Some(find) = &mut self.find {
            find.theme = Rc::clone(theme);
            find.metrics = metrics;
            find.input.update(cx, |input, cx| {
                input.set_style(InputStyle::compact(theme, &metrics), cx);
            });
        }
    }

    pub(crate) fn restart_find(&mut self, cx: &mut Context<Self>) {
        if let Some(find) = &mut self.find {
            find.results.clear();
        } else {
            return;
        }
        self.find_refresh = None;
        self.schedule_find(false, cx);
    }

    pub(crate) fn refresh_find(&mut self, cx: &mut Context<Self>) {
        self.schedule_find(true, cx);
    }

    fn schedule_find(&mut self, live_only: bool, cx: &mut Context<Self>) {
        if self.find.is_none() {
            return;
        }
        if self.find_refresh.is_none() {
            self.find_refresh = Some(after(cx, REFRESH, move |pane, cx| {
                pane.find_refresh = None;
                if matches!(pane.state, PaneState::Connecting | PaneState::Disconnected)
                    || (live_only && pane.scroll.view.is_some())
                {
                    return;
                }
                if pane
                    .find
                    .as_ref()
                    .is_some_and(|find| find.results.pending.is_some())
                {
                    pane.schedule_find(live_only, cx);
                    return;
                }
                if let Some(request) = pane.find.as_mut().and_then(|find| find.results.restart()) {
                    cx.emit(PaneEvent::Search(request));
                }
                cx.notify();
            }));
        }
        cx.notify();
    }

    fn find_query_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(find) = &mut self.find {
            find.reveal_first = true;
        }
        if self.scroll.view.is_some() {
            let height = usize::from(self.viewport().map_or(24, |size| size.rows));
            let request = self.scroll.refresh(height);
            self.validate_selection();
            if let Some(request) = request {
                self.request_history(request, cx);
            }
        }
        self.find_refresh = None;
        if let Some(request) = self.find.as_mut().and_then(|find| find.results.restart()) {
            cx.emit(PaneEvent::Search(request));
        }
        cx.notify();
    }

    pub(crate) fn receive_search(
        &mut self,
        request: &SearchRequest,
        result: Result<SearchPage, ClientError>,
        cx: &mut Context<Self>,
    ) {
        let Some(find) = &mut self.find else {
            return;
        };
        let was_empty = find.results.current.is_none();
        if let Some(next) = find.results.receive(request, result) {
            cx.emit(PaneEvent::Search(next));
        }
        if was_empty && find.results.current.is_some() && find.reveal_first {
            find.reveal_first = false;
            self.reveal_match(cx);
        }
        cx.notify();
    }

    pub(crate) fn step_find(&mut self, previous: bool, cx: &mut Context<Self>) {
        if let Some(find) = &mut self.find {
            find.results.step(previous);
        }
        self.reveal_match(cx);
        cx.notify();
    }

    #[allow(clippy::cast_precision_loss)]
    pub(crate) fn reveal_match(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &self.find else {
            return;
        };
        let Some(found) = find
            .results
            .current
            .and_then(|index| find.results.matches.get(index))
            .copied()
        else {
            return;
        };
        let total = find.results.total_rows;
        let Some(grid) = self.displayed_grid() else {
            return;
        };
        let height = usize::from(self.viewport().unwrap_or(grid.size).rows);
        let start = self.visible_start(grid);
        if grid
            .search_content_row(found.row, total)
            .is_some_and(|index| (start..start + height).contains(&index))
        {
            if let Some(find) = &mut self.find {
                find.results.loading_history = false;
            }
            return;
        }
        let screen_rows = grid.rows.len() as u64;
        let offset = total
            .saturating_add(screen_rows)
            .saturating_sub(found.row)
            .saturating_sub(height as u64 / 2)
            .max(1);
        let Some(live) = &self.grid else {
            return;
        };
        if let Some(request) = self.scroll.move_to(offset as f64, live, height) {
            self.request_history(request, cx);
        }
        let loaded = self
            .displayed_grid()
            .and_then(|grid| grid.search_content_row(found.row, total))
            .is_some();
        if let Some(find) = &mut self.find {
            find.results.loading_history = !loaded;
        }
        self.validate_selection();
        self.scroll.revision = self.scroll.revision.wrapping_add(1);
    }
}

pub(crate) fn bar(
    pane: &TerminalPane,
    cx: &mut Context<TerminalPane>,
) -> Option<runtime::AnyElement> {
    let find = pane.find.as_ref()?;
    let theme = &find.theme;
    let metrics = find.metrics;
    let style = &Style::new(theme.clone(), metrics);
    let button = |id: &'static str, icon, tooltip: runtime::SharedString, shortcut| {
        IconButton::glyph(
            style,
            id,
            tooltip,
            Glyph::new(icon, metrics.icon_md()).colors(theme.fg_muted, theme.fg),
            metrics.control_medium(),
            shortcut,
        )
    };
    Some(
        Stack::new(style)
            .align(Align::Center)
            .id("terminal-find")
            .role(runtime::Role::Group)
            .accessibility_id("terminal-find")
            .label(tr!("Find in Terminal"))
            .test_selector(|| "terminal-find".into())
            .fixed()
            .gap(Space::S2)
            .padding(Space::S2)
            .background(theme.surface)
            .border_width(Sides::BOTTOM, BorderWidth::Hairline)
            .border_paint(theme.border)
            .stop_mouse_buttons()
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .child(
                Stack::block(style)
                    .flexible()
                    .min_width(px(0.0))
                    .padding_on(Sides::HORIZONTAL, Space::S2)
                    .child(find.input.clone()),
            )
            .child(
                Stack::block(style)
                    .max_width(metrics.scaled(140.0))
                    .truncate()
                    .text_style(TextStyle::CAPTION)
                    .text_paint(theme.fg_muted)
                    .child(muxy_ui::accessibility::label(
                        "find-counter",
                        find.results.counter(),
                    )),
            )
            .child(
                button(
                    "find-previous",
                    Icon::ChevronUp,
                    tr!("Previous match"),
                    key_for(&FindPrevious, cx),
                )
                .on_accessible_click(cx.listener(|pane, _, _, cx| pane.step_find(true, cx))),
            )
            .child(
                button(
                    "find-next",
                    Icon::ChevronDown,
                    tr!("Next match"),
                    key_for(&FindNext, cx),
                )
                .on_accessible_click(cx.listener(|pane, _, _, cx| pane.step_find(false, cx))),
            )
            .child(ignore_case_switch(find, cx))
            .child(
                button(
                    "find-close",
                    Icon::X,
                    tr!("Close search"),
                    key_for(&super::pane::CloseFind, cx),
                )
                .on_accessible_click(
                    cx.listener(|pane, _, window, cx| pane.close_find(window, cx)),
                ),
            )
            .into_any_element(),
    )
}

fn ignore_case_switch(find: &Find, cx: &mut Context<TerminalPane>) -> impl IntoElement {
    let theme = &find.theme;
    let style = &Style::new(theme.clone(), find.metrics);
    Stack::block(style)
        .id("find-ignore-case")
        .role(runtime::Role::Switch)
        .accessibility_id("find-ignore-case")
        .label(tr!("Ignore Case"))
        .toggled(if find.results.ignore_case {
            runtime::Toggled::True
        } else {
            runtime::Toggled::False
        })
        .test_selector(|| "find-ignore-case".into())
        .cursor(Cursor::PointingHand)
        .padding_on(Sides::HORIZONTAL, Space::S2)
        .text_style(TextStyle::BODY)
        .text_paint(if find.results.ignore_case {
            theme.accent
        } else {
            theme.fg_muted
        })
        .on_click(cx.listener(|pane, _, _, cx| {
            if let Some(find) = &mut pane.find {
                find.results.ignore_case = !find.results.ignore_case;
            }
            pane.find_query_changed(cx);
        }))
        .child("Aa")
}
