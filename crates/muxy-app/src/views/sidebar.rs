use muxy_ui::{
    Align, ClickInfo, Cursor, Direction, Identified, Justify, Length, Paint, PressInfo, Radius,
    Sides, Space, Spacer, Stack, TextStyle,
};
mod background;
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
    settings::{HostFilter, ProjectOrder, SidebarCollapsedStyle},
};
use muxy_ui::runtime::{
    self, AccessibleAction, AnyElement, Bounds, Color, Context, DragMoveEvent, FluentBuilder,
    FontWeight, IntoElement, Pixels, Point, Role, SharedString, Window, px,
};

use super::{
    menu::{Command, Item},
    overlays::Overlay,
    tab_activity,
};
use crate::l10n::{tr, translate};
use muxy_core::capability::Feature;
use muxy_desktop_core::picker::path_service::natural_compare;
use muxy_ui::color::{Rgb, contrasting_foreground};
use muxy_ui::components::{IconGlyph, SymbolGlyph};
use muxy_ui::icon::Icon;
use muxy_ui::{CachedRegion, Image, ImageFit, Measure, Scroll};

use crate::model::{AppModel, project_icons};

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
    let has_workspaces = !model.state.workspaces().is_empty();
    let app = model;
    let model = cx.weak_entity();
    let switch_project = Command::list(
        SWITCH_PROJECT_PAGE,
        title(ShortcutId::SwitchProject),
        move |cx| {
            let mut projects = Registry::default();
            let Some(model) = model.upgrade() else {
                return projects;
            };
            let model = model.read(cx);
            for project in model
                .state
                .projects()
                .iter()
                .filter(|project| model.project_shown(project))
            {
                let id = project.id;
                let handler: Handler = Rc::new(move |model, _, cx| model.select_project(id, cx));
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
                    .keywords(project.directory.to_string_lossy())
                    .disabled(project.status() == ProjectStatus::Missing);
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
    let header = header(model, cx);
    let contents = project_list(model, cx);
    Stack::new(&model.style())
        .direction(Direction::Column)
        .test_selector(|| "workspace-sidebar".into())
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
                .child(header)
                .child(contents)
                .children(super::agents_panel::collapsed_button(model, cx)),
        )
        .children(super::agents_panel::docked(model, window, cx))
        .when(model.appearance.sidebar_footer_visible, |sidebar| {
            sidebar.child(footer(model, cx))
        })
        .into_any_element()
}

fn top_inset(model: &AppModel) -> Pixels {
    if model.sidebar_peeking() {
        model.metrics.spacing2()
    } else {
        model.metrics.title_bar_height()
    }
}

fn footer(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    Stack::new(&model.style())
        .fixed()
        .align(Align::Center)
        .padding_on(Sides::BOTTOM, Space::S3)
        .when(model.appearance.sidebar_expanded, |footer| {
            footer
                .gap(Space::S1)
                .padding_on(Sides::HORIZONTAL, Space::S3)
        })
        .when(!model.appearance.sidebar_expanded, |footer| {
            footer.direction(Direction::Column).gap(Space::S3)
        })
        .background(model.sidebar_background())
        .child(host_filter_button(model, cx))
        .when(model.appearance.sidebar_expanded, |footer| {
            footer.child(Spacer::new(&model.style()))
        })
        .child(extensions_button(model, cx))
        .when(model.supports(Feature::SshRemotes), |footer| {
            footer.child(super::remote_servers::section(model, cx))
        })
        .child(settings_button(model, cx))
        .into_any_element()
}

fn host_filter_button(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    const ID: &str = "sidebar-host-filter";
    let theme = &model.theme;
    let label = tr!(
        "Workspace: %@, Servers: %@",
        model.sidebar_filter_label().as_ref(),
        model.host_filter_label().as_ref()
    );
    let anchor = model.host_filter_anchor.clone();
    let open = model.menu_rises_from(&anchor);
    let tooltip = muxy_ui::components::tooltip(label.clone(), theme);
    footer_control(ID, &label, model)
        .when(!open, |button| button.tooltip_view(tooltip))
        .expanded(open)
        .when(open, |button| button.background(Paint::Hover))
        .on_activate(cx.listener(|model, _, window, cx| {
            model.open_host_filter(window, cx);
        }))
        .child(
            Measure::new(&model.style(), move |bounds| anchor.set(Some(bounds)))
                .into_element()
                .inset(Sides::BOTTOM | Sides::RIGHT, Length::auto())
                .fill(),
        )
        .child(footer_icon(
            ID,
            Icon::ListFilter,
            theme.fg_muted,
            None,
            model,
        ))
        .into_any_element()
}

pub(super) fn footer_button_size(model: &AppModel) -> Pixels {
    if model.appearance.sidebar_expanded {
        model.metrics.control_large()
    } else {
        collapsed_item_size(model)
    }
}

pub(super) fn collapsed_item_size(model: &AppModel) -> Pixels {
    model.metrics.scaled(34.0)
}

pub(super) fn footer_button(
    id: &'static str,
    label: impl Into<SharedString>,
    model: &AppModel,
) -> Stack<Identified> {
    let label = label.into();
    let tooltip = muxy_ui::components::tooltip(label.to_string(), &model.theme);
    footer_control(id, &label, model).tooltip_view(tooltip)
}

fn footer_control(id: &'static str, label: &SharedString, model: &AppModel) -> Stack<Identified> {
    Stack::new(&model.style())
        .align(Align::Center)
        .id(id)
        .role(Role::Button)
        .accessibility_id(id)
        .label(label.clone())
        .test_selector(move || id.into())
        .group(id)
        .relative()
        .fixed()
        .justify(Justify::Center)
        .size(footer_button_size(model))
        .radius(Radius::MD)
        .cursor(Cursor::PointingHand)
        .hover(|style| style.background(Paint::Hover))
        .focused(|style| style.background(Paint::Hover))
}

pub(super) fn footer_icon(
    group: &'static str,
    icon: Icon,
    color: Color,
    dot: Option<(&'static str, Color)>,
    model: &AppModel,
) -> Stack {
    let m = model.metrics;
    Stack::block(&model.style())
        .relative()
        .fixed()
        .child(IconGlyph::new(icon, m.icon_md(), color).hover_in_group(group, model.theme.fg))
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
    let open = model.menu_rises_from(&anchor);
    let tooltip = muxy_ui::components::tooltip(label.clone(), theme);
    footer_control(ID, &label.into(), model)
        .when(!open, |button| button.tooltip_view(tooltip))
        .expanded(open)
        .when(open, |button| button.background(Paint::Hover))
        .on_activate(cx.listener(|model, _, window, cx| {
            model.open_extensions_menu(window, cx);
        }))
        .child(
            Measure::new(&model.style(), move |bounds| anchor.set(Some(bounds)))
                .into_element()
                .inset(Sides::BOTTOM | Sides::RIGHT, Length::auto())
                .fill(),
        )
        .child(footer_icon(ID, Icon::Puzzle, theme.fg_muted, dot, model))
        .into_any_element()
}

fn settings_button(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    const ID: &str = "settings-button";
    footer_button(ID, super::tab_strip::settings_tooltip(model), model)
        .label(tr!("Settings"))
        .on_activate(cx.listener(|model, _, window, cx| model.open_settings(window, cx)))
        .child(footer_icon(
            ID,
            Icon::Settings,
            model.theme.fg_muted,
            None,
            model,
        ))
        .into_any_element()
}

fn add_project_row(server: ServerId, model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let wide = model.appearance.sidebar_expanded;
    let id = add_project_id(server);
    Stack::new(&model.style())
        .align(Align::Center)
        .id(id.clone())
        .role(Role::Button)
        .accessibility_id(id.clone())
        .label(tr!("Add Project"))
        .test_selector(move || id.to_string())
        .fixed()
        .radius(Radius::MD)
        .cursor(Cursor::PointingHand)
        .hover(|style| style.background(Paint::Hover))
        .focused(|style| style.background(Paint::Hover))
        .when(wide, |row| {
            row.padding(Space::S2)
                .height(row_height(model))
                .gap(Space::S3)
        })
        .when(!wide, |row| {
            row.justify(Justify::Center)
                .size(collapsed_item_size(model))
                .tooltip(if model.status_server() == server {
                    model.tooltip(
                        tr!("Add Project"),
                        muxy_core::shortcuts::ShortcutId::AddProject,
                    )
                } else {
                    tr!("Add Project")
                })
        })
        .on_activate(cx.listener(move |model, event: &ClickInfo, window, cx| {
            model.choose_project_source(server, event.position, window, cx);
        }))
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .fixed()
                .justify(Justify::Center)
                .size(tile_size(model))
                .radius(Radius::MD)
                .background(Paint::Surface)
                .child(IconGlyph::new(Icon::Plus, m.font_body(), theme.fg_muted)),
        )
        .when(wide, |row| {
            row.child(
                Stack::block(&model.style())
                    .flexible()
                    .min_width(Length::ZERO)
                    .truncate()
                    .text_style(TextStyle::BODY.weight(FontWeight::MEDIUM))
                    .text_paint(Paint::FgMuted)
                    .child(tr!("Add Project")),
            )
        })
        .into_any_element()
}

pub(super) fn row_height(model: &AppModel) -> Pixels {
    model.metrics.control_small() + model.metrics.spacing2() * 2.0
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
        let mut items = vec![Item::heading(tr!("Workspaces"))];
        items.extend(
            workspace_choices(self)
                .into_iter()
                .map(|item| item.checkmark(muxy_ui::menu::Checkmark::Trailing)),
        );
        items.push(Item::heading(tr!("Servers")).separated_if(true));
        if offered {
            items.extend([
                Item::action(tr!("All Servers"), Command::HostFilter(HostFilter::All))
                    .checkmark(muxy_ui::menu::Checkmark::Trailing)
                    .checked_if(filter == HostFilter::All),
                Item::action(
                    tr!("Online Servers"),
                    Command::HostFilter(HostFilter::Online),
                )
                .checkmark(muxy_ui::menu::Checkmark::Trailing)
                .checked_if(filter == HostFilter::Online),
            ]);
        }
        for (index, server) in self.known_servers().into_iter().enumerate() {
            let item = Item::action(self.server_label(server), Command::ToggleHost(server))
                .checkmark(muxy_ui::menu::Checkmark::Checkbox)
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
        if self.appearance.sidebar_expanded {
            f32::from(self.expanded_sidebar_width())
        } else if self.appearance.sidebar_collapsed_style == SidebarCollapsedStyle::Icons {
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
        let width = width.clamp(
            self.metrics.sidebar_expanded_min_width(),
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

fn server_heading(server: ServerId, model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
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
    Stack::new(&model.style())
        .align(Align::Center)
        .id(id.clone())
        .role(Role::Heading)
        .accessibility_id(id)
        .label(name.clone())
        .description(status.clone())
        .test_selector(move || selector.to_string())
        .group(group.clone())
        .fixed()
        .height(m.control_small())
        .padding_on(Sides::LEFT, Space::S2)
        .gap(Space::S2)
        .child(
            IconGlyph::new(Icon::Servers, m.icon_sm(), theme.fg_muted)
                .hover_in_group(group.clone(), theme.fg),
        )
        .on_press(
            runtime::MouseButton::Right,
            cx.listener(move |model, event: &PressInfo, window, cx| {
                cx.stop_propagation();
                model.open_sidebar_server_menu(server, event.position, window, cx);
            }),
        )
        .child(
            Stack::block(&model.style())
                .flexible()
                .min_width(Length::ZERO)
                .truncate()
                .text_style(TextStyle::FOOTNOTE.weight(FontWeight::SEMIBOLD))
                .text_paint(Paint::FgMuted)
                .group_hover(group.clone(), |style| style.text_paint(Paint::Fg))
                .child(name.clone()),
        )
        .child(
            Stack::block(&model.style())
                .fixed()
                .opacity(0.0)
                .group_hover(group, |style| style.opacity(1.0))
                .child(server_menu_button(server, &name, model, cx)),
        )
        .into_any_element()
}

fn server_menu_button(
    server: ServerId,
    name: &SharedString,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let theme = &model.theme;
    let m = model.metrics;
    let id = SharedString::from(format!("sidebar-server-menu-{server}"));
    let group = id.clone();
    let bounds = Rc::new(Cell::new(None::<Bounds<Pixels>>));
    let anchor = bounds.clone();
    Stack::new(&model.style())
        .align(Align::Center)
        .id(id.clone())
        .role(Role::Button)
        .accessibility_id(id.clone())
        .label(tr!("Server Actions for %@", name.as_ref()))
        .test_selector(move || id.to_string())
        .group(group.clone())
        .relative()
        .fixed()
        .justify(Justify::Center)
        .size(m.control_small())
        .radius(Radius::SM)
        .cursor(Cursor::PointingHand)
        .focused(|style| style.background(Paint::Hover))
        .tooltip(tr!("Server Actions"))
        .on_press(runtime::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_activate_at(
            cx.listener(move |model, position: &Option<Point<Pixels>>, window, cx| {
                cx.stop_propagation();
                let position = position
                    .is_none()
                    .then(|| anchor.get().map(|b| b.bottom_left()))
                    .flatten()
                    .unwrap_or_else(|| window.mouse_position());
                model.open_sidebar_server_menu(server, position, window, cx);
            }),
        )
        .child(
            Measure::new(&model.style(), move |b| bounds.set(Some(b)))
                .into_element()
                .inset(Sides::ALL, Length::auto())
                .fill(),
        )
        .child(
            IconGlyph::new(Icon::More, m.icon_xs(), theme.fg_dim).hover_in_group(group, theme.fg),
        )
        .into_any_element()
}

fn server_status_label(server: ServerId, model: &AppModel) -> SharedString {
    if let Some(remote) = model
        .remote_servers()
        .into_iter()
        .find(|remote| remote.entry.id == server)
    {
        return super::remote_servers::status_label(&remote);
    }
    translate(model.status_of(server).label())
}

fn server_note(server: ServerId, model: &AppModel) -> Option<AnyElement> {
    if server.is_local()
        || !model.appearance.sidebar_expanded
        || model.state.server_identity(server).is_some()
    {
        return None;
    }

    let status = server_status_label(server, model);
    let id = format!("sidebar-server-note-{server}");
    Some(
        Stack::block(&model.style())
            .test_selector(move || id.clone())
            .padding_on(Sides::HORIZONTAL, Space::S2)
            .text_style(TextStyle::FOOTNOTE)
            .text_paint(Paint::FgDim)
            .truncate()
            .child(status)
            .into_any_element(),
    )
}

fn header(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    if !model.appearance.sidebar_expanded || !model.appearance.sidebar_header_visible {
        return muxy_ui::empty();
    }
    let m = model.metrics;
    let theme = &model.theme;
    Stack::new(&model.style())
        .align(Align::Center)
        .gap(Space::S2)
        .padding_on(Sides::HORIZONTAL, Space::S3)
        .padding_on(Sides::TOP, Space::S2)
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .id("sidebar-project-filter")
                .role(Role::Button)
                .accessibility_id("sidebar-project-filter")
                .label(tr!(
                    "Workspace Filter: %@",
                    model.sidebar_filter_label().as_ref()
                ))
                .test_selector(|| "sidebar-project-filter".into())
                .flexible()
                .min_width(Length::ZERO)
                .justify(Justify::SpaceBetween)
                .padding_on(Sides::HORIZONTAL, Space::S4)
                .height(m.control_medium())
                .radius(Radius::MD)
                .background(Paint::Surface)
                .cursor(Cursor::PointingHand)
                .hover(|style| style.background(Paint::Hover))
                .text_style(TextStyle::CAPTION.weight(FontWeight::SEMIBOLD))
                .text_paint(Paint::FgMuted)
                .on_click(cx.listener(|model, event: &ClickInfo, window, cx| {
                    model.open_menu(filter_items(model), event.position, window, cx);
                }))
                .child(
                    Stack::block(&model.style())
                        .flexible()
                        .min_width(Length::ZERO)
                        .truncate()
                        .child(model.sidebar_filter_label()),
                )
                .child(IconGlyph::new(
                    Icon::ChevronDown,
                    m.font_caption(),
                    theme.fg_muted,
                )),
        )
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .id("sidebar-project-sort")
                .role(Role::Button)
                .accessibility_id("sidebar-project-sort")
                .label(tr!("Sort Projects"))
                .test_selector(|| "sidebar-project-sort".into())
                .justify(Justify::Center)
                .size(m.control_medium())
                .radius(Radius::MD)
                .background(Paint::Surface)
                .cursor(Cursor::PointingHand)
                .hover(|style| style.background(Paint::Hover))
                .on_click(cx.listener(|model, event: &ClickInfo, window, cx| {
                    model.open_menu(
                        [
                            (tr!("Manual Order"), ProjectOrder::Manual),
                            (tr!("Name (A–Z)"), ProjectOrder::Name),
                            (tr!("Name (Z–A)"), ProjectOrder::NameDescending),
                            (tr!("Recently Active"), ProjectOrder::RecentlyActive),
                            (tr!("Date Added"), ProjectOrder::DateAdded),
                        ]
                        .into_iter()
                        .map(|(title, order)| {
                            Item::action(title, Command::SortProjects(order))
                                .checked_if(model.appearance.sidebar_project_order == order)
                        })
                        .collect(),
                        event.position,
                        window,
                        cx,
                    );
                }))
                .child(IconGlyph::new(
                    Icon::ArrowUpDown,
                    m.font_body(),
                    theme.fg_muted,
                )),
        )
        .child(agents_panel_toggle(model, cx))
        .into_any_element()
}

fn current_parent(model: &AppModel) -> Option<ProjectId> {
    let project = model.state.current_project()?;
    Some(project.root_id())
}

fn workspace_choices(model: &AppModel) -> Vec<Item> {
    let focused = model.appearance.sidebar_focus;
    let active = model.state.active_workspace().map(|workspace| workspace.id);
    let mut items = vec![
        Item::action(tr!("All Projects"), Command::SelectWorkspace(None))
            .checked_if(!focused && active.is_none()),
    ];
    items.extend(model.state.workspaces().iter().map(|workspace| {
        Item::action(
            workspace.name.clone(),
            Command::SelectWorkspace(Some(workspace.id)),
        )
        .checked_if(!focused && active == Some(workspace.id))
    }));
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
    items
}

fn filter_items(model: &AppModel) -> Vec<Item> {
    let focused = model.appearance.sidebar_focus;
    let active = model.state.active_workspace().map(|workspace| workspace.id);
    let mut items = workspace_choices(model);
    if focused {
        let server = model.status_server();
        items.push(
            Item::submenu(tr!("Add Project"), model.project_source_items(server))
                .separated_if(true),
        );
    }
    items.push(Item::action(tr!("New Workspace…"), Command::NewWorkspace(None)).separated_if(true));
    if let Some(id) = active {
        items.push(Item::action(
            tr!("Rename Workspace…"),
            Command::RenameWorkspace(id),
        ));
        items.push(Item::action(
            tr!("Delete Workspace…"),
            Command::DeleteWorkspace(id),
        ));
    }
    items
}

fn agents_panel_toggle(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let visible = model.appearance.agents_panel_visible;
    Stack::new(&model.style())
        .align(Align::Center)
        .id("agents-panel-toggle")
        .role(Role::Button)
        .accessibility_id("agents-panel-toggle")
        .label(if visible {
            tr!("Hide agents panel")
        } else {
            tr!("Show agents panel")
        })
        .test_selector(|| "agents-panel-toggle".into())
        .group("agents-panel-toggle")
        .fixed()
        .justify(Justify::Center)
        .size(m.control_medium())
        .radius(Radius::MD)
        .background(Paint::Surface)
        .hover(|style| style.background(Paint::Hover))
        .cursor(Cursor::PointingHand)
        .on_press(runtime::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_activate(cx.listener(|model, _, window, cx| {
            cx.stop_propagation();
            if model.appearance.agents_panel_visible {
                model.hide_agents_panel(window, cx);
            } else {
                model.toggle_agents_panel(window, cx);
            }
        }))
        .child(
            IconGlyph::new(Icon::Grid, m.font_body(), theme.fg_muted)
                .hover_in_group("agents-panel-toggle", theme.fg),
        )
        .into_any_element()
}

struct DraggedProject {
    id: ProjectId,
    last_target: Cell<Option<ProjectId>>,
}

impl DraggedProject {
    fn move_to(&self, target: Option<ProjectId>, model: &mut AppModel, cx: &mut Context<AppModel>) {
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

fn project_list(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    let wide = model.appearance.sidebar_expanded;
    let targets = Rc::new(RefCell::new(ProjectRows::default()));
    let measured = targets.clone();
    let moving = targets.clone();
    let (rows, ids) = grouped_rows(model, cx);
    Scroll::new(&model.style(), "projects-scroll")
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
                .padding_on(
                    Sides::TOP,
                    if wide && model.appearance.sidebar_header_visible {
                        Space::S5
                    } else {
                        Space::S2
                    },
                )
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
    cx: &mut Context<AppModel>,
) -> (Vec<AnyElement>, Vec<Option<ProjectId>>) {
    let wide = model.appearance.sidebar_expanded;
    let shortcuts = model.navigation_projects();
    let mut rows = Vec::new();
    let mut ids = Vec::new();
    let mut index = 0;
    for (position, group) in model.sidebar_groups().into_iter().enumerate() {
        if group.heading && wide {
            rows.push(
                Stack::block(&model.style())
                    .when(position > 0, |heading| {
                        heading.padding_on(Sides::TOP, Space::S3)
                    })
                    .child(server_heading(group.server, model, cx))
                    .into_any_element(),
            );
            ids.push(None);
        }
        for project in group.projects {
            let shortcut = shortcuts.iter().take(9).position(|id| *id == project.id);
            rows.push(worktrees::group(project, index, shortcut, model, cx));
            ids.push(
                (project.parent_id.is_none() && project.status() == ProjectStatus::Available)
                    .then_some(project.id),
            );
            index += 1;
        }
        if group.heading
            && let Some(note) = server_note(group.server, model)
        {
            rows.push(note);
            ids.push(None);
        }
        if !model.appearance.sidebar_focus || !wide {
            rows.push(add_project_row(group.server, model, cx));
            ids.push(None);
        }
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
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let wide = model.appearance.sidebar_expanded;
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
        || project_tile(project, model, tile_size(model), Some(group.clone())),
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
    let description = project_description(missing, remote_description(project, model), activity);
    let expanded = has_worktrees.then(|| wide && model.expanded_worktrees.contains(&id));
    let drag = DraggedProject {
        id,
        last_target: Cell::new(None),
    };
    Stack::new(&model.style())
        .align(Align::Center)
        .id(group.clone())
        .role(Role::TreeItem)
        .accessibility_id(format!("project-row-{}", project.name))
        .label(name.clone())
        .selected(active)
        .level(project_level(project))
        .disabled(missing)
        .when_some(expanded, Stack::expanded)
        .when_some(description, Stack::description)
        .test_selector(|| format!("project-row-{index}"))
        .group(group)
        .relative()
        .when(!missing, |row| {
            row.child(super::move_drag::zone(
                &model.style(),
                &model.move_drag.zones,
                super::move_drag::Owner::Sidebar,
                super::move_drag::ZoneKind::Project(id),
            ))
        })
        .fixed()
        .when(wide && project.parent_id.is_some(), |row| {
            row.margin(Sides::LEFT, Space::S5)
        })
        .when(wide, |row| {
            row.padding(Space::S2)
                .height(row_height(model))
                .gap(Space::S3)
                .radius(Radius::MD)
                .when(active, |row| row.background(Paint::Surface))
                .hover(|style| style.background(if active { theme.surface } else { theme.hover }))
        })
        .when(!wide, |row| {
            row.justify(Justify::Center)
                .size(collapsed_item_size(model))
                .tooltip(name.clone())
        })
        .when(missing, |row| row.opacity(0.5))
        .when(!missing, |row| {
            let opens_worktrees = active && has_worktrees;
            row.cursor(Cursor::PointingHand)
                .on_click(cx.listener(move |model, _, window, cx| {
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
                    model.open_menu(model.project_menu(project), event.position, window, cx);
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
        .child(tile)
        .when(wide, |row| {
            row.child(
                Stack::block(&model.style())
                    .flexible()
                    .min_width(Length::ZERO)
                    .truncate()
                    .text_style(TextStyle::BODY.weight(FontWeight::MEDIUM))
                    .text_paint(Paint::Fg)
                    .child(name),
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
                        Stack::new(&model.style())
                            .align(Align::Center)
                            .justify(Justify::Center)
                            .size(tile_size(model))
                            .radius(Radius::MD)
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
        .when(!wide && active, |row| {
            row.child(
                Stack::block(&model.style())
                    .absolute()
                    .inset(Sides::ALL, Length::ZERO)
                    .radius(Radius::scaled(9.0))
                    .border_width(Sides::ALL, muxy_ui::BorderWidth::Thin)
                    .border_paint(Paint::Accent),
            )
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
                let surface = if model.sidebar_peeking() {
                    Paint::Raised
                } else {
                    Paint::Bg
                };
                muxy_ui::activity::corner_badge(&model.style(), inset, m.icon_sm(), surface)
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
        .when(missing, |row| {
            row.child(
                Stack::block(&model.style())
                    .absolute()
                    .top(Length::ZERO)
                    .right(Length::ZERO)
                    .child(IconGlyph::new(Icon::Alert, m.font_caption(), theme.warning)),
            )
        })
        .into_any_element()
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
        model.select_project(model.preferred_worktree(id), cx);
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
    muxy_ui::accessibility::action(
        &model.style(),
        SharedString::from(format!("project-actions-{}", project.name)),
        tr!("Actions for %@", title),
        cx.listener(move |model, position, window, cx| {
            if let Some(project) = model.state.project(id) {
                model.open_menu(model.project_menu(project), *position, window, cx);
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
) -> Option<SharedString> {
    describe([
        missing.then(|| tr!("Project folder is missing")),
        remote,
        tab_activity::activity_description(activity),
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
    if model.appearance.sidebar_expanded {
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

pub(crate) fn project_tile(
    project: &Project,
    model: &AppModel,
    size: Pixels,
    group: Option<SharedString>,
) -> AnyElement {
    let m = model.metrics;
    let id = project.id;
    let scale = f32::from(size) / f32::from(m.icon_xxl());
    let (background, foreground) = tile_colors(project_color(project), &model.theme);
    let glyph = if let Some((_, logo)) = model.project_logos.get(&project.id) {
        Image::encoded(&model.style(), logo.clone())
            .size(size)
            .radius(Radius::px(f32::from(m.radius_md() * scale)))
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
            .radius(Radius::px(f32::from(m.radius_md() * scale)))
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
    Stack::new(&model.style())
        .align(Align::Center)
        .test_selector(move || format!("project-tile-{id}"))
        .fixed()
        .justify(Justify::Center)
        .size(size)
        .radius(Radius::px(f32::from(m.radius_md() * scale)))
        .when(!model.project_logos.contains_key(&project.id), |tile| {
            tile.background(background)
        })
        .clip(true)
        .when_some(group, |tile, group| {
            tile.group_hover(group, |style| style.opacity(0.85))
        })
        .child(glyph)
        .into_any_element()
}

fn tile_colors(color: Rgb, theme: &muxy_ui::theme::Theme) -> (Color, Color) {
    const TINT: f32 = 0.2;
    const MARK_LIGHTNESS: f32 = 0.75;
    if theme.bg.l >= 0.5 {
        return (color.into(), contrasting_foreground(color).into());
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
        assert_eq!(mark, Color::from(contrasting_foreground(red)));
    }

    #[test]
    fn a_project_row_names_a_missing_folder_and_a_remote_computer() {
        assert_eq!(
            project_description(false, None, tab_activity::Status::None),
            None,
        );
        assert_eq!(
            project_description(
                true,
                Some("Remote project on nas".into()),
                tab_activity::Status::Blocked,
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
            project_description(false, None, tab_activity::Status::Progress(failed)),
            Some("Work reported an error.".into()),
        );
    }
}
