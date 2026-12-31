use muxy_ui::{
    Align, ClickInfo, Direction, Identified, Justify, Length, Paint, PressInfo, Radius, Sides,
    Space, Stack, TextStyle,
};
mod background;
pub(crate) mod filter;
mod island;
mod resize;
pub(super) mod worktrees;

pub(super) use island::layer as island;
pub(crate) use resize::SidebarResize;
pub(super) use resize::handle as resize_handle;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use muxy_app_core::{
    Project, ProjectId, ProjectStatus, ServerId,
    settings::{HostFilter, ProjectOrder, SidebarCollapsedStyle, SidebarView},
};
use muxy_ui::runtime::{
    self, AccessibleAction, AnyElement, Bounds, Color, Context, DragMoveEvent, FluentBuilder,
    FontWeight, IntoElement, KeyDownEvent, Pixels, Point, Role, SharedString, Window, px,
};

use super::{
    hidden_worktrees::HiddenTerminals,
    menu::{Command, Item},
    overlays::Overlay,
    tab_activity,
};
use crate::l10n::{tr, translate};
use muxy_core::capability::Feature;
use muxy_desktop_core::picker::path_service::natural_compare;
use muxy_ui::color::Rgb;
use muxy_ui::components::{IconGlyph, SymbolGlyph};
use muxy_ui::icon::Icon;
use muxy_ui::menu::Checkmark;
use muxy_ui::navigation::{self, State};
use muxy_ui::picker::{Confirm, Dismiss, SelectNext, SelectPrevious, ShiftTabPressed};
use muxy_ui::theme::contrast_ratio;
use muxy_ui::{CachedRegion, Image, ImageFit, Measure, Scroll};

use crate::model::{AppModel, ServerStatus, project_icons};
use filter::{ListFocus, ListRow};

pub(crate) fn register_commands(
    registry: &mut muxy_ui::command_palette::Registry<super::command_palette::Handler>,
    model: &AppModel,
    cx: &Context<AppModel>,
) {
    use super::command_palette::{Handler, with_shortcut};
    use super::workspace::commands::{
        SWITCH_PROJECT_PAGE, SWITCH_WORKSPACE_PAGE, register_placed, search_words, title,
    };
    use muxy_core::shortcuts::ShortcutId;
    use muxy_ui::command_palette::{Command, Registry};

    register_placed(registry, model, ShortcutId::AddProject, cx);
    register_placed(registry, model, ShortcutId::NewTabInProject, cx);
    register_menu_commands(registry, model);
    let has_workspaces = !model.state.workspaces().is_empty();
    let app = model;
    let model = cx.weak_entity();
    let switch_project =
        Command::list(
            SWITCH_PROJECT_PAGE,
            title(ShortcutId::SwitchProject),
            move |cx| {
                let mut projects = Registry::default();
                let Some(model) = model.upgrade() else {
                    return projects;
                };
                let model = model.read(cx);
                for project in model.state.projects().iter().filter(|project| {
                    model.project_shown(project) && !model.unlisted_worktree(project)
                }) {
                    let id = project.id;
                    let handler: Handler = Rc::new(move |model, _, cx| model.open_project(id, cx));
                    let title = project
                        .parent_id
                        .and_then(|parent| {
                            model
                                .state
                                .projects()
                                .iter()
                                .find(|project| project.id == parent)
                        })
                        .map_or_else(
                            || project.name.clone(),
                            |parent| format!("{} / {}", parent.name, project.name),
                        );
                    let command = Command::new(id.to_string(), title, handler)
                        .keywords(project.directory.to_string_lossy());
                    projects.register(if project.server_id.is_local() {
                        command
                    } else {
                        command.badge(model.server_label(project.server_id))
                    });
                }
                projects
            },
        )
        .keywords(search_words(ShortcutId::SwitchProject));
    registry.register(with_shortcut(
        app,
        ShortcutId::SwitchProject,
        switch_project,
    ));
    if !has_workspaces {
        return;
    }
    let model = cx.weak_entity();
    let switch_workspace = Command::list(
        SWITCH_WORKSPACE_PAGE,
        title(ShortcutId::SwitchWorkspace),
        move |cx| {
            let mut workspaces = Registry::default();
            let Some(model) = model.upgrade() else {
                return workspaces;
            };
            let model = model.read(cx);
            let all = std::iter::once((None, tr!("All Projects").to_string()));
            let named = model
                .state
                .workspaces()
                .iter()
                .map(|workspace| (Some(workspace.id), workspace.name.clone()));
            for (id, title) in all.chain(named) {
                let handler: Handler = Rc::new(move |model, _, cx| model.select_workspace(id, cx));
                let key = id.map_or_else(|| "all".to_owned(), |id| id.to_string());
                let command = Command::new(key, title, handler);
                workspaces.register(if id.is_none() {
                    command.keywords("All Projects")
                } else {
                    command
                });
            }
            workspaces
        },
    )
    .keywords(search_words(ShortcutId::SwitchWorkspace));
    registry.register(with_shortcut(
        app,
        ShortcutId::SwitchWorkspace,
        switch_workspace,
    ));
}

fn register_menu_commands(
    registry: &mut muxy_ui::command_palette::Registry<super::command_palette::Handler>,
    model: &AppModel,
) {
    use super::command_palette::Handler;
    use muxy_ui::command_palette::{Command as Entry, Registry};

    registry.register(
        Entry::list("sort-projects", tr!("Sort Projects…"), |_| {
            let mut orders = Registry::default();
            for (index, (title, order)) in sort_choices().into_iter().enumerate() {
                let handler: Handler =
                    Rc::new(move |model, _, cx| model.set_project_order(order, cx));
                orders.register(Entry::new(index.to_string(), title, handler));
            }
            orders
        })
        .keywords("Sort Projects Order Sidebar"),
    );
    if !model.extension_sidebar_active() {
        for (key, title, view) in [
            (
                "sidebar-projects",
                tr!("Show Projects in Sidebar"),
                SidebarView::Projects,
            ),
            (
                "sidebar-tabs",
                tr!("Show Tabs in Sidebar"),
                SidebarView::Tabs,
            ),
        ] {
            let show: Handler =
                Rc::new(move |model, window, cx| model.show_sidebar_view(view, window, cx));
            registry.register(Entry::new(key, title, show).keywords("Sidebar View Projects Tabs"));
        }
    }
    if let Some(workspace) = model.state.active_workspace() {
        let id = workspace.id;
        let rename: Handler = Rc::new(move |model, window, cx| {
            let position = model.editor_position(window);
            model.open_workspace_editor(id, position, window, cx);
        });
        let delete: Handler = Rc::new(move |model, _, cx| model.delete_workspace(id, cx));
        registry.register(
            Entry::new("rename-workspace", tr!("Rename Workspace…"), rename)
                .keywords("Rename Workspace"),
        );
        registry.register(
            Entry::new("delete-workspace", tr!("Delete Workspace"), delete)
                .keywords("Delete Workspace"),
        );
    }
}

