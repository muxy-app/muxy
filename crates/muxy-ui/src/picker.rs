use crate::accessibility::OnPress;
use crate::components::{
    BUTTON_TAB_INDEX, ButtonInteraction, IconGlyph, SymbolGlyph, h_flex, v_flex,
};
use crate::controls::{self, ControlSize, Style, emphasis, pressed};
use crate::fills::Strengths;
use crate::icon::Icon;
use crate::popover;
use crate::scrollbar::{MINIMUM_THUMB_LENGTH, ThumbGeometry, thumb_color, thumb_width};
use crate::text_input::{self, InputEvent, InputStyle, TextInput};
use crate::theme::{Metrics, Theme};
use crate::tr;
use crate::truncation::Truncation;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    HighlightStyle, Hsla, InteractiveElement, IntoElement, ListAlignment, ListOffset, ListState,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Render, Role,
    SharedString, StatefulInteractiveElement, Styled, StyledText, Subscription, Toggled,
    UnderlineStyle, Window, actions, div, px, relative,
};
use std::collections::HashMap;
use std::rc::Rc;

pub const KEY_CONTEXT: &str = "Picker";
const SCROLLBAR_GUTTER: f32 = 4.0;

actions!(
    picker,
    [
        SelectNext,
        SelectPrevious,
        Confirm,
        SecondaryConfirm,
        Dismiss,
        NextTab,
        PreviousTab,
        TabPressed,
        ShiftTabPressed,
        NavigateBack,
    ]
);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PickerPresentation {
    Modal,
    Popover,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DropdownWidth {
    Natural,
    MatchTrigger,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PickerFooterStyle {
    Standard,
    Compact,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PickerLayout {
    dense: bool,
    inline_tabs: bool,
    search_height: f32,
    search_gap: f32,
    search_radius: f32,
    row_height: f32,
    section_height: f32,
    tab_height: f32,
    swatch_size: f32,
    stacks_swatches: bool,
    row_radius: f32,
    row_inset: f32,
    row_margin: f32,
    item_gap: f32,
    list_vertical_inset: f32,
    status_height: f32,
    shell_padding: f32,
    shell_gap: f32,
    row_gap: f32,
    footer_height: f32,
}

impl PickerLayout {
    fn resolve(presentation: PickerPresentation, compact: bool) -> Self {
        let popover = presentation == PickerPresentation::Popover;
        let mut layout = Self {
            dense: popover || compact,
            inline_tabs: popover,
            search_height: 30.0,
            search_gap: 6.0,
            search_radius: 8.0,
            row_height: 28.0,
            section_height: 22.0,
            tab_height: 24.0,
            swatch_size: 16.0,
            stacks_swatches: compact,
            row_radius: 6.0,
            row_inset: 8.0,
            row_margin: 4.0,
            item_gap: 8.0,
            list_vertical_inset: 4.0,
            status_height: 48.0,
            shell_padding: 0.0,
            shell_gap: 0.0,
            row_gap: 0.0,
            footer_height: 37.0,
        };
        if layout.dense {
            layout.search_height = 28.0;
            layout.search_radius = 6.0;
            layout.row_height = popover::ROW_HEIGHT;
            layout.section_height = 20.0;
            layout.swatch_size = 12.0;
            layout.row_radius = 4.0;
            layout.item_gap = 6.0;
            layout.status_height = 40.0;
        }
        if popover {
            layout.tab_height = 20.0;
            layout.row_inset = popover::ROW_PADDING;
            layout.row_margin = 0.0;
            layout.search_gap = 5.0;
            layout.list_vertical_inset = 0.0;
            layout.shell_padding = popover::PADDING;
            layout.shell_gap = popover::ROW_GAP;
            layout.row_gap = popover::ROW_GAP;
            layout.footer_height = popover::ROW_HEIGHT + 5.0;
        }
        layout
    }

    fn content_inset(self) -> f32 {
        self.row_margin + self.row_inset
    }

    fn search_extent(self) -> f32 {
        self.row_margin + self.search_height + self.search_gap
    }

    fn search_style(self, theme: &Rc<Theme>, metrics: Metrics) -> InputStyle {
        let size = if self.dense {
            ControlSize::Small
        } else {
            ControlSize::Medium
        };
        size.input_style(&Style::new(theme.clone(), metrics))
    }

    fn title_size(self, metrics: Metrics) -> Pixels {
        if self.dense {
            metrics.font_emphasis()
        } else {
            metrics.font_headline()
        }
    }

    fn detail_size(self, metrics: Metrics) -> Pixels {
        if self.dense {
            metrics.font_body()
        } else {
            metrics.font_emphasis()
        }
    }

    fn section_size(self, metrics: Metrics) -> Pixels {
        if self.dense {
            metrics.font_footnote()
        } else {
            metrics.font_body()
        }
    }

    fn item_extent(self, item: &PickerItem, index: usize, count: usize) -> f32 {
        self.item_height(item) + if index + 1 < count { self.row_gap } else { 0.0 }
    }

    fn item_height(self, item: &PickerItem) -> f32 {
        match item {
            PickerItem::Section(_) => self.section_height,
            PickerItem::Row(row) => self.height_of(row),
        }
    }

    fn stacks(self, row: &PickerRow) -> bool {
        self.stacks_swatches && !row.swatches.is_empty()
    }

    fn height_of(self, row: &PickerRow) -> f32 {
        if self.stacks(row) {
            self.row_height + self.swatch_size + popover::PADDING
        } else {
            self.row_height
        }
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "GPUI measures row heights with f32 coordinates."
)]
fn content_height(
    layout: PickerLayout,
    tab_count: usize,
    items: &[PickerItem],
    status: &PickerStatus,
    has_footer: bool,
    searchable: bool,
) -> f32 {
    let tabs = if tab_count > 1 && !layout.inline_tabs {
        layout.tab_height + 8.0
    } else {
        0.0
    };
    let body = if matches!(status, PickerStatus::Ready) && !items.is_empty() {
        items
            .iter()
            .enumerate()
            .map(|(index, item)| layout.item_extent(item, index, items.len()))
            .sum::<f32>()
            + layout.list_vertical_inset * 2.0
    } else {
        layout.status_height
    };
    let footer = if has_footer {
        layout.footer_height
    } else {
        0.0
    };
    let search = if searchable {
        layout.search_extent()
    } else {
        0.0
    };
    let gaps = usize::from(searchable) + usize::from(tabs > 0.0) + usize::from(has_footer);
    let border = 2.0;
    tabs + search
        + body
        + footer
        + border
        + layout.shell_padding * 2.0
        + layout.shell_gap * gaps as f32
}

fn scrollbar_item_heights(layout: PickerLayout, scale: f32, items: &[PickerItem]) -> Vec<f32> {
    items
        .iter()
        .enumerate()
        .map(|(index, item)| layout.item_extent(item, index, items.len()) * scale)
        .collect()
}

fn scrollbar_offset(heights: &[f32], offset: ListOffset) -> f32 {
    heights.iter().take(offset.item_ix).sum::<f32>() + f32::from(offset.offset_in_item)
}

fn scrollbar_list_offset(heights: &[f32], target: f32) -> ListOffset {
    let mut remaining = target.max(0.0);
    for (item_ix, height) in heights.iter().copied().enumerate() {
        if remaining < height {
            return ListOffset {
                item_ix,
                offset_in_item: px(remaining),
            };
        }
        remaining -= height;
    }
    ListOffset {
        item_ix: heights.len(),
        offset_in_item: px(0.0),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickerGeometry {
    pub width: f32,
    pub height: f32,
    pub top: f32,
    pub backdrop: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickerMetrics {
    pub modal_width: f32,
    pub modal_height: f32,
    pub modal_top: f32,
    pub popover_width: f32,
    pub popover_height: f32,
    pub viewport_margin: f32,
}

impl Default for PickerMetrics {
    fn default() -> Self {
        Self {
            modal_width: 480.0,
            modal_height: 360.0,
            modal_top: popover::MODAL_TOP,
            popover_width: 340.0,
            popover_height: 360.0,
            viewport_margin: 8.0,
        }
    }
}

impl PickerMetrics {
    fn scaled(self, metrics: Metrics) -> Self {
        Self {
            modal_width: f32::from(metrics.scaled(self.modal_width)),
            modal_height: f32::from(metrics.scaled(self.modal_height)),
            popover_width: f32::from(metrics.scaled(self.popover_width)),
            popover_height: f32::from(metrics.scaled(self.popover_height)),
            ..self
        }
    }

    pub fn resolve(
        self,
        presentation: PickerPresentation,
        viewport_width: f32,
        viewport_height: f32,
    ) -> PickerGeometry {
        match presentation {
            PickerPresentation::Modal => {
                let width = self
                    .modal_width
                    .min((viewport_width - self.viewport_margin * 2.0).max(0.0));
                let top = if viewport_width < self.modal_width {
                    self.viewport_margin * 2.0
                } else {
                    self.modal_top
                }
                .min((viewport_height - self.viewport_margin).max(0.0));
                PickerGeometry {
                    width,
                    height: self
                        .modal_height
                        .min((viewport_height - top - self.viewport_margin * 2.0).max(0.0)),
                    top,
                    backdrop: true,
                }
            }
            PickerPresentation::Popover => PickerGeometry {
                width: self
                    .popover_width
                    .min((viewport_width - self.viewport_margin * 2.0).max(0.0)),
                height: self
                    .popover_height
                    .min((viewport_height - self.viewport_margin * 2.0).max(0.0)),
                top: 0.0,
                backdrop: false,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PickerLeading {
    Icon(Icon),
    Symbol(SharedString),
    Text(SharedString),
    Asset(SharedString),
    Swatch(Hsla),
    Drawn(PickerDrawing),
}

type DrawLeading = Rc<dyn Fn(Pixels, &App) -> AnyElement>;

#[derive(Clone)]
pub struct PickerDrawing {
    key: SharedString,
    draw: DrawLeading,
}

impl PickerDrawing {
    pub fn new(
        key: impl Into<SharedString>,
        draw: impl Fn(Pixels, &App) -> AnyElement + 'static,
    ) -> Self {
        Self {
            key: key.into(),
            draw: Rc::new(draw),
        }
    }
}

impl PartialEq for PickerDrawing {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl std::fmt::Debug for PickerDrawing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("PickerDrawing").field(&self.key).finish()
    }
}

#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub struct PickerAction {
    pub id: SharedString,
    pub label: SharedString,
    pub shortcut: Option<SharedString>,
    pub icon: Option<PickerLeading>,
    pub icon_only: bool,
    pub destructive: bool,
    pub disabled: bool,
    pub checked: Option<bool>,
}

impl PickerAction {
    pub const RETRY: &str = "retry";

    pub fn retry() -> Self {
        Self::new(Self::RETRY, tr!("Try Again"))
    }

    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            shortcut: None,
            icon: None,
            icon_only: false,
            destructive: false,
            disabled: false,
            checked: None,
        }
    }

    pub fn switch(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }

    pub fn icon(mut self, icon: PickerLeading) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn icon_only(mut self, icon: Icon) -> Self {
        self.icon = Some(PickerLeading::Icon(icon));
        self.icon_only = true;
        self
    }

    pub fn destructive(mut self, destructive: bool) -> Self {
        self.destructive = destructive;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent states of one row"
)]
pub struct PickerRow {
    pub id: SharedString,
    pub title: SharedString,
    pub detail: Option<SharedString>,
    pub leading: Option<PickerLeading>,
    pub trailing: Option<SharedString>,
    pub trailing_icon: Option<Icon>,
    pub badge: Option<SharedString>,
    pub actions: Vec<PickerAction>,
    pub swatches: Vec<Hsla>,
    pub nested: bool,
    pub current: bool,
    pub selected: bool,
    pub disabled: bool,
}

impl PickerRow {
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            detail: None,
            leading: None,
            trailing: None,
            trailing_icon: None,
            badge: None,
            actions: Vec::new(),
            swatches: Vec::new(),
            nested: false,
            current: false,
            selected: false,
            disabled: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[must_use]
pub enum PickerItem {
    Section(SharedString),
    Row(PickerRow),
}

impl PickerItem {
    pub fn section(label: impl Into<SharedString>) -> Self {
        Self::Section(label.into())
    }

    pub fn row(id: impl Into<SharedString>) -> Self {
        let id = id.into();
        Self::Row(PickerRow::new(id.clone(), id))
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        if let Self::Row(row) = &mut self {
            row.disabled = disabled;
        }
        self
    }

    pub fn row_data(self) -> Option<PickerRow> {
        match self {
            Self::Row(row) => Some(row),
            Self::Section(_) => None,
        }
    }

    fn selectable_id(&self) -> Option<&SharedString> {
        match self {
            Self::Row(row) if !row.disabled => Some(&row.id),
            Self::Section(_) | Self::Row(_) => None,
        }
    }

    fn is_current(&self) -> bool {
        matches!(self, Self::Row(row) if row.current)
    }
}

fn same_rows(current: &[PickerItem], next: &[PickerItem]) -> bool {
    current.len() == next.len()
        && current.iter().zip(next).all(|pair| match pair {
            (PickerItem::Row(current), PickerItem::Row(next)) => current.id == next.id,
            (PickerItem::Section(current), PickerItem::Section(next)) => current == next,
            _ => false,
        })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PickerSelection {
    pub id: SharedString,
}

impl PickerSelection {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self { id: id.into() }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnknownPickerTab;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnknownPickerRow;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum PickerStatus {
    #[default]
    Ready,
    Loading(SharedString),
    Empty(SharedString),
    Error(SharedString),
}

#[derive(Clone, Debug, Default)]
struct PickerTabState {
    query: String,
    listed_query: String,
    items: Vec<PickerItem>,
    selected_id: Option<SharedString>,
    status: PickerStatus,
}

#[derive(Clone, Debug)]
pub struct PickerState {
    tabs: Vec<SharedString>,
    active_tab: SharedString,
    active: PickerTabState,
    tab_states: HashMap<SharedString, PickerTabState>,
}

impl PickerState {
    pub fn new(tabs: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        let tabs = tabs.into_iter().map(Into::into).collect::<Vec<_>>();
        assert!(!tabs.is_empty(), "a picker needs at least one tab");
        let active_tab = tabs[0].clone();
        let tab_states = tabs
            .iter()
            .filter(|tab| **tab != active_tab)
            .cloned()
            .map(|tab| (tab, PickerTabState::default()))
            .collect();
        Self {
            tabs,
            active_tab,
            active: PickerTabState::default(),
            tab_states,
        }
    }

    pub fn active_tab(&self) -> &str {
        self.active_tab.as_ref()
    }

    pub fn query(&self) -> &str {
        &self.active_state().query
    }

    pub fn item_count(&self) -> usize {
        self.active_state().items.len()
    }

    pub fn items(&self) -> &[PickerItem] {
        &self.active_state().items
    }

    pub fn status(&self) -> &PickerStatus {
        &self.active_state().status
    }

    pub fn set_status(&mut self, status: PickerStatus) {
        self.active_state_mut().status = status;
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.active_state_mut().query = query.into();
    }

    fn searched(&self) -> bool {
        self.active.query != self.active.listed_query
    }

    pub fn set_items(&mut self, items: Vec<PickerItem>) {
        let searched = self.searched();
        let state = self.active_state();
        let searching = !state.query.trim().is_empty();
        let cleared = searched && !searching && items.iter().any(PickerItem::is_current);
        let selected_id = state
            .selected_id
            .clone()
            .filter(|selected| {
                let left_behind = cleared
                    || searched
                        && state.items.iter().any(|item| {
                            item.is_current() && item.selectable_id() == Some(selected)
                        });
                !left_behind
                    && items
                        .iter()
                        .any(|item| item.selectable_id() == Some(selected))
            })
            .or_else(|| {
                items
                    .iter()
                    .filter(|item| !searching && item.is_current())
                    .chain(&items)
                    .find_map(PickerItem::selectable_id)
                    .cloned()
            });
        let state = self.active_state_mut();
        state.listed_query.clone_from(&state.query);
        state.items = items;
        state.selected_id = selected_id;
        state.status = PickerStatus::Ready;
    }

    pub fn activate_tab(&mut self, tab: &str) -> Result<(), UnknownPickerTab> {
        if self.active_tab.as_ref() == tab {
            return Ok(());
        }
        let Some(tab) = self.tabs.iter().find(|candidate| candidate.as_ref() == tab) else {
            return Err(UnknownPickerTab);
        };
        let next = self.tab_states.remove(tab).ok_or(UnknownPickerTab)?;
        self.tab_states.insert(
            self.active_tab.clone(),
            std::mem::replace(&mut self.active, next),
        );
        self.active_tab = tab.clone();
        Ok(())
    }

    pub fn selected_row_id(&self) -> Option<&str> {
        if *self.status() != PickerStatus::Ready {
            return None;
        }
        self.active_state().selected_id.as_ref().map(AsRef::as_ref)
    }

    pub fn select_next(&mut self) {
        self.move_selection(1);
    }

    pub fn select_previous(&mut self) {
        self.move_selection(-1);
    }

    pub fn select_last(&mut self) {
        if *self.status() != PickerStatus::Ready {
            return;
        }
        let selected = self
            .active_state()
            .items
            .iter()
            .rev()
            .find_map(PickerItem::selectable_id)
            .cloned();
        self.active_state_mut().selected_id = selected;
    }

    pub fn select_row(&mut self, id: &str) -> Result<(), UnknownPickerRow> {
        if *self.status() != PickerStatus::Ready
            || !self.active_state().items.iter().any(|item| {
                item.selectable_id()
                    .is_some_and(|candidate| candidate.as_ref() == id)
            })
        {
            return Err(UnknownPickerRow);
        }
        self.active_state_mut().selected_id = Some(SharedString::from(id.to_owned()));
        Ok(())
    }

    pub fn confirm(&self) -> Option<PickerSelection> {
        self.selected_row_id()
            .map(|id| PickerSelection::new(id.to_owned()))
    }

    fn active_state(&self) -> &PickerTabState {
        &self.active
    }

    fn active_state_mut(&mut self) -> &mut PickerTabState {
        &mut self.active
    }

    fn move_selection(&mut self, delta: isize) {
        if *self.status() != PickerStatus::Ready {
            return;
        }
        let selectable = self
            .active_state()
            .items
            .iter()
            .filter_map(PickerItem::selectable_id)
            .cloned()
            .collect::<Vec<_>>();
        if selectable.is_empty() {
            self.active_state_mut().selected_id = None;
            return;
        }
        let current = self
            .selected_row_id()
            .and_then(|selected| selectable.iter().position(|id| id.as_ref() == selected))
            .unwrap_or(if delta > 0 { selectable.len() - 1 } else { 0 });
        let next = if delta > 0 {
            (current + 1) % selectable.len()
        } else {
            (current + selectable.len() - 1) % selectable.len()
        };
        self.active_state_mut().selected_id = Some(selectable[next].clone());
    }
}

#[derive(Clone, Debug)]
pub struct PickerTab {
    pub id: SharedString,
    pub label: SharedString,
}

impl PickerTab {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}

#[derive(Clone, Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent options of one picker"
)]
pub struct PickerConfig {
    pub id: SharedString,
    pub presentation: PickerPresentation,
    pub tabs: Vec<PickerTab>,
    pub placeholder: SharedString,
    pub footer_actions: Vec<PickerAction>,
    pub footer_style: PickerFooterStyle,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub compact: bool,
    pub searchable: bool,
    pub completion_on_tab: bool,
    pub confirm_on_click: bool,
}

impl PickerConfig {
    pub fn new(id: impl Into<SharedString>, placeholder: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            presentation: PickerPresentation::Modal,
            tabs: vec![PickerTab::new("items", tr!("Items"))],
            placeholder: placeholder.into(),
            footer_actions: Vec::new(),
            footer_style: PickerFooterStyle::Standard,
            width: None,
            height: None,
            compact: false,
            searchable: true,
            completion_on_tab: false,
            confirm_on_click: true,
        }
    }

    pub fn popover(id: impl Into<SharedString>, placeholder: impl Into<SharedString>) -> Self {
        Self {
            presentation: PickerPresentation::Popover,
            ..Self::new(id, placeholder)
        }
    }

    pub fn dropdown(id: impl Into<SharedString>, placeholder: impl Into<SharedString>) -> Self {
        Self {
            compact: true,
            width: Some(260.0),
            ..Self::popover(id, placeholder)
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PickerEvent {
    QueryChanged {
        tab: SharedString,
        query: SharedString,
    },
    TabChanged(SharedString),
    SelectionChanged(PickerSelection),
    RowClicked {
        row: SharedString,
        shift: bool,
        platform: bool,
    },
    Confirmed(PickerSelection),
    SecondaryConfirmed(PickerSelection),
    Submitted {
        secondary: bool,
    },
    CompletionRequested,
    NavigateBackRequested,
    RowAction {
        row: SharedString,
        action: SharedString,
    },
    FooterAction(SharedString),
    Dismissed,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum Control {
    Row {
        row: SharedString,
        action: SharedString,
    },
    Footer(SharedString),
}

struct PickerNotice {
    message: SharedString,
    placed: bool,
}

pub struct Picker {
    config: PickerConfig,
    state: PickerState,
    input: Entity<TextInput>,
    focus_handle: FocusHandle,
    controls: HashMap<Control, FocusHandle>,
    scroll: ListState,
    theme: Rc<Theme>,
    metrics: Metrics,
    focused: bool,
    can_navigate_back: bool,
    notice: Option<PickerNotice>,
    scope: Option<SharedString>,
    dropdown: Option<(popover::PopoverAnchor, DropdownWidth)>,
    scrollbar_drag: Option<Pixels>,
    center_selection: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PickerEvent> for Picker {}

impl Focusable for Picker {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Picker {
    pub fn new(
        config: PickerConfig,
        theme: Rc<Theme>,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> Self {
        assert!(!config.tabs.is_empty());
        let layout = PickerLayout::resolve(config.presentation, config.compact);
        let style = layout.search_style(&theme, metrics);
        let input = cx.new(|cx| {
            TextInput::new(style, cx)
                .with_key_context(text_input::BARE_CONTEXT)
                .with_placeholder(config.placeholder.clone())
        });
        let subscription = cx.subscribe(
            &input,
            |popover: &mut Self, input: Entity<TextInput>, event, cx| {
                if !matches!(event, InputEvent::Changed) {
                    return;
                }
                let query = input.read(cx).text().to_owned();
                popover.state.set_query(query.clone());
                cx.emit(PickerEvent::QueryChanged {
                    tab: popover.state.active_tab.clone(),
                    query: query.into(),
                });
                cx.notify();
            },
        );
        let state = PickerState::new(config.tabs.iter().map(|tab| tab.id.clone()));
        Self {
            config,
            state,
            input,
            focus_handle: cx.focus_handle(),
            controls: HashMap::new(),
            scroll: ListState::new(0, ListAlignment::Top, metrics.scaled(layout.row_height)),
            theme,
            metrics,
            focused: false,
            can_navigate_back: false,
            notice: None,
            scope: None,
            dropdown: None,
            scrollbar_drag: None,
            center_selection: false,
            _subscriptions: vec![subscription],
        }
    }

    #[must_use]
    pub fn with_dropdown_anchor(
        mut self,
        anchor: popover::PopoverAnchor,
        width: DropdownWidth,
    ) -> Self {
        self.dropdown = Some((anchor, width));
        self
    }

    pub fn input(&self) -> Entity<TextInput> {
        self.input.clone()
    }

    fn keyboard_home(&self, cx: &App) -> FocusHandle {
        if self.config.searchable {
            self.input.focus_handle(cx)
        } else {
            self.focus_handle.clone()
        }
    }

    pub fn active_tab(&self) -> &str {
        self.state.active_tab()
    }

    pub fn query(&self) -> &str {
        self.state.query()
    }

    pub fn items(&self) -> &[PickerItem] {
        self.state.items()
    }

    #[cfg(feature = "test-support")]
    pub fn status(&self) -> &PickerStatus {
        self.state.status()
    }

    pub fn selected_row_id(&self) -> Option<&str> {
        self.state.selected_row_id()
    }

    pub fn set_placeholder(&self, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, _| input.set_placeholder(placeholder.into()));
    }

    pub(crate) fn set_scope(&mut self, title: Option<SharedString>, cx: &mut Context<Self>) {
        let label = title
            .clone()
            .unwrap_or_else(|| self.config.placeholder.clone());
        self.scope = title.filter(|_| self.config.presentation == PickerPresentation::Modal);
        self.input.update(cx, |input, _| {
            input.set_accessible_name(label.clone());
            input.set_placeholder(if self.scope.is_some() {
                tr!("Search…")
            } else {
                label
            });
        });
        cx.notify();
    }

    pub fn focus_query(&mut self, cx: &mut Context<Self>) {
        self.focused = false;
        cx.notify();
    }

    pub fn set_can_navigate_back(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.can_navigate_back = enabled;
        cx.notify();
    }

    pub fn set_query(&mut self, query: impl Into<String>, cx: &mut Context<Self>) {
        let query = query.into();
        self.state.set_query(query.clone());
        self.input.update(cx, |input, cx| input.set_text(query, cx));
    }

    pub fn set_items(&mut self, items: Vec<PickerItem>, cx: &mut Context<Self>) {
        if self.state.items() == items && !self.state.searched() {
            return;
        }
        let refreshed = same_rows(self.state.items(), &items);
        let selected = self.state.active.selected_id.clone();
        self.state.set_items(items);
        if refreshed {
            self.scroll.remeasure_items(0..self.state.item_count());
            self.center_selection |= self.state.active.selected_id != selected;
        } else {
            self.reset_list();
        }
        cx.notify();
    }

    pub fn set_status(&mut self, status: PickerStatus, cx: &mut Context<Self>) {
        if self.state.status() == &status {
            return;
        }
        self.state.set_status(status);
        cx.notify();
    }

    pub fn set_notice(&mut self, notice: Option<SharedString>, cx: &mut Context<Self>) {
        if self.notice.as_ref().map(|notice| &notice.message) != notice.as_ref() {
            self.notice = notice.map(|message| PickerNotice {
                message,
                placed: false,
            });
            cx.notify();
        }
    }

    pub fn set_current_row(&mut self, id: &str, cx: &mut Context<Self>) {
        for item in &mut self.state.active.items {
            if let PickerItem::Row(row) = item {
                row.current = row.id == id;
            }
        }
        cx.notify();
    }

    pub fn set_footer_actions(&mut self, actions: Vec<PickerAction>, cx: &mut Context<Self>) {
        if self.config.footer_actions == actions {
            return;
        }
        self.config.footer_actions = actions;
        cx.notify();
    }

    pub fn select_row(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), UnknownPickerRow> {
        self.state.select_row(id)?;
        self.scroll_to_selection(false);
        cx.notify();
        Ok(())
    }

    pub fn set_appearance(&mut self, theme: Rc<Theme>, metrics: Metrics, cx: &mut Context<Self>) {
        let style = PickerLayout::resolve(self.config.presentation, self.config.compact)
            .search_style(&theme, metrics);
        self.theme = theme;
        self.metrics = metrics;
        self.input
            .update(cx, |input, cx| input.set_style(style, cx));
        cx.notify();
    }

    pub fn activate_tab(
        &mut self,
        tab: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), UnknownPickerTab> {
        if self.state.active_tab() == tab {
            return Ok(());
        }
        self.state.activate_tab(tab)?;
        self.focused = false;
        let query = self.state.query().to_owned();
        self.input.update(cx, |input, cx| input.set_text(query, cx));
        cx.emit(PickerEvent::TabChanged(self.state.active_tab.clone()));
        self.reset_list();
        cx.notify();
        Ok(())
    }

    fn move_selection(&mut self, direction: isize, cx: &mut Context<Self>) {
        if direction > 0 {
            self.state.select_next();
        } else {
            self.state.select_previous();
        }
        self.scroll_to_selection(true);
        if let Some(selection) = self.state.confirm() {
            cx.emit(PickerEvent::SelectionChanged(selection));
        }
        cx.notify();
    }

    fn select_next(&mut self, _: &SelectNext, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_controls(window, cx);
        self.move_selection(1, cx);
    }

    fn select_previous(&mut self, _: &SelectPrevious, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_controls(window, cx);
        self.move_selection(-1, cx);
    }

    fn reachable_controls(&self) -> Vec<Control> {
        let mut controls = Vec::new();
        if matches!(self.state.status(), PickerStatus::Ready)
            && let Some(selected) = self.state.selected_row_id()
            && let Some(row) = self.state.items().iter().find_map(|item| match item {
                PickerItem::Row(row) if row.id == selected => Some(row),
                _ => None,
            })
        {
            controls.extend(
                row.actions
                    .iter()
                    .filter(|action| !action.disabled)
                    .map(|action| Control::Row {
                        row: row.id.clone(),
                        action: action.id.clone(),
                    }),
            );
        }
        controls.extend(
            self.config
                .footer_actions
                .iter()
                .filter(|action| !action.disabled)
                .map(|action| Control::Footer(action.id.clone())),
        );
        controls
    }

    fn focused_control(&self, window: &Window) -> Option<&Control> {
        self.controls
            .iter()
            .find_map(|(control, focus)| focus.is_focused(window).then_some(control))
    }

    fn leave_controls(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focused_control(window).is_some() {
            window.focus(&self.keyboard_home(cx), cx);
        }
    }

    fn cycle_controls(
        &mut self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut controls = self.reachable_controls();
        if controls.is_empty() {
            return false;
        }
        let current = self
            .focused_control(window)
            .and_then(|focused| controls.iter().position(|control| control == focused));
        let next = match current {
            None if backwards => controls.len().checked_sub(1),
            None => Some(0),
            Some(index) if backwards => index.checked_sub(1),
            Some(index) => Some(index + 1).filter(|next| *next < controls.len()),
        };
        if let Some(index) = next {
            let control = controls.swap_remove(index);
            window.focus(self.control_focus(control, cx), cx);
        } else {
            window.focus(&self.keyboard_home(cx), cx);
        }
        cx.notify();
        true
    }

    fn sync_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let reachable = self.reachable_controls();
        match self.focused_control(window) {
            Some(focused) if !reachable.contains(focused) => {
                let home = self.keyboard_home(cx);
                window.defer(cx, move |window, cx| window.focus(&home, cx));
            }
            Some(Control::Row { .. }) => self.scroll_to_selection(true),
            _ => {}
        }
        for control in reachable {
            self.control_focus(control, cx);
        }
    }

    fn control_focus(&mut self, control: Control, cx: &mut Context<Self>) -> &FocusHandle {
        self.controls
            .entry(control)
            .or_insert_with(|| cx.focus_handle().tab_index(BUTTON_TAB_INDEX).tab_stop(true))
    }

    fn confirm(&mut self, _: &Confirm, _: &mut Window, cx: &mut Context<Self>) {
        if !self.accepts_submission() {
            return;
        }
        if let Some(selection) = self.state.confirm() {
            cx.emit(PickerEvent::Confirmed(selection));
        } else {
            cx.emit(PickerEvent::Submitted { secondary: false });
        }
    }

    fn secondary_confirm(&mut self, _: &SecondaryConfirm, _: &mut Window, cx: &mut Context<Self>) {
        if !self.accepts_submission() {
            return;
        }
        if let Some(selection) = self.state.confirm() {
            cx.emit(PickerEvent::SecondaryConfirmed(selection));
        } else {
            cx.emit(PickerEvent::Submitted { secondary: true });
        }
    }

    #[allow(
        clippy::unused_self,
        reason = "GPUI action listeners use the entity receiver."
    )]
    fn dismiss(&mut self, _: &Dismiss, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PickerEvent::Dismissed);
    }

    fn next_tab(&mut self, _: &NextTab, _: &mut Window, cx: &mut Context<Self>) {
        self.cycle_tab(1, cx);
    }

    fn previous_tab(&mut self, _: &PreviousTab, _: &mut Window, cx: &mut Context<Self>) {
        self.cycle_tab(-1, cx);
    }

    fn tab_pressed(&mut self, _: &TabPressed, window: &mut Window, cx: &mut Context<Self>) {
        if self.config.completion_on_tab
            && !matches!(self.state.status(), PickerStatus::Error(_))
            && self.focused_control(window).is_none()
        {
            if self.accepts_submission() {
                cx.emit(PickerEvent::CompletionRequested);
            }
        } else if !self.cycle_controls(false, window, cx) && self.accepts_submission() {
            self.move_selection(1, cx);
        }
    }

    fn shift_tab_pressed(
        &mut self,
        _: &ShiftTabPressed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.cycle_controls(true, window, cx) {
            self.move_selection(-1, cx);
        }
    }

    #[allow(
        clippy::unused_self,
        reason = "GPUI action listeners use the entity receiver."
    )]
    fn navigate_back(&mut self, _: &NavigateBack, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PickerEvent::NavigateBackRequested);
    }

    fn accepts_submission(&self) -> bool {
        matches!(
            self.state.status(),
            PickerStatus::Ready | PickerStatus::Empty(_)
        )
    }

    fn cycle_tab(&mut self, delta: isize, cx: &mut Context<Self>) {
        let current = self
            .config
            .tabs
            .iter()
            .position(|tab| tab.id.as_ref() == self.state.active_tab())
            .unwrap_or(0);
        if self.config.tabs.is_empty() {
            return;
        }
        let next = if delta > 0 {
            (current + 1) % self.config.tabs.len()
        } else {
            (current + self.config.tabs.len() - 1) % self.config.tabs.len()
        };
        let tab = self.config.tabs[next].id.clone();
        let _ = self.activate_tab(&tab, cx);
    }

    fn reset_list(&mut self) {
        self.scroll.reset(self.state.item_count());
        self.center_selection = true;
    }

    fn selected_index(&self) -> Option<usize> {
        let selected = self.state.selected_row_id()?;
        self.state.items().iter().position(|item| {
            item.selectable_id()
                .is_some_and(|candidate| candidate.as_ref() == selected)
        })
    }

    fn center_new_list(&mut self, layout: PickerLayout, panel_height: f32) {
        if !self.center_selection {
            return;
        }
        let Some(index) = self.selected_index() else {
            return;
        };
        self.center_selection = false;
        let heights = scrollbar_item_heights(layout, self.metrics.multiplier(), self.state.items());
        let visible = self.list_height(layout, panel_height);
        let above = heights[..index].iter().sum::<f32>();
        let offset = above - (visible - heights[index]) / 2.0;
        self.scroll
            .scroll_to(scrollbar_list_offset(&heights, offset));
    }

    fn scroll_to_selection(&self, keyboard_navigation: bool) {
        if let Some(index) = self.selected_index() {
            let first = self.state.items()[..index]
                .iter()
                .all(|item| matches!(item, PickerItem::Section(_)));
            let index = if first { 0 } else { index };
            if keyboard_navigation && self.scroll.bounds_for_item(index).is_none() {
                self.scroll.scroll_to(ListOffset {
                    item_ix: index,
                    offset_in_item: px(0.0),
                });
            } else {
                self.scroll.scroll_to_reveal_item(index);
            }
        }
    }

    fn limits(&self, layout: PickerLayout, window: &Window) -> PickerGeometry {
        let viewport = window.viewport_size();
        let mut metrics = PickerMetrics::default().scaled(self.metrics);
        if let Some(height) = self.config.height {
            metrics.popover_height = f32::from(self.metrics.scaled(height));
        }
        let mut width = self.config.width.map(|width| self.metrics.scaled(width));
        if let Some((anchor, mode)) = &self.dropdown
            && let Some(bounds) = anchor.get()
        {
            if *mode == DropdownWidth::MatchTrigger {
                width = Some(bounds.size.width);
            }
            let available =
                popover::dropdown_max_height(bounds, viewport, px(self.fitted_height(layout, &[])));
            metrics.popover_height = metrics.popover_height.min(f32::from(available));
        }
        let mut geometry = metrics.resolve(
            self.config.presentation,
            f32::from(viewport.width),
            f32::from(viewport.height),
        );
        if let Some(width) = width {
            geometry.width = f32::from(width)
                .min((f32::from(viewport.width) - metrics.viewport_margin * 2.0).max(0.0));
        }
        if self.config.compact {
            geometry.height = geometry.height.min(f32::from(self.metrics.scaled(268.0)));
        }
        geometry
    }

    fn fitted_height(&self, mut layout: PickerLayout, items: &[PickerItem]) -> f32 {
        if self.config.footer_style == PickerFooterStyle::Compact {
            layout.footer_height = 29.0;
        }
        let has_footer = !self.config.footer_actions.is_empty();
        let logical_height = content_height(
            layout,
            self.config.tabs.len(),
            items,
            self.state.status(),
            has_footer,
            self.config.searchable,
        );
        let borders = 2.0 + f32::from(has_footer);
        f32::from(self.metrics.scaled(logical_height - borders)) + borders
    }

    fn list_height(&self, layout: PickerLayout, panel_height: f32) -> f32 {
        panel_height - self.fitted_height(layout, &[])
            + f32::from(self.metrics.scaled(layout.status_height))
    }

    fn render_leading(
        leading: &PickerLeading,
        color: Hsla,
        metrics: Metrics,
        cx: &App,
    ) -> AnyElement {
        match leading {
            PickerLeading::Icon(icon) => {
                IconGlyph::new(*icon, metrics.icon_md(), color).into_any_element()
            }
            PickerLeading::Symbol(symbol) => {
                SymbolGlyph::new(symbol.clone(), metrics.icon_md(), color)
                    .or(Icon::Puzzle.name())
                    .into_any_element()
            }
            PickerLeading::Text(text) => div()
                .w(metrics.icon_md())
                .flex_none()
                .text_size(metrics.font_caption())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color)
                .child(text.clone())
                .into_any_element(),
            PickerLeading::Asset(path) => gpui::svg()
                .path(path.clone())
                .size(metrics.icon_md())
                .flex_none()
                .text_color(color)
                .into_any_element(),
            PickerLeading::Swatch(color) => div()
                .size(metrics.icon_md())
                .rounded(metrics.radius_sm())
                .bg(*color)
                .into_any_element(),
            PickerLeading::Drawn(drawing) => (drawing.draw)(metrics.icon_md(), cx),
        }
    }

    fn result_title(&self, title: SharedString) -> StyledText {
        let query = self.query().trim();
        if query.is_empty() {
            return StyledText::new(title);
        }
        let start = title
            .as_bytes()
            .windows(query.len())
            .position(|part| part.eq_ignore_ascii_case(query.as_bytes()));
        let matches = start.map(|start| {
            (
                start..start + query.len(),
                HighlightStyle {
                    font_weight: Some(FontWeight::SEMIBOLD),
                    underline: Some(UnderlineStyle {
                        color: Some(self.theme.fg_muted),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..Default::default()
                },
            )
        });
        StyledText::new(title).with_highlights(matches)
    }

    #[allow(
        clippy::too_many_lines,
        reason = "The declarative row tree keeps its layout and event handlers together."
    )]
    fn render_item(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.state.items().get(index).cloned() else {
            return div().into_any_element();
        };
        let layout = PickerLayout::resolve(self.config.presentation, self.config.compact);
        let metrics = self.metrics;
        match item {
            PickerItem::Section(label) => popover::header(&self.theme, metrics)
                .items_end()
                .px(metrics.scaled(layout.content_inset()))
                .pb(metrics.spacing1())
                .text_size(layout.section_size(metrics))
                .w_full()
                .h(self.metrics.scaled(layout.section_height))
                .truncate()
                .child(crate::accessibility::label(
                    SharedString::from(format!("picker-section-{index}")),
                    label,
                ))
                .into_any_element(),
            PickerItem::Row(row) => {
                let highlighted = self.state.selected_row_id() == Some(row.id.as_ref());
                let saved = row.selected || row.current;
                let row_inset = metrics.scaled(layout.row_inset);
                let surface = popover::surface_color(&self.theme);
                let mut fill = surface;
                if row.selected {
                    fill = fill.blend(self.theme.fg_alpha(Strengths::of(&self.theme).current));
                }
                if highlighted {
                    fill = fill.blend(self.theme.hover);
                }
                let accent = emphasis(&self.theme, self.theme.accent, fill);
                let secondary = self
                    .theme
                    .fg_alpha(self.theme.muted_over(&[fill]).a.max(0.75));
                let style = Style::new(self.theme.clone(), metrics);
                let id = row.id.clone();
                let hover_id = row.id.clone();
                let truncation = Truncation::default();
                let group = SharedString::from(format!("command-row-{}", row.id));
                let height = self.metrics.scaled(layout.height_of(&row));
                let stacked = layout.stacks(&row);
                let element_id = SharedString::from(format!("picker-row-{}", row.id));
                let content =
                    popover::menu_row(&self.theme, metrics, element_id, !row.disabled, false)
                        .px(row_inset)
                        .when(row.nested, |row| {
                            row.pl(row_inset + metrics.icon_md() + metrics.scaled(layout.item_gap))
                        })
                        .gap(metrics.scaled(layout.item_gap))
                        .rounded(metrics.scaled(layout.row_radius))
                        .when(row.selected || highlighted, |row| row.bg(fill))
                        .when(!row.disabled, |row| {
                            row.active(|active| active.bg(fill.blend(pressed(&self.theme))))
                        });
                let description = [
                    row.detail.as_ref(),
                    row.trailing.as_ref(),
                    row.badge.as_ref(),
                ]
                .into_iter()
                .flatten()
                .map(SharedString::as_ref)
                .collect::<Vec<_>>()
                .join(", ");
                let mut content = content
                    .debug_selector({
                        let id = row.id.clone();
                        move || format!("picker-row-{id}")
                    })
                    .role(Role::MenuItem)
                    .accessibility_id(format!("picker-row-{}", row.id))
                    .aria_label(row.title.clone())
                    .tooltip(truncation.tooltip(row.title.clone(), &style))
                    .aria_selected(highlighted)
                    .aria_disabled(row.disabled)
                    .when(row.current || row.selected, |element| {
                        element.aria_toggled(Toggled::True)
                    })
                    .when(!description.is_empty(), |element| {
                        element.aria_description(description)
                    })
                    .group(group.clone())
                    .relative()
                    .w_full()
                    .h(height)
                    .when(!row.disabled, |element| {
                        element
                            .on_hover(cx.listener(move |popover, hovered: &bool, _, cx| {
                                if *hovered {
                                    if popover.state.select_row(&hover_id).is_err() {
                                        return;
                                    }
                                    if let Some(selection) = popover.state.confirm() {
                                        cx.emit(PickerEvent::SelectionChanged(selection));
                                    }
                                    cx.notify();
                                }
                            }))
                            .on_press(cx.listener(
                                move |popover, event: &gpui::ClickEvent, _, cx| {
                                    if popover.state.select_row(&id).is_err() {
                                        return;
                                    }
                                    cx.emit(PickerEvent::RowClicked {
                                        row: id.clone(),
                                        shift: event.modifiers().shift,
                                        platform: event.modifiers().platform,
                                    });
                                    if popover.config.confirm_on_click
                                        && let Some(selection) = popover.state.confirm()
                                    {
                                        cx.emit(PickerEvent::Confirmed(selection));
                                    }
                                },
                            ))
                    });
                let marks = self.state.items().iter().any(PickerItem::is_current);
                if row.selected {
                    content = content.child(
                        div()
                            .absolute()
                            .left(metrics.spacing1())
                            .top(metrics.spacing2())
                            .bottom(metrics.spacing2())
                            .w(metrics.spacing1())
                            .rounded_full()
                            .bg(accent),
                    );
                }
                if let Some(leading) = &row.leading {
                    content = content.child(Self::render_leading(
                        leading,
                        self.theme.fg_muted,
                        metrics,
                        cx,
                    ));
                }
                let text = h_flex()
                    .min_w(px(0.0))
                    .gap(metrics.spacing4())
                    .child(
                        div()
                            .debug_selector({
                                let id = row.id.clone();
                                move || format!("picker-title-{id}")
                            })
                            .relative()
                            .min_w(px(0.0))
                            .when(row.detail.is_some(), |element| element.max_w(relative(0.6)))
                            .truncate()
                            .text_size(layout.title_size(metrics))
                            .font_weight(if saved {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .child(self.result_title(row.title.clone()))
                            .child(truncation.watch(&style, row.title.clone())),
                    )
                    .when_some(row.detail, |element, detail| {
                        element.child(
                            div()
                                .debug_selector({
                                    let id = row.id.clone();
                                    move || format!("picker-detail-{id}")
                                })
                                .min_w(px(0.0))
                                .flex_1()
                                .truncate()
                                .text_size(layout.detail_size(metrics))
                                .text_color(secondary)
                                .child(detail),
                        )
                    });
                let swatches = row.swatches;
                let preview = (!swatches.is_empty()).then(|| {
                    let diameter = metrics.scaled(layout.swatch_size);
                    let step = diameter / 2.0;
                    let width = swatches
                        .iter()
                        .skip(1)
                        .fold(diameter, |width, _| width + step);
                    let mut preview = div().relative().w(width).h(diameter).flex_none();
                    let mut left = px(0.0);
                    for (index, color) in swatches.into_iter().enumerate() {
                        preview = preview.child(
                            div()
                                .debug_selector({
                                    let id = row.id.clone();
                                    move || format!("picker-swatch-{id}-{index}")
                                })
                                .absolute()
                                .left(left)
                                .top_0()
                                .size(diameter)
                                .rounded_full()
                                .border_1()
                                .border_color(fill.blend(self.theme.surface))
                                .bg(color),
                        );
                        left += step;
                    }
                    preview
                });
                content = if stacked {
                    content.child(
                        v_flex()
                            .min_w(px(0.0))
                            .flex_1()
                            .gap(metrics.spacing1())
                            .pb(metrics.scaled(3.0))
                            .child(text)
                            .children(preview),
                    )
                } else {
                    content.child(text.flex_1()).children(preview)
                };
                let shows_actions = highlighted && !row.actions.is_empty();
                if let Some(trailing) = row.trailing.filter(|_| !shows_actions) {
                    content = content.child(
                        div()
                            .flex_none()
                            .max_w(relative(0.4))
                            .truncate()
                            .text_size(layout.detail_size(metrics))
                            .text_color(secondary)
                            .child(trailing),
                    );
                }
                if let Some(icon) = row.trailing_icon.filter(|_| !shows_actions) {
                    content = content.child(
                        div()
                            .debug_selector({
                                let id = row.id.clone();
                                move || format!("picker-trailing-icon-{id}")
                            })
                            .flex_none()
                            .child(IconGlyph::new(icon, metrics.icon_md(), secondary)),
                    );
                }
                if let Some(badge) = row.badge.filter(|_| !shows_actions) {
                    content = content.child(
                        controls::badge(&style, false)
                            .test_selector({
                                let id = row.id.clone();
                                move || format!("picker-badge-{id}")
                            })
                            .max_width(crate::Length::relative(0.4))
                            .child(div().min_w(px(0.)).truncate().child(badge)),
                    );
                }
                let mut hidden_actions = Vec::new();
                if !row.actions.is_empty() {
                    let mut actions = h_flex().flex_none().h_full().gap(metrics.spacing1()).when(
                        !highlighted,
                        |actions| {
                            actions
                                .absolute()
                                .top_0()
                                .right(if marks {
                                    row_inset + metrics.icon_md() + metrics.scaled(layout.item_gap)
                                } else {
                                    row_inset
                                })
                                .pl(metrics.spacing2())
                                .bg(fill)
                                .invisible()
                                .group_hover(group, Styled::visible)
                        },
                    );
                    let mut previous: Option<bool> = None;
                    for action in row.actions {
                        let apart = previous.is_some_and(|kind| kind != action.destructive);
                        previous = Some(action.destructive);
                        let row_id = row.id.clone();
                        let action_id = action.id.clone();
                        let disabled = action.disabled;
                        let accessible = tr!("%@: %@", action.label.as_ref(), row.title.as_ref());
                        let client_id = format!("picker-client-action-{row_id}-{action_id}");
                        let focus = highlighted
                            .then(|| {
                                self.controls.get(&Control::Row {
                                    row: row_id.clone(),
                                    action: action_id.clone(),
                                })
                            })
                            .flatten()
                            .cloned();
                        if !disabled && focus.is_none() {
                            let picker = cx.entity().downgrade();
                            let row_id = row_id.clone();
                            let action_id = action_id.clone();
                            hidden_actions.push(crate::accessibility::hidden_button(
                                client_id.clone(),
                                accessible.clone(),
                                move |_, _, cx| {
                                    let _ = picker.update(cx, |_, cx| {
                                        cx.emit(PickerEvent::RowAction {
                                            row: row_id.clone(),
                                            action: action_id.clone(),
                                        });
                                    });
                                },
                            ));
                        }
                        let color = if action.destructive {
                            self.theme.readable_over(self.theme.danger, fill)
                        } else {
                            secondary
                        };
                        let icon_only = action.icon.is_some();
                        let size = if layout.dense {
                            ControlSize::ExtraSmall
                        } else {
                            ControlSize::Small
                        };
                        let name =
                            SharedString::from(format!("picker-action-{}-{}", row_id, action.id));
                        actions = actions.child(
                            h_flex()
                                .id(name.clone())
                                .debug_selector(move || name.to_string())
                                .h(style.length(size.height()))
                                .when(icon_only, |element| element.w(style.length(size.height())))
                                .when(!icon_only, |element| element.px(metrics.spacing3()))
                                .when(apart, |element| element.ml(metrics.spacing6()))
                                .justify_center()
                                .on_mouse_down(gpui::MouseButton::Left, |_, window, cx| {
                                    window.prevent_default();
                                    cx.stop_propagation();
                                })
                                .when(disabled, |element| element.opacity(controls::DISABLED))
                                .when(!disabled, |element| {
                                    let element = controls::ghost_surface(
                                        &style,
                                        element,
                                        crate::Radius::SM,
                                        None,
                                    );
                                    let run = cx.listener(move |_, _: &gpui::ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        cx.emit(PickerEvent::RowAction {
                                            row: row_id.clone(),
                                            action: action_id.clone(),
                                        });
                                    });
                                    match focus {
                                        Some(focus) => element
                                            .role(Role::Button)
                                            .accessibility_id(client_id)
                                            .aria_label(accessible)
                                            .button_interaction(run)
                                            .track_focus(&focus),
                                        None => element.on_click(run),
                                    }
                                })
                                .when_some(action.icon, |element, icon| {
                                    element.child(Self::render_leading(&icon, color, metrics, cx))
                                })
                                .when(!icon_only, |element| {
                                    element
                                        .text_size(layout.detail_size(metrics))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(color)
                                        .child(action.label.clone())
                                }),
                        );
                    }
                    content = content.child(actions).children(hidden_actions);
                }
                if marks {
                    let mut slot = div().flex_none().w(metrics.icon_md());
                    if row.current {
                        slot = slot.child(popover::current_mark(&self.theme, metrics, fill));
                    }
                    content = content.child(slot);
                }
                div()
                    .w_full()
                    .h(height)
                    .px(self.metrics.scaled(layout.row_margin))
                    .child(content)
                    .into_any_element()
            }
        }
    }

    fn render_tab_strip(
        &self,
        layout: PickerLayout,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let inline = layout.inline_tabs;
        h_flex()
            .id("picker-tabs")
            .role(Role::TabList)
            .min_w(px(0.0))
            .gap(self.metrics.spacing1())
            .when(inline, |strip| strip.max_w(relative(0.55)))
            .children(self.config.tabs.iter().map(|tab| {
                let selected = tab.id.as_ref() == self.state.active_tab();
                let id = tab.id.clone();
                let name = SharedString::from(format!("picker-tab-{id}"));
                h_flex()
                    .id(name.clone())
                    .accessibility_id(name.clone())
                    .debug_selector(move || name.to_string())
                    .role(Role::Tab)
                    .aria_label(tab.label.clone())
                    .aria_selected(selected)
                    .relative()
                    .min_w(px(0.0))
                    .px(self.metrics.spacing4())
                    .h(self.metrics.scaled(layout.tab_height))
                    .rounded(self.metrics.radius_sm())
                    .cursor_pointer()
                    .text_size(layout.detail_size(self.metrics))
                    .text_color(if selected {
                        self.theme.fg
                    } else {
                        self.theme.fg_muted
                    })
                    .when(inline && selected, |tab| {
                        tab.bg(self.theme.bg)
                            .border_1()
                            .border_color(self.theme.border)
                    })
                    .when(!inline && selected, |tab| {
                        tab.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left(self.metrics.spacing4())
                                .right(self.metrics.spacing4())
                                .h(self.metrics.spacing1())
                                .rounded_full()
                                .bg(emphasis(
                                    &self.theme,
                                    self.theme.accent,
                                    popover::surface_color(&self.theme),
                                )),
                        )
                    })
                    .when(!selected, |tab| {
                        tab.hover(|hover| hover.text_color(self.theme.fg).bg(self.theme.hover))
                            .active(|active| {
                                active.bg(if inline {
                                    self.theme.bg
                                } else {
                                    gpui::transparent_black()
                                })
                            })
                    })
                    .on_press(cx.listener(move |picker, _, _, cx| {
                        let _ = picker.activate_tab(&id, cx);
                    }))
                    .child(div().min_w(px(0.0)).truncate().child(tab.label.clone()))
            }))
    }

    fn render_header(&self, layout: PickerLayout, gutter: Pixels, cx: &Context<Self>) -> gpui::Div {
        let metrics = self.metrics;
        let style = Style::new(self.theme.clone(), metrics);
        let tabs = layout.inline_tabs && self.config.tabs.len() > 1;
        let input = self.input.focus_handle(cx);
        let mut field = h_flex()
            .h_full()
            .flex_grow(1.)
            .min_w(px(0.0))
            .px(metrics.scaled(layout.row_inset))
            .gap(metrics.scaled(layout.item_gap))
            .rounded(metrics.scaled(layout.search_radius))
            .bg(self.theme.bg)
            .cursor_text();
        if self.can_navigate_back {
            let size = metrics.control_small();
            let back = h_flex()
                .id("picker-back")
                .debug_selector(|| "picker-back".into())
                .role(Role::Button)
                .accessibility_id("picker-back")
                .aria_label(tr!("Back"))
                .size(size)
                .mx((metrics.icon_md() - size) / 2.0)
                .flex_none()
                .justify_center()
                .on_press(cx.listener(|picker, _, window, cx| {
                    picker.navigate_back(&NavigateBack, window, cx);
                }))
                .child(IconGlyph::new(
                    Icon::ChevronLeft,
                    metrics.icon_md(),
                    self.theme.fg,
                ));
            field = field.child(controls::ghost_surface(
                &style,
                back,
                crate::Radius::SM,
                None,
            ));
        } else {
            field = field.child(IconGlyph::new(
                Icon::Search,
                metrics.icon_md(),
                self.theme.fg_muted,
            ));
        }
        let field = field
            .when_some(self.scope.as_ref(), |field, scope| {
                field.child(
                    h_flex()
                        .flex_none()
                        .max_w(relative(0.45))
                        .h(style.length(ControlSize::ExtraSmall.height()))
                        .px(metrics.spacing3())
                        .rounded(metrics.radius_sm())
                        .bg(self.theme.surface)
                        .text_size(layout.title_size(metrics))
                        .font_weight(FontWeight::MEDIUM)
                        .child(div().min_w(px(0.0)).truncate().child(scope.clone())),
                )
            })
            .child(text_input::growing_input(&self.input));
        h_flex()
            .debug_selector(|| "picker-header".into())
            .flex_none()
            .h(metrics.scaled(layout.search_height))
            .mt(metrics.scaled(layout.row_margin))
            .ml(metrics.scaled(layout.row_margin))
            .mr(metrics.scaled(layout.row_margin) + gutter)
            .mb(metrics.scaled(layout.search_gap))
            .gap(metrics.scaled(layout.item_gap))
            .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                window.focus(&input, cx);
                window.prevent_default();
            })
            .child(field)
            .when(tabs, |header| {
                header.child(self.render_tab_strip(layout, cx))
            })
    }

    fn status_message(
        &self,
        layout: PickerLayout,
        status: &PickerStatus,
        above: Pixels,
    ) -> gpui::Stateful<gpui::Div> {
        let metrics = self.metrics;
        let (message, icon) = match status {
            PickerStatus::Ready => (tr!("No matches"), None),
            PickerStatus::Empty(message) => (message.clone(), None),
            PickerStatus::Loading(message) => (message.clone(), Some(Icon::Loader)),
            PickerStatus::Error(message) => (message.clone(), Some(Icon::AlertCircle)),
        };
        let color = if matches!(status, PickerStatus::Error(_)) {
            self.theme.readable(self.theme.danger)
        } else {
            self.theme.fg_at_least(0.75)
        };
        let size = layout.title_size(metrics);
        let line_height = (size * 1.4).round();
        v_flex()
            .id("picker-status")
            .debug_selector(|| "picker-status".into())
            .flex_grow(1.)
            .min_h(px(0.0))
            .overflow_y_scroll()
            .child(
                h_flex()
                    .flex_shrink_0()
                    .items_start()
                    .my_auto()
                    .px(metrics.scaled(layout.content_inset()))
                    .pt(metrics.spacing3())
                    .pb(metrics.spacing3() + above)
                    .gap(metrics.scaled(layout.item_gap))
                    .text_size(size)
                    .line_height(line_height)
                    .text_color(color)
                    .when_some(icon, |row, icon| {
                        row.child(h_flex().flex_none().h(line_height).child(IconGlyph::new(
                            icon,
                            metrics.icon_md(),
                            color,
                        )))
                    })
                    .child(div().min_w(px(0.)).child(crate::accessibility::label(
                        "picker-status-message",
                        message,
                    ))),
            )
    }

    fn render_footer(&self, layout: PickerLayout, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.config.footer_actions.is_empty() {
            return None;
        }
        Some(
            popover::footer(&self.theme, self.metrics)
                .when(
                    self.config.presentation == PickerPresentation::Modal,
                    |footer| {
                        footer
                            .px(self.metrics.scaled(layout.content_inset()))
                            .py(self.metrics.spacing3())
                    },
                )
                .debug_selector(|| "picker-footer".into())
                .when(
                    self.config.footer_style == PickerFooterStyle::Compact,
                    |footer| {
                        footer
                            .p(self.metrics.spacing2())
                            .gap(self.metrics.spacing2())
                    },
                )
                .children(
                    self.config
                        .footer_actions
                        .iter()
                        .map(|action| self.render_footer_action(layout, action, cx)),
                )
                .into_any_element(),
        )
    }

    fn render_footer_action(
        &self,
        layout: PickerLayout,
        action: &PickerAction,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(on) = action.checked {
            return self.render_footer_switch(layout, action, on, cx);
        }
        let action_id = action.id.clone();
        let id = format!("picker-footer-{}", action.id);
        let label = if action.icon_only || action.shortcut.is_some() {
            ""
        } else {
            &action.label
        };
        let button = if action.destructive {
            controls::Button::danger(label)
        } else {
            controls::Button::secondary(label)
        };
        controls::button(
            &Style::new(self.theme.clone(), self.metrics),
            &id,
            button
                .named(&action.label)
                .size(if self.config.footer_style == PickerFooterStyle::Compact {
                    ControlSize::ExtraSmall
                } else {
                    ControlSize::Small
                })
                .enabled(!action.disabled),
            cx.listener(move |_, _, _, cx| {
                cx.emit(PickerEvent::FooterAction(action_id.clone()));
            }),
        )
        .debug_selector(move || id.clone())
        .when_some(
            self.controls.get(&Control::Footer(action.id.clone())),
            InteractiveElement::track_focus,
        )
        .text_size(if self.config.footer_style == PickerFooterStyle::Compact {
            self.metrics.font_body()
        } else {
            layout.detail_size(self.metrics)
        })
        .gap(self.metrics.spacing2())
        .when(
            self.config.footer_style == PickerFooterStyle::Compact && !action.icon_only,
            |button| button.flex_initial().min_w(px(0.0)),
        )
        .when_some(action.shortcut.as_ref(), |button, shortcut| {
            button
                .gap_0()
                .child(self.render_footer_label(action, shortcut))
        })
        .when_some(action.icon.clone(), |element, icon| {
            element.child(Self::render_leading(
                &icon,
                self.theme.fg_muted,
                self.metrics,
                cx,
            ))
        })
        .when(action.icon_only, |button| {
            button.w(self.metrics.control_small()).px_0().gap_0()
        })
        .when(action.icon_only || action.shortcut.is_some(), |button| {
            let label = action.shortcut.as_ref().map_or_else(
                || action.label.clone(),
                |shortcut| crate::shortcuts::with_key(&action.label, shortcut),
            );
            button.tooltip(crate::components::tooltip(label, &self.theme))
        })
        .into_any_element()
    }

    fn render_footer_switch(
        &self,
        layout: PickerLayout,
        action: &PickerAction,
        on: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let style = Style::new(self.theme.clone(), self.metrics);
        let id = format!("picker-footer-{}", action.id);
        let label_id = format!("picker-footer-label-{}", action.id);
        let action_id = action.id.clone();
        let switch = controls::Switch::new(&style, id, &action.label, on)
            .enabled(!action.disabled)
            .on_activate(cx.listener(move |_, _, _, cx| {
                cx.emit(PickerEvent::FooterAction(action_id.clone()));
            }))
            .on_press(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default();
            })
            .when_some(
                self.controls.get(&Control::Footer(action.id.clone())),
                crate::Stack::track_focus,
            );
        let action_id = action.id.clone();
        let label = div()
            .id(label_id.clone())
            .debug_selector(move || label_id.clone())
            .min_w(px(0.0))
            .truncate()
            .text_size(layout.detail_size(self.metrics))
            .child(action.label.clone())
            .map(|label| {
                if action.disabled {
                    return label.opacity(controls::DISABLED);
                }
                label
                    .cursor_pointer()
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(PickerEvent::FooterAction(action_id.clone()));
                    }))
            });
        h_flex()
            .min_w(px(0.0))
            .h(style.length(ControlSize::Small.height()))
            .mr_auto()
            .gap(self.metrics.spacing3())
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default();
            })
            .child(switch)
            .child(label)
            .into_any_element()
    }

    fn render_footer_label(&self, action: &PickerAction, shortcut: &SharedString) -> AnyElement {
        let label_id = format!("picker-footer-label-{}", action.id);
        let shortcut_id = format!("picker-footer-shortcut-{}", action.id);
        h_flex()
            .min_w(px(0.0))
            .gap(self.metrics.spacing2())
            .child(
                div()
                    .debug_selector(move || label_id.clone())
                    .min_w(px(0.0))
                    .truncate()
                    .child(action.label.clone()),
            )
            .child(
                div()
                    .debug_selector(move || shortcut_id.clone())
                    .flex_none()
                    .rounded(self.metrics.radius_sm())
                    .bg(self.theme.surface)
                    .px(self.metrics.spacing2())
                    .line_height(self.metrics.line_height_compact())
                    .text_size(self.metrics.font_footnote())
                    .text_color(self.theme.fg_at_least(0.75))
                    .child(shortcut.clone()),
            )
            .into_any_element()
    }

    #[allow(
        clippy::cast_possible_truncation,
        reason = "Scrollbar calculations return to GPUI f32 pixel coordinates."
    )]
    fn scrollbar_geometry(&self) -> Option<PickerScrollbarGeometry> {
        let viewport = self.scroll.viewport_bounds();
        let visible = f64::from(viewport.size.height);
        let layout = PickerLayout::resolve(self.config.presentation, self.config.compact);
        let scale = self.metrics.multiplier();
        let heights = scrollbar_item_heights(layout, scale, self.state.items());
        let vertical_inset = f32::from(self.metrics.scaled(layout.list_vertical_inset)) * 2.0;
        let content = heights.iter().sum::<f32>() + vertical_inset;
        let maximum = f64::from((content - f32::from(viewport.size.height)).max(0.0));
        let inset = f64::from(self.metrics.spacing2());
        let track = (visible - inset * 2.0).max(0.0);
        let offset = f64::from(
            scrollbar_offset(&heights, self.scroll.logical_scroll_top()).clamp(0.0, maximum as f32),
        );
        let thumb = ThumbGeometry::from_lengths(
            visible + maximum,
            visible,
            offset,
            track,
            MINIMUM_THUMB_LENGTH,
        )?;
        Some(PickerScrollbarGeometry {
            track_origin: viewport.origin.y + self.metrics.spacing2(),
            track_length: px(track as f32),
            thumb_origin: px(thumb.origin as f32),
            thumb_length: px(thumb.length as f32),
            maximum_offset: px(maximum as f32),
        })
    }

    fn begin_scrollbar_drag(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(geometry) = self.scrollbar_geometry() else {
            return;
        };
        let thumb_top = geometry.track_origin + geometry.thumb_origin;
        let thumb_bottom = thumb_top + geometry.thumb_length;
        let grab = if event.position.y >= thumb_top && event.position.y <= thumb_bottom {
            event.position.y - thumb_top
        } else {
            geometry.thumb_length / 2.0
        };
        self.leave_controls(window, cx);
        self.scroll.scrollbar_drag_started();
        self.scrollbar_drag = Some(grab);
        self.drag_scrollbar_to(event.position.y, geometry);
        cx.stop_propagation();
        cx.notify();
    }

    fn drag_scrollbar(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !event.dragging() || self.scrollbar_drag.is_none() {
            return;
        }
        let Some(geometry) = self.scrollbar_geometry() else {
            return;
        };
        self.drag_scrollbar_to(event.position.y, geometry);
        cx.stop_propagation();
        cx.notify();
    }

    fn drag_scrollbar_to(&self, pointer_y: Pixels, geometry: PickerScrollbarGeometry) {
        let travel = geometry.track_length - geometry.thumb_length;
        if travel <= px(0.0) {
            return;
        }
        let grab = self.scrollbar_drag.unwrap_or(geometry.thumb_length / 2.0);
        let origin = (pointer_y - geometry.track_origin - grab).clamp(px(0.0), travel);
        let offset = geometry.maximum_offset * (origin / travel);
        let layout = PickerLayout::resolve(self.config.presentation, self.config.compact);
        let heights = scrollbar_item_heights(layout, self.metrics.multiplier(), self.state.items());
        self.scroll
            .scroll_to(scrollbar_list_offset(&heights, f32::from(offset)));
    }

    fn end_scrollbar_drag(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.scrollbar_drag.take().is_some() {
            self.scroll.scrollbar_drag_ended();
            cx.notify();
        }
    }

    fn render_scrollbar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let geometry = self.scrollbar_geometry()?;
        let dragging = self.scrollbar_drag.is_some();
        Some(
            div()
                .id("picker-scrollbar")
                .debug_selector(|| "picker-scrollbar".into())
                .absolute()
                .right(match self.config.presentation {
                    PickerPresentation::Modal => px(0.0),
                    PickerPresentation::Popover => -self.metrics.scaled(popover::PADDING),
                })
                .top(self.metrics.spacing2())
                .w(self.metrics.scaled(8.0))
                .h(geometry.track_length)
                .cursor_pointer()
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(Self::begin_scrollbar_drag),
                )
                .child(
                    div()
                        .absolute()
                        .right(self.metrics.spacing1())
                        .top(geometry.thumb_origin)
                        .w(thumb_width(dragging) * self.metrics.multiplier())
                        .h(geometry.thumb_length)
                        .rounded_full()
                        .bg(thumb_color(&self.theme, dragging)),
                )
                .into_any_element(),
        )
    }
}

