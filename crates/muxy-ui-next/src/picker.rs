use std::{cmp::Reverse, collections::HashSet, fmt, rc::Rc};

use rune::{El, Key, KeyEvent, Mods, Span, TextEdit, Tx, col, memo, row};
use rune_kit::{
    Kit, ListNav, PopupItem, PopupList,
    headless::{combobox_option_key, score_combobox_match},
    list_nav::{NavAction, NavPolicy, NavStep, page_size},
};

use crate::{
    Button, ButtonKind, ContentState, Divider, Icon, Size, State, Text, TextInput, checkbox,
    keybinding,
    theme::{Colors, Metrics},
    tr,
};

#[path = "../../muxy-desktop-core/src/picker/fold.rs"]
mod fold;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickerFilter {
    #[default]
    Fuzzy,
    Words,
    Substring,
    External,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickerTab {
    #[default]
    Navigate,
    Complete,
    Focus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerEvent {
    QueryChanged,
    Highlighted,
    Toggled,
    Clicked,
    Confirm,
    SecondaryConfirm,
    Complete,
    Back,
    CycleTab { backwards: bool },
}

#[derive(Debug, Default)]
pub struct PickerRow {
    pub id: String,
    pub title: String,
    pub keywords: String,
    pub badge: String,
    pub detail: Option<String>,
    pub shortcut: Option<String>,
    pub trailing_icon: Option<Icon>,
    pub icon: Option<Icon>,
    pub disabled: bool,
    pub current: bool,
    pub heading: bool,
    pub filter: Option<PickerFilter>,
}

impl PickerRow {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            ..Self::default()
        }
    }

    fn enabled(&self) -> bool {
        !self.heading && !self.disabled
    }

    fn option(
        &self,
        k: &Kit,
        filter: PickerFilter,
        terms: &[String],
        check: Option<El>,
        trailing: Option<&Trailing>,
    ) -> PopupItem {
        let option = PopupItem::new(&self.id, &self.title)
            .disabled(!self.enabled())
            .height(k.ext::<Metrics>().picker_row());
        if self.heading {
            return option.label_with(Text::Label.truncated(k, &self.title));
        }
        let mut option = option.label_with(filter.label(k, &self.title, terms));
        if let Some(check) = check {
            option = option.leading(check);
        } else if let Some(icon) = self.icon {
            option = option.leading(icon.build(k, Size::Default, k.c.icon_muted));
        }
        let mut end = row().center_y().gap(k.ext::<Metrics>().space_4()).shrink();
        if self.current {
            end.push_child(Icon::Check.build(k, Size::Default, k.c.text_accent));
        }
        if let Some(chord) = &self.shortcut {
            end.push_child(keybinding(k, chord));
        }
        if let Some(icon) = self.trailing_icon {
            end.push_child(icon.build(k, Size::Compact, k.c.icon_muted));
        }
        if self.enabled()
            && let Some(trailing) = trailing
        {
            end.extend_children(trailing(k, self));
        }
        option
            .description(self.detail.as_deref().unwrap_or(&self.badge))
            .trailing(end)
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Exact,
    Prefix,
    Substring,
    Context,
    Fuzzy(Reverse<i64>),
}

impl PickerFilter {
    fn normalize(self, text: &str) -> String {
        match self {
            Self::Fuzzy | Self::External => fold::fold(text),
            _ => text.to_lowercase(),
        }
    }

    fn terms(self, query: &str) -> Vec<String> {
        if self == Self::Substring && !query.is_empty() {
            return vec![self.normalize(query)];
        }
        let paths = matches!(self, Self::Fuzzy | Self::External);
        query
            .split(|c: char| c.is_whitespace() || paths && c == '/')
            .filter(|s| !s.is_empty())
            .map(|s| self.normalize(s))
            .collect()
    }

    fn rank(self, item: &PickerRow, terms: &[String]) -> Option<Rank> {
        if self == Self::External || terms.is_empty() {
            return Some(Rank::Exact);
        }
        let title = self.normalize(&item.title);
        let context = self.normalize(&format!("{} {}", item.keywords, item.badge));
        let mut rank = Rank::Context;
        let mut score = None;
        for term in terms {
            let matched = if title == *term {
                Rank::Exact
            } else if title.starts_with(term) {
                Rank::Prefix
            } else if title.contains(term) {
                Rank::Substring
            } else if context.contains(term) {
                Rank::Context
            } else if self == Self::Fuzzy {
                *score.get_or_insert(0_i64) += i64::from(score_combobox_match(term, &title)?);
                continue;
            } else {
                return None;
            };
            rank = rank.min(matched);
        }
        Some(score.map_or(rank, |s| Rank::Fuzzy(Reverse(s))))
    }