pub(crate) fn sidebar(model: &AppModel, window: &Window, cx: &mut Context<AppModel>) -> AnyElement {
    let m = model.metrics;
    model.move_drag.zones.clear(
        window.window_handle().window_id(),
        super::move_drag::Owner::Sidebar,
    );
    if model.extension_sidebar_active() {
        return Stack::new(&model.style())
            .direction(Direction::Column)
            .test_selector(|| "workspace-sidebar".into())
            .fixed()
            .width(px(model.sidebar_panel_width()))
            .height(Length::FULL)
            .min_height(Length::ZERO)
            .background(model.sidebar_background())
            .map(|sidebar| super::titlebar::top_corners(sidebar, window, true, false))
            .child(
                Stack::block(&model.style())
                    .height(top_inset(model))
                    .fixed(),
            )
            .children(model.webviews.sidebar.as_ref().map(|sidebar| {
                Stack::new(&model.style())
                    .flexible()
                    .min_height(Length::ZERO)
                    .when(model.sidebar_peeking(), |surface| {
                        surface
                            .padding_on(Sides::TOP, Space::S3)
                            .padding_on(Sides::BOTTOM, Space::px(f32::from(m.radius_xl())))
                    })
                    .child(sidebar.surface.view.clone())
            }))
            .into_any_element();
    }
    let contents = if model.tab_view() {
        super::tab_sidebar::list(model, window, cx)
    } else {
        project_list(model, window, cx)
    };
    Stack::new(&model.style())
        .direction(Direction::Column)
        .id("workspace-sidebar")
        .test_selector(|| "workspace-sidebar".into())
        .key_context(muxy_ui::picker::KEY_CONTEXT)
        .on_action(cx.listener(|model, _: &SelectNext, window, cx| {
            model.move_list_selection(true, window, cx);
        }))
        .on_action(cx.listener(|model, _: &SelectPrevious, window, cx| {
            model.move_list_selection(false, window, cx);
        }))
        .on_action(cx.listener(|model, _: &ShiftTabPressed, window, cx| {
            model.move_list_selection(false, window, cx);
        }))
        .on_action(cx.listener(|model, _: &Confirm, window, cx| {
            model.open_list_selection(window, cx);
        }))
        .on_action(cx.listener(|model, _: &Dismiss, window, cx| {
            model.leave_list(window, cx);
        }))
        .on_key_down(cx.listener(|model, event: &KeyDownEvent, window, cx| {
            if model.press_list_key(&event.keystroke, window, cx) {
                cx.stop_propagation();
            }
        }))
        .fixed()
        .width(px(model.sidebar_panel_width()))
        .height(Length::FULL)
        .min_height(Length::ZERO)
        .child(
            Stack::new(&model.style())
                .direction(Direction::Column)
                .flexible()
                .min_height(Length::ZERO)
                .background(model.sidebar_background())
                .map(|sidebar| super::titlebar::top_corners(sidebar, window, true, false))
                .child(
                    Stack::block(&model.style())
                        .height(top_inset(model))
                        .fixed(),
                )
                .child(contents)
                .children(super::agents_panel::collapsed_button(model, cx)),
        )
        .children(super::agents_panel::docked(model, window, cx))
        .when(
            model.appearance.sidebar_footer_visible || model.sidebar_filter.is_open(),
            |sidebar| sidebar.child(footer(model, window, cx)),
        )
        .into_any_element()
}

fn top_inset(model: &AppModel) -> Pixels {
    if model.sidebar_peeking() {
        model.metrics.spacing2()
    } else {
        model.metrics.title_bar_height()
    }
}

const FOOTER_INSET: f32 = 8.0;
const FOOTER_STEP: f32 = 26.0;
const FOOTER_GAP: f32 = 2.0;
const FILTER_FIELD_INSET: f32 = 6.0;
const FILTER_FIELD_PADDING: f32 = 9.0;
const FILTER_LABEL_PADDING: f32 = 4.0;

fn footer(model: &AppModel, window: &Window, cx: &mut Context<AppModel>) -> AnyElement {
    let wide = model.sidebar_wide();
    let shown = model.appearance.sidebar_footer_visible;
    let servers = model.supports(Feature::SshRemotes);
    let buttons = if servers { 3.0 } else { 2.0 };
    let width = model.sidebar_panel_width() / model.metrics.multiplier();
    let room = width - FOOTER_INSET * 2.0 - FOOTER_STEP * (buttons + 1.0);
    let grown = if shown {
        filter::progress(model, window)
    } else {
        1.0
    };
    let field = wide && grown > 0.0;
    let between = |start: f32, end: f32| start + (end - start) * grown;
    Stack::block(&model.style())
        .fixed()
        .when(!wide, |footer| footer.padding_on(Sides::BOTTOM, Space::S3))
        .background(model.sidebar_background())
        .child(
            Stack::new(&model.style())
                .relative()
                .align(Align::Center)
                .when(wide, |footer| {
                    footer
                        .height(model.metrics.status_bar_height())
                        .gap(Space::S1)
                        .padding_on(Sides::HORIZONTAL, Space::S4)
                })
                .when(!wide, |footer| {
                    footer.direction(Direction::Column).gap(Space::S3)
                })
                .when(!field || grown < 1.0, |footer| {
                    footer
                        .child(faded(grown, host_filter_button(model, cx), model))
                        .child(
                            Stack::new(&model.style())
                                .min_width(Length::ZERO)
                                .when(wide, |slot| slot.flexible().margin(Sides::LEFT, -Space::S1))
                                .opacity(1.0 - grown)
                                .child(filter::button(room, model, cx)),
                        )
                        .child(faded(grown, extensions_button(model, cx), model))
                        .when(servers, |footer| {
                            let section = super::remote_servers::section(model, cx);
                            footer.child(faded(grown, section.into_any_element(), model))
                        })
                        .child(faded(grown, settings_button(model, cx), model))
                })
                .when(field, |footer| {
                    footer.child(filter::field(
                        between(FOOTER_INSET + FOOTER_STEP - FOOTER_GAP, FILTER_FIELD_INSET),
                        between(FOOTER_INSET + FOOTER_STEP * buttons, FILTER_FIELD_INSET),
                        between(FILTER_LABEL_PADDING, FILTER_FIELD_PADDING),
                        model,
                        cx,
                    ))
                }),
        )
        .into_any_element()
}

fn faded(grown: f32, button: AnyElement, model: &AppModel) -> AnyElement {
    if grown <= 0.0 {
        return button;
    }
    Stack::block(&model.style())
        .fixed()
        .opacity(1.0 - grown)
        .child(button)
        .into_any_element()
}

fn host_filter_button(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    const ID: &str = "sidebar-host-filter";
    let view = if model.tab_view() {
        tr!("Tabs")
    } else {
        tr!("Projects")
    };
    let label = tr!(
        "View: %@, Workspace: %@, Servers: %@",
        view.as_ref(),
        model.sidebar_filter_label().as_ref(),
        model.host_filter_label().as_ref()
    );
    let anchor = model.host_filter_anchor.clone();
    let state = State::open(model.menu_rises_from(&anchor));
    footer_control(ID, label, state, model)
        .expanded(state.open)
        .on_activate(cx.listener(|model, _, window, cx| {
            model.open_host_filter(window, cx);
        }))
        .child(
            Measure::new(&model.style(), move |bounds| anchor.set(Some(bounds)))
                .into_element()
                .inset(Sides::BOTTOM | Sides::RIGHT, Length::auto())
                .fill(),
        )
        .child(footer_icon(ID, Icon::ListFilter, state, None, model))
        .into_any_element()
}

pub(super) fn footer_button_size(model: &AppModel) -> Pixels {
    if model.sidebar_wide() {
        model.metrics.control_medium()
    } else {
        collapsed_item_size(model)
    }
}

pub(super) fn collapsed_item_size(model: &AppModel) -> Pixels {
    model.metrics.scaled(34.0)
}

pub(super) fn footer_control(
    id: &'static str,
    label: impl Into<SharedString>,
    state: State,
    model: &AppModel,
) -> Stack<Identified> {
    let label = label.into();
    let tooltip = muxy_ui::components::tooltip(label.clone(), &model.theme);
    navigation::tile(&model.style(), id, label, footer_button_size(model), state)
        .when(!state.open, |button| button.tooltip_view(tooltip))
}