#[derive(Clone, Copy)]
struct PickerScrollbarGeometry {
    track_origin: Pixels,
    track_length: Pixels,
    thumb_origin: Pixels,
    thumb_length: Pixels,
    maximum_offset: Pixels,
}

impl Render for Picker {
    #[allow(
        clippy::too_many_lines,
        reason = "The declarative popup tree keeps its focus and layout behavior together."
    )]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focused {
            self.focused = true;
            let home = self.keyboard_home(cx);
            window.defer(cx, move |window, cx| window.focus(&home, cx));
        }
        self.sync_controls(window, cx);
        let layout = PickerLayout::resolve(self.config.presentation, self.config.compact);
        let mut geometry = self.limits(layout, window);
        let tallest = geometry.height;
        geometry.height = self.fitted_height(layout, self.state.items()).min(tallest);
        let listed = *self.state.status() == PickerStatus::Ready && self.state.item_count() > 0;
        self.center_new_list(layout, geometry.height);
        let mut notice = self.notice.as_mut().filter(|_| listed);
        if let Some(notice) = &mut notice
            && !std::mem::replace(&mut notice.placed, true)
        {
            cx.defer_in(window, |picker, _, cx| {
                picker.scroll_to_selection(true);
                cx.notify();
            });
        }
        let notice = notice.map(|notice| notice.message.clone());
        let gutter = if self.fitted_height(layout, self.state.items()) > geometry.height
            || (notice.is_some() && self.scrollbar_geometry().is_some())
        {
            self.metrics.scaled(SCROLLBAR_GUTTER)
        } else {
            px(0.0)
        };
        let surface = popover::surface(&self.theme, self.metrics).when(
            self.config.presentation == PickerPresentation::Modal,
            |surface| {
                surface
                    .p_0()
                    .gap_0()
                    .rounded(self.metrics.scaled(12.0))
                    .shadow(crate::theme::Elevation::Modal.shadow(self.theme.bg))
            },
        );
        let mut panel = surface
            .id(self.config.id.clone())
            .debug_selector(|| self.config.id.to_string())
            .role(Role::Group)
            .accessibility_id(self.config.id.clone())
            .when(!self.config.searchable, |panel| {
                panel.aria_label(self.config.placeholder.clone())
            })
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::secondary_confirm))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::next_tab))
            .on_action(cx.listener(Self::previous_tab))
            .on_action(cx.listener(Self::tab_pressed))
            .on_action(cx.listener(Self::shift_tab_pressed))
            .on_action(cx.listener(Self::navigate_back))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_move(cx.listener(Self::drag_scrollbar))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(Self::end_scrollbar_drag),
            )
            .on_mouse_up_out(
                gpui::MouseButton::Left,
                cx.listener(Self::end_scrollbar_drag),
            )
            .w(px(geometry.width))
            .map(|panel| {
                if listed && notice.is_none() {
                    panel.h(px(geometry.height))
                } else {
                    panel.min_h(px(geometry.height)).max_h(px(tallest))
                }
            })
            .overflow_hidden();
        if self.config.tabs.len() > 1 && !layout.inline_tabs {
            panel = panel.child(
                h_flex()
                    .px(self.metrics.scaled(layout.row_margin))
                    .pt(self.metrics.spacing4())
                    .child(self.render_tab_strip(layout, cx)),
            );
        }
        if self.config.searchable {
            panel = panel.child(self.render_header(layout, gutter, cx));
        }
        let list = gpui::list(
            self.scroll.clone(),
            cx.processor(move |popover, index: usize, _, cx| {
                if popover.config.presentation == PickerPresentation::Popover {
                    let layout =
                        PickerLayout::resolve(popover.config.presentation, popover.config.compact);
                    let height = popover.state.items().get(index).map_or(0.0, |item| {
                        layout.item_extent(item, index, popover.state.item_count())
                    });
                    div()
                        .w_full()
                        .h(popover.metrics.scaled(height))
                        .pr(gutter)
                        .child(popover.render_item(index, cx))
                        .into_any_element()
                } else {
                    div()
                        .w_full()
                        .pr(gutter)
                        .child(popover.render_item(index, cx))
                        .into_any_element()
                }
            }),
        )
        .w_full()
        .flex_grow(1.)
        .min_h(px(0.0))
        .py(self.metrics.scaled(layout.list_vertical_inset));
        let list = v_flex()
            .relative()
            .min_h(px(0.0))
            .map(|list| {
                if notice.is_some() {
                    list.h(px(self.list_height(layout, geometry.height)))
                } else {
                    list.flex_grow(1.)
                }
            })
            .on_scroll(cx.listener(|picker, _, window, cx| {
                picker.leave_controls(window, cx);
            }))
            .child(list)
            .when_some(self.render_scrollbar(cx), |element, scrollbar| {
                element.child(scrollbar)
            });
        panel = if listed {
            panel.child(list).children(notice.map(|notice| {
                let inset = self.metrics.scaled(layout.list_vertical_inset);
                self.status_message(layout, &PickerStatus::Error(notice), inset)
                    .flex_grow(0.)
                    .flex_shrink_0()
                    .max_h(px(tallest / 2.0))
            }))
        } else {
            let above = if self.config.searchable {
                self.metrics.scaled(layout.search_gap)
            } else {
                px(0.0)
            };
            panel.child(self.status_message(layout, self.state.status(), above))
        };
        if let Some(footer) = self.render_footer(layout, cx) {
            panel = panel.child(footer);
        }
        match self.config.presentation {
            PickerPresentation::Modal => v_flex()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .items_center()
                .when(geometry.backdrop, |element| {
                    element.bg(popover::modal_backdrop(&self.theme))
                })
                .pt(px(geometry.top))
                .child(panel)
                .into_any_element(),
            PickerPresentation::Popover => panel.into_any_element(),
        }
    }
}

