use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use muxy_app_core::ServerId;
use muxy_core::capability::Feature;
use muxy_ui::activity::{LampSize, lamp};
use muxy_ui::command_palette::{Command, Registry};
use muxy_ui::components::IconGlyph;
use muxy_ui::form::Form;
use muxy_ui::icon::Icon;
use muxy_ui::menu::{
    ConfirmHighlighted, HighlightFirst, HighlightLast, HighlightNext, HighlightPrevious, TypeAhead,
    Typed, find_typed, is_menu_key,
};
use muxy_ui::navigation::State;
use muxy_ui::popover::Popover;
use muxy_ui::runtime::{
    self, AnyElement, Bounds, Color, Context, Entity, FluentBuilder, Focusable, IntoElement,
    KeyDownEvent, Keystroke, Pixels, Role, SharedString, Subscription, Window, px,
};
use muxy_ui::task::then;
use muxy_ui::text_input::TextInput;
use muxy_ui::theme::Theme;
use muxy_ui::{
    Align, Direction, Identified, Justify, Length, LiveRegion, Measure, Paint, PressInfo, Radius,
    ScrollState, Sides, Space, Spacer, Stack, TextStyle, accessibility, controls,
};

use super::command_palette::Handler;
use super::form;
use super::overlays::{Dismissal, Mark, Overlay, OverlayView, Placement};
use super::server_menu::{Servers, server_actions};

use crate::l10n::{tr, tr_key, translate};
use crate::model::{
    AppModel, ConnectionTest, FormError, RemoteServer, ServerField, ServerFields, ServerStatus,
};

pub(crate) struct ServerForm {
    server: Option<ServerId>,
    name: Entity<TextInput>,
    group: Entity<TextInput>,
    host: Entity<TextInput>,
    command: Entity<TextInput>,
    custom_command: bool,
    user: Entity<TextInput>,
    port: Entity<TextInput>,
    identity: Entity<TextInput>,
    automatic_identity: bool,
    identity_task: Option<runtime::Task<()>>,
    password: Entity<TextInput>,
    password_login: bool,
    error: Option<FormError<ServerField>>,
    _subscriptions: Vec<Subscription>,
}

impl ServerForm {
    fn input(&self, field: ServerField) -> &Entity<TextInput> {
        match field {
            ServerField::Name => &self.name,
            ServerField::Group => &self.group,
            ServerField::Host => &self.host,
            ServerField::Command => &self.command,
            ServerField::User => &self.user,
            ServerField::Port => &self.port,
            ServerField::Identity => &self.identity,
            ServerField::Password => &self.password,
        }
    }

    fn text_field(&self, style: &muxy_ui::Style, field: ServerField, id: &str) -> AnyElement {
        controls::TextField::new(style, id, self.input(field))
            .invalid(self.field_error(field).is_some())
            .into_any_element()
    }

    fn field_error(&self, field: ServerField) -> Option<&str> {
        self.error
            .as_ref()
            .filter(|error| error.field == Some(field))
            .map(|error| error.message.as_str())
    }

    fn error_message(&self, model: &AppModel, field: ServerField) -> Option<Stack<Identified>> {
        self.field_error(field)
            .map(|error| form_error(model, error))
    }

    fn labeled(
        &self,
        model: &AppModel,
        field: ServerField,
        label: &str,
        control: AnyElement,
    ) -> Stack {
        Form::new(&model.style())
            .labeled(label, control)
            .children(self.error_message(model, field))
    }

    fn submitted(&self, cx: &runtime::App) -> ServerFields {
        let text = |input: &Entity<TextInput>| input.read(cx).text().to_owned();
        ServerFields {
            name: text(&self.name),
            host: text(&self.host),
            ssh_command: self.custom_command.then(|| text(&self.command)),
            user: text(&self.user),
            port: text(&self.port),
            identity_file: if self.automatic_identity {
                String::new()
            } else {
                text(&self.identity)
            },
            password_login: self.password_login,
            password: text(&self.password),
            group: text(&self.group),
        }
    }
}

pub(crate) struct PasswordPrompt {
    server: ServerId,
    input: Entity<TextInput>,
    _subscription: Subscription,
}

pub(crate) fn status_color(server: &RemoteServer, model: &AppModel) -> Color {
    status_tone(server.status, server.error.is_some(), &model.theme)
}

pub(crate) fn status_tone(status: ServerStatus, failed: bool, theme: &Theme) -> Color {
    match status {
        ServerStatus::Connected => theme.accent,
        ServerStatus::Connecting | ServerStatus::Restarting | ServerStatus::Stopping => {
            theme.warning
        }
        ServerStatus::Disconnected if failed => theme.danger,
        ServerStatus::Disconnected => theme.fg,
    }
}

pub(crate) fn status_label(server: &RemoteServer) -> SharedString {
    if server.needs_password && server.status == ServerStatus::Disconnected {
        tr!("Password needed")
    } else if matches!(server.install, Some(crate::model::Install::Running(_))) {
        tr!("Installing…")
    } else if server.install == Some(crate::model::Install::Updating) {
        tr!("Updating…")
    } else {
        translate(server.status.label())
    }
}

pub(crate) fn install_error(server: &RemoteServer) -> Option<String> {
    match &server.install {
        Some(crate::model::Install::Failed(error)) => {
            Some(tr!("Install failed: %@", error).to_string())
        }
        Some(crate::model::Install::UpdateFailed(error)) => {
            Some(tr!("Update failed: %@", error).to_string())
        }
        _ => server.error.clone(),
    }
}

pub(crate) fn install_note(server: &RemoteServer) -> Option<(SharedString, Paint)> {
    if server.missing && crate::model::released_version().is_none() {
        return Some((
            tr!("Install a Linux build there by hand, from scripts/build-linux-dev.sh."),
            Paint::FgMuted,
        ));
    }
    let outdated = server.outdated.as_ref()?;
    let running = outdated.running.as_str();
    let note = if server.entry.paired.is_some() {
        tr!(
            "Muxy %@ there is older than this app. Update Muxy on that computer.",
            running
        )
    } else if let Some(installed) = outdated.waiting() {
        tr!(
            "Muxy %@ is installed there. Its server switches to it once no terminals are running there.",
            installed
        )
    } else if let Some(installed) = &outdated.installed
        && !installed.managed
    {
        tr!(
            "Muxy %@ there is older than this app. Update %@ with the tool that installed it.",
            running,
            installed.path.as_str()
        )
    } else {
        tr!("Muxy %@ there is older than this app.", running)
    };
    Some((note, Paint::Warning))
}

pub(crate) fn can_update(server: &RemoteServer) -> bool {
    server.entry.paired.is_none()
        && server
            .outdated
            .as_ref()
            .is_some_and(crate::model::Outdated::updatable)
        && !server
            .install
            .as_ref()
            .is_some_and(crate::model::Install::active)
}

pub(crate) fn dot(color: Color, model: &AppModel) -> Stack {
    lamp(&model.style(), LampSize::ExtraSmall, color)
}

fn attention(server: &RemoteServer) -> usize {
    match server.status {
        ServerStatus::Connected => 0,
        ServerStatus::Disconnected if server.error.is_none() => 0,
        ServerStatus::Connecting | ServerStatus::Restarting | ServerStatus::Stopping => 1,
        ServerStatus::Disconnected => 2,
    }
}