pub(super) fn footer_icon(
    group: &'static str,
    icon: Icon,
    state: State,
    dot: Option<(&'static str, Color)>,
    model: &AppModel,
) -> Stack {
    let m = model.metrics;
    let style = &model.style();
    Stack::block(style)
        .relative()
        .fixed()
        .child(navigation::tile_glyph(
            style,
            group,
            icon,
            Length::ICON_MD,
            state,
        ))
        .children(dot.map(|(selector, color)| {
            super::remote_servers::dot(color, model)
                .test_selector(move || selector.into())
                .absolute()
                .top(-m.spacing1())
                .right(-m.spacing1())
        }))
}

fn extensions_button(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    const ID: &str = "sidebar-extensions";
    let theme = &model.theme;
    let name = tr!("Extensions");
    let label = match model.extension_update_count() {
        0 => name.to_string(),
        1 => format!("{name} · {}", tr!("1 update available")),
        count => format!("{name} · {}", tr!("%lld updates available", count)),
    };
    let dot =
        (model.extension_update_count() > 0).then_some(("sidebar-extensions-dot", theme.accent));
    let anchor = model.extensions_anchor.clone();
    let state = State::open(model.menu_rises_from(&anchor));
    footer_control(ID, label, state, model)
        .expanded(state.open)
        .on_activate(cx.listener(|model, _, window, cx| {
            model.open_extensions_menu(window, cx);
        }))
        .child(
            Measure::new(&model.style(), move |bounds| anchor.set(Some(bounds)))
                .into_element()
                .inset(Sides::BOTTOM | Sides::RIGHT, Length::auto())
                .fill(),
        )
        .child(footer_icon(ID, Icon::Puzzle, state, dot, model))
        .into_any_element()
}

fn settings_button(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    const ID: &str = "settings-button";
    let state = State::default();
    footer_control(ID, super::tab_strip::settings_tooltip(model), state, model)
        .label(tr!("Settings"))
        .on_activate(cx.listener(|model, _, window, cx| model.open_settings(window, cx)))
        .child(footer_icon(ID, Icon::Settings, state, None, model))
        .into_any_element()
}

fn add_project_row(server: ServerId, model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    let style = &model.style();
    let wide = model.sidebar_wide();
    let id = add_project_id(server);
    let state = State::open(model.menu_opened_from(&id));
    let size = tile_size(model);
    let row = if wide {
        let selector = id.clone();
        navigation::action_row(style, id.clone(), tr!("Add Project"), state)
            .accessibility_id(id.clone())
            .test_selector(move || selector.to_string())
            .group(id.clone())
    } else {
        let name = if server.is_local() {
            tr!("Add Project")
        } else {
            tr!("Add Project on %@", model.server_label(server))
        };
        let tooltip = if model.status_server() == server {
            model.tooltip(name.clone(), muxy_core::shortcuts::ShortcutId::AddProject)
        } else {
            name.clone()
        };
        navigation::tile(style, id.clone(), name, collapsed_item_size(model), state)
            .when(!state.open, |row| row.tooltip(tooltip))
    };
    let source = id.clone();
    row.on_activate(cx.listener(move |model, event: &ClickInfo, window, cx| {
        model.choose_project_source(server, event.position, window, cx);
        model.mark_menu_source(&source);
    }))
    .child(
        navigation::mark(style, size)
            .background(Paint::Surface)
            .child(navigation::tile_glyph(
                style,
                id,
                Icon::Plus,
                Length::ICON_SM,
                state,
            )),
    )
    .when(wide, |row| {
        row.child(
            Stack::block(style)
                .flexible()
                .min_width(Length::ZERO)
                .truncate()
                .text_style(TextStyle::default().weight(FontWeight::MEDIUM))
                .child(tr!("Add Project")),
        )
    })
    .into_any_element()
}

pub(super) fn describe(
    parts: impl IntoIterator<Item = Option<SharedString>>,
) -> Option<SharedString> {
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(", ").into())
}