impl std::fmt::Debug for Picker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Picker")
            .field("config", &self.config)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<PickerItem> {
        vec![
            PickerItem::section("Local Branches"),
            PickerItem::row("main"),
            PickerItem::row("feature"),
            PickerItem::section("Remote Branches"),
            PickerItem::row("origin/main"),
        ]
    }

    #[test]
    fn a_search_highlights_its_first_match_instead_of_the_current_choice() {
        let fonts = |names: &[&str]| {
            names
                .iter()
                .map(|&name| {
                    let mut row = PickerRow::new(name, name);
                    row.current = name == "SF Mono";
                    PickerItem::Row(row)
                })
                .collect::<Vec<_>>()
        };
        let mut state = PickerState::new(["fonts"]);
        state.set_items(fonts(&["Menlo", "Monaco", "SF Mono"]));
        assert_eq!(state.selected_row_id(), Some("SF Mono"));

        state.set_query("mon");
        state.set_items(fonts(&["Monaco", "SF Mono"]));
        assert_eq!(state.selected_row_id(), Some("Monaco"));

        state.set_query("");
        state.set_items(fonts(&["Menlo", "Monaco", "SF Mono"]));
        assert_eq!(state.selected_row_id(), Some("SF Mono"));
    }

    #[test]
    fn replacing_items_retains_identity_or_selects_the_first_actionable_row() {
        let mut state = PickerState::new(["branches"]);
        state.set_items(rows());
        state.select_last();
        assert_eq!(state.selected_row_id(), Some("origin/main"));

        state.set_items(vec![
            PickerItem::section("Local Branches"),
            PickerItem::row("main"),
            PickerItem::row("origin/main"),
        ]);
        assert_eq!(state.selected_row_id(), Some("origin/main"));

        state.set_items(vec![
            PickerItem::section("Local Branches"),
            PickerItem::row("main"),
        ]);
        assert_eq!(state.selected_row_id(), Some("main"));
    }
}