fn section_label(servers: &[RemoteServer]) -> String {
    let offline = servers
        .iter()
        .filter(|server| server.status == ServerStatus::Disconnected)
        .count();
    let connecting = servers
        .iter()
        .filter(|server| {
            matches!(
                server.status,
                ServerStatus::Connecting | ServerStatus::Restarting
            )
        })
        .count();
    let mut label = tr!("Servers").to_string();
    if offline > 0 {
        label = format!("{label} · {}", tr!("%lld offline", offline));
    }
    if connecting > 0 {
        label = format!("{label} · {}", tr!("%lld connecting", connecting));
    }
    label
}

pub(crate) fn section(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    const ID: &str = "remote-servers-section";
    let anchor = model.remote_anchor.clone();
    let state = State::open(matches!(model.overlay, Some(Overlay::RemoteServers)));
    let servers = model.remote_servers();
    let dot = servers
        .iter()
        .filter(|server| attention(server) > 0)
        .max_by_key(|server| attention(server))
        .map(|server| ("remote-servers-dot", status_color(server, model)));
    super::sidebar::footer_control(ID, section_label(&servers), state, model)
        .expanded(state.open)
        .on_activate(cx.listener(|model, _, window, cx| {
            model.toggle_remote_popover(window, cx);
        }))
        .child(Measure::new(&model.style(), move |bounds| {
            anchor.set(Some(bounds));
        }))
        .child(super::sidebar::footer_icon(
            ID,
            Icon::Servers,
            state,
            dot,
            model,
        ))
        .into_any_element()
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) enum PopoverRow {
    Group(Option<String>),
    Server(ServerId),
    Action(PopoverAction),
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum PopoverAction {
    Add,
    Pair,
    CopyLink,
    Manage,
}

impl PopoverAction {
    const ALL: [Self; 4] = [Self::Add, Self::Pair, Self::CopyLink, Self::Manage];

    fn id(self) -> &'static str {
        match self {
            Self::Add => "remote-add-server",
            Self::Pair => "remote-pair-server",
            Self::CopyLink => "remote-copy-pair-link",
            Self::Manage => "remote-manage-servers",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Add => Icon::Plus,
            Self::Pair => Icon::Network,
            Self::CopyLink => Icon::Copy,
            Self::Manage => Icon::Settings,
        }
    }

    fn label(self) -> SharedString {
        match self {
            Self::Add => tr!("Add Server…"),
            Self::Pair => tr!("Pair with Link…"),
            Self::CopyLink => tr!("Copy My Pair Link"),
            Self::Manage => tr!("Manage Servers…"),
        }
    }
}

#[derive(Default)]
pub(crate) struct PopoverKeys {
    highlighted: Option<PopoverRow>,
    pointed: bool,
    typing: TypeAhead,
    scroll: ScrollState,
    bounds: Rc<RefCell<HashMap<PopoverRow, Bounds<Pixels>>>>,
}

enum Listed<'a> {
    Group(Option<&'a str>),
    Server(&'a RemoteServer),
}

impl Listed<'_> {
    fn row(&self) -> PopoverRow {
        match self {
            Self::Group(group) => PopoverRow::Group(group.map(str::to_owned)),
            Self::Server(server) => PopoverRow::Server(server.entry.id),
        }
    }

    fn name(&self) -> SharedString {
        match self {
            Self::Group(group) => group_title(*group),
            Self::Server(server) => server.entry.name.clone().into(),
        }
    }
}

fn listed(servers: &[RemoteServer]) -> Vec<Listed<'_>> {
    let groups = crate::model::by_group(servers, |server| &server.entry);
    let headed = groups.iter().any(|(group, _)| group.is_some());
    groups
        .into_iter()
        .flat_map(|(group, members)| {
            headed
                .then_some(Listed::Group(group))
                .into_iter()
                .chain(members.into_iter().map(Listed::Server))
        })
        .collect()
}

fn group_title(group: Option<&str>) -> SharedString {
    group.map_or_else(|| tr!("Ungrouped"), |group| group.to_owned().into())
}

fn keyed_row(row: Stack<Identified>, key: PopoverRow, model: &AppModel) -> Stack<Identified> {
    let bounds = model.remote_popover.bounds.clone();
    row.relative()
        .selected(model.remote_popover.highlighted.as_ref() == Some(&key))
        .child(
            Measure::new(&model.style(), move |row| {
                bounds.borrow_mut().insert(key.clone(), row);
            })
            .into_element()
            .inset(Sides::ALL, Length::ZERO),
        )
}

