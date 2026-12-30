use super::{Category, SettingsView, fields, keyboard, server};
use crate::l10n::{tr, tr_key, translate};
use muxy_ui::form::Form;
use muxy_ui::runtime::{self, AnyElement, Context, FocusHandle, IntoElement, Pixels, Window, px};
use muxy_ui::{Length, LiveRegion, Sides, Space, Stack, controls};
use std::{cell::Cell, collections::HashMap, rc::Rc};

pub(super) struct Results {
    pub(super) state: muxy_ui::VirtualListState,
    items: Vec<Item>,
    focus: HashMap<Category, FocusHandle>,
    pub(super) row_focus: HashMap<String, FocusHandle>,
    pub(super) shortcut_focus: Vec<[FocusHandle; 3]>,
    pub(super) extension_focus: HashMap<String, [FocusHandle; 3]>,
    pub(super) command_focus: HashMap<String, [FocusHandle; 4]>,
    pub(super) reveal_focus: Rc<Cell<bool>>,
    pub(super) reveal_row: Rc<Cell<Option<&'static str>>>,
    pub(super) dirty: bool,
    pub(super) editable: bool,
    reset_scroll: bool,
    overdraw: Pixels,
}

const SEARCH_ORDER: [Category; 15] = [
    Category::General,
    Category::QuickTerminal,
    Category::Composer,
    Category::Appearance,
    Category::Terminal,
    Category::Keyboard,
    Category::Commands,
    Category::Browser,
    Category::LocalServer,
    Category::RemoteServers,
    Category::Clients,
    Category::Extensions,
    Category::Ai,
    Category::Backup,
    Category::About,
];

#[derive(Clone, Copy, PartialEq)]
enum Item {
    Section(Category),
    KeyboardHeading,
    ShortcutGroup(&'static str),
    CommandsHeading,
    CustomCommand(usize),
    Shortcut(usize),
    ExtensionHeading(usize),
    ExtensionShortcut(usize),
    Empty,
    Footer,
}

impl Results {
    pub(super) fn new(cx: &mut Context<SettingsView>) -> Self {
        Self {
            state: muxy_ui::VirtualListState::new(0, px(0.0)),
            items: Vec::new(),
            focus: Category::ALL
                .into_iter()
                .map(|category| (category, cx.focus_handle()))
                .collect(),
            row_focus: fields::FIELDS
                .iter()
                .map(|field| field.setting.id)
                .chain(muxy_core::shortcuts::ALL.iter().map(|shortcut| shortcut.id))
                .map(|id| (id.to_owned(), cx.focus_handle()))
                .collect(),
            shortcut_focus: muxy_core::shortcuts::ALL
                .iter()
                .map(|_| [(); 3].map(|()| cx.focus_handle().tab_stop(true)))
                .collect(),
            extension_focus: HashMap::new(),
            command_focus: HashMap::new(),
            reveal_focus: Rc::new(Cell::new(false)),
            reveal_row: Rc::new(Cell::new(None)),
            dirty: true,
            editable: false,
            reset_scroll: true,
            overdraw: px(0.0),
        }
    }

    pub(super) fn reset(&mut self) {
        self.dirty = true;
        self.reset_scroll = true;
    }
}

impl SettingsView {
    pub(super) fn advance_focus(
        &mut self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.results.reveal_focus.set(true);
        let controls: Vec<_> = self
            .results
            .items
            .iter()
            .enumerate()
            .filter_map(|(item, entry)| match entry {
                Item::Shortcut(index) => {
                    let id = muxy_core::shortcuts::ALL[*index].id;
                    let reset = usize::from(!self.snapshot.settings.keymap.changed(id));
                    Some((item, &self.results.shortcut_focus[*index][reset..]))
                }
                Item::ExtensionShortcut(index) => {
                    let shortcut = self.snapshot.extension_shortcuts.get(*index)?;
                    let focus = self.results.extension_focus.get(&shortcut.id)?;
                    Some((item, &focus[usize::from(!shortcut.changed)..]))
                }
                Item::CustomCommand(index) => self
                    .snapshot
                    .settings
                    .commands
                    .get(*index)
                    .and_then(|command| self.results.command_focus.get(&command.shortcut_id()))
                    .map(|focus| (item, &focus[..])),
                _ => None,
            })
            .flat_map(|(item, handles)| handles.iter().map(move |focus| (item, focus)))
            .collect();
        let target = controls
            .iter()
            .position(|(_, focus)| focus.is_focused(window))
            .and_then(|current| {
                if backwards {
                    current.checked_sub(1)
                } else {
                    current.checked_add(1)
                }
            })
            .and_then(|index| controls.get(index));
        if let Some((item, focus)) = target {
            let viewport = self.results.state.viewport_bounds();
            if self
                .results
                .state
                .bounds_for_item(*item)
                .is_none_or(|bounds| {
                    bounds.top() < viewport.top() || bounds.bottom() > viewport.bottom()
                })
            {
                self.results.state.scroll_to_reveal_item(*item);
            }
            focus.focus(window, cx);
        } else {
            muxy_ui::form::advance_focus_within(&self.focus, backwards, window, cx);
        }
        cx.notify();
    }