    fn label(self, k: &Kit, title: &str, terms: &[String]) -> El {
        let label = Text::Body.truncated(k, title);
        if terms.is_empty() {
            return label;
        }
        let folded = self.normalize(title);
        let mut hits = vec![false; folded.len()];
        for term in terms {
            if let Some(start) = folded.find(term) {
                hits[start..start + term.len()].fill(true);
            } else if self == Self::Fuzzy && score_combobox_match(term, &folded).is_some() {
                let mut chars = folded.char_indices();
                for c in term.chars() {
                    if let Some((i, _)) = chars.find(|&(_, ch)| c == ch) {
                        hits[i] = true;
                    }
                }
            }
        }
        let colors = k.ext::<Colors>();
        let mut offsets = folded.char_indices();
        let matches = title.char_indices().filter_map(|(i, c)| {
            let matched = offsets
                .by_ref()
                .take(c.to_lowercase().count())
                .fold(false, |found, (b, _)| found || hits[b]);
            matched.then(|| Span::new(i, i + c.len_utf8()).bold().color(colors.selected))
        });
        label.spans(matches.collect::<Vec<_>>())
    }
}

#[derive(Default, Debug)]
pub struct PickerState {
    edit: TextEdit,
    filter: PickerFilter,
    rows: Rc<[PickerRow]>,
    visible: Rc<[usize]>,
    active: Option<usize>,
    anchor: Option<usize>,
    selected: Rc<HashSet<String>>,
    pub confirm_actions: Option<[&'static str; 2]>,
    pub multiple: bool,
    pub can_go_back: bool,
    pub tab: PickerTab,
    pub status: Option<(ContentState, String, String)>,
}

impl PickerState {
    pub fn new(filter: PickerFilter, rows: Vec<PickerRow>) -> Self {
        let mut state = Self {
            filter,
            ..Self::default()
        };
        state.set_rows(rows);
        state
    }

    pub fn query(&self) -> &str {
        &self.edit.text
    }

    pub fn set_query(&mut self, value: impl Into<String>) {
        self.edit.replace_text(value);
        self.filter_rows(None);
    }

    pub fn set_rows(&mut self, rows: Vec<PickerRow>) {
        let active = self.active.map(|i| self.item(i).id.clone());
        if !self.selected.is_empty() {
            self.selected = Rc::new(
                rows.iter()
                    .filter(|r| r.enabled() && self.selected.contains(&r.id))
                    .map(|r| r.id.clone())
                    .collect(),
            );
        }
        self.rows = rows.into();
        self.status = None;
        self.filter_rows(active.as_deref());
    }

    pub fn selected(&self) -> &HashSet<String> {
        &self.selected
    }

    fn item(&self, index: usize) -> &PickerRow {
        &self.rows[self.visible[index]]
    }

    pub fn active(&self) -> Option<&PickerRow> {
        self.active
            .filter(|_| self.status.is_none())
            .map(|i| self.item(i))
    }

    pub fn highlight(&mut self, id: &str) -> bool {
        let found = self.visible.iter().position(|&i| {
            let item = &self.rows[i];
            item.enabled() && item.id == id
        });
        self.active = found.or(self.active);
        found.is_some()
    }

    fn filter_rows(&mut self, previous: Option<&str>) {
        let terms = self.filter.terms(self.query());
        let mut order = Vec::with_capacity(self.rows.len());
        let mut section = 0;
        let mut heading = None;
        for (i, item) in self.rows.iter().enumerate() {
            if item.heading {
                heading = Some(i);
            } else if let Some(rank) = item.filter.unwrap_or(self.filter).rank(item, &terms) {
                if let Some(index) = heading.take() {
                    section = index;
                    order.push((section, Rank::Exact, index));
                }
                order.push((section, rank, i));
            }
        }
        if self.filter == PickerFilter::Fuzzy && !terms.is_empty() {
            order.sort_unstable();
        }
        self.visible = order.into_iter().map(|(_, _, i)| i).collect();
        self.anchor = None;
        if !previous.is_some_and(|id| self.highlight(id)) {
            self.active = self.visible.iter().position(|&i| self.rows[i].enabled());
        }
    }

