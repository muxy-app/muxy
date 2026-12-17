use std::{cmp::Reverse, collections::HashSet, fmt, rc::Rc};

use rune::{El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, Span, TextEdit, Tx, col, memo, row};
use rune_kit::{
    Kit, ListNav, ScrollBarStyle,
    headless::{combobox_option_key, score_combobox_match},
    list_nav::{NavAction, NavPolicy, NavStep, page_size},
};

use crate::{
    Button, ButtonKind, ContentState, Icon, Size, State, Text, TextInput, checkbox,
    keybinding::shortcut,
    theme::{
        Colors, Metrics, PICKER_LABEL_SHARE, PICKER_THUMB, PICKER_THUMB_ACTIVE,
        PICKER_TRAILING_SHARE,
    },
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

#[derive(Clone, Debug, Default)]
pub struct PickerRow {
    pub id: String,
    pub title: String,
    pub keywords: String,
    pub badge: String,
    pub detail: Option<String>,
    pub shortcut: Option<String>,
    pub trailing: Option<String>,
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

    fn hint(&self) -> String {
        let mut hint = self.shortcut.as_deref().map(shortcut).unwrap_or_default();
        if let Some(detail) = &self.trailing {
            if !hint.is_empty() {
                hint.push_str("  ");
            }
            hint.push_str(detail);
        }
        hint
    }

    fn option(
        &self,
        k: &Kit,
        layout: PickerLayout,
        label: El,
        selected: Option<bool>,
        trailing: Option<&Trailing>,
    ) -> El {
        let m = *k.ext::<Metrics>();
        let c = k.c;
        let muted = if self.disabled {
            c.text_faint
        } else {
            c.text_muted
        };
        let line = row().w_full().h(layout.height(m, self));
        let mut line = line.px(layout.inset(m)).gap(m.space_6());
        if layout.panel_height.is_some() {
            let line = line.px(m.space_6());
            if self.heading {
                let font = Metrics::semibold(m.micro());
                let heading = label.font(font).color(c.text_faint);
                return line.items_end().role("heading").child(heading);
            }
            let mut text = col().min_w(0.).grow(1.0).child(label);
            if let Some(detail) = &self.detail {
                text.push_child(Text::Caption.truncated(k, detail).color(muted));
            }
            let glyph = |i: Icon| i.sized(m.icon_sm(), i.brand(c.text_base));
            let line = line.center_y().radius(k.radius.md);
            return line.children(self.icon.map(glyph)).child(text);
        }
        if self.heading {
            if !layout.popover {
                line = line.border_sides([0.0, 0.0, m.stroke(), 0.0], c.border_base);
            }
            return line
                .items_end()
                .pb(m.space_4())
                .role("heading")
                .label(&self.title)
                .child(Text::Button.truncated(k, &self.title).color(c.text_muted));
        }
        line = line.center_y();
        if layout.popover {
            line = line.radius(k.radius.sm);
        }
        if let Some(on) = selected.filter(|_| !layout.popover) {
            line.push_child(
                checkbox(k, &self.title, on, State::Rest)
                    .inert()
                    .a11y_hidden(),
            );
        } else if layout.checkmarks && self.current {
            line.push_child(Icon::Check.build(k, Size::Compact, c.bg_accent));
        } else if let Some(icon) = self.icon {
            line.push_child(icon.build(k, Size::Default, muted));
        } else if layout.checkmarks {
            line.push_child(rune::el().w(m.icon_sm()));
        }
        let mut title = label.shrink().min_w(0.0);
        if self.current || !layout.popover && selected == Some(true) {
            title = title.font(Metrics::semibold(k.ty.body));
        }
        if self.disabled {
            title = title.color(c.text_faint);
        }
        let text = row().center_y().gap(m.space_8());
        let mut text = text.min_w(0.0).grow(1.0).shrink();
        if let Some(detail) = &self.detail {
            let hint = Text::Caption.truncated(k, detail).color(muted);
            text.push_child(title.max_w_frac(PICKER_LABEL_SHARE));
            text.push_child(hint.min_w(0.0).shrink());
        } else {
            text.push_child(title);
        }
        line.push_child(text);
        if !self.badge.is_empty() {
            let badge = row()
                .px(m.space_4())
                .radius(k.radius.sm)
                .border(m.stroke(), c.border_base);
            let badge = badge.max_w_frac(PICKER_TRAILING_SHARE).shrink();
            let text = Text::Caption.truncated(k, &self.badge).font(m.caption());
            line.push_child(badge.child(text.color(muted).shrink()));
        }
        let hint = self.hint();
        if !hint.is_empty() {
            let hint = Text::Caption.truncated(k, hint).color(c.text_muted);
            line.push_child(hint.max_w_frac(PICKER_TRAILING_SHARE));
        }
        if self.enabled()
            && let Some(trailing) = trailing
        {
            line = line.hover_group().children(trailing(k, self));
        }
        line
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
        let context = self.normalize(&format!(
            "{} {} {}",
            item.keywords,
            item.badge,
            item.trailing.as_deref().unwrap_or_default()
        ));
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
    pub backspace_on_empty: bool,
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
            Key::Backspace
                if m.is_empty() && self.backspace_on_empty && self.query().is_empty() =>
            {
                return Some(Back);
            }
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
    pub compact_footer: bool,
    pub empty: Option<std::borrow::Cow<'static, str>>,
}

impl fmt::Debug for Picker<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Picker")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PickerLayout {
    pub panel_height: Option<f32>,
    pub row_height: Option<f32>,
    pub compact: bool,
    pub popover: bool,
    pub checkmarks: bool,
}

impl PickerLayout {
    fn highlight(self, k: &Kit) -> rune::Color {
        if self.popover || self.panel_height.is_some() {
            k.c.hover
        } else {
            k.ext::<Colors>().surface
        }
    }

    pub fn actions(self, k: &Kit) -> El {
        let m = *k.ext::<Metrics>();
        let base = if self.popover {
            k.c.bg_base
        } else {
            k.c.layer_01
        };
        row()
            .pin(None, Some(0.0), Some(self.inset(m)), Some(0.0))
            .pl(m.space_4())
            .center_y()
            .gap(m.space_2())
            .fill(rune_kit::over(k.c.hover, base))
            .group_opacity(0.0, 1.0)
    }

    pub fn action(self, k: &Kit, name: &str, danger: bool) -> El {
        let m = k.ext::<Metrics>();
        let height = if self.popover {
            m.control_small()
        } else {
            m.control_medium()
        };
        let ink = if danger {
            k.c.danger.icon
        } else {
            k.c.text_muted
        };
        row()
            .h(height)
            .px(m.space_6())
            .center_y()
            .radius(k.radius.sm)
            .hover_fill(k.c.hover)
            .cursor(rune::Cursor::Pointer)
            .role("button")
            .label(name)
            .press_on_return()
            .child(Text::Caption.truncated(k, name).color(ink))
    }

    fn footer(self, k: &Kit, compact: bool) -> El {
        let m = k.ext::<Metrics>();
        if self.popover {
            return crate::Popover::footer(k);
        }
        let pad = if compact || self.compact {
            m.space_4()
        } else {
            m.space_6()
        };
        row()
            .w_full()
            .center_y()
            .justify_end()
            .padding(pad)
            .pt(pad + m.stroke())
            .gap(m.space_4())
            .border_sides([m.stroke(), 0.0, 0.0, 0.0], k.c.border_base)
    }

    fn viewport(self, k: &Kit, name: &str, multiple: bool, rows: El) -> El {
        let m = k.ext::<Metrics>();
        let viewport = col()
            .w_full()
            .min_h(0.0)
            .shrink()
            .scroll(ScrollSpec::default())
            .clip_soft(0.0)
            .child(rows);
        let list = rune_kit::headless::Listbox::new("viewport")
            .label(name)
            .container(viewport)
            .multiselectable(multiple)
            .focus_group(false)
            .emit_orientation(false)
            .build();
        let ink = k.c.text_muted;
        let thumb = ink.alpha(ink.a * PICKER_THUMB);
        let bar = ScrollBarStyle::menu_scroll(thumb, thumb)
            .always_visible()
            .webkit_parts(
                m.space_8(),
                0.0,
                if self.popover { m.space_4() } else { 0.0 },
            )
            .track_offset(
                0.0,
                if self.popover {
                    -m.space_2()
                } else {
                    m.space_4()
                },
            )
            .min_thumb(m.space_24())
            .width(m.space_4())
            .hover_width(m.space_5())
            .thumb_press(ink.alpha(ink.a * PICKER_THUMB_ACTIVE));
        bar.fill_viewport(list)
            .self_stretch()
            .shrink()
            .min_h(0.0)
            .hit()
            .preserve_focus_on_press(true)
    }

    fn status(self, k: &Kit, value: &str, ink: rune::Color) -> El {
        let m = k.ext::<Metrics>();
        row()
            .role("status")
            .w_full()
            .h(if self.compact {
                m.picker_compact_status()
            } else {
                m.picker_status()
            })
            .center()
            .child(Text::Body.truncated(k, value).color(ink).shrink())
    }

    fn inset(self, m: Metrics) -> f32 {
        if self.popover {
            m.space_6()
        } else {
            m.space_8()
        }
    }

    fn header(self, m: Metrics) -> f32 {
        if self.compact {
            m.picker_compact_header()
        } else {
            m.space_32()
        }
    }

    fn height(self, m: Metrics, item: &PickerRow) -> f32 {
        if item.heading {
            if self.panel_height.is_some() {
                m.space_14()
            } else if self.compact {
                m.space_20()
            } else {
                m.space_22()
            }
        } else if self.panel_height.is_some() {
            m.list_detail() + m.space_1()
        } else if let Some(height) = self.row_height {
            height
        } else if self.compact || self.popover && item.detail.is_none() {
            m.control_medium()
        } else {
            m.picker_row()
        }
    }

    fn gap(self, m: Metrics) -> f32 {
        if self.popover { m.space_1() } else { 0.0 }
    }

    fn limit(self, m: Metrics) -> f32 {
        if let Some(height) = self.panel_height {
            return height;
        }
        let cap = if self.compact {
            m.picker_compact_height()
        } else {
            m.picker_height()
        };
        cap - 2.0 * m.stroke() - if self.popover { m.space_8() } else { 0.0 }
    }
}

impl Picker<'_> {
    #[cfg(target_os = "macos")]
    pub fn symbol_grid<S: 'static>(
        &self,
        k: &Kit,
        state: &PickerState,
        removable: bool,
        access: impl Fn(&mut S) -> &mut PickerState + Copy + 'static,
        notify: impl Fn(&mut S, PickerEvent, &mut Tx) + Copy + 'static,
    ) -> El {
        use crate::Popover;
        let m = k.ext::<Metrics>();
        let field = self.field(7, true, k, state, access, notify);
        let mut grid = row().w_full().flex_wrap().gap(m.space_8());
        let mut empty = true;
        for &i in state.visible.iter() {
            let item = &state.rows[i];
            let Some(name) = item.id.strip_prefix("sf:") else {
                continue;
            };
            empty = false;
            let size = m.icon_lg();
            let id = item.id.clone();
            let active = item.current;
            let color = if active { k.c.bg_accent } else { k.c.text_base };
            let glyph = memo(&item.id, (size.to_bits(), color), || {
                let mut glyph = rune::el().size(size, size);
                if let Some(image) = crate::system_symbol(name, size) {
                    let (width, height) = image.size();
                    let points = |n| f32::from(u16::try_from(n).unwrap_or_default()) / 2.0;
                    glyph = glyph
                        .size(points(width), points(height))
                        .pixels_fit(&image, rune::SurfaceFit::Fit)
                        .pixels_tint(color);
                }
                glyph
            });
            let mut cell = row()
                .key(&item.id)
                .role("button")
                .label(&item.title)
                .help(&item.title)
                .a11y_selected(active)
                .size(m.control_large(), m.control_large())
                .center()
                .radius(k.radius.sm)
                .hover_fill(k.c.hover)
                .cursor(rune::Cursor::Pointer)
                .child(glyph)
                .on_press(move |s: &mut S, tx: &mut Tx| {
                    if access(s).highlight(&id) {
                        notify(s, PickerEvent::Clicked, tx);
                    }
                });
            if active {
                cell = cell.fill(k.ext::<Colors>().accent_soft);
            }
            grid.push_child(cell);
        }
        if empty {
            grid.push_child(
                Text::Body
                    .truncated(k, tr!("No symbols found"))
                    .color(k.c.text_muted),
            );
        }
        let label = tr!("Remove Icon");
        let remove = row()
            .role("button")
            .label(&*label)
            .key("remove-project-icon")
            .h(m.control_medium())
            .px(m.space_6())
            .gap(m.space_6())
            .center_y()
            .child(Icon::CircleX.sized(k.caption().size, k.c.icon_muted))
            .child(Text::Body.truncated(k, label).color(if removable {
                k.c.text_base
            } else {
                k.c.text_faint
            }))
            .disabled(!removable)
            .hover_fill(k.c.hover)
            .radius(k.radius.sm)
            .on_press(move |s: &mut S, tx: &mut Tx| {
                let picker = access(s);
                picker.set_query("");
                if removable && picker.highlight("default") {
                    notify(s, PickerEvent::Clicked, tx);
                }
            });
        let scroll = col()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .child(grid);
        Popover::sections(k)
            .h(m.symbol_height())
            .child(Popover::header(k, &tr!("Icon")))
            .child(
                Popover::body(k)
                    .grow(1.0)
                    .min_h(0.0)
                    .child(field)
                    .child(scroll),
            )
            .child(Popover::divider(k))
            .child(remove)
    }

    fn field<S: 'static>(
        &self,
        page: usize,
        framed: bool,
        k: &Kit,
        state: &PickerState,
        access: impl Fn(&mut S) -> &mut PickerState + Copy + 'static,
        notify: impl Fn(&mut S, PickerEvent, &mut Tx) + Clone + 'static,
    ) -> El {
        let changed = notify.clone();
        let mapped = state.confirm_actions.is_some();
        let confirm = notify.clone();
        let input = TextInput::new(format!("{}-query", self.key), &state.edit, move |s| {
            &mut access(s).edit
        })
        .label(self.name)
        .placeholder(self.name);
        let input = if framed { input } else { input.inline_search() };
        let mut body = input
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
        self.build_with(PickerLayout::default(), None, k, state, access, notify)
    }

    pub fn build_with<S: 'static>(
        mut self,
        layout: PickerLayout,
        tabs: Option<El>,
        k: &Kit,
        state: &PickerState,
        access: impl Fn(&mut S) -> &mut PickerState + Copy + 'static,
        notify: impl Fn(&mut S, PickerEvent, &mut Tx) + Clone + 'static,
    ) -> El {
        let m = *k.ext::<Metrics>();
        let gap = layout.gap(m);
        let limit = layout.limit(m);
        let pitch = state
            .active()
            .map_or_else(|| m.picker_row(), |r| layout.height(m, r))
            + gap;
        let height = memo::layout_size_in(self.key, "viewport")
            .map_or(limit - layout.header(m) - m.space_8(), |r| r[1]);
        let field = self.field(
            page_size(height + gap, pitch),
            false,
            k,
            state,
            access,
            notify.clone(),
        );
        let mut header = row()
            .w_full()
            .h(layout.header(m))
            .center_y()
            .px(layout.inset(m))
            .gap(m.space_6());
        let mut body = col()
            .key(self.key)
            .role("group")
            .label(self.name)
            .w_full()
            .max_h(limit)
            .min_h(0.0)
            .shrink()
            .gap(gap)
            .key_context("Picker")
            .unset_key_context("TerminalPane");
        let mut tools = None;
        if layout.panel_height.is_some() {
            tools = tabs;
            header = header.px(m.space_9()).gap(m.space_8());
            header = header.border_sides([0., 0., m.stroke(), 0.], k.c.border_base);
        } else if layout.popover {
            header = header.pb(m.space_4()).children(tabs);
        } else {
            body.extend_children(tabs);
            header = header
                .pl(m.space_9())
                .gap(m.space_8())
                .border_sides([0.0, 0.0, m.stroke(), 0.0], k.c.border_base);
        }
        if state.can_go_back {
            let back = notify.clone();
            header.push_child(
                Button::icon_only(ButtonKind::Ghost, Icon::ChevronLeft, tr!("Back"))
                    .build(k)
                    .size(m.control_small(), m.control_small())
                    .key(format!("{}-back", self.key))
                    .on_press(move |s: &mut S, tx: &mut Tx| back(s, PickerEvent::Back, tx)),
            );
        } else if !layout.popover {
            header.push_child(Icon::Search.build(k, Size::Default, k.c.icon_muted));
        }
        body.push_child(
            header
                .child(field.grow(1.0).flex_basis(0.0).min_w(0.0))
                .children(tools),
        );
        let content = if let Some((status, title, message)) = &state.status {
            let ink = if *status == ContentState::Error {
                k.c.danger.fg
            } else {
                k.c.text_muted
            };
            let value = [title.as_str(), message.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            let band = layout.status(k, &value, ink);
            match status {
                ContentState::Error => band.role("alert"),
                ContentState::Loading => band.busy(true),
                ContentState::Empty(_) => band,
            }
        } else if state.visible.is_empty() {
            layout.status(
                k,
                &self.empty.unwrap_or_else(|| tr!("No matches")),
                k.c.text_muted,
            )
        } else {
            self.list(layout, k, state, access, notify)
        };
        body.push_child(content);
        if let Some(actions) = self.footer {
            body.push_child(layout.footer(k, self.compact_footer).child(actions));
        }
        body
    }

    fn list<S: 'static>(
        &mut self,
        layout: PickerLayout,
        k: &Kit,
        state: &PickerState,
        access: impl Fn(&mut S) -> &mut PickerState + Copy + 'static,
        notify: impl Fn(&mut S, PickerEvent, &mut Tx) + Clone + 'static,
    ) -> El {
        let m = *k.ext::<Metrics>();
        let gap = layout.gap(m);
        let count = state.visible.len();
        let extent = move |i, item: &PickerRow| {
            layout.height(m, item) + if i + 1 == count { 0.0 } else { gap }
        };
        let mut height = 0.0;
        for i in 0..count.min(self.max_rows.map_or(count, usize::from)) {
            height += extent(i, state.item(i));
            if height >= layout.limit(m) {
                break;
            }
        }
        let key = self.key.to_owned();
        let (rows, order) = (state.rows.clone(), state.visible.clone());
        let (keys, indices) = (rows.clone(), order.clone());
        let (sizes, positions) = (rows.clone(), order.clone());
        let panel = layout.panel_height.is_some();
        let active = state.active.filter(|_| !panel || state.edit.focused);
        let selected = state.multiple.then(|| state.selected.clone());
        let filter = state.filter;
        let terms = filter.terms(state.query());
        let kit = k.clone();
        let trailing = self.trailing.take();
        let active_key = state.active().map(|r| combobox_option_key(&key, &r.id));
        let body = col()
            .key("rows")
            .w_full()
            .instant_changes()
            .growth(GrowthSpec::default());
        let rows = body
            .virtual_rows(
                count,
                m.picker_row(),
                move |_: &S, i| combobox_option_key(&key, &keys[indices[i]].id).into(),
                move |_: &S, i| {
                    let item = &rows[order[i]];
                    let terms: &[String] = if item.disabled { &[] } else { &terms };
                    let label = filter.label(&kit, &item.title, terms);
                    let on = selected.as_ref().map(|ids| ids.contains(&item.id));
                    let mut line = item.option(&kit, layout, label, on, trailing.as_ref());
                    let highlighted = active == Some(i);
                    if !item.heading {
                        let option = rune_kit::headless::ListboxItem::new(&item.id, &item.title)
                            .description(item.detail.as_deref().unwrap_or(&item.badge))
                            .disabled(item.disabled)
                            .selected(on.unwrap_or(item.current))
                            .visual(line);
                        line = if on.is_some() {
                            option.build_virtual_option_selected(i, count, highlighted)
                        } else {
                            option.build_virtual_option(i, count, highlighted)
                        };
                    }
                    if item.enabled() {
                        if highlighted || on == Some(true) {
                            line = line.fill(layout.highlight(&kit));
                        } else {
                            line = line.hover_fill(kit.c.hover);
                        }
                        let id = item.id.clone();
                        let (hover, choose) = (notify.clone(), notify.clone());
                        line = line
                            .preserve_focus_on_press(true)
                            .focusable(false)
                            .on_pointer_move_local(move |s, _, tx| {
                                let picker = access(s);
                                let idle = picker.active == Some(i) || picker.status.is_some();
                                if panel || idle {
                                    tx.live_only();
                                } else {
                                    picker.active = Some(i);
                                    hover(s, PickerEvent::Highlighted, tx);
                                }
                            })
                            .on_press(move |s: &mut S, tx: &mut Tx| {
                                let picker = access(s);
                                if picker.status.is_none() && picker.highlight(&id) {
                                    let event = if picker.multiple {
                                        picker.toggle(tx.mods().shift)
                                    } else {
                                        PickerEvent::Clicked
                                    };
                                    choose(s, event, tx);
                                }
                            });
                    }
                    line
                },
            )
            .virtual_row_heights(move |_: &S, i| extent(i, &sizes[positions[i]]))
            .virtual_selected_row(active_key.as_deref())
            .reveal_selected(true);
        let list = layout.viewport(k, self.name, state.multiple, rows);
        let inset = if layout.popover { 0.0 } else { m.space_4() };
        let body = row().w_full().h(height + inset + inset).shrink().min_h(0.);
        let horizontal = if panel { inset } else { 0. };
        let body = body.py(inset).px(horizontal).gap(m.space_8());
        let list = list.grow(1.0).flex_basis(0.);
        body.child(list).children(self.preview.take())
    }
}

#[cfg(test)]
mod tests;