impl AppModel {
    pub(crate) fn open_extensions_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let manage = tr!("Manage Extensions");
        let manage = match self.extension_update_count() {
            0 => manage.to_string(),
            1 => format!("{manage} · {}", tr!("1 update available")),
            count => format!("{manage} · {}", tr!("%lld updates available", count)),
        };
        let items = vec![
            Item::action(tr!("Create Extension…"), Command::CreateExtension),
            Item::action(manage, Command::ManageExtensions),
        ];
        let anchor = self.extensions_anchor.get();
        let position = anchor.map_or_else(
            || runtime::point(self.metrics.scaled(8.0), self.metrics.scaled(40.0)),
            |anchor| anchor.bottom_left(),
        );
        self.open_menu(items, position, window, cx);
        if let Some(Overlay::Menu(menu)) = &mut self.overlay {
            menu.popup.rises_from = anchor;
        }
    }

    pub(crate) fn menu_rises_from(&self, anchor: &muxy_ui::popover::PopoverAnchor) -> bool {
        matches!(
            &self.overlay,
            Some(Overlay::Menu(menu)) if menu.popup.rises_from.is_some() && menu.popup.rises_from == anchor.get()
        )
    }

    pub(super) fn mark_menu_source(&mut self, source: &SharedString) {
        if let Some(Overlay::Menu(menu)) = &mut self.overlay {
            menu.source = Some(source.clone());
        }
    }

    pub(crate) fn open_menu_from(
        &mut self,
        source: &SharedString,
        items: Vec<Item>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu(items, position, window, cx);
        self.mark_menu_source(source);
    }

    pub(crate) fn menu_opened_from(&self, source: &SharedString) -> bool {
        matches!(
            &self.overlay,
            Some(Overlay::Menu(menu)) if menu.source.as_ref() == Some(source)
        )
    }

    pub(crate) fn host_filter_label(&self) -> SharedString {
        if !self.host_filter_offered() {
            return self.server_label(ServerId::local()).into();
        }
        match self.appearance.sidebar_hosts {
            HostFilter::All => tr!("All Servers"),
            HostFilter::Online => tr!("Online Servers"),
            HostFilter::Chosen => match self.shown_servers().as_slice() {
                [] => tr!("No Servers"),
                [server] => self.server_label(*server).into(),
                shown => tr!("%lld Servers", shown.len()),
            },
        }
    }

    pub(crate) fn open_host_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let filter = self.appearance.sidebar_hosts;
        let offered = self.host_filter_offered();
        let mut items = view_items(self);
        items.push(Item::heading(tr!("Workspaces")).separated_if(true));
        items.extend(workspace_items(self));
        items.extend(focus_items(self));
        items.push(
            Item::submenu(tr!("Sort Projects"), sort_items(self))
                .separated_if(!self.appearance.sidebar_focus && current_parent(self).is_none()),
        );
        items.push(Item::heading(tr!("Servers")).separated_if(true));
        if offered {
            items.extend([
                Item::action(tr!("All Servers"), Command::HostFilter(HostFilter::All))
                    .checked_if(filter == HostFilter::All),
                Item::action(
                    tr!("Online Servers"),
                    Command::HostFilter(HostFilter::Online),
                )
                .checked_if(filter == HostFilter::Online),
            ]);
        }
        for (index, server) in self.known_servers().into_iter().enumerate() {
            let item = Item::action(self.server_label(server), Command::ToggleHost(server))
                .checkmark(Checkmark::Checkbox)
                .checked_if(self.server_shown(server))
                .enabled(offered);
            items.push(item.separated_if(offered && index == 0));
        }
        let anchor = self.host_filter_anchor.get();
        let position = anchor.map_or_else(
            || runtime::point(self.metrics.scaled(8.0), self.metrics.scaled(40.0)),
            |anchor| anchor.bottom_left(),
        );
        self.open_menu(items, position, window, cx);
        if let Some(Overlay::Menu(menu)) = &mut self.overlay {
            menu.popup.rises_from = anchor;
        }
    }

    pub(crate) fn settings_button_in_top_bar(&self) -> bool {
        self.appearance.top_bar_buttons_visible
            && self.appearance.sidebar_footer_visible
            && !self.sidebar_footer_shown()
    }

    pub(crate) fn sidebar_footer_shown(&self) -> bool {
        self.sidebar_width() > 0.0 && !self.extension_sidebar_active()
    }

    pub(crate) fn choose_project_source(
        &mut self,
        server: ServerId,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = self.project_source_items(server);
        self.open_menu(items, position, window, cx);
    }

    fn project_source_items(&self, server: ServerId) -> Vec<Item> {
        let mut items = vec![Item::action(tr!("Folder…"), Command::AddProject(server))];
        let removed = self.restorable_projects(server);
        if !removed.is_empty() {
            items.push(Item::submenu(tr!("Recently Removed"), removed).separated_if(true));
        }
        items
    }

    fn restorable_projects(&self, server: ServerId) -> Vec<Item> {
        self.state
            .removed_projects()
            .iter()
            .enumerate()
            .filter(|(_, removed)| {
                removed.server_id == server
                    && (removed.server_id.is_local()
                        || self.state.server_identity(removed.server_id).is_some())
                    && !self.state.projects().iter().any(|project| {
                        project.server_id == removed.server_id
                            && project.directory == removed.directory
                    })
            })
            .map(|(index, removed)| {
                Item::action(removed.name.clone(), Command::RestoreRemovedProject(index))
            })
            .collect()
    }

    pub(crate) fn project_path_label(&self, project: &Project) -> String {
        if project.server_id.is_local() {
            return super::project_picker::display_path(&project.directory);
        }
        let directory = project.directory.to_string_lossy();
        match self.remote_home(project.server_id) {
            Some(home) if project.directory == home => "~".to_owned(),
            Some(home) => project.directory.strip_prefix(&home).map_or_else(
                |_| directory.into_owned(),
                |relative| format!("~/{}", relative.display()),
            ),
            None => directory.into_owned(),
        }
    }

    pub(crate) fn cached_sidebar(&self) -> impl IntoElement + use<> {
        CachedRegion::new(&self.style(), self.sidebar_view.clone())
            .width(px(self.sidebar_panel_width()))
            .height(Length::FULL)
            .min_height(Length::ZERO)
            .fixed()
    }

    pub(crate) fn sidebar_width(&self) -> f32 {
        if self.appearance.sidebar_auto_hide {
            0.0
        } else {
            self.sidebar_natural_width()
        }
    }

    pub(crate) fn sidebar_natural_width(&self) -> f32 {
        if self.sidebar_wide() {
            f32::from(self.expanded_sidebar_width())
        } else if self.appearance.sidebar_collapsed_style == SidebarCollapsedStyle::Icons
            && !self.tab_view()
        {
            f32::from(self.metrics.sidebar_collapsed_width())
        } else {
            0.0
        }
    }

    pub(crate) fn sidebar_panel_width(&self) -> f32 {
        if self.sidebar_peeking() {
            self.sidebar_natural_width()
        } else {
            self.sidebar_width()
        }
    }

    fn expanded_sidebar_width(&self) -> Pixels {
        let width = self
            .appearance
            .sidebar_expanded_width
            .filter(|width| width.is_finite())
            .map_or_else(
                || self.metrics.sidebar_expanded_width(),
                |width| self.metrics.scaled(width),
            );
        self.clamp_expanded_sidebar_width(width)
    }

    fn clamp_expanded_sidebar_width(&self, width: Pixels) -> Pixels {
        let least = self.metrics.sidebar_expanded_min_width();
        let width = width.clamp(
            if self.more_actions_shown() {
                least.max(self.metrics.scaled(200.0))
            } else {
                least
            },
            self.metrics.sidebar_expanded_max_width(),
        );
        #[cfg(not(target_os = "macos"))]
        let width = width.min(self.sidebar_available_width);
        width
    }

    #[cfg(not(target_os = "macos"))]
    pub(crate) fn fit_sidebar_to_window(
        &mut self,
        window: &Window,
        actions_width: f32,
        cx: &mut Context<Self>,
    ) {
        let available = (super::titlebar::content_size(window).width
            - px(actions_width)
            - self.metrics.control_medium()
            - self.metrics.spacing2()
            - self.metrics.scaled(56.0))
        .max(self.metrics.sidebar_expanded_min_width());
        if self.sidebar_available_width != available {
            self.sidebar_available_width = available;
            self.sidebar_view.update(cx, |_, cx| cx.notify());
        }
    }

    pub(crate) fn sidebar_filter_label(&self) -> SharedString {
        if self.appearance.sidebar_focus {
            return tr!("Focused Project");
        }
        self.state.active_workspace().map_or_else(
            || tr!("All Projects"),
            |workspace| workspace.name.clone().into(),
        )
    }

    pub(crate) fn listed_parents(&self) -> Vec<&Project> {
        self.shown_servers()
            .into_iter()
            .flat_map(|server| self.listed_parents_on(server))
            .collect()
    }

    fn listed_parents_on(&self, server: ServerId) -> Vec<&Project> {
        let mut parents: Vec<_> = self
            .state
            .projects()
            .iter()
            .filter(|project| {
                project.server_id == server
                    && project.parent_id.is_none()
                    && self.state.is_listed(project)
                    && self.project_shown(project)
            })
            .collect();
        self.sort_projects(&mut parents);
        parents
    }

    pub(crate) fn set_project_order(&mut self, order: ProjectOrder, cx: &mut Context<Self>) {
        self.appearance.sidebar_project_order = order;
        self.save_appearance(cx);
        cx.notify();
    }

    pub(crate) fn sort_projects(&self, projects: &mut [&Project]) {
        match self.appearance.sidebar_project_order {
            ProjectOrder::Manual => {}
            ProjectOrder::Name | ProjectOrder::NameDescending => {
                projects.sort_by(|left, right| {
                    let order = natural_compare(&left.name, &right.name);
                    if self.appearance.sidebar_project_order == ProjectOrder::NameDescending {
                        order.reverse()
                    } else {
                        order
                    }
                });
            }
            ProjectOrder::RecentlyActive => {
                let recent: std::collections::HashMap<_, _> = self
                    .appearance
                    .project_recent
                    .iter()
                    .enumerate()
                    .map(|(index, id)| (*id, index))
                    .collect();
                projects
                    .sort_by_key(|project| recent.get(&project.id).copied().unwrap_or(usize::MAX));
            }
            ProjectOrder::DateAdded => {
                projects.sort_by_key(|project| project.created_at);
            }
        }
    }

    pub(crate) fn sidebar_projects(&self) -> Vec<&Project> {
        self.sidebar_groups()
            .into_iter()
            .flat_map(|group| group.projects)
            .collect()
    }

    pub(crate) fn sidebar_groups(&self) -> Vec<ServerGroup<'_>> {
        if self.appearance.sidebar_focus
            && let Some(active) = self.state.current_project()
        {
            let focused = active.root_id();
            let projects = self
                .listed_parents_on(active.server_id)
                .into_iter()
                .filter(|project| project.id == focused)
                .collect();
            return vec![ServerGroup {
                server: active.server_id,
                heading: false,
                projects,
            }];
        }
        let heading = self.sidebar_server_headings();
        self.shown_servers()
            .into_iter()
            .map(|server| ServerGroup {
                server,
                heading,
                projects: self.listed_parents_on(server),
            })
            .collect()
    }
}

pub(crate) struct ServerGroup<'a> {
    pub(crate) server: ServerId,
    pub(crate) heading: bool,
    pub(crate) projects: Vec<&'a Project>,
}

fn add_project_id(server: ServerId) -> SharedString {
    if server.is_local() {
        "add-project".into()
    } else {
        format!("add-project-{server}").into()
    }
}

fn headed(group: &ServerGroup, model: &AppModel) -> bool {
    group.heading || server_offline(group.server, model)
}