#[cfg(test)]
mod gpui_regression_tests {
    use super::*;
    use crate::theme::ColorScheme;
    use gpui::{TestAppContext, VisualTestContext};

    struct Host {
        popover: Entity<Picker>,
        events: Vec<PickerEvent>,
        _subscription: Subscription,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("popover-test-host")
                .size_full()
                .child(self.popover.clone())
        }
    }

    fn open(
        cx: &mut TestAppContext,
        presentation: PickerPresentation,
        completion_on_tab: bool,
    ) -> (Entity<Host>, &mut VisualTestContext) {
        open_searchable(cx, presentation, completion_on_tab, true)
    }

    fn open_searchable(
        cx: &mut TestAppContext,
        presentation: PickerPresentation,
        completion_on_tab: bool,
        searchable: bool,
    ) -> (Entity<Host>, &mut VisualTestContext) {
        cx.update(|cx| crate::shortcuts::register(crate::shortcuts::defaults(), cx));
        let (host, cx) = cx.add_window_view(|_, cx| {
            let popover = cx.new(|cx| {
                Picker::new(
                    PickerConfig {
                        id: "tested-popover".into(),
                        presentation,

                        tabs: vec![
                            PickerTab::new("first", "First"),
                            PickerTab::new("second", "Second"),
                        ],
                        placeholder: "Search".into(),
                        footer_actions: Vec::new(),
                        footer_style: PickerFooterStyle::Standard,

                        width: None,
                        height: None,
                        compact: false,
                        searchable,
                        completion_on_tab,
                        confirm_on_click: false,
                    },
                    Rc::new(Theme::from_scheme(&ColorScheme::default())),
                    Metrics::new(1.0),
                    cx,
                )
            });
            let subscription = cx.subscribe(&popover, |host: &mut Host, _, event, _| {
                host.events.push(event.clone());
            });
            Host {
                popover,
                events: Vec::new(),
                _subscription: subscription,
            }
        });
        let popover = host.read_with(cx, |host, _| host.popover.clone());
        if searchable {
            cx.update(|window, cx| window.focus(&popover.read(cx).input.focus_handle(cx), cx));
        }
        cx.run_until_parked();
        (host, cx)
    }

    #[gpui::test]
    fn a_list_without_a_search_field_takes_the_keyboard(cx: &mut TestAppContext) {
        let (host, cx) = open_searchable(cx, PickerPresentation::Popover, false, false);
        let picker = host.read_with(cx, |host, _| host.popover.clone());
        picker.update(cx, |picker, cx| {
            picker.set_items(vec![PickerItem::row("only")], cx);
        });
        cx.run_until_parked();

        cx.simulate_keystrokes("enter escape");

        host.read_with(cx, |host, _| {
            assert_eq!(
                host.events,
                [
                    PickerEvent::Confirmed(PickerSelection::new("only")),
                    PickerEvent::Dismissed,
                ]
            );
        });
    }

    #[gpui::test]
    #[cfg(debug_assertions)]
    fn reselecting_a_picker_tab_does_not_emit_another_change(cx: &mut TestAppContext) {
        let (host, cx) = open(cx, PickerPresentation::Modal, false);
        for selector in ["picker-tab-first", "picker-tab-second", "picker-tab-second"] {
            let tab = cx.debug_bounds(selector).expect("picker tab");
            cx.simulate_click(tab.center(), gpui::Modifiers::none());
            cx.run_until_parked();
        }
        host.read_with(cx, |host, _| {
            assert_eq!(host.events, [PickerEvent::TabChanged("second".into())]);
        });
    }

    #[gpui::test]
    fn the_search_field_can_take_the_keyboard_back(cx: &mut TestAppContext) {
        let (host, cx) = open(cx, PickerPresentation::Modal, true);
        let popover = host.read_with(cx, |host, _| host.popover.clone());
        cx.update(Window::blur);
        cx.run_until_parked();
        popover.update(cx, Picker::focus_query);
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert!(popover.read(cx).input.focus_handle(cx).is_focused(window));
        });
    }

    #[gpui::test]
    fn pressing_beside_the_search_text_keeps_the_keyboard_in_it(cx: &mut TestAppContext) {
        let (host, cx) = open(cx, PickerPresentation::Popover, false);
        let picker = host.read_with(cx, |host, _| host.popover.clone());
        cx.update(Window::blur);
        let header = cx.debug_bounds("picker-header").expect("header");
        cx.simulate_click(
            header.origin + gpui::point(px(3.0), px(3.0)),
            gpui::Modifiers::none(),
        );
        cx.simulate_input("main");
        assert_eq!(
            picker.read_with(cx, |picker, _| picker.query().to_owned()),
            "main"
        );
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn wrapping_in_a_long_list_reveals_the_result_that_enter_confirms(cx: &mut TestAppContext) {
        let (host, cx) = open(cx, PickerPresentation::Popover, false);
        let picker = host.read_with(cx, |host, _| host.popover.clone());
        picker.update(cx, |picker, cx| {
            picker.set_items(
                (0..80)
                    .map(|index| PickerItem::row(format!("branch-{index}")).disabled(index == 79))
                    .collect(),
                cx,
            );
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("up");
        cx.run_until_parked();
        let target = cx
            .debug_bounds("picker-row-branch-78")
            .expect("wrapped selection");
        cx.simulate_keystrokes("enter");
        host.read_with(cx, |host, _| {
            let selection = PickerSelection::new("branch-78");
            assert_eq!(
                host.events,
                [
                    PickerEvent::SelectionChanged(selection.clone()),
                    PickerEvent::Confirmed(selection),
                ]
            );
        });
        cx.simulate_click(target.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        host.read_with(cx, |host, _| {
            assert!(host.events.contains(&PickerEvent::RowClicked {
                row: "branch-78".into(),
                shift: false,
                platform: false,
            }));
        });
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn a_notice_under_a_full_list_leaves_the_row_that_enter_confirms_in_view(
        cx: &mut TestAppContext,
    ) {
        let (host, cx) = open(cx, PickerPresentation::Popover, false);
        let picker = host.read_with(cx, |host, _| host.popover.clone());
        picker.update(cx, |picker, cx| {
            picker.set_items(
                (0..80)
                    .map(|index| PickerItem::row(format!("branch-{index}")))
                    .collect(),
                cx,
            );
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("up");
        cx.run_until_parked();
        picker.update(cx, |picker, cx| {
            picker.set_notice(Some("Could not read this folder".into()), cx);
        });
        cx.run_until_parked();
        let row = cx.debug_bounds("picker-row-branch-79").expect("selection");
        let notice = cx.debug_bounds("picker-status").expect("notice");
        assert!(row.bottom() <= notice.top());
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn refreshing_the_same_rows_keeps_the_highlight_and_scroll_position(cx: &mut TestAppContext) {
        let (host, cx) = open(cx, PickerPresentation::Popover, false);
        let picker = host.read_with(cx, |host, _| host.popover.clone());
        let rows = |current: usize| {
            (0..80)
                .map(|index| {
                    let mut row =
                        PickerRow::new(format!("branch-{index}"), format!("branch-{index}"));
                    row.current = index == current;
                    PickerItem::Row(row)
                })
                .collect::<Vec<_>>()
        };
        picker.update(cx, |picker, cx| picker.set_items(rows(0), cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("up up");
        cx.run_until_parked();
        assert!(cx.debug_bounds("picker-row-branch-78").is_some());
        picker.update(cx, |picker, cx| picker.set_items(rows(78), cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("picker-row-branch-78").is_some());
        assert!(cx.debug_bounds("picker-row-branch-0").is_none());
        cx.simulate_keystrokes("enter");
        host.read_with(cx, |host, _| {
            assert_eq!(
                host.events.last(),
                Some(&PickerEvent::Confirmed(PickerSelection::new("branch-78")))
            );
        });
    }

    #[gpui::test]
    fn a_search_that_keeps_every_row_still_highlights_the_first(cx: &mut TestAppContext) {
        let (host, cx) = open(cx, PickerPresentation::Popover, false);
        let picker = host.read_with(cx, |host, _| host.popover.clone());
        let rows = || {
            ["Menlo", "SF Mono"].map(|name| {
                let mut row = PickerRow::new(name, name);
                row.current = name == "SF Mono";
                PickerItem::Row(row)
            })
        };
        picker.update(cx, |picker, cx| picker.set_items(rows().into(), cx));
        cx.run_until_parked();
        cx.simulate_input("m");
        picker.update(cx, |picker, cx| picker.set_items(rows().into(), cx));
        picker.read_with(cx, |picker, _| {
            assert_eq!(picker.selected_row_id(), Some("Menlo"));
        });
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn a_list_opens_at_the_current_choice(cx: &mut TestAppContext) {
        let (host, cx) = open(cx, PickerPresentation::Popover, false);
        let picker = host.read_with(cx, |host, _| host.popover.clone());
        picker.update(cx, |picker, cx| {
            picker.set_items(
                (0..80)
                    .map(|index| {
                        let mut row =
                            PickerRow::new(format!("font-{index}"), format!("font-{index}"));
                        row.current = index == 60;
                        PickerItem::Row(row)
                    })
                    .collect(),
                cx,
            );
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("picker-row-font-60").is_some());
        cx.simulate_keystrokes("enter");
        host.read_with(cx, |host, _| {
            assert_eq!(
                host.events,
                [PickerEvent::Confirmed(PickerSelection::new("font-60"))]
            );
        });
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn clearing_a_search_that_kept_every_row_shows_the_current_choice(cx: &mut TestAppContext) {
        let (host, cx) = open(cx, PickerPresentation::Popover, false);
        let picker = host.read_with(cx, |host, _| host.popover.clone());
        let list = |cx: &mut VisualTestContext| {
            picker.update(cx, |picker, cx| {
                picker.set_items(
                    (0..80)
                        .map(|index| {
                            let id = format!("font-{index}");
                            let mut row = PickerRow::new(id.clone(), id);
                            row.current = index == 60;
                            PickerItem::Row(row)
                        })
                        .collect(),
                    cx,
                );
            });
            cx.run_until_parked();
        };
        list(cx);
        cx.simulate_input("f");
        list(cx);
        assert!(cx.debug_bounds("picker-row-font-0").is_some());
        cx.simulate_keystrokes("backspace");
        list(cx);
        picker.read_with(cx, |picker, _| {
            assert_eq!(picker.selected_row_id(), Some("font-60"));
        });
        assert!(cx.debug_bounds("picker-row-font-60").is_some());
    }

    #[gpui::test]
    fn returning_to_the_first_row_shows_the_heading_above_it(cx: &mut TestAppContext) {
        let (host, cx) = open(cx, PickerPresentation::Popover, false);
        let picker = host.read_with(cx, |host, _| host.popover.clone());
        picker.update(cx, |picker, cx| {
            let rows = (0..80).map(|index| PickerItem::row(format!("branch-{index}")));
            picker.set_items(
                std::iter::once(PickerItem::section("Recent"))
                    .chain(rows)
                    .collect(),
                cx,
            );
        });
        cx.run_until_parked();
        let top = |cx: &mut VisualTestContext| {
            picker.read_with(cx, |picker, _| picker.scroll.logical_scroll_top().item_ix)
        };
        cx.simulate_keystrokes("up");
        cx.run_until_parked();
        assert!(top(cx) > 1);
        picker.update(cx, |picker, cx| {
            picker.select_row("branch-0", cx).expect("first row");
        });
        cx.run_until_parked();
        assert_eq!(top(cx), 0);
    }

    #[gpui::test]
    fn keyboard_navigation_skips_disabled_picker_footer_actions(cx: &mut TestAppContext) {
        let (host, cx) = open(cx, PickerPresentation::Modal, true);
        let popover = host.read_with(cx, |host, _| host.popover.clone());
        popover.update(cx, |popover, cx| {
            popover.config.footer_style = PickerFooterStyle::Compact;
            popover.set_footer_actions(
                vec![
                    PickerAction::new("primary", "Open"),
                    PickerAction::new("disabled", "Remove").disabled(true),
                    PickerAction::new("folder", "Choose Folder").icon_only(Icon::Folder),
                ],
                cx,
            );
        });
        cx.run_until_parked();
        for _ in 0..2 {
            cx.update(Window::focus_next);
            cx.simulate_keystrokes("space");
        }
        host.read_with(cx, |host, _| {
            assert_eq!(
                host.events,
                [
                    PickerEvent::FooterAction("primary".into()),
                    PickerEvent::FooterAction("folder".into()),
                ]
            );
        });
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn icon_footer_actions_remain_independently_clickable(cx: &mut TestAppContext) {
        let (host, cx) = open(cx, PickerPresentation::Modal, true);
        let popover = host.read_with(cx, |host, _| host.popover.clone());
        popover.update(cx, |popover, cx| {
            popover.config.footer_style = PickerFooterStyle::Compact;
            popover.set_footer_actions(
                vec![
                    PickerAction::new("finder", "Finder…").icon_only(Icon::Folder),
                    PickerAction::new("location", "Search Location…").icon_only(Icon::Search),
                ],
                cx,
            );
        });
        cx.run_until_parked();
        for id in ["picker-footer-finder", "picker-footer-location"] {
            let bounds = cx.debug_bounds(id).expect("icon button");
            cx.simulate_click(bounds.center(), gpui::Modifiers::none());
            cx.run_until_parked();
        }
        host.read_with(cx, |host, _| {
            assert_eq!(
                host.events,
                [
                    PickerEvent::FooterAction("finder".into()),
                    PickerEvent::FooterAction("location".into()),
                ]
            );
        });
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn compact_footer_keeps_long_shortcuts_visible_when_the_panel_narrows(cx: &mut TestAppContext) {
        let (host, cx) = open(cx, PickerPresentation::Modal, true);
        let popover = host.read_with(cx, |host, _| host.popover.clone());
        popover.update(cx, |popover, cx| {
            popover.config.footer_style = PickerFooterStyle::Compact;
            let mut primary = PickerAction::new("primary", "Create & Add Project");
            primary.shortcut = Some("ctrl-alt-enter".into());
            let mut secondary = PickerAction::new("secondary", "Terminal in Home");
            secondary.shortcut = Some("ctrl-shift-enter".into());
            popover.set_footer_actions(
                vec![
                    primary,
                    secondary,
                    PickerAction::new("finder", "Finder…").icon_only(Icon::Folder),
                    PickerAction::new("location", "Search Location…").icon_only(Icon::Search),
                ],
                cx,
            );
        });
        let ids = [
            "picker-footer-primary",
            "picker-footer-secondary",
            "picker-footer-finder",
            "picker-footer-location",
        ];
        let mut hint_widths = None;
        for width in [600.0, 360.0] {
            cx.simulate_resize(gpui::size(px(width), px(600.0)));
            cx.run_until_parked();
            let panel = cx.debug_bounds("tested-popover").expect("panel");
            let actions = ids.map(|id| cx.debug_bounds(id).expect("button"));
            for action in actions {
                assert!(action.left() >= panel.left());
                assert!(action.right() <= panel.right());
                assert_eq!(action.top(), actions[0].top());
                assert_eq!(action.size.height, px(20.0));
            }
            for pair in actions.windows(2) {
                assert!(pair[0].right() < pair[1].left());
            }
            let hints = [
                (
                    "picker-footer-label-primary",
                    "picker-footer-shortcut-primary",
                ),
                (
                    "picker-footer-label-secondary",
                    "picker-footer-shortcut-secondary",
                ),
            ]
            .map(|(label, shortcut)| {
                let label = cx.debug_bounds(label).expect("label");
                let shortcut = cx.debug_bounds(shortcut).expect("shortcut");
                assert!(label.size.width > px(0.0));
                assert!(label.right() < shortcut.left());
                shortcut
            });
            for (hint, action) in hints.into_iter().zip(actions) {
                assert!(hint.left() >= action.left());
                assert!(hint.right() <= action.right());
            }
            let widths = hints.map(|hint| hint.size.width);
            if let Some(previous) = hint_widths {
                assert_eq!(widths, previous);
            }
            hint_widths = Some(widths);
        }
        for id in ids {
            let bounds = cx.debug_bounds(id).expect("button");
            cx.simulate_click(bounds.center(), gpui::Modifiers::none());
            cx.run_until_parked();
        }
        host.read_with(cx, |host, _| {
            assert_eq!(
                host.events,
                ["primary", "secondary", "finder", "location"]
                    .map(|id| PickerEvent::FooterAction(id.into()))
            );
        });
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn row_actions_never_activate_the_result_underneath(cx: &mut TestAppContext) {
        let (host, cx) = open(cx, PickerPresentation::Popover, false);
        let picker = host.read_with(cx, |host, _| host.popover.clone());
        picker.update(cx, |picker, cx| {
            picker.config.confirm_on_click = true;
            let mut row = PickerRow::new("branch", "feature");
            row.actions = vec![
                PickerAction::new("rename", "Rename"),
                PickerAction::new("delete", "Delete").disabled(true),
            ];
            picker.set_items(vec![PickerItem::Row(row)], cx);
        });
        cx.run_until_parked();
        let row = cx.debug_bounds("picker-row-branch").expect("result");
        cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
        cx.run_until_parked();
        host.update(cx, |host, _| host.events.clear());
        for id in ["picker-action-branch-delete", "picker-action-branch-rename"] {
            let action = cx.debug_bounds(id).expect("row action");
            cx.simulate_click(action.center(), gpui::Modifiers::none());
            cx.run_until_parked();
        }
        cx.simulate_keystrokes("enter");
        host.read_with(cx, |host, _| {
            assert_eq!(
                host.events,
                [
                    PickerEvent::RowAction {
                        row: "branch".into(),
                        action: "rename".into()
                    },
                    PickerEvent::Confirmed(PickerSelection::new("branch")),
                ]
            );
        });
    }

    #[gpui::test]
    fn hidden_status_rows_do_not_receive_keyboard_actions(cx: &mut TestAppContext) {
        let (host, cx) = open(cx, PickerPresentation::Popover, true);
        let popover = host.read_with(cx, |host, _| host.popover.clone());
        popover.update(cx, |popover, cx| {
            popover.set_items(vec![PickerItem::row("old"), PickerItem::row("next")], cx);
        });
        for status in [
            PickerStatus::Loading("Searching".into()),
            PickerStatus::Error("Failed".into()),
        ] {
            popover.update(cx, |popover, cx| popover.set_status(status, cx));
            cx.run_until_parked();
            cx.simulate_keystrokes(if cfg!(target_os = "macos") {
                "down up enter alt-enter cmd-enter tab shift-tab"
            } else {
                "down up enter alt-enter ctrl-shift-enter tab shift-tab"
            });
            assert_eq!(host.read_with(cx, |host, _| host.events.clone()), []);
        }
        popover.update(cx, |popover, cx| {
            popover.set_status(PickerStatus::Empty("No results".into()), cx);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "down up enter alt-enter cmd-enter tab shift-tab"
        } else {
            "down up enter alt-enter ctrl-shift-enter tab shift-tab"
        });
        assert_eq!(
            host.read_with(cx, |host, _| host.events.clone()),
            vec![
                PickerEvent::Submitted { secondary: false },
                PickerEvent::Submitted { secondary: true },
                PickerEvent::Submitted { secondary: true },
                PickerEvent::CompletionRequested,
            ]
        );
        host.update(cx, |host, _| host.events.clear());
        popover.update(cx, |popover, cx| {
            popover.set_status(PickerStatus::Ready, cx);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        assert_eq!(
            host.read_with(cx, |host, _| host.events.clone()),
            vec![PickerEvent::Confirmed(PickerSelection::new("old"))]
        );
    }

    fn row_with_actions(id: impl Into<SharedString>, actions: &[&'static str]) -> PickerItem {
        let id = id.into();
        let mut row = PickerRow::new(id.clone(), id);
        row.actions = actions
            .iter()
            .map(|action| PickerAction::new(*action, *action))
            .collect();
        PickerItem::Row(row)
    }

    fn open_with_controls(
        cx: &mut TestAppContext,
        completion_on_tab: bool,
    ) -> (Entity<Host>, Entity<Picker>, &mut VisualTestContext) {
        let (host, cx) = open(cx, PickerPresentation::Popover, completion_on_tab);
        let picker = host.read_with(cx, |host, _| host.popover.clone());
        picker.update(cx, |picker, cx| {
            picker.set_items(
                vec![
                    row_with_actions("feature", &["delete"]),
                    row_with_actions("topic", &["delete"]),
                ],
                cx,
            );
            picker.set_footer_actions(
                vec![
                    PickerAction::new("refresh", "Refresh"),
                    PickerAction::new("create", "New Branch"),
                ],
                cx,
            );
        });
        cx.run_until_parked();
        (host, picker, cx)
    }

    fn ran(host: &Entity<Host>, cx: &mut VisualTestContext) -> Vec<PickerEvent> {
        host.update(cx, |host, _| {
            std::mem::take(&mut host.events)
                .into_iter()
                .filter(|event| !matches!(event, PickerEvent::SelectionChanged(_)))
                .collect()
        })
    }

    fn row_action(row: &'static str, action: &'static str) -> PickerEvent {
        PickerEvent::RowAction {
            row: row.into(),
            action: action.into(),
        }
    }

    #[gpui::test]
    fn tab_reaches_the_highlighted_rows_actions_then_the_footer(cx: &mut TestAppContext) {
        let (host, _, cx) = open_with_controls(cx, false);

        cx.simulate_keystrokes("down tab enter");
        assert_eq!(ran(&host, cx), [row_action("topic", "delete")]);

        cx.simulate_keystrokes("tab space");
        assert_eq!(
            ran(&host, cx),
            [PickerEvent::FooterAction("refresh".into())]
        );

        cx.simulate_keystrokes("shift-tab shift-tab shift-tab enter");
        assert_eq!(ran(&host, cx), [PickerEvent::FooterAction("create".into())]);

        cx.simulate_keystrokes("tab enter");
        assert_eq!(
            ran(&host, cx),
            [PickerEvent::Confirmed(PickerSelection::new("topic"))]
        );
    }

    #[gpui::test]
    fn arrows_take_the_keyboard_from_a_control_back_to_the_list(cx: &mut TestAppContext) {
        let (host, _, cx) = open_with_controls(cx, false);

        cx.simulate_keystrokes("tab down enter");
        assert_eq!(
            ran(&host, cx),
            [PickerEvent::Confirmed(PickerSelection::new("topic"))]
        );

        cx.simulate_keystrokes("shift-tab down enter");
        assert_eq!(
            ran(&host, cx),
            [PickerEvent::Confirmed(PickerSelection::new("feature"))]
        );

        cx.simulate_keystrokes("shift-tab up enter");
        assert_eq!(
            ran(&host, cx),
            [PickerEvent::Confirmed(PickerSelection::new("topic"))]
        );
    }

    #[gpui::test]
    fn a_focused_row_action_never_moves_to_another_row(cx: &mut TestAppContext) {
        let (host, picker, cx) = open_with_controls(cx, false);
        cx.simulate_keystrokes("tab");

        picker.update(cx, |picker, cx| {
            picker.set_items(vec![row_with_actions("topic", &["delete"])], cx);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");

        assert_eq!(
            ran(&host, cx),
            [PickerEvent::Confirmed(PickerSelection::new("topic"))]
        );
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn a_footer_switch_takes_the_keyboard_and_the_pointer(cx: &mut TestAppContext) {
        let (host, picker, cx) = open_with_controls(cx, false);
        picker.update(cx, |picker, cx| {
            picker.set_footer_actions(
                vec![PickerAction::new("remember", "Remember").switch(false)],
                cx,
            );
        });
        cx.run_until_parked();
        let toggled = [PickerEvent::FooterAction("remember".into())];

        for selector in ["picker-footer-remember", "picker-footer-label-remember"] {
            let bounds = cx.debug_bounds(selector).expect("footer switch");
            cx.simulate_click(bounds.center(), gpui::Modifiers::none());
            cx.run_until_parked();
            assert_eq!(ran(&host, cx), toggled, "{selector}");
            cx.update(|window, cx| {
                assert!(picker.read(cx).input.focus_handle(cx).is_focused(window));
            });
        }

        cx.simulate_keystrokes("tab tab space");
        assert_eq!(ran(&host, cx), toggled);
        cx.simulate_keystrokes("enter");
        assert_eq!(ran(&host, cx), toggled);
    }

    #[gpui::test]
    fn completion_keeps_tab_and_shift_tab_reaches_the_footer(cx: &mut TestAppContext) {
        let (host, _, cx) = open_with_controls(cx, true);

        cx.simulate_keystrokes("tab");
        assert_eq!(ran(&host, cx), [PickerEvent::CompletionRequested]);

        cx.simulate_keystrokes("shift-tab enter");
        assert_eq!(ran(&host, cx), [PickerEvent::FooterAction("create".into())]);

        cx.simulate_keystrokes("shift-tab enter");
        assert_eq!(
            ran(&host, cx),
            [PickerEvent::FooterAction("refresh".into())]
        );
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn clicking_a_row_action_leaves_the_keyboard_in_the_search_field(cx: &mut TestAppContext) {
        let (host, picker, cx) = open_with_controls(cx, false);
        let action = cx
            .debug_bounds("picker-action-feature-delete")
            .expect("row action");

        cx.simulate_click(action.center(), gpui::Modifiers::none());
        cx.run_until_parked();

        assert_eq!(ran(&host, cx), [row_action("feature", "delete")]);
        cx.update(|window, cx| {
            assert!(picker.read(cx).input.focus_handle(cx).is_focused(window));
        });
    }

    #[gpui::test]
    fn scrolling_a_focused_row_action_away_keeps_the_keyboard(cx: &mut TestAppContext) {
        let (host, picker, cx) = open_with_controls(cx, false);
        picker.update(cx, |picker, cx| {
            let rows = (0..80)
                .map(|index| row_with_actions(format!("row-{index}"), &["delete"]))
                .collect();
            picker.set_items(rows, cx);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("tab");

        let title = cx.debug_bounds("tested-popover").expect("panel");
        cx.simulate_event(gpui::ScrollEvent {
            position: title.center(),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.0), px(-4000.0))),
            ..Default::default()
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert!(picker.read(cx).input.focus_handle(cx).is_focused(window));
        });
        cx.simulate_keystrokes("down enter");

        assert_eq!(
            ran(&host, cx),
            [PickerEvent::Confirmed(PickerSelection::new("row-1"))]
        );
    }

    #[gpui::test]
    fn a_refresh_keeps_the_focused_row_action_reachable(cx: &mut TestAppContext) {
        let (host, picker, cx) = open_with_controls(cx, false);
        cx.simulate_keystrokes("tab");

        picker.update(cx, |picker, cx| {
            let rows = (0..80)
                .map(|index| row_with_actions(format!("row-{index}"), &["delete"]))
                .chain([row_with_actions("feature", &["delete"])])
                .collect();
            picker.set_items(rows, cx);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");

        assert_eq!(ran(&host, cx), [row_action("feature", "delete")]);
    }

    #[gpui::test]
    fn focus_handed_back_to_a_removed_action_returns_to_the_search_field(cx: &mut TestAppContext) {
        let (host, picker, cx) = open_with_controls(cx, false);
        cx.simulate_keystrokes("tab");
        let action = cx.update(|window, cx| window.focused(cx).expect("focused action"));

        cx.update(Window::blur);
        picker.update(cx, |picker, cx| {
            picker.set_items(vec![row_with_actions("topic", &["delete"])], cx);
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.focus(&action, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");

        assert_eq!(
            ran(&host, cx),
            [PickerEvent::Confirmed(PickerSelection::new("topic"))]
        );
    }
}