    pub(super) fn refresh_results(&mut self, overdraw: Pixels, cx: &mut Context<Self>) {
        if !self.results.dirty && self.results.overdraw == overdraw {
            return;
        }
        let mut items = Vec::new();
        let order = if self.query.is_empty() {
            Category::ALL
        } else {
            SEARCH_ORDER
        };
        for category in order {
            if self.query.is_empty() && category != self.category {
                continue;
            }
            if category == Category::Keyboard {
                let shortcuts = keyboard::matching(self);
                let extensions = keyboard::matching_extensions(self);
                if !shortcuts.is_empty() || !extensions.is_empty() {
                    items.push(Item::KeyboardHeading);
                    for (heading, rows) in shortcuts {
                        items.push(Item::ShortcutGroup(heading));
                        items.extend(rows.into_iter().map(Item::Shortcut));
                    }
                }
                let mut previous = None;
                for index in extensions {
                    let extension = &self.snapshot.extension_shortcuts[index].extension;
                    if previous != Some(extension) {
                        items.push(Item::ExtensionHeading(index));
                        previous = Some(extension);
                    }
                    items.push(Item::ExtensionShortcut(index));
                }
            } else if category == Category::Commands {
                let commands = super::commands::matching(self);
                if !commands.is_empty()
                    || self.matches(
                        category,
                        tr_key!("Custom commands shell terminal shortcuts"),
                    )
                {
                    items.push(Item::CommandsHeading);
                    items.extend(commands.into_iter().map(Item::CustomCommand));
                }
            } else if self.has_rows(category, cx) {
                items.push(Item::Section(category));
            }
        }
        self.results.editable = items.iter().any(|item| {
            !matches!(
                item,
                Item::Section(Category::About | Category::Extensions | Category::Clients)
            )
        });
        if items.is_empty() {
            items.push(Item::Empty);
        }
        if self.results.editable {
            items.push(Item::Footer);
        }
        if self.unchanged(&items, overdraw) {
            self.results.dirty = false;
            return;
        }
        self.refresh_shortcut_focus(&items, cx);
        let offset = self.results.state.logical_scroll_top();
        self.scrollbar.reset();
        if self.results.overdraw == overdraw {
            self.results.state.reset(items.len());
        } else {
            self.results.state = muxy_ui::VirtualListState::new(items.len(), overdraw);
            self.results.overdraw = overdraw;
        }
        self.results.state.splice_focusable(
            0..items.len(),
            items.iter().map(|item| match item {
                Item::Section(category) => Some(self.results.focus[category].clone()),
                Item::CommandsHeading => Some(self.results.focus[&Category::Commands].clone()),
                Item::CustomCommand(index) => Some(
                    self.results.row_focus[&self.snapshot.settings.commands[*index].shortcut_id()]
                        .clone(),
                ),
                Item::Shortcut(index) => {
                    Some(self.results.row_focus[muxy_core::shortcuts::ALL[*index].id].clone())
                }
                Item::ExtensionShortcut(index) => Some(
                    self.results.row_focus[&self.snapshot.extension_shortcuts[*index].id].clone(),
                ),
                _ => None,
            }),
        );
        if !self.results.reset_scroll {
            self.results.state.scroll_to(offset);
        }
        self.results.items = items;
        self.results.dirty = false;
        self.results.reset_scroll = false;
    }