pub(super) fn server_heading(
    server: ServerId,
    focus: ListFocus,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let name = SharedString::from(model.server_label(server));
    let status = server_status_label(server, model);
    let id = SharedString::from(format!("sidebar-server-{server}"));
    let selector = if server.is_local() {
        SharedString::from("sidebar-server-local")
    } else {
        id.clone()
    };
    let group = id.clone();
    let source = server_menu_id(server);
    let held = focus.holds(ListRow::Server(server));
    Stack::new(&model.style())
        .align(Align::Center)
        .id(id.clone())
        .map(|row| filter::held(row, held, model))
        .radius(Radius::MD)
        .focus_visible(|row| row.focus_ring(true))
        .role(Role::Heading)
        .accessibility_id(id)
        .label(name.clone())
        .description(status.clone())
        .test_selector(move || selector.to_string())
        .group(group.clone())
        .fixed()
        .height(m.control_small())
        .padding_on(Sides::HORIZONTAL, Space::S2)
        .gap(Space::S3)
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .justify(Justify::Center)
                .fixed()
                .width(tile_size(model))
                .child(IconGlyph::new(Icon::Servers, m.icon_md(), theme.fg_muted)),
        )
        .on_press(
            runtime::MouseButton::Right,
            cx.listener(move |model, event: &PressInfo, window, cx| {
                cx.stop_propagation();
                model.open_sidebar_server_menu(server, event.position, window, cx);
                model.mark_menu_source(&source);
            }),
        )
        .child(muxy_ui::fit([Some(status), None].map(|word| {
            server_title(server, &name, &group, word, held, model, cx)
        })))
        .children(reconnect_button(server, &name, model, cx))
        .into_any_element()
}

fn server_title(
    server: ServerId,
    name: &SharedString,
    row: &SharedString,
    word: Option<SharedString>,
    held: bool,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    Stack::new(&model.style())
        .align(Align::Center)
        .width(Length::FULL)
        .height(Length::FULL)
        .gap(Space::S3)
        .child(
            Stack::block(&model.style())
                .flexible()
                .min_width(Length::ZERO)
                .truncate()
                .text_style(TextStyle::FOOTNOTE.weight(FontWeight::SEMIBOLD))
                .text_paint(Paint::FgMuted)
                .test_selector(move || format!("sidebar-server-name-{server}"))
                .child(name.clone()),
        )
        .child(server_menu_button(
            server,
            name,
            row.clone(),
            held,
            model,
            cx,
        ))
        .children(server_state(server, word, model))
        .into_any_element()
}

fn server_offline(server: ServerId, model: &AppModel) -> bool {
    !server.is_local() && model.status_of(server) != ServerStatus::Connected
}

fn server_divider(
    server: ServerId,
    separated: bool,
    focus: ListFocus,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let style = &model.style();
    let m = model.metrics;
    let name = SharedString::from(model.server_label(server));
    let offline = server_offline(server, model);
    let id = if server.is_local() {
        SharedString::from("sidebar-server-mark-local")
    } else {
        SharedString::from(format!("sidebar-server-mark-{server}"))
    };
    let tooltip = if offline {
        format!("{name} · {}", server_status_label(server, model)).into()
    } else {
        name.clone()
    };
    let source = server_menu_id(server);
    let state = State::open(model.menu_opened_from(&source));
    let mark = navigation::tile(
        style,
        id.clone(),
        tooltip.clone(),
        collapsed_item_size(model),
        state,
    )
    .height(m.control_medium())
    .map(|mark| filter::held(mark, focus.holds(ListRow::Server(server)), model))
    .when(!state.open, |mark| mark.tooltip(tooltip))
    .map(|mark| opens_server_menu(mark, server, source, model, cx))
    .child(
        Stack::block(style)
            .fixed()
            .relative()
            .child(navigation::tile_glyph(
                style,
                id,
                Icon::Servers,
                Length::ICON_MD,
                state,
            ))
            .children(offline.then(|| offline_dot(server, model))),
    );
    Stack::new(style)
        .direction(Direction::Column)
        .align(Align::Center)
        .fixed()
        .gap(Space::S2)
        .when(separated, |column| {
            column.child(
                Stack::block(style)
                    .fixed()
                    .width(m.icon_xxl())
                    .height(Length::px(1.0))
                    .background(Paint::Border),
            )
        })
        .child(mark)
        .children(reconnect_button(server, &name, model, cx))
        .into_any_element()
}

fn offline_dot(server: ServerId, model: &AppModel) -> Stack {
    let style = &model.style();
    let failed = model.server_error(server).is_some();
    muxy_ui::activity::corner_badge(
        style,
        px(0.0),
        model.metrics.scaled(OFFLINE_BADGE),
        sidebar_surface(model),
    )
    .flex_layout(Direction::Row)
    .align(Align::Center)
    .justify(Justify::Center)
    .test_selector(move || format!("sidebar-server-state-{server}"))
    .child(muxy_ui::activity::lamp(
        style,
        muxy_ui::activity::LampSize::Small,
        super::remote_servers::status_tone(model.status_of(server), failed, &model.theme),
    ))
}

const OFFLINE_BADGE: f32 = 11.0;

fn reconnect_button(
    server: ServerId,
    name: &SharedString,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    offers_reconnect(server, model).then(|| {
        let style = &model.style();
        let id = SharedString::from(format!("sidebar-server-reconnect-{server}"));
        let label = tr!("Reconnect to %@", name.as_ref());
        let state = State::default();
        navigation::tile(
            style,
            id.clone(),
            label.clone(),
            model.metrics.control_small(),
            state,
        )
        .tooltip(label)
        .on_activate(cx.listener(move |model, _, _, cx| {
            cx.stop_propagation();
            model.reconnect_remote_server(server, cx);
        }))
        .child(navigation::tile_glyph(
            style,
            id,
            Icon::Refresh,
            Length::ICON_SM,
            state,
        ))
        .into_any_element()
    })
}

fn offers_reconnect(server: ServerId, model: &AppModel) -> bool {
    !server.is_local() && model.status_of(server) == ServerStatus::Disconnected
}

pub(super) fn server_menu_id(server: ServerId) -> SharedString {
    format!("sidebar-server-menu-{server}").into()
}

fn server_menu_button(
    server: ServerId,
    name: &SharedString,
    row: SharedString,
    held: bool,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let id = server_menu_id(server);
    let open = model.menu_opened_from(&id);
    let source = id.clone();
    navigation::row_action(
        &model.style(),
        id,
        tr!("Server Actions for %@", name.as_ref()),
        Icon::More,
        row,
        open,
    )
    .when(!open, |button| button.tooltip(tr!("Server Actions")))
    .when(held, |button| button.opacity(1.0))
    .map(|button| opens_server_menu(button, server, source, model, cx))
    .into_any_element()
}