fn pointed_row(
    row: Stack<Identified>,
    key: PopoverRow,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> Stack<Identified> {
    let left = key.clone();
    let pointed = key.clone();
    keyed_row(row, key, model)
        .on_pointer_move(cx.listener(move |model, _, _, cx| {
            model.point_popover_row(pointed.clone(), cx);
        }))
        .on_pointer_leave(cx.listener(move |model, (), _, cx| {
            model.leave_popover_row(&left, cx);
        }))
}

fn row_menu_action(
    id: ServerId,
    name: &str,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> Stack<Identified> {
    accessibility::action(
        &model.style(),
        format!("remote-server-actions-{id}"),
        tr!("Actions for %@", name),
        cx.listener(
            move |model, position: &runtime::Point<Pixels>, window, cx| {
                model.open_popover_server_menu(id, *position, window, cx);
            },
        ),
    )
}

fn server_row(server: &RemoteServer, model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let m = model.metrics;
    let id = server.entry.id;
    let group = SharedString::from(format!("remote-server-{id}"));
    let error = install_error(server);
    let hint = install_note(server);
    let name = server.entry.name.clone();
    let open = model.menu_opened_from(&group);
    let key = PopoverRow::Server(id);
    let highlighted = model.remote_popover.highlighted.as_ref() == Some(&key);
    let row = Popover::new(&model.style()).menu_row(group.clone(), true, highlighted);
    Stack::new(&model.style())
        .direction(Direction::Column)
        .child(
            pointed_row(row, key, model, cx)
                .when(open, |row| row.background(Paint::Hover))
                .group(group.clone())
                .role(Role::TreeItem)
                .label(name.clone())
                .description(tr!(
                    "%@. Opens server actions",
                    status_label(server).as_ref()
                ))
                .test_selector(move || format!("remote-server-{id}"))
                .on_click(cx.listener(move |model, _, window, cx| {
                    model.open_remote_servers(id, window, cx);
                }))
                .on_press(
                    runtime::MouseButton::Right,
                    cx.listener(move |model, event: &PressInfo, window, cx| {
                        model.open_popover_server_menu(id, event.position, window, cx);
                        cx.stop_propagation();
                    }),
                )
                .child(dot(status_color(server, model), model))
                .child(
                    Stack::block(&model.style())
                        .flexible()
                        .min_width(Length::ZERO)
                        .truncate()
                        .child(server.entry.name.clone()),
                )
                .child(
                    Stack::new(&model.style())
                        .align(Align::Center)
                        .relative()
                        .fixed()
                        .justify(Justify::End)
                        .min_width(m.control_small())
                        .child(
                            Stack::block(&model.style())
                                .text_style(TextStyle::FOOTNOTE)
                                .text_paint(Paint::FgMuted)
                                .group_hover(group.clone(), |style| style.opacity(0.0))
                                .child(status_label(server)),
                        )
                        .child(edit_button(id, &name, group, model, cx)),
                )
                .child(IconGlyph::new(
                    Icon::ChevronRight,
                    m.icon_sm(),
                    model.theme.fg_muted,
                ))
                .child(row_menu_action(id, &name, model, cx)),
        )
        .children(error.map(|error| {
            Stack::block(&model.style())
                .id(SharedString::from(format!("remote-server-error-{id}")))
                .test_selector(move || format!("remote-server-error-{id}"))
                .padding_on(
                    Sides::HORIZONTAL,
                    Space::px(f32::from(
                        m.scaled(muxy_ui::popover::ROW_PADDING) + m.scaled(12.0),
                    )),
                )
                .padding_on(Sides::BOTTOM, Space::S2)
                .text_style(TextStyle::FOOTNOTE)
                .text_paint(Paint::Danger)
                .label(error.clone())
                .live_region(LiveRegion::Assertive)
                .child(error)
        }))
        .children(hint.map(|(hint, _)| {
            Stack::block(&model.style())
                .test_selector(move || format!("remote-server-hint-{id}"))
                .padding_on(
                    Sides::HORIZONTAL,
                    Space::px(f32::from(
                        m.scaled(muxy_ui::popover::ROW_PADDING) + m.scaled(12.0),
                    )),
                )
                .padding_on(Sides::BOTTOM, Space::S2)
                .text_style(TextStyle::FOOTNOTE)
                .text_paint(Paint::FgMuted)
                .child(accessibility::label(
                    SharedString::from(format!("remote-server-hint-{id}")),
                    hint,
                ))
        }))
}

fn edit_button(
    id: ServerId,
    name: &str,
    group: SharedString,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let theme = &model.theme;
    Stack::new(&model.style())
        .align(Align::Center)
        .test_selector(move || format!("remote-server-edit-{id}"))
        .absolute()
        .top(Length::ZERO)
        .right(Length::ZERO)
        .height(Length::FULL)
        .opacity(0.0)
        .group_hover(group, |style| style.opacity(1.0))
        .on_press(runtime::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            controls::IconButton::compact(
                &model.style(),
                SharedString::from(format!("remote-server-edit-{id}")),
                tr!("Edit…"),
                Icon::Pencil,
                theme.fg_muted,
            )
            .label(tr!("Edit %@", name))
            .on_accessible_click(cx.listener(move |model, _, _, cx| {
                cx.stop_propagation();
                model.open_server_form(Some(id), cx);
            })),
        )
        .into_any_element()
}

fn group_heading(group: Option<&str>, model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    let name = group.map(str::to_owned);
    let hidden_name = name.clone();
    let key = group.unwrap_or_default();
    let selector = format!("remote-group-{key}");
    let title = group_title(group);
    let row = PopoverRow::Group(name.clone());
    let highlighted = model.remote_popover.highlighted.as_ref() == Some(&row);
    let header = Popover::new(&model.style())
        .header()
        .id(SharedString::from(selector.clone()));
    keyed_row(header, row, model)
        .test_selector(move || selector.clone())
        .padding_on(Sides::VERTICAL, Space::scaled(5.0))
        .when(highlighted, |header| {
            header.background(Paint::Hover).radius(Radius::SM)
        })
        .on_press(
            runtime::MouseButton::Right,
            cx.listener(move |model, event: &PressInfo, window, cx| {
                model.remote_popover.highlighted = None;
                model.open_group_menu(name.as_deref(), event.position, window, cx);
                cx.stop_propagation();
            }),
        )
        .child(accessibility::label(
            SharedString::from(format!("remote-group-title-{key}")),
            title.clone(),
        ))
        .child(accessibility::action(
            &model.style(),
            format!("remote-group-actions-{key}"),
            tr!("Actions for %@", &title),
            cx.listener(
                move |model, position: &runtime::Point<Pixels>, window, cx| {
                    model.open_group_menu(hidden_name.as_deref(), *position, window, cx);
                },
            ),
        ))
        .into_any_element()
}

pub(crate) struct RemotePopover;

impl OverlayView for RemotePopover {
    fn render(
        &self,
        _: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        popover(model, window, cx)
    }

    fn placement(&self, model: &AppModel) -> Placement {
        Placement::Above(model.remote_anchor.clone())
    }

    fn marks_bounds(&self, _: &AppModel) -> bool {
        true
    }
}

fn popover(model: &AppModel, window: &Window, cx: &mut Context<AppModel>) -> AnyElement {
    list(model, window, cx)
        .key_context(muxy_ui::menu::KEY_CONTEXT)
        .contain_focus(&model.overlay_focus)
        .on_action(cx.listener(|model, _: &super::menu::DismissMenu, _, cx| {
            model.dismiss_overlay(cx);
        }))
        .on_action(cx.listener(|model, _: &HighlightNext, _, cx| {
            model.move_popover_highlight(true, cx);
        }))
        .on_action(cx.listener(|model, _: &HighlightPrevious, _, cx| {
            model.move_popover_highlight(false, cx);
        }))
        .on_action(cx.listener(|model, _: &HighlightFirst, _, cx| {
            model.highlight_popover_end(false, cx);
        }))
        .on_action(cx.listener(|model, _: &HighlightLast, _, cx| {
            model.highlight_popover_end(true, cx);
        }))
        .on_action(cx.listener(|model, _: &ConfirmHighlighted, window, cx| {
            model.press_popover_highlight(window, cx);
        }))
        .on_key_down(cx.listener(|model, event: &KeyDownEvent, window, cx| {
            if model.press_popover_key(&event.keystroke, window, cx) {
                cx.stop_propagation();
            }
        }))
        .into_any_element()
}

fn list_title(model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let style = &model.style();
    Popover::new(style)
        .title()
        .child(tr!("Servers"))
        .child(super::overlays::close_button(
            style,
            "close-remote-servers",
            cx,
        ))
}

pub(crate) fn list(
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> Stack<Identified> {
    let m = model.metrics;
    let theme = &model.theme;
    let servers = model.remote_servers();
    let width = m
        .scaled(320.0)
        .min((window.viewport_size().width - px(16.0)).max(px(0.0)));
    let rows: Vec<_> = listed(&servers)
        .into_iter()
        .map(|row| match row {
            Listed::Group(group) => group_heading(group, model, cx),
            Listed::Server(server) => server_row(server, model, cx).into_any_element(),
        })
        .collect();
    let actions: Vec<_> = PopoverAction::ALL
        .into_iter()
        .map(|action| {
            let id = action.id();
            let label = action.label();
            let key = PopoverRow::Action(action);
            let highlighted = model.remote_popover.highlighted.as_ref() == Some(&key);
            let row = Popover::new(&model.style()).menu_row(id, true, highlighted);
            pointed_row(row, key, model, cx)
                .role(Role::Button)
                .accessibility_id(id)
                .label(label.clone())
                .test_selector(move || id.into())
                .child(IconGlyph::new(action.icon(), m.icon_sm(), theme.fg_muted))
                .child(label)
                .on_click(cx.listener(move |model, _, window, cx| {
                    model.run_popover_action(action, window, cx);
                }))
        })
        .collect();
    Popover::new(&model.style())
        .scroll_state(&model.remote_popover.scroll)
        .scroll("remote-servers-popover")
        .role(Role::Group)
        .accessibility_id("remote-servers-popover")
        .label(tr!("Servers"))
        .test_selector(|| "remote-servers-popover".into())
        .on_press(runtime::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .width(width)
        .max_height((window.viewport_size().height - m.status_bar_height() - px(16.0)).max(px(0.0)))
        .into_element()
        .child(list_title(model, cx))
        .when(servers.is_empty(), |list| {
            list.child(
                Stack::block(&model.style())
                    .padding_on(
                        Sides::HORIZONTAL,
                        Space::scaled(muxy_ui::popover::ROW_PADDING),
                    )
                    .padding_on(Sides::BOTTOM, Space::S2)
                    .text_paint(Paint::FgMuted)
                    .child(accessibility::label(
                        "remote-servers-empty",
                        tr!("No remote servers yet."),
                    )),
            )
        })
        .when(!rows.is_empty(), |list| {
            list.child(
                Stack::new(&model.style())
                    .direction(Direction::Column)
                    .id("remote-servers-rows")
                    .role(Role::Tree)
                    .label(tr!("Servers"))
                    .fixed()
                    .gap(Space::scaled(muxy_ui::popover::ROW_GAP))
                    .children(rows),
            )
        })
        .child(Popover::new(&model.style()).divider())
        .children(actions)
}

pub(crate) fn command(model: &AppModel, cx: &Context<AppModel>) -> Command<Handler> {
    let _ = model;
    let model = cx.weak_entity();
    let title = super::workspace::commands::title(muxy_core::shortcuts::ShortcutId::ShowServers);
    Command::list(super::workspace::commands::SERVERS_PAGE, title, move |cx| {
        let mut servers = Registry::default();
        let add: Handler = Rc::new(|model, _, cx| model.open_server_form(None, cx));
        servers.register(
            Command::new("remote-add-server", tr!("Add Server…"), add).keywords("Add Server"),
        );
        let pair: Handler = Rc::new(|model, _, cx| model.open_pair_form(None, cx));
        servers.register(
            Command::new("remote-pair-server", tr!("Pair with Link…"), pair)
                .keywords("Pair with Link Computer"),
        );
        let copy: Handler = Rc::new(|model, _, cx| model.copy_pairing_link(cx));
        servers.register(
            Command::new("remote-copy-pair-link", tr!("Copy My Pair Link"), copy)
                .keywords("Copy My Pair Link Pairing Code Computer Phone"),
        );
        let manage: Handler = Rc::new(AppModel::show_servers_settings);
        servers.register(
            Command::new("remote-manage-servers", tr!("Manage Servers…"), manage)
                .keywords("Manage Servers Clients Pairing"),
        );
        let Some(model) = model.upgrade() else {
            return servers;
        };
        for server in model.read(cx).remote_servers() {
            servers.register(server_command(&server, model.downgrade()));
        }
        servers
    })
    .keywords(super::workspace::commands::search_words(
        muxy_core::shortcuts::ShortcutId::ShowServers,
    ))
}

pub(crate) fn server_commands(model: &AppModel, server: &RemoteServer) -> Registry<Handler> {
    let servers = Servers::One(server.entry.id);
    let mut commands = Registry::default();
    for (action, label) in server_actions(model, server) {
        let handler: Handler = Rc::new(move |model, window, cx| {
            model.perform_server_menu(servers, action, window.mouse_position(), window, cx);
        });
        let (command, keywords) = action.command();
        commands.register(Command::new(command, label, handler).keywords(keywords));
    }
    commands
}

fn server_command(server: &RemoteServer, model: runtime::WeakEntity<AppModel>) -> Command<Handler> {
    let id = server.entry.id;
    let title = format!("{}  ·  {}", server.entry.name, status_label(server));
    Command::list(format!("remote-{id}"), title, move |cx| {
        let Some(model) = model.upgrade() else {
            return Registry::default();
        };
        let model = model.read(cx);
        model
            .remote_servers()
            .iter()
            .find(|server| server.entry.id == id)
            .map_or_else(Registry::default, |server| server_commands(model, server))
    })
    .keywords(
        [
            server.entry.destination(),
            server.entry.group.as_deref().unwrap_or_default(),
        ]
        .join(" "),
    )
}

fn default_identity(home: &std::path::Path) -> Option<String> {
    [
        "id_ed25519",
        "id_ed25519_sk",
        "id_ecdsa",
        "id_ecdsa_sk",
        "id_rsa",
    ]
    .into_iter()
    .map(|name| home.join(".ssh").join(name))
    .find(|path| path.is_file())
    .map(|path| path.to_string_lossy().into_owned())
}

impl AppModel {
    pub(crate) fn toggle_remote_popover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialogs.is_open() {
            return;
        }
        if matches!(self.overlay, Some(Overlay::RemoteServers)) {
            self.dismiss_overlay(cx);
            return;
        }
        self.dismiss_overlay(cx);
        self.remote_popover = PopoverKeys::default();
        self.open_overlay(Overlay::RemoteServers, cx);
        self.overlay_focus.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn show_servers_popover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.require(Feature::SshRemotes, cx) {
            return;
        }
        self.close_sidebar_filter(cx);
        if !self.servers_button_shown() {
            let main = self.window;
            let viewport = main
                .update(cx, |_, window, _| window.viewport_size())
                .unwrap_or_else(|_| window.viewport_size());
            let inset = self.metrics.scaled(8.0);
            let bottom = viewport.height - self.metrics.status_bar_height();
            self.remote_anchor.set(Some(Bounds::new(
                runtime::point(inset, bottom),
                runtime::Size::default(),
            )));
        }
        self.toggle_remote_popover(window, cx);
        if matches!(self.overlay, Some(Overlay::RemoteServers)) {
            self.focus_owner.request(&self.overlay_focus);
            self.highlight_popover_end(false, cx);
        }
    }

    fn servers_button_shown(&self) -> bool {
        self.appearance.sidebar_footer_visible
            && !self.extension_sidebar_active()
            && if self.appearance.sidebar_auto_hide {
                self.sidebar_peek_open()
            } else {
                self.sidebar_natural_width() > 0.0
            }
    }

    fn popover_rows(&self) -> Vec<(PopoverRow, SharedString)> {
        let servers = self.remote_servers();
        listed(&servers)
            .iter()
            .map(|row| (row.row(), row.name()))
            .chain(PopoverAction::ALL.map(|action| (PopoverRow::Action(action), action.label())))
            .collect()
    }

    fn highlighted_popover_index(&self, rows: &[(PopoverRow, SharedString)]) -> Option<usize> {
        let highlighted = self.remote_popover.highlighted.as_ref()?;
        rows.iter().position(|(row, _)| row == highlighted)
    }

    fn move_popover_highlight(&mut self, down: bool, cx: &mut Context<Self>) {
        let rows = self.popover_rows();
        let count = rows.len();
        let next = match (self.highlighted_popover_index(&rows), down) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(index), true) => (index + 1) % count,
            (Some(index), false) => (index + count - 1) % count,
        };
        self.remote_popover.typing.clear();
        self.highlight_popover_row(rows[next].0.clone(), cx);
    }

    fn highlight_popover_end(&mut self, last: bool, cx: &mut Context<Self>) {
        let mut rows = self.popover_rows().into_iter();
        let end = if last { rows.next_back() } else { rows.next() };
        if let Some((row, _)) = end {
            self.remote_popover.typing.clear();
            self.highlight_popover_row(row, cx);
        }
    }

    fn highlight_popover_row(&mut self, row: PopoverRow, cx: &mut Context<Self>) {
        let keys = &mut self.remote_popover;
        if let Some(bounds) = keys.bounds.borrow().get(&row) {
            let view = keys.scroll.bounds();
            let mut offset = keys.scroll.offset();
            if bounds.top() < view.top() {
                offset.y += view.top() - bounds.top();
            } else if bounds.bottom() > view.bottom() {
                offset.y -= bounds.bottom() - view.bottom();
            }
            keys.scroll.set_offset(offset);
        }
        keys.highlighted = Some(row);
        keys.pointed = false;
        cx.notify();
    }

    fn point_popover_row(&mut self, row: PopoverRow, cx: &mut Context<Self>) {
        if self.remote_popover.highlighted.as_ref() != Some(&row) {
            self.remote_popover.highlighted = Some(row);
            self.remote_popover.pointed = true;
            cx.notify();
        }
    }

    fn leave_popover_row(&mut self, row: &PopoverRow, cx: &mut Context<Self>) {
        if self.remote_popover.pointed && self.remote_popover.highlighted.as_ref() == Some(row) {
            self.remote_popover.highlighted = None;
            cx.notify();
        }
    }

    fn press_popover_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if is_menu_key(key) {
            self.open_popover_row_menu(window, cx);
            return true;
        }
        let now = cx.background_executor().now();
        match self.remote_popover.typing.press(key, now) {
            Some(Typed::Confirm) => self.press_popover_highlight(window, cx),
            Some(Typed::Find(typed)) => {
                let rows = self.popover_rows();
                let current = self.highlighted_popover_index(&rows);
                let names = rows.iter().map(|(_, name)| Some(name.as_ref()));
                if let Some(index) = find_typed(names, current, &typed) {
                    self.highlight_popover_row(rows[index].0.clone(), cx);
                }
            }
            None => return false,
        }
        true
    }

    fn press_popover_highlight(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.remote_popover.highlighted.clone() {
            Some(PopoverRow::Server(server)) => self.open_remote_servers(server, window, cx),
            Some(PopoverRow::Group(_)) => self.open_popover_row_menu(window, cx),
            Some(PopoverRow::Action(action)) => self.run_popover_action(action, window, cx),
            None => {}
        }
    }

    fn open_popover_row_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.remote_popover.highlighted.clone() else {
            return;
        };
        let Some(position) = self
            .remote_popover
            .bounds
            .borrow()
            .get(&row)
            .map(Bounds::top_right)
        else {
            return;
        };
        self.remote_popover.pointed = false;
        match row {
            PopoverRow::Server(id) => {
                self.open_popover_server_menu(id, position, window, cx);
            }
            PopoverRow::Group(group) => {
                self.open_group_menu(group.as_deref(), position, window, cx);
            }
            PopoverRow::Action(_) => return,
        }
        self.highlight_menu(cx);
    }

    fn open_popover_server_menu(
        &mut self,
        id: ServerId,
        position: runtime::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.point_popover_row(PopoverRow::Server(id), cx);
        self.open_server_menu(id, false, position, window, cx);
        self.mark_menu_source(&format!("remote-server-{id}").into());
    }

    fn run_popover_action(
        &mut self,
        action: PopoverAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            PopoverAction::Add => self.open_server_form(None, cx),
            PopoverAction::Pair => self.open_pair_form(None, cx),
            PopoverAction::CopyLink => self.copy_pairing_link(cx),
            PopoverAction::Manage => self.show_servers_settings(window, cx),
        }
    }

    pub(crate) fn open_remote_servers(
        &mut self,
        server: ServerId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(listed) = self
            .remote_servers()
            .into_iter()
            .find(|listed| listed.entry.id == server)
        else {
            return;
        };
        let mut registry = Registry::default();
        registry.register(command(self, cx));
        registry.register(server_command(&listed, cx.weak_entity()));
        self.show_palette(registry, Some(&format!("remote-{server}")), window, cx);
    }

    pub(crate) fn open_server_form(&mut self, server: Option<ServerId>, cx: &mut Context<Self>) {
        let entry = server.and_then(|id| self.settings.server(id).cloned());
        if entry.as_ref().is_some_and(|entry| entry.paired.is_some()) {
            self.open_pair_form(server, cx);
        } else {
            self.open_ssh_form(server, entry.as_ref(), cx);
        }
    }

    #[allow(clippy::too_many_lines, reason = "Creates all of the form's inputs")]
    fn open_ssh_form(
        &mut self,
        server: Option<ServerId>,
        entry: Option<&muxy_app_core::settings::ServerEntry>,
        cx: &mut Context<Self>,
    ) {
        self.clear_server_probe();
        let custom_command = entry
            .as_ref()
            .is_some_and(|entry| entry.ssh_command.is_some());
        let automatic_identity = entry
            .as_ref()
            .is_none_or(|entry| entry.identity_file.is_none());
        let (host, user, port) = entry
            .as_ref()
            .map_or_default(|entry| crate::model::split_destination(&entry.ssh));
        let name = form::input(self, "server-name", tr_key!("Name"), cx, |input| {
            input
                .with_placeholder_key(tr_key!("Shown in the sidebar"))
                .with_text(entry.map_or_default(|entry| entry.name.clone()))
        });
        let group = form::input(self, "server-group", tr_key!("Group"), cx, |input| {
            input.with_placeholder_key(tr_key!("optional")).with_text(
                entry
                    .and_then(|entry| entry.group.clone())
                    .unwrap_or_default(),
            )
        });
        let host = form::input(self, "server-host", tr_key!("SSH host"), cx, |input| {
            input
                .with_placeholder_key(tr_key!("host, address, or ~/.ssh/config alias"))
                .with_text(host)
        });
        let command = form::input(
            self,
            "server-command",
            tr_key!("SSH command"),
            cx,
            |input| {
                input.with_placeholder_key("swiftvm ssh my-vm").with_text(
                    entry
                        .and_then(|entry| entry.ssh_command.clone())
                        .unwrap_or_default(),
                )
            },
        );
        let user = form::input(self, "server-user", tr_key!("User"), cx, |input| {
            input
                .with_placeholder_key(tr_key!("optional"))
                .with_text(user)
        });
        let port = form::input(self, "server-port", tr_key!("Port"), cx, |input| {
            input.with_placeholder_key("22").with_text(port)
        });
        let default_identity = automatic_identity
            .then(|| std::env::home_dir().and_then(|home| default_identity(&home)))
            .flatten()
            .unwrap_or_default();
        let identity = form::input(
            self,
            "server-identity",
            tr_key!("Identity file"),
            cx,
            |input| {
                input
                    .with_placeholder_key(tr_key!("Use SSH config or agent"))
                    .with_text(
                        entry
                            .and_then(|entry| entry.identity_file.clone())
                            .unwrap_or(default_identity),
                    )
            },
        );
        let password = form::input(self, "server-password", tr_key!("Password"), cx, |input| {
            input
                .secure()
                .with_placeholder_key(tr_key!("Asked when connecting if empty"))
        });
        let subscriptions = [
            &name, &group, &host, &command, &user, &port, &identity, &password,
        ]
        .map(|input| {
            form::bind(
                input,
                Self::submit_server_form,
                Self::server_form_changed,
                cx,
            )
        })
        .into();
        self.focus_owner.request(&name.focus_handle(cx));
        self.open_overlay(
            Overlay::ServerForm(Box::new(ServerForm {
                server,
                name,
                group,
                host,
                command,
                custom_command,
                user,
                port,
                identity,
                automatic_identity,
                identity_task: None,
                password,
                password_login: entry.as_ref().is_some_and(|entry| entry.password_login),
                error: None,
                _subscriptions: subscriptions,
            })),
            cx,
        );
        self.autofill_server_identity(cx);
        cx.notify();
    }

    fn server_form_changed(&mut self, input: &Entity<TextInput>, cx: &mut Context<Self>) {
        let Some(Overlay::ServerForm(form)) = &mut self.overlay else {
            return;
        };
        form.error = None;
        if *input == form.identity {
            form.automatic_identity = false;
            form.identity_task = None;
        }
        let addressed = *input == form.host || *input == form.user || *input == form.port;
        self.clear_server_probe();
        if addressed {
            self.autofill_server_identity(cx);
        }
        cx.notify();
    }

    fn autofill_server_identity(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::ServerForm(form)) = &mut self.overlay else {
            return;
        };
        if form.custom_command || !form.automatic_identity {
            return;
        }
        form.identity_task = None;
        let submitted = form.submitted(cx);
        let Ok(destination) =
            crate::model::join_destination(&submitted.host, &submitted.user, &submitted.port)
        else {
            return;
        };
        let Ok(target) = muxy_client::SshTarget::new(&destination) else {
            return;
        };
        let identity = form.identity.clone();
        form.identity_task = Some(cx.spawn(async move |model, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(250))
                .await;
            let path = cx
                .background_executor()
                .spawn(async move { target.default_identity().ok().flatten() })
                .await;
            let _ = model.update(cx, |model, cx| {
                model.apply_server_identity(&identity, path.as_deref(), cx);
            });
        }));
    }

    #[cfg(all(test, unix))]
    pub(crate) fn server_form_identity(&self) -> Option<Entity<TextInput>> {
        match &self.overlay {
            Some(Overlay::ServerForm(form)) => Some(form.identity.clone()),
            _ => None,
        }
    }

    pub(crate) fn apply_server_identity(
        &mut self,
        identity: &Entity<TextInput>,
        path: Option<&std::path::Path>,
        cx: &mut Context<Self>,
    ) {
        let Some(Overlay::ServerForm(form)) = &mut self.overlay else {
            return;
        };
        if form.custom_command || !form.automatic_identity || form.identity != *identity {
            return;
        }
        form.identity_task = None;
        let text = path.map_or_default(|path| path.to_string_lossy().into_owned());
        if form.identity.read(cx).text() == text {
            cx.notify();
            return;
        }
        form.identity
            .update(cx, |input, cx| input.set_text(text, cx));
        cx.notify();
    }

    fn submit_server_form(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::ServerForm(form)) = &self.overlay else {
            return;
        };
        let (server, submitted) = (form.server, form.submitted(cx));
        if self.server_form_installing(&submitted) {
            return;
        }
        match self.save_remote_server(server, &submitted, cx) {
            Ok(_) if matches!(self.overlay, Some(Overlay::ServerForm(_))) => {
                self.dismiss_overlay(cx);
            }
            Ok(_) => {}
            Err(error) => self.show_server_form_error(error, cx),
        }
    }

    pub(crate) fn show_server_form_error(
        &mut self,
        error: FormError<ServerField>,
        cx: &mut Context<Self>,
    ) {
        let Some(Overlay::ServerForm(form)) = &mut self.overlay else {
            return;
        };
        if let Some(field) = error.field {
            let input = form.input(field).clone();
            input.update(cx, TextInput::select_all_text);
            self.focus_owner.request(&input.focus_handle(cx));
        }
        form.error = Some(error);
        cx.notify();
    }

    fn test_server_form(&mut self, cx: &mut Context<Self>) {
        if let Some(Overlay::ServerForm(form)) = &self.overlay {
            let (server, submitted) = (form.server, form.submitted(cx));
            if self.server_form_installing(&submitted) {
                return;
            }
            self.test_remote_server(server, &submitted, cx);
            cx.notify();
        }
    }

    fn trust_server_form(&mut self, cx: &mut Context<Self>) {
        if let Some(Overlay::ServerForm(form)) = &self.overlay {
            let (server, submitted) = (form.server, form.submitted(cx));
            self.trust_test_server(server, &submitted, cx);
            cx.notify();
        }
    }

    fn toggle_custom_command(&mut self, cx: &mut Context<Self>) {
        self.clear_server_probe();
        if let Some(Overlay::ServerForm(form)) = &mut self.overlay {
            form.custom_command = !form.custom_command;
            form.identity_task = None;
            form.error = None;
            let focus = if form.custom_command {
                &form.command
            } else {
                &form.host
            }
            .focus_handle(cx);
            self.focus_owner.request(&focus);
            self.autofill_server_identity(cx);
            cx.notify();
        }
    }

    fn toggle_password_login(&mut self, cx: &mut Context<Self>) {
        self.clear_server_probe();
        if let Some(Overlay::ServerForm(form)) = &mut self.overlay {
            form.password_login = !form.password_login;
            form.error = None;
            cx.notify();
        }
    }

    fn server_form_installing(&self, form: &ServerFields) -> bool {
        form.destination().is_ok_and(|destination| {
            self.server_probe(&destination) == Some(&ConnectionTest::Installing)
        })
    }

    fn confirm_install_server_form(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(Overlay::ServerForm(form)) = &self.overlay else {
            return;
        };
        if self.quitting() {
            return;
        }
        let (server, submitted, host) = (form.server, form.submitted(cx), form.host.clone());
        let Ok(destination) = submitted.destination() else {
            return;
        };
        if !matches!(
            self.server_probe(&destination),
            Some(ConnectionTest::NotInstalled(_) | ConnectionTest::InstallFailed(_))
        ) {
            return;
        }
        let source = crate::remote_install::Source::current();
        let described = source.clone();
        self.ask_once(
            crate::model::dialogs::Question::InstallFormServer(destination.clone()),
            window.window_handle(),
            async move |parent, cx| {
                super::confirm::prompt_install_server(parent, &destination, &described, cx).await
            },
            move |model, response, cx| {
                let current = matches!(&model.overlay, Some(Overlay::ServerForm(form))
                    if form.host == host && form.submitted(cx) == submitted);
                if current {
                    match response {
                        Ok(true) => model.install_test_server(server, &submitted, source, cx),
                        Ok(false) => {}
                        Err(error) => {
                            if let Some(Overlay::ServerForm(form)) = &mut model.overlay {
                                form.error = Some(error.into());
                            }
                        }
                    }
                }
            },
            cx,
        );
    }

    fn choose_server_identity(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::ServerForm(form)) = &self.overlay else {
            return;
        };
        let identity = form.identity.clone();
        let (sender, receiver) = async_channel::bounded(1);
        let directory = std::env::home_dir().unwrap_or_default().join(".ssh");
        let dialog = muxy_ui::dialog::choose_file(
            cx,
            &tr!("Choose a private key"),
            &directory,
            move |path| {
                let _ = sender.try_send(path);
            },
        );
        let dialog = match dialog {
            Ok(dialog) => dialog,
            Err(error) => {
                if let Some(Overlay::ServerForm(form)) = &mut self.overlay {
                    let message = tr!("Could not choose a key file: %@", error.to_string());
                    form.error = Some(message.to_string().into());
                }
                cx.notify();
                return;
            }
        };
        then(
            cx,
            async move {
                let answer = receiver.recv().await.unwrap_or(Ok(None));
                drop(dialog);
                answer
            },
            move |model, answer, cx| {
                let Some(Overlay::ServerForm(form)) = &mut model.overlay else {
                    return;
                };
                if form.identity != identity {
                    return;
                }
                match answer {
                    Ok(Some(path)) => model.set_server_identity(&path, cx),
                    Ok(None) => {}
                    Err(error) => {
                        let message = tr!("Could not choose a key file: %@", error.to_string());
                        form.error = Some(message.to_string().into());
                        cx.notify();
                    }
                }
            },
        )
        .detach();
    }

    pub(crate) fn set_server_identity(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        let Some(Overlay::ServerForm(form)) = &mut self.overlay else {
            return;
        };
        form.automatic_identity = false;
        form.identity_task = None;
        form.identity.update(cx, |input, cx| {
            input.set_text(path.to_string_lossy().into_owned(), cx);
        });
        form.error = None;
        self.clear_server_probe();
        cx.notify();
    }

    pub(crate) fn ask_password(&mut self, server: ServerId, cx: &mut Context<Self>) {
        if !self.accepts_prompts() {
            return;
        }
        if self.asking_password_for(server) {
            return;
        }
        let input = form::input(
            self,
            "server-password-input",
            tr_key!("Password"),
            cx,
            TextInput::secure,
        );
        let subscription = form::bind(&input, Self::submit_password, |_, _, _| {}, cx);
        self.focus_owner.request(&input.focus_handle(cx));
        self.open_overlay(
            Overlay::Password(Box::new(PasswordPrompt {
                server,
                input,
                _subscription: subscription,
            })),
            cx,
        );
        cx.notify();
    }

    fn submit_password(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::Password(prompt)) = &self.overlay else {
            return;
        };
        let server = prompt.server;
        let password = prompt.input.read(cx).text().to_owned();
        if password.is_empty() || self.status_of(server) == ServerStatus::Connecting {
            return;
        }
        self.remember_password(server, password, cx);
    }

    pub(crate) fn asking_password_for(&self, server: ServerId) -> bool {
        matches!(&self.overlay, Some(Overlay::Password(prompt)) if prompt.server == server)
    }

    pub(crate) fn close_password_prompt(&mut self, server: ServerId, cx: &mut Context<Self>) {
        if self.asking_password_for(server) {
            self.restart_patience(server);
            self.close_overlay(cx);
        }
    }

    pub(crate) fn retype_password(&mut self, server: ServerId, cx: &mut Context<Self>) {
        let Some(Overlay::Password(prompt)) = &self.overlay else {
            return;
        };
        if prompt.server != server {
            return;
        }
        let input = prompt.input.clone();
        input.update(cx, TextInput::select_all_text);
        self.focus_owner.request(&input.focus_handle(cx));
    }
}