    fn unchanged(&self, items: &[Item], overdraw: Pixels) -> bool {
        self.results.overdraw == overdraw
            && !self.results.reset_scroll
            && self.results.items == items
            && !items.iter().any(|item| {
                matches!(
                    item,
                    Item::CustomCommand(_) | Item::ExtensionHeading(_) | Item::ExtensionShortcut(_)
                )
            })
    }

    fn refresh_shortcut_focus(&mut self, items: &[Item], cx: &mut Context<Self>) {
        for item in items {
            if let Item::ExtensionShortcut(index) = item {
                let id = &self.snapshot.extension_shortcuts[*index].id;
                if !self.results.row_focus.contains_key(id) {
                    self.results.row_focus.insert(id.clone(), cx.focus_handle());
                    self.results.extension_focus.insert(
                        id.clone(),
                        [(); 3].map(|()| cx.focus_handle().tab_stop(true)),
                    );
                }
            }
        }
        let command_ids: std::collections::HashSet<_> = self
            .snapshot
            .settings
            .commands
            .iter()
            .map(muxy_app_core::settings::CustomCommand::shortcut_id)
            .collect();
        self.results
            .command_focus
            .retain(|id, _| command_ids.contains(id));
        self.results
            .row_focus
            .retain(|id, _| !id.starts_with("command.") || command_ids.contains(id));
        for id in command_ids {
            self.results
                .row_focus
                .entry(id.clone())
                .or_insert_with(|| cx.focus_handle());
            self.results
                .command_focus
                .entry(id)
                .or_insert_with(|| [(); 4].map(|()| cx.focus_handle().tab_stop(true)));
        }
    }

    fn has_rows(&self, category: Category, cx: &mut Context<Self>) -> bool {
        match category {
            Category::General
            | Category::Ai
            | Category::Appearance
            | Category::Terminal
            | Category::Backup
            | Category::QuickTerminal
            | Category::Browser
            | Category::Composer => fields::matching(self, category).next().is_some(),
            Category::LocalServer => {
                fields::matching(self, category).next().is_some()
                    || server::update_note(self).is_some()
                    || server::status_note(self).is_some()
            }
            _ => !self.section_rows(category, cx).is_empty(),
        }
    }

    fn section_rows(&self, category: Category, cx: &mut Context<Self>) -> Vec<AnyElement> {
        match category {
            Category::General
            | Category::Ai
            | Category::Appearance
            | Category::Terminal
            | Category::Backup => {
                fields::matching(self, category)
                    .map(|field| field.row(self, cx))
                    .collect()
            }
            Category::Composer => super::composer::rows(self, cx),
            Category::Browser => super::browser::rows(self, cx),
            Category::About => super::about::rows(self, cx),
            Category::Keyboard | Category::Commands => Vec::new(),
            Category::Extensions => self.page_rows(
                Category::Extensions,
                self.extensions.as_ref(),
                tr_key!("Manage extensions marketplace installed unpacked"),
                ("manage-extensions", tr_key!("Manage Extensions")),
                cx,
            ),
            Category::LocalServer => server::rows(self, cx),
            Category::RemoteServers => self.page_rows(
                Category::RemoteServers,
                self.servers.as_ref(),
                tr_key!("Manage remote servers ssh pair link groups connect"),
                ("manage-servers", tr_key!("Manage Remote Servers")),
                cx,
            ),
            Category::Clients => self.page_rows(
                Category::Clients,
                self.clients.as_ref(),
                tr_key!("Clients allow pairing paired mobile phones computers port qr code push notifications revoke"),
                ("manage-clients", tr_key!("Manage Clients")),
                cx,
            ),
            Category::QuickTerminal => super::quick_terminal::rows(self, cx),
        }
    }