fn opens_server_menu(
    button: Stack<Identified>,
    server: ServerId,
    source: SharedString,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> Stack<Identified> {
    let bounds = Rc::new(Cell::new(None::<Bounds<Pixels>>));
    let anchor = bounds.clone();
    button
        .on_activate_at(
            cx.listener(move |model, position: &Option<Point<Pixels>>, window, cx| {
                cx.stop_propagation();
                let position = position
                    .is_none()
                    .then(|| anchor.get().map(|b| b.bottom_left()))
                    .flatten()
                    .unwrap_or_else(|| window.mouse_position());
                model.open_sidebar_server_menu(server, position, window, cx);
                model.mark_menu_source(&source);
            }),
        )
        .child(
            Measure::new(&model.style(), move |b| bounds.set(Some(b)))
                .into_element()
                .inset(Sides::ALL, Length::auto())
                .fill(),
        )
}

pub(super) fn server_status_label(server: ServerId, model: &AppModel) -> SharedString {
    if let Some(remote) = model
        .remote_servers()
        .into_iter()
        .find(|remote| remote.entry.id == server)
    {
        return super::remote_servers::status_label(&remote);
    }
    translate(model.status_of(server).label())
}

fn server_state(server: ServerId, word: Option<SharedString>, model: &AppModel) -> Option<Stack> {
    let state = model.status_of(server);
    if state == ServerStatus::Connected {
        return None;
    }
    let failed = model
        .remote_servers()
        .into_iter()
        .find(|remote| remote.entry.id == server)
        .is_some_and(|remote| remote.error.is_some());
    let style = &model.style();
    Some(
        Stack::new(style)
            .test_selector(move || format!("sidebar-server-state-{server}"))
            .align(Align::Center)
            .fixed()
            .justify(Justify::Center)
            .gap(Space::S3)
            .when(word.is_some(), |shown| {
                shown.padding_on(Sides::RIGHT, Space::S4)
            })
            .when(word.is_none() && !offers_reconnect(server, model), |dot| {
                dot.width(model.metrics.control_small())
            })
            .text_style(TextStyle::FOOTNOTE)
            .text_paint(Paint::FgMuted)
            .child(muxy_ui::activity::lamp(
                style,
                muxy_ui::activity::LampSize::Small,
                super::remote_servers::status_tone(state, failed, &model.theme),
            ))
            .children(word),
    )
}

fn current_parent(model: &AppModel) -> Option<ProjectId> {
    let project = model.state.current_project()?;
    Some(project.root_id())
}

fn view_items(model: &AppModel) -> Vec<Item> {
    let mut items = vec![Item::heading(tr!("View"))];
    items.extend(
        [
            (tr!("Projects"), SidebarView::Projects),
            (tr!("Tabs"), SidebarView::Tabs),
        ]
        .map(|(name, view)| {
            Item::action(name, Command::SidebarView(view))
                .checked_if(model.appearance.sidebar_view == view)
        }),
    );
    items
}

fn workspace_items(model: &AppModel) -> Vec<Item> {
    let focused = model.appearance.sidebar_focus;
    let active = model.state.active_workspace().map(|workspace| workspace.id);
    let choices = std::iter::once((tr!("All Projects"), None)).chain(
        model
            .state
            .workspaces()
            .iter()
            .map(|workspace| (workspace.name.clone().into(), Some(workspace.id))),
    );
    let mut items: Vec<_> = choices
        .map(|(name, id)| {
            Item::action(name, Command::SelectWorkspace(id)).checked_if(!focused && active == id)
        })
        .collect();
    items.push(Item::action(tr!("New Workspace…"), Command::NewWorkspace(None)).separated_if(true));
    if let Some(id) = active {
        items.extend([
            Item::action(tr!("Rename Workspace…"), Command::RenameWorkspace(id)),
            Item::action(tr!("Delete Workspace"), Command::DeleteWorkspace(id)),
        ]);
    }
    items
}

fn focus_items(model: &AppModel) -> Vec<Item> {
    let focused = model.appearance.sidebar_focus;
    let mut items = Vec::new();
    if let Some(parent) = current_parent(model) {
        items.push(
            Item::action(
                tr!("Focus Current Project"),
                Command::FocusProject(Some(parent)),
            )
            .checked_if(focused)
            .separated_if(true),
        );
    }
    if focused {
        let server = model.status_server();
        items.push(
            Item::submenu(tr!("Add Project"), model.project_source_items(server))
                .separated_if(items.is_empty()),
        );
    }
    items
}

fn sort_choices() -> [(SharedString, ProjectOrder); 5] {
    [
        (tr!("Manual Order"), ProjectOrder::Manual),
        (tr!("Name (A–Z)"), ProjectOrder::Name),
        (tr!("Name (Z–A)"), ProjectOrder::NameDescending),
        (tr!("Recently Active"), ProjectOrder::RecentlyActive),
        (tr!("Date Added"), ProjectOrder::DateAdded),
    ]
}

fn sort_items(model: &AppModel) -> Vec<Item> {
    sort_choices()
        .into_iter()
        .map(|(title, order)| {
            Item::action(title, Command::SortProjects(order))
                .checked_if(model.appearance.sidebar_project_order == order)
        })
        .collect()
}

#[derive(Clone)]
pub(super) struct DraggedProject {
    pub(super) id: ProjectId,
    last_target: Rc<Cell<Option<ProjectId>>>,
}

impl DraggedProject {
    pub(super) fn new(id: ProjectId) -> Self {
        Self {
            id,
            last_target: Rc::default(),
        }
    }

    pub(super) fn move_to(
        &self,
        target: Option<ProjectId>,
        model: &mut AppModel,
        cx: &mut Context<AppModel>,
    ) {
        if model.coverage().modal()
            || model.appearance.sidebar_project_order != ProjectOrder::Manual
        {
            return;
        }
        let server = model.state.project_server(self.id);
        let target = target
            .filter(|target| *target != self.id && model.state.project_server(*target) == server);
        if self.last_target.replace(target) != target
            && let Some(target) = target
        {
            model.move_project(self.id, target, cx);
        }
    }
}

#[derive(Default)]
struct ProjectRows(Vec<(ProjectId, Bounds<Pixels>)>);

impl ProjectRows {
    fn at(&self, position: Point<Pixels>) -> Option<ProjectId> {
        self.0
            .iter()
            .find_map(|(id, bounds)| bounds.contains(&position).then_some(*id))
    }
}

fn project_list(model: &AppModel, window: &Window, cx: &mut Context<AppModel>) -> AnyElement {
    let wide = model.sidebar_wide();
    let targets = Rc::new(RefCell::new(ProjectRows::default()));
    let measured = targets.clone();
    let moving = targets.clone();
    let (rows, ids) = grouped_rows(model, window, cx);
    Scroll::with_state(
        &model.style(),
        "projects-scroll",
        &model.sidebar_filter.scroll,
    )
    .block()
    .role(Role::Tree)
    .accessibility_id("projects-scroll")
    .label(tr!("Projects"))
    .test_selector(|| "projects-scroll".into())
    .flexible()
    .min_height(Length::ZERO)
    .on_drag_move(cx.listener(
        move |model, event: &DragMoveEvent<DraggedProject>, window, cx| {
            if event.event.pressed_button != Some(runtime::MouseButton::Left) {
                cx.stop_active_drag(window);
                return;
            }
            let target = event
                .bounds
                .contains(&event.event.position)
                .then(|| moving.borrow().at(event.event.position))
                .flatten();
            let drag = event.dragged_item().downcast_ref::<DraggedProject>();
            if let Some(drag) = drag {
                drag.move_to(target, model, cx);
            }
        },
    ))
    .on_drop(
        cx.listener(move |model, drag: &DraggedProject, window, cx| {
            drag.move_to(targets.borrow().at(window.mouse_position()), model, cx);
        }),
    )
    .child(
        Stack::new(&model.style())
            .direction(Direction::Column)
            .padding_on(Sides::HORIZONTAL, if wide { Space::S3 } else { Space::S4 })
            .gap(if wide { Space::S2 } else { Space::S3 })
            .padding_on(Sides::TOP, Space::S2)
            .padding_on(Sides::BOTTOM, Space::S3)
            .when(!wide, |row| row.align(Align::Center))
            .children(rows)
            .measure_children(move |bounds| {
                measured.borrow_mut().0 = ids
                    .iter()
                    .zip(bounds.iter().copied())
                    .filter_map(|(id, bounds)| id.map(|id| (id, bounds)))
                    .collect();
            }),
    )
    .into_any_element()
}

fn grouped_rows(
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> (Vec<AnyElement>, Vec<Option<ProjectId>>) {
    let wide = model.sidebar_wide();
    let shortcuts = model.navigation_projects();
    let mut rows = Vec::new();
    let mut ids = Vec::new();
    let mut index = 0;
    let filtering = model.sidebar_filter.active();
    let focus = model.list_focus(window, cx);
    let groups = model.sidebar_groups().into_iter().filter_map(|mut group| {
        group
            .projects
            .retain(|project| model.project_listed(project));
        (!filtering || !group.projects.is_empty()).then_some(group)
    });
    for (position, group) in groups.enumerate() {
        if headed(&group, model) {
            rows.push(if wide {
                Stack::block(&model.style())
                    .when(position > 0, |heading| {
                        heading.padding_on(Sides::TOP, Space::S3)
                    })
                    .child(server_heading(group.server, focus, model, cx))
                    .into_any_element()
            } else {
                server_divider(group.server, position > 0, focus, model, cx)
            });
            ids.push(None);
        }
        for project in group.projects {
            let shortcut = shortcuts.iter().take(9).position(|id| *id == project.id);
            rows.push(worktrees::group(project, index, shortcut, focus, model, cx));
            ids.push(
                (project.parent_id.is_none() && project.status() == ProjectStatus::Available)
                    .then_some(project.id),
            );
            index += 1;
        }
        if filtering {
            continue;
        }
        if !model.appearance.sidebar_focus || !wide {
            rows.push(add_project_row(group.server, model, cx));
            ids.push(None);
        }
    }
    if filtering && rows.is_empty() {
        rows.push(filter::no_projects_match(model, cx));
        ids.push(None);
    }
    (rows, ids)
}

#[allow(
    clippy::too_many_lines,
    reason = "Declarative project row and interaction layout"
)]
fn project_row(
    project: &Project,
    index: usize,
    shortcut: Option<usize>,
    focus: ListFocus,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let wide = model.sidebar_wide();
    let id = project.id;
    let missing = project.status() == ProjectStatus::Missing;
    let active = model
        .state
        .current_project()
        .is_some_and(|current| current.id == id || current.parent_id == Some(id));
    let has_worktrees = model.has_worktrees(project) && !missing;
    let group = SharedString::from(format!("project-{id}"));
    let hint = shortcut.and_then(|index| {
        model.shortcut_hints.label(
            muxy_core::shortcuts::ShortcutId::PROJECTS[index],
            &model.settings.keymap,
        )
    });
    let hinted = hint.is_some();
    let tile = hint.map_or_else(
        || project_tile(project, model, tile_size(model)),
        |label| {
            Stack::block(&model.style())
                .test_selector(move || format!("project-shortcut-{id}"))
                .child(muxy_ui::shortcuts::KeyHint::new(
                    &model.style(),
                    label,
                    tile_size(model),
                ))
                .into_any_element()
        },
    );
    let activity = tab_activity::project_status(id, model);
    let dimmed = !wide
        && !hinted
        && matches!(
            activity,
            tab_activity::Status::Busy(_) | tab_activity::Status::Progress(_)
        );
    let name = SharedString::from(project.name.clone());
    let hidden = model.hidden_terminals(id);
    let description = project_description(
        missing,
        remote_description(project, model),
        activity,
        hidden.map(HiddenTerminals::description),
    );
    let expanded = has_worktrees.then(|| wide && model.worktree_list_open(project));
    let drag = DraggedProject::new(id);
    let state = State {
        current: active,
        open: model.menu_opened_from(&group),
        highlighted: focus.highlights(ListRow::Project(id)),
        ..State::default()
    };
    let source = group.clone();
    let truncation = model.truncations.of(format!("project-{id}"));
    if !wide {
        truncation.set(true);
    }
    let tooltip = (!state.open && !model.hides_name_tooltips(cx))
        .then(|| truncation.tooltip(name.clone(), &model.style()));
    let row = if wide {
        navigation::tree_row(&model.style(), group.clone(), state)
    } else {
        navigation::tree_tile(
            &model.style(),
            group.clone(),
            collapsed_item_size(model),
            state,
        )
    };
    row.when_some(tooltip, Stack::tooltip_view)
        .accessibility_id(format!("project-row-{}", project.name))
        .map(|row| filter::held(row, focus.holds(ListRow::Project(id)), model))
        .label(name.clone())
        .level(project_level(project))
        .when_some(expanded, Stack::expanded)
        .when_some(description, Stack::description)
        .test_selector(|| format!("project-row-{index}"))
        .group(group)
        .when(!missing, |row| {
            row.child(super::move_drag::zone(
                &model.style(),
                &model.move_drag.zones,
                super::move_drag::Owner::Sidebar,
                super::move_drag::ZoneKind::Project(id),
            ))
        })
        .when(wide && project.parent_id.is_some(), |row| {
            row.margin(Sides::LEFT, Space::S5)
        })
        .map(|row| {
            let opens_worktrees = active && has_worktrees;
            row.on_click(cx.listener(move |model, _, window, cx| {
                press_project(model, id, opens_worktrees, wide, window, cx);
            }))
            .on_accessible_action(
                AccessibleAction::Click,
                muxy_ui::accessibility::press(cx, move |model, window, cx| {
                    press_project(model, id, opens_worktrees, wide, window, cx);
                }),
            )
        })
        .on_press(
            runtime::MouseButton::Right,
            cx.listener(move |model, event: &PressInfo, window, cx| {
                if let Some(project) = model.state.project(id) {
                    let items = model.project_menu(project);
                    model.open_menu_from(&source, items, event.position, window, cx);
                }
            }),
        )
        .child(project_actions(model, project, &name, cx))
        .when(
            project.parent_id.is_none()
                && !missing
                && model.appearance.sidebar_project_order == ProjectOrder::Manual,
            |row| row.draggable_without_preview(drag),
        )
        .child(if missing {
            Stack::block(&model.style())
                .fixed()
                .opacity(MISSING_TILE_OPACITY)
                .child(tile)
                .into_any_element()
        } else {
            tile
        })
        .when(wide, |row| {
            row.child(
                Stack::block(&model.style())
                    .relative()
                    .flexible()
                    .min_width(Length::ZERO)
                    .truncate()
                    .text_style(TextStyle::default().weight(FontWeight::MEDIUM))
                    .child(filter::matched_text(&name, model))
                    .child(truncation.watch(&model.style(), name.clone())),
            )
        })
        .when(dimmed, |row| {
            row.child(
                Stack::new(&model.style())
                    .align(Align::Center)
                    .absolute()
                    .inset(Sides::ALL, Length::ZERO)
                    .justify(Justify::Center)
                    .child(
                        navigation::mark(&model.style(), tile_size(model))
                            .background(theme.bg.opacity(0.6))
                            .child(tab_activity::status_glyph(
                                format!("project-activity-{id}"),
                                activity,
                                m.icon_lg(),
                                model,
                            )),
                    ),
            )
        })
        .when_some(hidden, |row, hidden| {
            row.child(worktrees::hidden_terminals_mark(project, hidden, model, cx))
        })
        .when(activity != tab_activity::Status::None && !dimmed, |row| {
            let badge = if wide {
                Stack::new(&model.style())
                    .align(Align::Center)
                    .fixed()
                    .justify(Justify::Center)
                    .min_width(Length::scaled(18.0))
                    .height(Length::scaled(18.0))
            } else {
                let inset = (collapsed_item_size(model) - tile_size(model)) * 0.5;
                muxy_ui::activity::corner_badge(
                    &model.style(),
                    inset,
                    m.icon_sm(),
                    sidebar_surface(model),
                )
            };
            row.child(badge.child(tab_activity::status_glyph(
                format!("project-activity-{id}"),
                activity,
                m.icon_sm(),
                model,
            )))
        })
        .when(wide && has_worktrees, |row| {
            row.child(worktrees::disclosure(project, model, cx))
        })
        .when(missing, |row| row.child(missing_mark(id, wide, model)))
        .into_any_element()
}