fn is_problem(probe: Option<&ConnectionTest>) -> bool {
    matches!(
        probe,
        Some(
            ConnectionTest::UntrustedHost(_)
                | ConnectionTest::Failed(_)
                | ConnectionTest::InstallFailed(_)
        )
    )
}

fn connection_status(
    probe: Option<&ConnectionTest>,
    finding_identity: bool,
    custom_command: bool,
    theme: &Theme,
) -> (SharedString, Color) {
    match probe {
        None if finding_identity => (tr!("Finding SSH key…"), theme.fg_muted),
        None if custom_command => (
            tr!(
                "Runs a local program with Muxy's remote command appended. It must connect without prompts or a TTY. Use an absolute program path if it isn't on Muxy's PATH."
            ),
            theme.fg_muted,
        ),
        None => (
            tr!("Muxy uses your SSH config, keys, and agent. A password is never saved."),
            theme.fg_muted,
        ),
        Some(ConnectionTest::Testing) => (tr!("Testing connection…"), theme.fg_muted),
        Some(ConnectionTest::UntrustedHost(prompt)) => {
            let details = prompt
                .split("\nAre you sure you want to continue connecting")
                .next()
                .unwrap_or(prompt);
            (
                tr!(
                    "%@\n\nVerify this fingerprint with your server administrator before trusting it.",
                    details
                ),
                theme.warning,
            )
        }
        Some(ConnectionTest::Installing) => (
            tr!("Installing muxy-server, then testing connection…"),
            theme.fg_muted,
        ),
        Some(ConnectionTest::Succeeded(version)) => {
            (tr!("Connection succeeded · Muxy %@", version), theme.accent)
        }
        Some(ConnectionTest::NotInstalled(_)) => (
            tr!("SSH connected. Install muxy-server to finish setting up this server."),
            theme.fg_muted,
        ),
        Some(ConnectionTest::Failed(error)) => (error.clone().into(), theme.danger),
        Some(ConnectionTest::InstallFailed(error)) => {
            (tr!("Install failed: %@", error), theme.danger)
        }
    }
}

