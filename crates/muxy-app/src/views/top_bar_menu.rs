use std::collections::HashMap;
use std::sync::Arc;

use muxy_app_core::extensions::Icon as ExtensionIcon;
use muxy_app_core::{PaneId, ProjectId, ProjectStatus};
use muxy_ui::icon::Icon;
use muxy_ui::popover::PopoverAnchor;
use muxy_ui::runtime::{
    self, AnyElement, Context, FluentBuilder, IntoElement, MouseButton, Window,
};
use muxy_ui::{Length, Measure, Sides, Stack, tabs};

use super::menu::{Command, Item as MenuItem, MenuIcon};
use super::overlays::Overlay;
use crate::l10n::tr;
use crate::model::AppModel;
use crate::model::extensions::{Item, Placement};

const BUTTON: &str = "more-actions";
pub(super) const WIDTH: f32 = 220.0;

#[derive(Default)]
pub(crate) struct TopBarMenu {
    pub(crate) anchor: PopoverAnchor,
    offered: Vec<Item>,
    seen: HashMap<String, ExtensionIcon>,
}

impl TopBarMenu {
    pub(super) fn offer(&mut self, items: Vec<Item>) {
        self.offered = items;
    }
}

pub(crate) enum Entry {
    ExistingTerminals { project: ProjectId, count: usize },
    BrowserTab,
    Zoom { pane: PaneId, zoomed: bool },
    Layouts(ProjectId),
    Extension(Box<Item>),
    AgentSessions,
    Settings,
    Rail,
}

impl Entry {
    fn group(&self) -> u8 {
        match self {
            Self::ExistingTerminals { .. }
            | Self::BrowserTab
            | Self::Zoom { .. }
            | Self::Layouts(_) => 0,
            Self::Extension(_) => 1,
            Self::AgentSessions | Self::Settings | Self::Rail => 2,
        }
    }

    pub(super) fn bar_button(
        self,
        model: &AppModel,
        cx: &mut Context<AppModel>,
    ) -> Option<AnyElement> {
        Some(match self {
            Self::ExistingTerminals { count, .. } => {
                super::tab_strip::existing_terminals_button(count, model, cx)
            }
            Self::BrowserTab => super::tab_strip::browser_button(model, cx),
            Self::Zoom { zoomed, .. } => super::tab_strip::zoom_control(zoomed, model, cx),
            Self::Layouts(project) => super::project_layouts::button(project, model, cx),
            Self::Extension(item) => model.item_button(*item, cx),
            Self::AgentSessions => super::agent_sessions::button(model, cx).into_any_element(),
            Self::Settings => super::tab_strip::settings_button(model, cx),
            Self::Rail => return super::rail::toggle(model, cx),
        })
    }

    fn menu_item(&self, offered: &mut Vec<Item>, model: &AppModel) -> MenuItem {
        let (label, command, icon) = match self {
            Self::ExistingTerminals { project, .. } => (
                tr!("Existing Terminals…"),
                Command::ExistingSessions(*project),
                Icon::TerminalStack,
            ),
            Self::BrowserTab => (tr!("New Browser Tab"), Command::NewBrowserTab, Icon::Globe),
            Self::Zoom { pane, zoomed: true } => (
                tr!("Restore Pane"),
                Command::ToggleZoomPane(*pane),
                Icon::Minimize,
            ),
            Self::Zoom { pane, .. } => (
                tr!("Maximize Pane"),
                Command::ToggleZoomPane(*pane),
                Icon::Maximize,
            ),
            Self::Layouts(project) => (
                tr!("Apply Layout…"),
                Command::ProjectLayouts(*project),
                Icon::LayoutSplit2x2,
            ),
            Self::Extension(item) => {
                let command = Command::ExtensionItem(offered.len());
                offered.push(Item::clone(item));
                return MenuItem::action(item.tooltip.clone(), command).icon(MenuIcon::Drawn(
                    Arc::new(model.extension_glyph(&item.root, &item.icon)),
                ));
            }
            Self::AgentSessions => (
                tr!("Toggle Agent Sessions"),
                Command::ToggleAgentSessions,
                Icon::History,
            ),
            Self::Settings => (tr!("Settings…"), Command::OpenSettings, Icon::Settings),
            Self::Rail => (tr!("Toggle Rail"), Command::ToggleRail, Icon::PanelRight),
        };
        MenuItem::action(label, command).icon(MenuIcon::Glyph(icon))
    }
}