const MISSING_TILE_OPACITY: f32 = 0.45;

fn missing_mark(id: ProjectId, wide: bool, model: &AppModel) -> Stack {
    let m = model.metrics;
    let mark = if wide {
        Stack::new(&model.style())
            .align(Align::Center)
            .fixed()
            .justify(Justify::Center)
            .size(m.control_small())
    } else {
        let inset = (collapsed_item_size(model) - tile_size(model)) * 0.5;
        muxy_ui::activity::corner_badge(&model.style(), inset, m.icon_md(), sidebar_surface(model))
            .align(Align::Center)
            .justify(Justify::Center)
    };
    mark.test_selector(move || format!("project-missing-{id}"))
        .child(IconGlyph::new(
            Icon::Alert,
            m.icon_sm(),
            model.theme.warning,
        ))
}

fn sidebar_surface(model: &AppModel) -> Paint {
    if model.sidebar_peeking() {
        Paint::Raised
    } else {
        Paint::Bg
    }
}

fn press_project(
    model: &mut AppModel,
    id: ProjectId,
    opens_worktrees: bool,
    wide: bool,
    window: &mut Window,
    cx: &mut Context<AppModel>,
) {
    if opens_worktrees && wide {
        model.toggle_worktree_list(id, cx);
    } else if opens_worktrees {
        model.expanded_worktrees.insert(id);
        model.toggle_sidebar(window, cx);
    } else {
        model.open_project(model.pressed_project(id), cx);
        model.focus_active(window, cx);
    }
}