impl OverlayView for ServerForm {
    fn render(
        &self,
        _: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        render_form(self, model, window, cx)
    }

    fn placement(&self, _: &AppModel) -> Placement {
        Placement::Modal
    }

    fn on_dismiss(&self, model: &mut AppModel, _: &mut Context<AppModel>) -> Dismissal {
        model.clear_server_probe();
        Dismissal::Close
    }

    fn holds_typed_text(&self, _: &AppModel, cx: &runtime::App) -> bool {
        form::typed(
            &[
                &self.name,
                &self.group,
                &self.host,
                &self.command,
                &self.user,
                &self.port,
                &self.identity,
                &self.password,
            ],
            cx,
        )
    }
}

pub(crate) fn render_form(
    form: &ServerForm,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let theme = &model.theme;
    let style = &model.style();
    let submitted = form.submitted(cx);
    let destination = submitted.probe_key();
    let probe = model.server_probe(&destination);
    let installing = probe == Some(&ConnectionTest::Installing);
    let testing = installing || probe == Some(&ConnectionTest::Testing);
    let installable = matches!(
        probe,
        Some(ConnectionTest::NotInstalled(_) | ConnectionTest::InstallFailed(_))
    );
    let has_destination = !submitted
        .ssh_command
        .as_deref()
        .unwrap_or(&submitted.host)
        .trim()
        .is_empty();
    let (status, color) = connection_status(
        probe,
        form.identity_task.is_some(),
        form.custom_command,
        theme,
    );
    let field = |field, id, label: &str| {
        form.labeled(model, field, label, form.text_field(style, field, id))
    };
    let heading = if form.server.is_some() {
        tr!("Edit Remote Server")
    } else {
        tr!("Add Remote Server")
    };
    let body = form::body(model, "server-form", heading.clone())
        .child(field(ServerField::Name, "server-name", &tr!("Name")))
        .child(field(ServerField::Group, "server-group", &tr!("Group")))
        .child(connection_fields(form, model, cx))
        .child(Form::new(style).message("server-form-probe", status, color, is_problem(probe)))
        .children(
            form.error
                .as_ref()
                .filter(|error| error.field.is_none())
                .map(|error| form_error(model, &error.message)),
        )
        .when(installable, |form| form.child(install_offer(model, cx)))
        .when(
            matches!(probe, Some(ConnectionTest::UntrustedHost(_))),
            |form| {
                form.child(
                    controls::Button::new(
                        style,
                        "settings-button-server-trust",
                        &tr!("Trust & Test"),
                    )
                    .on_activate(cx.listener(|model, _, _, cx| model.trust_server_form(cx)))
                    .test_selector(|| "server-trust".into()),
                )
            },
        );
    form::traversal(
        form::frame(model, window, "server-form", heading),
        model,
        cx,
    )
    .child(body)
    .child(form_actions(
        has_destination && !testing,
        has_destination && !installing,
        model,
        cx,
    ))
    .into_any_element()
}