pub(super) fn button(model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let style = &model.style();
    let anchor = model.top_bar_menu.anchor.clone();
    let changed = model.extension_icon_changed();
    let name = if changed {
        tr!("More Actions, extension changed")
    } else {
        tr!("More Actions")
    };
    Stack::block(style)
        .relative()
        .fixed()
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            tabs::title_menu_button(
                style,
                BUTTON,
                name.clone(),
                Icon::MoreVertical,
                model.top_bar_menu_open(),
            )
            .tooltip(name)
            .on_accessible_click(cx.listener(|model, _, window, cx| {
                cx.stop_propagation();
                model.open_top_bar_menu(window, cx);
            })),
        )
        .child(
            Measure::new(style, move |bounds| anchor.set(Some(bounds)))
                .into_element()
                .inset(Sides::ALL, Length::ZERO),
        )
        .when(changed, |button| {
            button.child(
                muxy_ui::activity::lamp(
                    style,
                    muxy_ui::activity::LampSize::ExtraSmall,
                    model.theme.accent,
                )
                .test_selector(|| "more-actions-dot".into())
                .absolute()
                .top(Length::scaled(2.0))
                .right(Length::scaled(1.0)),
            )
        })
}

impl AppModel {
    pub(crate) fn top_bar_entries(&self) -> Vec<Entry> {
        let buttons = self.appearance.top_bar_buttons_visible;
        let mut entries = Vec::new();
        if let Some(project) = self
            .state
            .current_project()
            .filter(|project| buttons && project.status() == ProjectStatus::Available)
        {
            let count = self.existing_terminal_count();
            if count > 0 {
                entries.push(Entry::ExistingTerminals {
                    project: project.id,
                    count,
                });
            }
            if self.browser_enabled() {
                entries.push(Entry::BrowserTab);
            }
            if !self.appearance.pane_headers
                && let Some(pane) = self.active_pane()
                && let Some(tab) = project
                    .tabs
                    .iter()
                    .find(|tab| Some(tab.id) == self.active_tab())
                && (tab.zoomed.is_some() || tab.panes.len() > 1)
            {
                entries.push(Entry::Zoom {
                    pane,
                    zoomed: tab.zoomed.is_some(),
                });
            }
            if self.has_project_layouts() {
                entries.push(Entry::Layouts(project.id));
            }
        }
        entries.extend(
            self.topbar_items()
                .into_iter()
                .map(|item| Entry::Extension(Box::new(item))),
        );
        if buttons {
            entries.push(Entry::AgentSessions);
        }
        if self.settings_button_in_top_bar() {
            entries.push(Entry::Settings);
        }
        if !self.rail_items().is_empty() {
            entries.push(Entry::Rail);
        }
        entries
    }

    pub(crate) fn more_actions_shown(&self) -> bool {
        self.main_top_bar_hidden()
            && (self.appearance.top_bar_buttons_visible
                || !self.topbar_items().is_empty()
                || !self.rail_items().is_empty())
    }

    pub(crate) fn more_actions_offered(&self) -> bool {
        self.more_actions_shown() || self.top_bar_compact.get()
    }

    pub(crate) fn extension_icon_changed(&self) -> bool {
        self.topbar_items().iter().any(|item| {
            *self
                .top_bar_menu
                .seen
                .get(&item.key)
                .unwrap_or(&item.declared_icon)
                != item.icon
        })
    }

    pub(crate) fn popover_anchor(&self, key: &str, placement: Placement) -> PopoverAnchor {
        let folded = self.main_top_bar_hidden() || self.top_bar_compact.get();
        if placement == Placement::Topbar && folded {
            self.top_bar_menu.anchor.clone()
        } else {
            self.extensions.items.anchor(key)
        }
    }

    pub(super) fn top_bar_menu_open(&self) -> bool {
        match &self.overlay {
            Some(Overlay::Menu(menu)) => {
                menu.source.as_ref().is_some_and(|source| source == BUTTON)
            }
            Some(Overlay::Popover) => self
                .webviews
                .popover
                .as_ref()
                .is_some_and(|popover| popover.placement == Placement::Topbar),
            _ => false,
        }
    }

    pub(crate) fn open_top_bar_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialogs.is_open() || !self.more_actions_offered() {
            return;
        }
        let entries = self.top_bar_entries();
        let Some(anchor) = self.top_bar_menu.anchor.get() else {
            return;
        };
        let mut offered = Vec::new();
        let mut group = entries.first().map_or(0, Entry::group);
        let mut items: Vec<_> = entries
            .iter()
            .map(|entry| {
                let separated = std::mem::replace(&mut group, entry.group()) != entry.group();
                entry.menu_item(&mut offered, self).separated_if(separated)
            })
            .collect();
        if let Some(chooser) =
            super::project_apps::chooser(self).filter(|_| self.top_bar_compact.get())
        {
            let separated = !items.is_empty();
            items.push(chooser.separated_if(separated));
        }
        self.top_bar_menu.seen = offered
            .iter()
            .map(|item| (item.key.clone(), item.icon.clone()))
            .collect();
        self.top_bar_menu.offered = offered;
        self.open_menu_from(
            &runtime::SharedString::from(BUTTON),
            items,
            anchor.bottom_left(),
            window,
            cx,
        );
        if let Some(Overlay::Menu(menu)) = &mut self.overlay {
            menu.popup.drops_from = Some(anchor);
        }
    }

    pub(super) fn offered_extension_item(&self, index: usize) -> Option<&Item> {
        self.top_bar_menu
            .offered
            .get(index)
            .filter(|item| self.extension_item_shown(&item.key, item.placement))
    }
}