fn project_actions(
    model: &AppModel,
    project: &Project,
    title: &str,
    cx: &Context<AppModel>,
) -> Stack<Identified> {
    let id = project.id;
    let source = SharedString::from(format!("project-{id}"));
    muxy_ui::accessibility::action(
        &model.style(),
        SharedString::from(format!("project-actions-{}", project.name)),
        tr!("Actions for %@", title),
        cx.listener(move |model, position, window, cx| {
            if let Some(project) = model.state.project(id) {
                let items = model.project_menu(project);
                model.open_menu_from(&source, items, *position, window, cx);
            }
        }),
    )
}

fn project_level(project: &Project) -> usize {
    if project.parent_id.is_some() { 2 } else { 1 }
}

fn project_description(
    missing: bool,
    remote: Option<SharedString>,
    activity: tab_activity::Status,
    hidden: Option<SharedString>,
) -> Option<SharedString> {
    describe([
        missing.then(|| tr!("Project folder is missing")),
        remote,
        tab_activity::activity_description(activity),
        hidden,
    ])
}

fn remote_description(project: &Project, model: &AppModel) -> Option<SharedString> {
    if project.server_id.is_local() {
        return None;
    }
    model
        .server_name(project.server_id)
        .map(|name| tr!("Remote project on %@", name))
}

pub(super) fn tile_size(model: &AppModel) -> Pixels {
    if model.sidebar_wide() {
        model.metrics.control_small()
    } else {
        model.metrics.icon_xxl()
    }
}

pub(crate) fn project_color(project: &Project) -> Rgb {
    Rgb::parse(project.color.as_str()).unwrap_or(Rgb(0x80_80_80))
}

fn draws_project_icon(icon: &str) -> bool {
    if let Some(name) = muxy_core::project_icon::orbit_name(icon) {
        Icon::named(&name).is_some()
    } else if let Some(symbol) = icon.strip_prefix("sf:") {
        muxy_ui::components::draws_symbol(symbol)
    } else {
        true
    }
}

pub(crate) fn project_tile(project: &Project, model: &AppModel, size: Pixels) -> AnyElement {
    let m = model.metrics;
    let id = project.id;
    let scale = size / m.icon_xxl();
    let radius = navigation::mark_radius(&model.style(), size);
    let (background, foreground) = tile_colors(project_color(project), &model.theme);
    let glyph = if let Some((_, logo)) = model.project_logos.get(&project.id) {
        Image::encoded(&model.style(), logo.clone())
            .size(size)
            .radius(radius)
            .fit(ImageFit::Cover)
            .into_any_element()
    } else if let Some(icon) = project
        .icon
        .as_ref()
        .filter(|icon| draws_project_icon(icon))
    {
        if let Some(glyph) = project_icons::from_value(icon) {
            IconGlyph::new(glyph, m.font_title_large() * scale, foreground).into_any_element()
        } else if let Some(symbol) = icon.strip_prefix("sf:") {
            SymbolGlyph::new(symbol.to_owned(), m.font_title_large() * scale, foreground)
                .into_any_element()
        } else {
            Stack::block(&model.style())
                .text_style(TextStyle::default().size((m.font_title_large() * scale).into()))
                .child(icon.clone())
                .into_any_element()
        }
    } else if let Some(image) = model.project_icons.image(project) {
        Image::bitmap(&model.style(), image)
            .size(size)
            .radius(radius)
            .fit(ImageFit::Contain)
            .into_any_element()
    } else {
        Stack::block(&model.style())
            .text_style(TextStyle::default().size((m.font_emphasis() * scale).into()))
            .text_style(TextStyle::default().weight(FontWeight::BOLD))
            .text_paint(foreground)
            .child(muxy_app_core::initial(&project.name).to_uppercase())
            .into_any_element()
    };
    navigation::mark(&model.style(), size)
        .test_selector(move || format!("project-tile-{id}"))
        .when(!model.project_logos.contains_key(&project.id), |tile| {
            tile.background(background)
        })
        .child(glyph)
        .into_any_element()
}

fn tile_colors(color: Rgb, theme: &muxy_ui::theme::Theme) -> (Color, Color) {
    const TINT: f32 = 0.2;
    const MARK_LIGHTNESS: f32 = 0.75;
    if theme.bg.l >= 0.5 {
        let tile = Color::from(color);
        let white = muxy_ui::color::white();
        let mark = if contrast_ratio(white, tile) >= 4.5 {
            white
        } else {
            muxy_ui::color::black()
        };
        return (tile, mark);
    }
    let color = Color::from(color);
    let mark = Color {
        l: color.l.max(MARK_LIGHTNESS),
        ..color
    };
    (color.opacity(TINT), mark)
}

#[cfg(test)]
mod tests {
    use super::*;
    use muxy_ui::theme::{ColorScheme, Theme};

    fn theme(background: &str) -> Theme {
        Theme::from_scheme(&ColorScheme::parse(&format!("background = {background}")))
    }

    #[test]
    fn dark_themes_tint_tiles_and_lighten_their_marks() {
        let red = Rgb(0xe5_48_4d);
        let (background, mark) = tile_colors(red, &theme("#19171f"));
        assert!((background.a - 0.2).abs() < f32::EPSILON);
        assert!((background.h - Color::from(red).h).abs() < 0.001);
        assert!(mark.l >= 0.75 && (mark.a - 1.0).abs() < f32::EPSILON);

        let (background, mark) = tile_colors(red, &theme("#ffffff"));
        assert_eq!(background, Color::from(red));
        assert_eq!(mark, muxy_ui::color::black());
    }

    #[test]
    fn project_initials_are_readable_on_every_tile_color_in_light_themes() {
        let failures: Vec<_> = muxy_protocol::PROJECT_COLORS
            .into_iter()
            .chain(["#808080"])
            .filter_map(|color| {
                let (tile, mark) = tile_colors(Rgb::parse(color)?, &theme("#ffffff"));
                let reached = contrast_ratio(mark, tile);
                (reached < 4.5).then(|| format!("{color}: {reached:.2}"))
            })
            .collect();
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[test]
    fn a_project_row_names_a_missing_folder_and_a_remote_computer() {
        assert_eq!(
            project_description(false, None, tab_activity::Status::None, None),
            None,
        );
        assert_eq!(
            project_description(
                true,
                Some("Remote project on nas".into()),
                tab_activity::Status::Blocked,
                None,
            ),
            Some(
                "Project folder is missing, Remote project on nas, \
                 An agent is waiting for your attention."
                    .into()
            ),
        );
    }

    #[test]
    fn a_project_row_reports_failed_work() {
        let failed = muxy_protocol::TerminalProgress {
            state: muxy_protocol::ProgressState::Error,
            percent: None,
        };
        assert_eq!(
            project_description(false, None, tab_activity::Status::Progress(failed), None),
            Some("Work reported an error.".into()),
        );
    }
}