fn install_offer(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    controls::Button::new(
        &model.style(),
        "settings-button-server-install",
        &tr!("Install muxy-server & Test Connection"),
    )
    .on_activate(cx.listener(|model, _, window, cx| model.confirm_install_server_form(window, cx)))
    .test_selector(|| "server-install".into())
    .into_any_element()
}

fn form_error(model: &AppModel, error: &str) -> Stack<Identified> {
    Form::new(&model.style()).message(
        "server-form-error",
        error.to_owned(),
        model.theme.danger,
        true,
    )
}

fn connection_fields(form: &ServerForm, model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let style = &model.style();
    let field = |field, id, label: &str| {
        form.labeled(model, field, label, form.text_field(style, field, id))
    };
    Stack::new(style)
        .direction(Direction::Column)
        .gap(Space::scaled(14.0))
        .child(Form::new(style).labeled_toggle(
            "settings-toggle-server-custom-command",
            &tr!("Custom command"),
            form.custom_command,
            cx.listener(|model, _, _, cx| model.toggle_custom_command(cx)),
        ))
        .when(form.custom_command, |view| {
            view.child(field(
                ServerField::Command,
                "server-command",
                &tr!("SSH command"),
            ))
        })
        .when(!form.custom_command, |view| {
            view.child(field(ServerField::Host, "server-host", &tr!("SSH host")))
                .child(login(form, model, cx))
        })
}

