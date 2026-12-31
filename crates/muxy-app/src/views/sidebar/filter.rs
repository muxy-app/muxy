use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use muxy_app_core::{Project, ProjectId, ProjectStatus, ServerId, TabId};
use muxy_ui::motion::VisibilityMotion;
use muxy_ui::runtime::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, FluentBuilder, FocusHandle,
    Focusable, FontWeight, IntoElement, Keystroke, MouseButton, Pixels, Point, Role, Subscription,
    Window,
};
use muxy_ui::text_input::{InputEvent, InputStyle, TextInput};
use muxy_ui::{
    Align, Identified, Justify, Length, LiveRegion, Measure, Paint, Radius, ScrollState, Sides,
    Space, Span, Stack, Text, TextStyle,
    icon::Icon,
    navigation::{self, State},
};

use crate::l10n::{tr, tr_key};
use crate::model::AppModel;
use crate::model::tab_list::TabListRow;
use muxy_core::shortcuts::ShortcutId;

const GROW: Duration = Duration::from_millis(180);

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Words(Vec<String>);

impl Words {
    pub(crate) fn new(text: &str) -> Self {
        Self(text.split_whitespace().map(str::to_lowercase).collect())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn hit(&self, text: &str) -> bool {
        let text = text.to_lowercase();
        self.0.iter().all(|word| text.contains(word))
    }

    fn found_in(&self, text: &str) -> Vec<Range<usize>> {
        let mut lower = String::with_capacity(text.len());
        let mut origin = Vec::with_capacity(text.len());
        for (start, character) in text.char_indices() {
            let range = start..start + character.len_utf8();
            for character in character.to_lowercase() {
                lower.push(character);
                origin.resize(lower.len(), range.clone());
            }
        }
        let mut found: Vec<Range<usize>> = self
            .0
            .iter()
            .flat_map(|word| lower.match_indices(word.as_str()))
            .map(|(start, word)| origin[start].start..origin[start + word.len() - 1].end)
            .collect();
        found.sort_by_key(|range| range.start);
        found.into_iter().fold(Vec::new(), |mut merged, range| {
            match merged.last_mut() {
                Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
                _ => merged.push(range),
            }
            merged
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ListRow {
    Project(ProjectId),
    Worktree(ProjectId),
    Tab(TabId),
    Server(ServerId),
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ListFocus {
    first: Option<ListRow>,
    row: Option<ListRow>,
}

impl ListFocus {
    pub(crate) fn highlights(self, row: ListRow) -> bool {
        self.first == Some(row)
    }

    pub(crate) fn holds(self, row: ListRow) -> bool {
        self.row == Some(row)
    }
}

pub(crate) struct SidebarFilter {
    pub(crate) focus: FocusHandle,
    pub(crate) scroll: ScrollState,
    input: Option<Entity<TextInput>>,
    subscription: Option<Subscription>,
    words: Words,
    open: bool,
    widens: bool,
    reveals: bool,
    motion: Option<VisibilityMotion>,
    selected: Option<ListRow>,
    anchor: Rc<Cell<Option<Bounds<Pixels>>>>,
    shown: Option<(Option<ProjectId>, Option<TabId>)>,
}

impl SidebarFilter {
    pub(crate) fn new(cx: &Context<AppModel>) -> Self {
        Self {
            focus: cx.focus_handle(),
            scroll: ScrollState::new(),
            input: None,
            subscription: None,
            words: Words::default(),
            open: false,
            widens: false,
            reveals: false,
            motion: None,
            selected: None,
            anchor: Rc::default(),
            shown: None,
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn active(&self) -> bool {
        !self.words.is_empty()
    }

    pub(crate) fn matches(&self, text: &str) -> bool {
        self.words.hit(text)
    }

    fn typing(&self, window: &Window, cx: &Context<AppModel>) -> bool {
        self.input
            .as_ref()
            .is_some_and(|input| input.focus_handle(cx).is_focused(window))
    }
}

impl AppModel {
    pub(crate) fn sidebar_wide(&self) -> bool {
        self.appearance.sidebar_expanded
            || self.sidebar_filter.widens
            || self.tab_view() && self.appearance.sidebar_auto_hide
    }

    pub(crate) fn open_sidebar_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.extension_sidebar_active() {
            return;
        }
        self.dismiss_overlay(cx);
        if !self.sidebar_filter.open {
            self.sidebar_filter.open = true;
            self.sidebar_filter.reveals = !self.sidebar_peek_pinned();
            self.sidebar_filter.widens = !self.appearance.sidebar_expanded;
            self.sidebar_filter.shown = Some(self.shown_tab());
            self.sidebar_filter.motion = (!self.quick.reduce_motion()
                && self.appearance.sidebar_footer_visible
                && !self.sidebar_filter.widens)
                .then(|| {
                    VisibilityMotion::showing(GROW, cx.background_executor().clone()).emphasized()
                });
        }
        self.pin_sidebar_peek(cx);
        let input = self.sidebar_filter_input(cx);
        self.focus_owner.place(&input.focus_handle(cx), window, cx);
        input.update(cx, TextInput::select_all_text);
        cx.notify();
    }

    fn sidebar_filter_input(&mut self, cx: &mut Context<Self>) -> Entity<TextInput> {
        if let Some(input) = &self.sidebar_filter.input {
            return input.clone();
        }
        let input = cx.new(|cx| {
            TextInput::new(InputStyle::compact(&self.theme, &self.metrics), cx)
                .with_placeholder_key(tr_key!("Filter"))
                .with_accessibility_id("sidebar-filter-input")
        });
        self.sidebar_filter.subscription =
            Some(cx.subscribe(&input, |model, input, event, cx| match event {
                InputEvent::Changed => {
                    model.sidebar_filter.words = Words::new(input.read(cx).text());
                    model.sidebar_filter.selected = None;
                    model.sidebar_filter.scroll.set_offset(Point::default());
                    cx.notify();
                }
                InputEvent::Submitted => {
                    if let Some(row) = model.first_match(cx) {
                        model.show_list_row(row, cx);
                        model.focus_owner.return_to_pane();
                    }
                }
                InputEvent::Cancelled => {
                    model.close_sidebar_filter(cx);
                    model.focus_owner.return_to_pane();
                }
            }));
        self.sidebar_filter.input = Some(input.clone());
        input
    }

    #[cfg(all(test, target_os = "macos"))]
    pub(crate) fn type_sidebar_filter(&mut self, text: &str, cx: &mut Context<Self>) {
        let input = self.sidebar_filter_input(cx);
        input.update(cx, |input, cx| input.replace_selection(text, cx));
    }

    pub(crate) fn sync_sidebar_filter_style(&self, cx: &mut Context<Self>) {
        if let Some(input) = &self.sidebar_filter.input {
            let style = InputStyle::compact(&self.theme, &self.metrics);
            input.update(cx, |input, cx| input.set_style(style, cx));
        }
    }

    pub(crate) fn close_sidebar_filter(&mut self, cx: &mut Context<Self>) {
        if !self.sidebar_filter.open {
            return;
        }
        self.sidebar_filter.open = false;
        self.sidebar_filter.widens = false;
        self.sidebar_filter.words = Words::default();
        self.sidebar_filter.selected = None;
        self.sidebar_filter.input = None;
        self.sidebar_filter.subscription = None;
        if let Some(motion) = &mut self.sidebar_filter.motion {
            motion.hide();
        }
        if self.sidebar_filter.reveals {
            self.release_sidebar_peek(cx);
        }
        cx.notify();
    }

    fn clear_sidebar_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.sidebar_filter_input(cx);
        input.update(cx, |input, cx| input.set_text("", cx));
        self.sidebar_filter.words = Words::default();
        self.sidebar_filter.selected = None;
        self.focus_owner.place(&input.focus_handle(cx), window, cx);
        cx.notify();
    }

    fn leave_empty_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let empty = self
            .sidebar_filter
            .input
            .as_ref()
            .is_none_or(|input| input.read(cx).text().is_empty());
        if !self.sidebar_filter.open || !empty {
            return;
        }
        let held =
            self.sidebar_filter.typing(window, cx) || self.sidebar_filter.focus.is_focused(window);
        self.close_sidebar_filter(cx);
        if held {
            self.focus_active(window, cx);
        }
    }

    fn shown_tab(&self) -> (Option<ProjectId>, Option<TabId>) {
        (self.state.current_project_id(), self.active_tab())
    }

    pub(crate) fn settle_sidebar_filter(&mut self, window: &Window, cx: &mut Context<Self>) {
        let focus = &self.sidebar_filter.focus;
        let held = focus.is_focused(window)
            || self.overlay.is_some()
            || self.focus_owner.returns_to(focus);
        if let Some(row) = self.sidebar_filter.selected
            && !(held && self.list_rows(cx).contains(&row))
        {
            self.sidebar_filter.selected = None;
            if self.sidebar_filter.focus.is_focused(window) {
                self.focus_owner.return_to_pane();
            }
            cx.notify();
        }
        if !self.sidebar_filter.open {
            return;
        }
        if self.extension_sidebar_active() {
            self.close_sidebar_filter(cx);
            return;
        }
        let shown = Some(self.shown_tab());
        if std::mem::replace(&mut self.sidebar_filter.shown, shown) == shown
            || !self.sidebar_filter.active()
        {
            return;
        }
        let tab = self
            .tab_view()
            .then(|| self.active_tab().and_then(|id| self.tab(id)))
            .flatten();
        let hidden = self
            .state
            .current_project()
            .is_some_and(|project| match tab {
                Some(tab) => !self.tab_matches(project, tab, cx),
                None => !self.sidebar_filter.matches(&self.place_name(project)),
            });
        if hidden {
            self.close_sidebar_filter(cx);
        }
    }

    pub(crate) fn place_name(&self, project: &Project) -> String {
        project
            .parent_id
            .and_then(|parent| self.state.project(parent))
            .map_or_else(
                || project.name.clone(),
                |parent| format!("{} / {}", parent.name, project.name),
            )
    }

    pub(crate) fn project_matches(&self, project: &Project) -> bool {
        self.sidebar_filter.words.hit(&project.name)
    }

    pub(crate) fn matching_worktrees(&self, parent: &Project) -> Vec<&Project> {
        if !self.has_worktrees(parent) {
            return Vec::new();
        }
        let mut worktrees = self.listed_worktrees(parent.id);
        worktrees.retain(|worktree| self.sidebar_filter.words.hit(&self.place_name(worktree)));
        worktrees
    }

    pub(crate) fn project_listed(&self, project: &Project) -> bool {
        !self.sidebar_filter.active()
            || self.project_matches(project)
            || !self.matching_worktrees(project).is_empty()
    }

    pub(crate) fn worktree_list_open(&self, project: &Project) -> bool {
        self.expanded_worktrees.contains(&project.id)
            || self.sidebar_filter.active() && !self.project_matches(project)
    }

    fn list_rows(&self, cx: &App) -> Vec<ListRow> {
        let headings = !self.sidebar_filter.active();
        if self.tab_view() {
            return self
                .tab_list(cx)
                .into_iter()
                .filter_map(|row| match row {
                    TabListRow::Group(group) => Some(ListRow::Project(group.project.id)),
                    TabListRow::Tab(tab) => Some(ListRow::Tab(tab.id)),
                    TabListRow::Server(server) => headings.then_some(ListRow::Server(server)),
                    TabListRow::Creating { .. } => None,
                })
                .collect();
        }
        let mut rows = Vec::new();
        for group in self.sidebar_groups() {
            if headings && super::headed(&group, self) {
                rows.push(ListRow::Server(group.server));
            }
            for project in group
                .projects
                .into_iter()
                .filter(|project| self.project_listed(project))
            {
                rows.push(ListRow::Project(project.id));
                if super::worktrees::listed(project, self) {
                    if self.project_matches(project) {
                        rows.push(ListRow::Worktree(project.id));
                    }
                    rows.extend(
                        self.matching_worktrees(project)
                            .into_iter()
                            .map(|worktree| ListRow::Worktree(worktree.id)),
                    );
                }
            }
        }
        rows
    }

    fn first_match(&self, cx: &App) -> Option<ListRow> {
        if !self.sidebar_filter.active() {
            return None;
        }
        let available = |project: &Project| project.status() == ProjectStatus::Available;
        let opens = |project: &Project| available(project) && !self.worktree_removing(project.id);
        self.list_rows(cx).into_iter().find(|row| match row {
            ListRow::Project(_) if self.tab_view() => false,
            ListRow::Project(id) => self.state.project(*id).is_some_and(|project| {
                !self.worktree_removing(project.id) && self.project_matches(project)
            }),
            ListRow::Worktree(id) => self.state.project(*id).is_some_and(opens),
            ListRow::Tab(id) => self.tab_project(*id).is_some_and(available),
            ListRow::Server(_) => false,
        })
    }

    pub(crate) fn list_focus(&self, window: &Window, cx: &Context<Self>) -> ListFocus {
        ListFocus {
            first: self
                .sidebar_filter
                .typing(window, cx)
                .then(|| self.first_match(cx))
                .flatten(),
            row: self.sidebar_filter.selected,
        }
    }

    pub(super) fn move_list_selection(
        &mut self,
        down: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.list_rows(cx);
        let current = self
            .sidebar_filter
            .focus
            .is_focused(window)
            .then_some(self.sidebar_filter.selected)
            .flatten()
            .and_then(|selected| rows.iter().position(|row| *row == selected));
        let next = match (current, down) {
            (None, true) => Some(0),
            (None, false) => rows.len().checked_sub(1),
            (Some(index), true) if index + 1 == rows.len() && self.sidebar_filter.open => {
                self.sidebar_filter.selected = None;
                let input = self.sidebar_filter_input(cx);
                self.focus_owner.place(&input.focus_handle(cx), window, cx);
                cx.notify();
                return;
            }
            (Some(index), true) => Some((index + 1).min(rows.len() - 1)),
            (Some(index), false) => Some(index.saturating_sub(1)),
        };
        let Some(row) = next.and_then(|index| rows.get(index)) else {
            return;
        };
        self.sidebar_filter.selected = Some(*row);
        let focus = self.sidebar_filter.focus.clone();
        self.focus_owner.place(&focus, window, cx);
        cx.notify();
    }

    fn open_held_row_menu(&mut self, row: ListRow, window: &mut Window, cx: &mut Context<Self>) {
        let position = self
            .sidebar_filter
            .anchor
            .get()
            .map_or_else(Point::default, |row| row.bottom_left());
        self.open_list_row_menu(row, position, window, cx);
        self.highlight_menu(cx);
    }

    pub(super) fn open_list_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.sidebar_filter.selected {
            if matches!(row, ListRow::Server(_)) {
                return self.open_held_row_menu(row, window, cx);
            }
            self.show_list_row(row, cx);
            if !(self.tab_view() && matches!(row, ListRow::Project(_))) {
                self.focus_active(window, cx);
            }
        }
    }

    pub(super) fn press_list_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.sidebar_filter.focus.is_focused(window) {
            return false;
        }
        let Some(row) = self.sidebar_filter.selected else {
            return false;
        };
        if muxy_ui::menu::is_menu_key(key) {
            self.open_held_row_menu(row, window, cx);
            return true;
        }
        match (key.key.as_str(), row) {
            ("left" | "right", ListRow::Project(id)) if self.tab_view() => {
                if !self.sidebar_filter.active() && self.press_folds(id) {
                    self.set_group_folded(id, key.key == "left", cx);
                }
            }
            ("left", ListRow::Tab(tab)) => {
                self.sidebar_filter.selected = self
                    .tab_project(tab)
                    .map(|project| ListRow::Project(project.id));
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    fn press_folds(&self, project: ProjectId) -> bool {
        self.state
            .project(project)
            .is_some_and(|project| project.listed_tabs().next().is_some())
    }

    pub(super) fn leave_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_sidebar_filter(cx);
        self.focus_active(window, cx);
        cx.notify();
    }

    fn show_list_row(&mut self, row: ListRow, cx: &mut Context<Self>) {
        match row {
            ListRow::Tab(id) => self.select_tab(id, cx),
            ListRow::Project(id) if self.tab_view() => self.press_group(id, cx),
            ListRow::Project(id) => self.open_project(self.pressed_project(id), cx),
            ListRow::Worktree(id) => self.select_project(id, cx),
            ListRow::Server(_) => {}
        }
    }
}

pub(crate) fn held(row: Stack<Identified>, held: bool, model: &AppModel) -> Stack<Identified> {
    if !held {
        return row;
    }
    let anchor = model.sidebar_filter.anchor.clone();
    row.track_focus(&model.sidebar_filter.focus).child(
        Measure::new(&model.style(), move |bounds| anchor.set(Some(bounds)))
            .into_element()
            .inset(Sides::ALL, Length::ZERO),
    )
}

pub(crate) fn matched_text(text: &str, model: &AppModel) -> Text {
    matched_parts([(text, None, true)], model)
}

pub(crate) fn matched_parts<const COUNT: usize>(
    parts: [(&str, Option<FontWeight>, bool); COUNT],
    model: &AppModel,
) -> Text {
    let mut line = Text::new(&model.style(), "");
    for (text, weight, searched) in parts {
        let part = |text: &str| {
            let span = Span::new(text.to_owned());
            match weight {
                Some(weight) => span.weight(weight),
                None => span,
            }
        };
        let found = if searched {
            model.sidebar_filter.words.found_in(text)
        } else {
            Vec::new()
        };
        let mut end = 0;
        for range in found {
            line = line
                .span(part(&text[end..range.start]))
                .span(part(&text[range.clone()]).background(model.theme.fg_alpha(0.15)));
            end = range.end;
        }
        line = line.span(part(&text[end..]));
    }
    line
}

pub(super) fn no_match(
    what: impl Into<muxy_ui::runtime::SharedString>,
    model: &AppModel,
) -> AnyElement {
    Stack::block(&model.style())
        .test_selector(|| "sidebar-no-match".into())
        .padding(Space::S4)
        .text_style(TextStyle::BODY)
        .text_paint(Paint::FgMuted)
        .child(muxy_ui::accessibility::label(
            "sidebar-no-match",
            what.into(),
        ))
        .into_any_element()
}

pub(super) fn no_projects_match(model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
    no_match(
        tr!("No projects match “%@”", typed(model, cx).as_str()),
        model,
    )
}

pub(crate) fn no_tabs_match(model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
    no_match(tr!("No tabs match “%@”", typed(model, cx).as_str()), model)
}

fn typed(model: &AppModel, cx: &Context<AppModel>) -> String {
    model
        .sidebar_filter
        .input
        .as_ref()
        .map_or_else(String::new, |input| input.read(cx).text().trim().to_owned())
}

pub(super) fn progress(model: &AppModel, window: &Window) -> f32 {
    let open = if model.sidebar_filter.open { 1.0 } else { 0.0 };
    if model.quick.reduce_motion() || !model.sidebar_wide() {
        return open;
    }
    model
        .sidebar_filter
        .motion
        .as_ref()
        .map_or(open, |motion| motion.sample(window))
}

pub(super) fn button(room: f32, model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    const ID: &str = "sidebar-filter";
    let state = State::default();
    let tooltip = model.tooltip(tr!("Filter"), ShortcutId::FilterSidebar);
    if !model.sidebar_wide() {
        return super::footer_control(ID, tooltip, state, model)
            .label(tr!("Filter"))
            .on_activate(cx.listener(|model, _, window, cx| model.open_sidebar_filter(window, cx)))
            .child(super::footer_icon(ID, Icon::Search, state, None, model))
            .into_any_element();
    }
    let slim = room < 46.0;
    super::footer_control(ID, tooltip, state, model)
        .label(tr!("Filter"))
        .flexible()
        .min_width(Length::ZERO)
        .clip(true)
        .when(!slim, |button| {
            button
                .justify(Justify::Start)
                .padding_on(Sides::LEFT, Space::S2)
                .padding_on(Sides::RIGHT, Space::S4)
        })
        .text_style(TextStyle::BODY)
        .text_paint(Paint::FgMuted)
        .on_activate(cx.listener(|model, _, window, cx| model.open_sidebar_filter(window, cx)))
        .child(tr!("Filter"))
        .into_any_element()
}

pub(super) fn field(
    left: f32,
    right: f32,
    padding: f32,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let style = &model.style();
    let filled = model
        .sidebar_filter
        .input
        .as_ref()
        .is_some_and(|input| !input.read(cx).text().is_empty());
    Stack::new(style)
        .test_selector(|| "sidebar-filter-field".into())
        .align(Align::Center)
        .absolute()
        .top((model.metrics.status_bar_height() - super::footer_button_size(model)) / 2.0)
        .left(Length::scaled(left))
        .right(Length::scaled(right))
        .height(super::footer_button_size(model))
        .gap(Space::S3)
        .padding_on(Sides::LEFT, Space::scaled(padding))
        .padding_on(Sides::RIGHT, Space::S3)
        .radius(Radius::MD)
        .clip(true)
        .background(Paint::Hover)
        .text_style(TextStyle::BODY)
        .text_paint(Paint::FgMuted)
        .on_release_outside(
            MouseButton::Left,
            cx.listener(|_, (), window, cx| {
                cx.defer_in(window, AppModel::leave_empty_filter);
            }),
        )
        .map(|field| match &model.sidebar_filter.input {
            Some(input) => field
                .when(model.tab_view() && filled, |field| {
                    field.child(
                        Stack::block(style)
                            .id("sidebar-filter-matches")
                            .role(Role::Status)
                            .live_region(LiveRegion::Polite)
                            .label(crate::views::tab_sidebar::matches(model, cx))
                            .test_selector(|| "sidebar-filter-matches".into())
                            .absolute()
                            .size(Length::scaled(1.0)),
                    )
                })
                .child(
                    Stack::block(style)
                        .flexible()
                        .min_width(Length::ZERO)
                        .child(input.clone()),
                )
                .when(filled, |field| field.child(clear_button(model, cx))),
            None => field.child(tr!("Filter")),
        })
        .into_any_element()
}

fn clear_button(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    const ID: &str = "sidebar-filter-clear";
    let style = &model.style();
    let state = State::default();
    navigation::tile(
        style,
        ID,
        tr!("Clear Filter"),
        model.metrics.control_small(),
        state,
    )
    .radius(Radius::SM)
    .tooltip(tr!("Clear Filter"))
    .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    .on_activate(cx.listener(|model, _, window, cx| model.clear_sidebar_filter(window, cx)))
    .child(navigation::tile_glyph(
        style,
        ID,
        Icon::X,
        Length::ICON_MD,
        state,
    ))
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::Words;

    #[test]
    fn every_word_has_to_be_there_in_any_order() {
        let words = Words::new("  Fix muxy ");
        assert!(words.hit("Muxy / fix-login"));
        assert!(!words.hit("Muxy / main"));
        assert!(Words::new(" ").is_empty());
    }

    #[test]
    fn matches_are_marked_at_their_place_in_the_original_text() {
        let marked = |filter: &str, text: &'static str| {
            Words::new(filter)
                .found_in(text)
                .into_iter()
                .map(|range| &text[range])
                .collect::<Vec<_>>()
        };
        assert_eq!(marked("log in", "Login logs"), ["Login", "log"]);
        assert_eq!(marked("straße", "İ STRAßE é"), ["STRAßE"]);
        assert_eq!(marked("i", "İx"), ["İ"]);
        assert_eq!(marked("zz", "Login"), [""; 0]);
    }
}