    fn page_rows(
        &self,
        category: Category,
        page: Option<&runtime::Entity<impl runtime::Render>>,
        keywords: &'static str,
        (id, label): (&'static str, &'static str),
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if self.query.is_empty() {
            if category != self.category {
                return Vec::new();
            }
            return page
                .cloned()
                .map(IntoElement::into_any_element)
                .into_iter()
                .collect();
        }
        if !self.matches(category, keywords) {
            return Vec::new();
        }
        vec![
            Form::new(&self.layout_style())
                .action_row()
                .child(
                    controls::Button::new(
                        &self.layout_style(),
                        format!("settings-button-{id}"),
                        &translate(label),
                    )
                    .on_activate(cx.listener(move |view, _, _, cx| view.show_page(category, cx)))
                    .test_selector(move || format!("settings-{id}")),
                )
                .into_any_element(),
        ]
    }

    fn section_heading(&self, category: Category, first: bool) -> AnyElement {
        controls::collection::page_title(&self.layout_style())
            .padding_on(Sides::TOP, if first { Space::S2 } else { Space::S9 })
            .child(muxy_ui::accessibility::label(
                runtime::SharedString::from(format!("settings-heading-{}", category.label())),
                translate(category.label()),
            ))
            .into_any_element()
    }

    pub(super) fn subsection_heading(
        &self,
        category: Category,
        section: &'static str,
    ) -> AnyElement {
        Form::new(&self.layout_style())
            .section_heading(
                runtime::SharedString::from(format!(
                    "settings-heading-{}-{section}",
                    category.label()
                )),
                &translate(section),
            )
            .test_selector(move || format!("settings-heading-{section}"))
            .into_any_element()
    }

    pub(super) fn result(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        match self.results.items[index] {
            Item::Section(category) => Stack::block(&self.layout_style())
                .width(Length::FULL)
                .min_width(Length::ZERO)
                .track_focus(&self.results.focus[&category])
                .test_selector(move || format!("settings-section-{}", category.label()))
                .child(self.section_heading(category, index == 0))
                .children(self.section_rows(category, cx))
                .into_any_element(),
            Item::CommandsHeading => Stack::block(&self.layout_style())
                .width(Length::FULL)
                .track_focus(&self.results.focus[&Category::Commands])
                .child(self.section_heading(Category::Commands, index == 0))
                .child(super::commands::heading(self, cx))
                .into_any_element(),
            Item::CustomCommand(index) => super::commands::row(self, index, cx),
            Item::KeyboardHeading => Stack::block(&self.layout_style())
                .width(Length::FULL)
                .test_selector(|| "settings-section-Keyboard".into())
                .child(self.section_heading(Category::Keyboard, index == 0))
                .child(self.note(&tr!(
                    "Click a shortcut to record it. Escape cancels. Muxy asks before it replaces a shortcut in use."
                ), false))
                .into_any_element(),
            Item::ShortcutGroup(heading) => self.subsection_heading(Category::Keyboard, heading),
            Item::Shortcut(index) => {
                #[cfg(test)]
                {
                    self.shortcut_row_count += 1;
                }
                keyboard::row(self, index, cx)
            }
            Item::ExtensionHeading(index) => {
                let extension = self.snapshot.extension_shortcuts[index].extension.clone();
                Form::new(&self.layout_style())
                    .section_heading(
                        runtime::SharedString::from(format!(
                            "settings-heading-extension-{extension}"
                        )),
                        &extension,
                    )
                    .test_selector(move || format!("settings-heading-extension-{extension}"))
                    .into_any_element()
            }
            Item::ExtensionShortcut(index) => keyboard::extension_row(self, index, cx),
            Item::Empty => Stack::block(&self.layout_style())
                .width(Length::FULL)
                .test_selector(|| "settings-empty".into())
                .child({
                    let empty = tr!("No settings found. Try another search.");
                    self.note(&empty, false)
                        .id("settings-empty")
                        .label(empty)
                        .live_region(LiveRegion::Polite)
                })
                .into_any_element(),
            Item::Footer => self
                .note(
                    &if self.category == Category::Commands {
                        tr!(
                            "Use Save to keep command edits. Shortcuts recorded in the list apply immediately."
                        )
                    } else {
                        tr!("Changes apply immediately. Press Return or leave a field to save text.")
                    },
                    false,
                )
                .into_any_element(),
        }
    }
}