fn login(form: &ServerForm, model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let style = &model.style();
    let text = |field, id| form.text_field(style, field, id);
    let fields = Form::new(style);
    let identity_label = if form.automatic_identity {
        tr!("Identity file (automatic)")
    } else {
        tr!("Identity file")
    };
    let identity = Stack::new(style)
        .gap(Space::S3)
        .child(
            Stack::block(style)
                .flexible()
                .min_width(Length::ZERO)
                .child(text(ServerField::Identity, "server-identity")),
        )
        .child(
            controls::Button::new(
                style,
                "settings-button-server-identity-browse",
                &tr!("Browse…"),
            )
            .on_activate(cx.listener(|model, _, _, cx| model.choose_server_identity(cx))),
        );
    Stack::new(style)
        .direction(Direction::Column)
        .gap(Space::scaled(14.0))
        .child(
            Stack::new(style)
                .direction(Direction::Column)
                .gap(Space::S3)
                .child(
                    Stack::new(style)
                        .gap(Space::S4)
                        .child(
                            fields
                                .labeled(&tr!("User"), text(ServerField::User, "server-user"))
                                .flexible(),
                        )
                        .child(
                            fields
                                .labeled(&tr!("Port"), text(ServerField::Port, "server-port"))
                                .width(Length::scaled(96.0)),
                        ),
                )
                .children(form.error_message(model, ServerField::User))
                .children(
                    form.error_message(model, ServerField::Port)
                        .map(|error| Stack::new(style).justify(Justify::End).child(error)),
                ),
        )
        .child(form.labeled(
            model,
            ServerField::Identity,
            &identity_label,
            identity.into_any_element(),
        ))
        .when(form.automatic_identity, |fields| {
            fields.child(
                Stack::block(style)
                    .text_style(TextStyle::FOOTNOTE)
                    .text_paint(Paint::FgMuted)
                    .child(accessibility::label("server-identity-hint", tr!("SSH can also try your other keys. Edit or browse to use a specific key."))),
            )
        })
        .child(fields.labeled_toggle(
            "settings-toggle-server-password-login",
            &tr!("Log in with a password"),
            form.password_login,
            cx.listener(|model, _, _, cx| model.toggle_password_login(cx)),
        ))
        .when(form.password_login, |view| {
            view.child(form.labeled(
                model,
                ServerField::Password,
                &tr!("Password"),
                text(ServerField::Password, "server-password"),
            ))
        })
}