    fn toggle(&mut self, extend: bool) -> PickerEvent {
        if let Some(i) = self.active {
            let anchor = self.anchor.unwrap_or(i);
            let selected = Rc::make_mut(&mut self.selected);
            if extend {
                for &index in &self.visible[anchor.min(i)..=anchor.max(i)] {
                    let item = &self.rows[index];
                    if item.enabled() {
                        selected.insert(item.id.clone());
                    }
                }
            } else {
                self.anchor = Some(i);
                let id = &self.rows[self.visible[i]].id;
                if !selected.remove(id) {
                    selected.insert(id.clone());
                }
            }
        }
        PickerEvent::Toggled
    }

    fn key(&mut self, ev: &KeyEvent, page: usize) -> Option<PickerEvent> {
        use PickerEvent::{Back, Complete, Confirm, CycleTab, Highlighted, SecondaryConfirm};
        let m = ev.mods;
        let secondary = if cfg!(target_os = "macos") {
            m.cmd
        } else {
            m.ctrl && m.shift
        };
        let step = match ev.key {
            Key::Backspace | Key::Left if m == Mods::ALT => return Some(Back),
            Key::Tab if m.ctrl => return Some(CycleTab { backwards: m.shift }),
            Key::Tab if self.tab == PickerTab::Focus => return None,
            Key::Tab if m == Mods::SHIFT => NavStep::Up,
            Key::Tab if m.is_empty() && self.tab == PickerTab::Complete => return Some(Complete),
            Key::Tab if m.is_empty() => NavStep::Down,
            Key::Enter if m.alt || secondary => return Some(SecondaryConfirm),
            Key::Enter if self.multiple && self.active().is_some() => {
                return Some(self.toggle(m.shift));
            }
            Key::Enter => return Some(Confirm),
            _ => match NavPolicy::search_list(true).decode(ev, page)? {
                NavAction::Move { step, .. } => step,
                _ => return None,
            },
        };
        self.active()?;
        let previous = self.active;
        self.active =
            ListNav::vertical()
                .wrap(true)
                .active(previous)
                .step(step, self.visible.len(), |i| !self.item(i).enabled());
        if self.multiple && m.shift && ev.key != Key::Tab {
            self.anchor = self.anchor.or(previous);
            return Some(self.toggle(true));
        }
        Some(Highlighted)
    }
}

type Trailing = Box<dyn Fn(&Kit, &PickerRow) -> Option<El>>;

#[derive(Default)]
pub struct Picker<'a> {
    pub key: &'a str,
    pub name: &'a str,
    pub max_rows: Option<u16>,
    pub trailing: Option<Trailing>,
    pub preview: Option<El>,
    pub footer: Option<El>,
}

impl fmt::Debug for Picker<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Picker")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

impl Picker<'_> {
    fn height(&self, m: Metrics) -> f32 {
        self.max_rows
            .map_or_else(|| m.picker_height(), |n| f32::from(n) * m.picker_row())
    }