fn form_actions(
    testable: bool,
    savable: bool,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let style = &model.style();
    Popover::new(style)
        .pinned_footer()
        .child(
            controls::Button::new(
                style,
                "settings-button-server-test",
                &tr!("Test Connection"),
            )
            .enabled(testable)
            .on_activate(cx.listener(|model, _, _, cx| model.test_server_form(cx)))
            .test_selector(|| "server-test".into()),
        )
        .child(Spacer::new(style))
        .child(
            controls::Button::new(style, "settings-button-server-cancel", &tr!("Cancel"))
                .on_activate(cx.listener(|model, _, _, cx| model.dismiss_overlay(cx))),
        )
        .child(
            controls::Button::new(style, "settings-button-server-save", &tr!("Save"))
                .kind(controls::ButtonKind::Primary)
                .enabled(savable)
                .on_activate(cx.listener(|model, _, _, cx| model.submit_server_form(cx)))
                .test_selector(|| "server-save".into()),
        )
        .into_any_element()
}

impl OverlayView for PasswordPrompt {
    fn render(
        &self,
        _: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        render_password(self, model, window, cx)
    }

    fn placement(&self, _: &AppModel) -> Placement {
        Placement::Modal
    }

    fn on_dismiss(&self, model: &mut AppModel, _: &mut Context<AppModel>) -> Dismissal {
        if !model.can_disconnect_remote(self.server) {
            model.pending_remote = None;
            model.forget_session_link(self.server);
        }
        Dismissal::Close
    }

    fn on_cancel(&self, model: &mut AppModel, cx: &mut Context<AppModel>) {
        model.cancel_password_login(self.server, cx);
    }

    fn holds_typed_text(&self, _: &AppModel, cx: &runtime::App) -> bool {
        form::typed(&[&self.input], cx)
    }
}

pub(crate) fn render_password(
    prompt: &PasswordPrompt,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let theme = &model.theme;
    let style = &model.style();
    let server = model
        .remote_servers()
        .into_iter()
        .find(|server| server.entry.id == prompt.server);
    let (name, destination) = server.as_ref().map_or_else(Default::default, |server| {
        (server.entry.name.clone(), server.entry.ssh.clone())
    });
    let connecting = server
        .as_ref()
        .is_some_and(|server| server.status == ServerStatus::Connecting);
    let error = server
        .and_then(|server| server.error)
        .filter(|_| !connecting);
    let heading = tr!("Password for %@", &name);
    let body = form::body(model, "server-password", heading.clone())
        .child(
            Stack::block(style)
                .text_style(TextStyle::FOOTNOTE)
                .text_paint(Paint::FgMuted)
                .child(accessibility::label(
                    "server-password-hint",
                    tr!("%@ · Muxy keeps it in memory until it quits.", &destination),
                )),
        )
        .child(controls::text_field(
            style,
            "server-password-input",
            &prompt.input,
            None,
        ))
        .children(connecting.then(|| {
            Form::new(style).message(
                "server-password-status",
                tr!("Connecting…"),
                theme.fg_muted,
                false,
            )
        }))
        .children(error.map(|error| {
            Form::new(style).message("server-password-error", error, theme.danger, true)
        }));
    form::traversal(
        form::frame(model, window, "server-password", heading),
        model,
        cx,
    )
    .child(body)
    .child(
        Popover::new(style)
            .pinned_footer()
            .child(
                controls::Button::new(
                    style,
                    "settings-button-server-password-cancel",
                    &tr!("Cancel"),
                )
                .on_activate(cx.listener(|model, _, _, cx| model.cancel_overlay(cx))),
            )
            .child(
                controls::Button::new(
                    style,
                    "settings-button-server-password-connect",
                    &tr!("Connect"),
                )
                .kind(controls::ButtonKind::Primary)
                .enabled(!connecting)
                .on_activate(cx.listener(|model, _, _, cx| model.submit_password(cx)))
                .test_selector(|| "server-password-connect".into()),
            ),
    )
    .into_any_element()
}