    fn field<S: 'static>(
        &self,
        k: &Kit,
        state: &PickerState,
        access: impl Fn(&mut S) -> &mut PickerState + Copy + 'static,
        notify: impl Fn(&mut S, PickerEvent, &mut Tx) + Clone + 'static,
    ) -> El {
        let m = k.ext::<Metrics>();
        let changed = notify.clone();
        let mapped = state.confirm_actions.is_some();
        let height = self.height(*m);
        let page = page_size(
            memo::layout_size_in(self.key, "viewport").map_or(height, |r| r[1]),
            m.picker_row(),
        );
        let confirm = notify.clone();
        let mut body = TextInput::new(format!("{}-query", self.key), &state.edit, move |s| {
            &mut access(s).edit
        })
        .label(self.name)
        .placeholder(self.name)
        .icon(Icon::Search)
        .suggestions(state.active().map(|r| combobox_option_key(self.key, &r.id)))
        .on_change(move |s, tx| {
            let picker = access(s);
            if picker.filter != PickerFilter::External {
                let id = picker.active().map(|r| r.id.clone());
                picker.filter_rows(
                    id.as_deref()
                        .filter(|_| picker.filter != PickerFilter::Fuzzy),
                );
            }
            changed(s, PickerEvent::QueryChanged, tx);
        })
        .build(k)
        .on_key_preview(move |s, ev, tx| {
            let picker = access(s);
            if picker.edit.preedit().is_some() {
                return false;
            }
            if matches!(
                picker.status,
                Some((ContentState::Loading | ContentState::Error, ..))
            ) {
                return ev.key == Key::Enter
                    || (ev.key == Key::Tab && picker.tab != PickerTab::Focus);
            }
            if mapped && ev.key == Key::Enter {
                return false;
            }
            let Some(event) = picker.key(ev, page) else {
                return false;
            };
            notify(s, event, tx);
            true
        });
        if let Some(actions) = state.confirm_actions {
            for (id, event) in actions
                .into_iter()
                .zip([PickerEvent::Confirm, PickerEvent::SecondaryConfirm])
            {
                let confirm = confirm.clone();
                body = body.on_action_id(id, move |s: &mut S, tx| {
                    let picker = access(s);
                    if picker.edit.preedit().is_some() {
                        return false;
                    }
                    if !matches!(
                        picker.status,
                        Some((ContentState::Loading | ContentState::Error, ..))
                    ) {
                        confirm(s, event, tx);
                    }
                    true
                });
            }
        }
        body
    }

    pub fn build<S: 'static>(
        self,
        k: &Kit,
        state: &PickerState,
        access: impl Fn(&mut S) -> &mut PickerState + Copy + 'static,
        notify: impl Fn(&mut S, PickerEvent, &mut Tx) + Clone + 'static,
    ) -> El {
        let m = k.ext::<Metrics>();
        let field = self.field(k, state, access, notify.clone());
        let field = if state.can_go_back {
            let back = notify.clone();
            let button = Button::icon_only(ButtonKind::Ghost, Icon::ChevronLeft, tr!("Back"))
                .build(k)
                .key(format!("{}-back", self.key))
                .on_press(move |s: &mut S, tx: &mut Tx| back(s, PickerEvent::Back, tx));
            row()
                .w_full()
                .center_y()
                .gap(m.space_8())
                .child(button)
                .child(field.grow(1.0).flex_basis(0.0).min_w(0.0))
        } else {
            field
        };
        let highlighted = notify.clone();
        let content = if let Some((status, title, message)) = &state.status {
            status.build(k, title, message, None)
        } else if state.visible.is_empty() {
            ContentState::Empty(Icon::Search).build(k, tr!("No matches"), "", None)
        } else {
            let (rows, order) = (state.rows.clone(), state.visible.clone());
            let (keys, indices) = (rows.clone(), order.clone());
            let terms = state.filter.terms(state.query());
            let filter = state.filter;
            let selected = state.multiple.then(|| state.selected.clone());
            let kit = k.clone();
            let choose = move |s: &mut S, id: &str, tx: &mut Tx| {
                let picker = access(s);
                if picker.status.is_none() && picker.highlight(id) {
                    let event = if picker.multiple {
                        picker.toggle(tx.mods().shift)
                    } else {
                        PickerEvent::Clicked
                    };
                    notify(s, event, tx);
                }
            };
            let toggle = choose.clone();
            let list = PopupList::new(self.key, "")
                .label(self.name)
                .empty_message("")
                .active(state.active)
                .max_height(self.height(*m))
                .from_count_keyed(
                    order.len(),
                    move |i| keys[indices[i]].id.clone(),
                    move |i| {
                        let item = &rows[order[i]];
                        let check = selected.as_ref().map(|ids| {
                            let id = item.id.clone();
                            let toggle = toggle.clone();
                            checkbox(&kit, &item.title, ids.contains(&id), State::Rest)
                                .focusable(false)
                                .disabled(item.disabled)
                                .on_press(move |s: &mut S, tx: &mut Tx| toggle(s, &id, tx))
                        });
                        item.option(&kit, filter, &terms, check, self.trailing.as_ref())
                    },
                )
                .on_active_tx(move |s, i, tx| {
                    let picker = access(s);
                    if picker.status.is_none()
                        && picker
                            .visible
                            .get(i)
                            .is_some_and(|&index| picker.rows[index].enabled())
                    {
                        picker.active = Some(i);
                        highlighted(s, PickerEvent::Highlighted, tx);
                    }
                })
                .on_choose(choose)
                .build_list(k);
            row()
                .w_full()
                .shrink()
                .gap(m.space_8())
                .child(list.grow(1.0).flex_basis(0.0))
                .children(self.preview)
        };
        let root = col().key(self.key).role("group").label(self.name);
        let mut body = root
            .w_full()
            .shrink()
            .gap(m.space_8())
            .child(field)
            .child(content);
        if let Some(footer) = self.footer {
            body = body.child(Divider::horizontal().build(k)).child(footer);
        }
        body.key_context("Picker").unset_key_context("TerminalPane")
    }
}

#[cfg(test)]
mod tests;
