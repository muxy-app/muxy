use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Role, SharedString, StatefulInteractiveElement,
    Styled, Subscription, Window, div, px,
};
use muxy_app_core::ServerId;
use muxy_ui::accessibility;
use muxy_ui::components::{IconButton, IconGlyph};
use muxy_ui::controls::{self, Style};
use muxy_ui::icon::Icon;
use muxy_ui::l10n::tr_key;
use muxy_ui::text_input::{InputEvent, InputStyle, TextInput};
use muxy_ui::theme::Metrics;
use muxy_ui::tr;

use super::remote_servers::{dot, status_color, status_label};
use super::server_menu::{Action, Servers, connect_choice};
use crate::model::{AppModel, RemoteServer, ServerStatus};

pub(crate) struct ServersPage {
    pub(crate) metrics: Metrics,
    search: Option<(Entity<TextInput>, Subscription)>,
    port: Option<(Entity<TextInput>, Subscription)>,
    port_edited: bool,
    pairing_addresses: Option<(Entity<TextInput>, Subscription)>,
}

impl ServersPage {
    pub(crate) fn new(metrics: Metrics) -> Self {
        Self {
            metrics: crate::views::settings::content_metrics(metrics),
            search: None,
            port: None,
            port_edited: false,
            pairing_addresses: None,
        }
    }

    pub(crate) fn set_metrics(&mut self, metrics: Metrics) {
        self.metrics = crate::views::settings::content_metrics(metrics);
    }

    pub(crate) fn search_input(&self) -> Option<&Entity<TextInput>> {
        self.search.as_ref().map(|(input, _)| input)
    }

    pub(crate) fn port_input(&self) -> Option<&Entity<TextInput>> {
        self.port.as_ref().map(|(input, _)| input)
    }

    pub(crate) fn pairing_addresses_input(&self) -> Option<&Entity<TextInput>> {
        self.pairing_addresses.as_ref().map(|(input, _)| input)
    }
}

fn shown<'a>(
    servers: &'a [RemoteServer],
    query: &str,
) -> Vec<(Option<&'a str>, Vec<&'a RemoteServer>)> {
    let groups = crate::model::by_group(servers, |server| &server.entry);
    if query.trim().is_empty() {
        return groups;
    }
    let query = query.to_lowercase();
    let matches = |server: &RemoteServer| {
        let entry = &server.entry;
        let text = [
            entry.name.as_str(),
            entry.destination(),
            entry.group.as_deref().unwrap_or_default(),
        ]
        .join(" ")
        .to_lowercase();
        query.split_whitespace().all(|word| text.contains(word))
    };
    groups
        .into_iter()
        .map(|(group, members)| {
            (
                group,
                members
                    .into_iter()
                    .filter(|server| matches(server))
                    .collect::<Vec<_>>(),
            )
        })
        .filter(|(_, members)| !members.is_empty())
        .collect()
}

impl AppModel {
    pub(crate) fn ensure_servers_search(&mut self, cx: &mut Context<Self>) {
        if self.servers_page.port.is_none() {
            let style = InputStyle::field(&self.theme, &self.servers_page.metrics);
            let port = self
                .client_access()
                .state
                .as_ref()
                .map(|state| state.settings.port.to_string())
                .unwrap_or_default();
            let input = cx.new(|cx| {
                TextInput::new(style, cx)
                    .with_accessible_label(tr_key!("Port"))
                    .with_accessibility_id("settings-field-clients-port")
                    .with_text(port)
            });
            let subscription = cx.subscribe(&input, |model, input, event, cx| match event {
                InputEvent::Changed => model.servers_page.port_edited = true,
                InputEvent::Submitted => {
                    let port = input.read(cx).text().to_owned();
                    model.set_client_port(&port, cx);
                }
                InputEvent::Cancelled => {}
            });
            self.servers_page.port = Some((input, subscription));
        }
        if self.servers_page.pairing_addresses.is_none() {
            let style = InputStyle::field(&self.theme, &self.servers_page.metrics);
            let input = cx.new(|cx| {
                TextInput::new(style, cx)
                    .with_accessible_label(tr_key!("Pairing address"))
                    .with_placeholder_key(tr_key!("Automatic (optional IP or host)"))
                    .with_accessibility_id("settings-field-clients-addresses")
            });
            let subscription = cx.subscribe(&input, |model, _, event, cx| {
                if matches!(event, InputEvent::Submitted)
                    && model.client_access().state.as_ref().is_some_and(|state| {
                        state.status == muxy_protocol::ListenerStatus::Listening
                    })
                {
                    model.show_pairing_code(cx);
                }
            });
            self.servers_page.pairing_addresses = Some((input, subscription));
        }
        if self.servers_page.search.is_some() {
            return;
        }
        let style = InputStyle::compact(&self.theme, &self.servers_page.metrics);
        let input = cx.new(|cx| {
            TextInput::new(style, cx)
                .with_placeholder_key(tr_key!("Search servers…"))
                .with_accessibility_id("servers-search")
        });
        let subscription = cx.subscribe(&input, |model, _, event, cx| {
            if matches!(event, InputEvent::Changed) {
                let shown = model.shown_server_ids(cx);
                model
                    .remote_selection
                    .retain(|selected| shown.contains(selected));
                cx.notify();
            } else if matches!(event, InputEvent::Cancelled) {
                model.clear_servers_search(cx);
            }
        });
        self.servers_page.search = Some((input, subscription));
    }

    fn clear_servers_search(&mut self, cx: &mut Context<Self>) {
        if let Some((input, _)) = &self.servers_page.search {
            input.update(cx, |input, cx| input.set_text("", cx));
        }
    }

    pub(crate) fn show_client_port(&mut self, cx: &mut Context<Self>) {
        let Some(port) = self
            .client_access()
            .state
            .as_ref()
            .map(|state| state.settings.port.to_string())
        else {
            return;
        };
        let Some(input) = self.servers_page.port_input().cloned() else {
            return;
        };
        if input.read(cx).text() == port {
            self.servers_page.port_edited = false;
        } else if !self.servers_page.port_edited {
            input.update(cx, |input, cx| input.set_text(port, cx));
        }
    }

    fn servers_query(&self, cx: &gpui::App) -> String {
        self.servers_page
            .search_input()
            .map(|input| input.read(cx).text().to_owned())
            .unwrap_or_default()
    }

    fn shown_server_ids(&self, cx: &gpui::App) -> Vec<ServerId> {
        let servers = self.remote_servers();
        shown(&servers, &self.servers_query(cx))
            .into_iter()
            .flat_map(|(_, members)| members)
            .map(|server| server.entry.id)
            .collect()
    }

    fn tick_server(&mut self, id: ServerId, range: bool, cx: &mut Context<Self>) {
        let shown = self.shown_server_ids(cx);
        let position = |server| shown.iter().position(|listed| *listed == server);
        let anchor = self.remote_selection_anchor.and_then(position);
        if let (true, Some(anchor), Some(clicked)) = (range, anchor, position(id)) {
            let (first, last) = (anchor.min(clicked), anchor.max(clicked));
            for server in &shown[first..=last] {
                if !self.remote_selection.contains(server) {
                    self.remote_selection.push(*server);
                }
            }
        } else if self.remote_selection.contains(&id) {
            self.remote_selection.retain(|selected| *selected != id);
        } else {
            self.remote_selection.push(id);
        }
        self.remote_selection_anchor = Some(id);
        cx.notify();
    }

    fn tick_all_servers(&mut self, cx: &mut Context<Self>) {
        let shown = self.shown_server_ids(cx);
        if !shown.is_empty() && shown.iter().all(|id| self.remote_selection.contains(id)) {
            self.remote_selection.clear();
        } else {
            for server in shown {
                if !self.remote_selection.contains(&server) {
                    self.remote_selection.push(server);
                }
            }
        }
        self.remote_selection_anchor = None;
        cx.notify();
    }
}

pub(crate) fn render(model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
    let servers = model.remote_servers();
    let shown = shown(&servers, &model.servers_query(cx));
    let everyone = crate::model::by_group(&servers, |server| &server.entry);
    let selected: Vec<_> = everyone
        .iter()
        .flat_map(|(_, members)| members)
        .copied()
        .filter(|server| model.remote_selection.contains(&server.entry.id))
        .collect();
    let selection: Vec<_> = selected.iter().map(|server| server.entry.id).collect();
    let groups: Vec<_> = shown
        .iter()
        .map(|(group, members)| {
            let whole = everyone
                .iter()
                .find(|(name, _)| name == group)
                .map_or(&[][..], |(_, members)| members.as_slice());
            let section = Section {
                group: *group,
                members,
                whole,
                selection: &selection,
            };
            group_section(&section, model, cx)
        })
        .collect();
    div()
        .id("servers-tab")
        .debug_selector(|| "servers-tab".into())
        .w_full()
        .min_w(px(0.0))
        .text_color(model.theme.fg)
        .text_size(model.servers_page.metrics.font_body())
        .child(sections(&selected, &shown, groups, model, cx))
        .into_any_element()
}

pub(super) fn style(model: &AppModel) -> Style<'_> {
    Style {
        theme: &model.theme,
        metrics: &model.servers_page.metrics,
    }
}

fn icon_button(
    id: String,
    icon: Icon,
    tooltip: SharedString,
    name: SharedString,
    model: &AppModel,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let theme = &model.theme;
    div()
        .debug_selector({
            let id = id.clone();
            move || id.clone()
        })
        .child(
            IconButton::new(
                SharedString::from(id),
                tooltip,
                icon,
                model.servers_page.metrics.icon_sm(),
                model.servers_page.metrics.control_small(),
                theme.fg_muted,
                theme.fg,
            )
            .named(name)
            .tooltip(theme)
            .on_click(on_click),
        )
        .into_any_element()
}

fn badge(server: &RemoteServer, model: &AppModel) -> gpui::Div {
    let m = model.servers_page.metrics;
    let theme = &model.theme;
    let connected = server.status == ServerStatus::Connected;
    div()
        .flex_none()
        .px(m.spacing3())
        .py(m.spacing1())
        .rounded(m.radius_sm())
        .text_size(m.font_footnote())
        .text_color(if connected {
            theme.accent
        } else {
            theme.fg_muted
        })
        .bg(if connected {
            theme.accent_soft
        } else {
            theme.hover
        })
        .child(status_label(server))
}

pub(super) fn card(model: &AppModel) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .rounded(model.servers_page.metrics.radius_lg())
        .bg(model.theme.surface)
        .border_1()
        .border_color(model.theme.border)
}

fn toolbar(model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
    let m = model.servers_page.metrics;
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(m.spacing4())
        .pt(m.spacing4())
        .children(model.servers_page.search_input().map(|input| {
            div().flex_1().min_w(m.scaled(200.0)).child(
                controls::search_field(style(model), "servers-search", input)
                    .debug_selector(|| "servers-search".into()),
            )
        }))
        .child(
            div()
                .flex()
                .gap(m.spacing3())
                .child(
                    controls::button(
                        style(model),
                        "servers-pair",
                        controls::Button::secondary(&tr!("Pair with Link…")),
                        cx.listener(|model, _, _, cx| model.open_pair_form(None, cx)),
                    )
                    .debug_selector(|| "servers-pair".into()),
                )
                .child(
                    controls::button(
                        style(model),
                        "servers-add",
                        controls::Button::secondary(&tr!("Add Server…")),
                        cx.listener(|model, _, _, cx| model.open_server_form(None, cx)),
                    )
                    .debug_selector(|| "servers-add".into()),
                ),
        )
        .into_any_element()
}

fn sections(
    selected: &[&RemoteServer],
    shown: &[(Option<&str>, Vec<&RemoteServer>)],
    groups: Vec<AnyElement>,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> AnyElement {
    let m = model.servers_page.metrics;
    let count: usize = shown.iter().map(|(_, members)| members.len()).sum();
    div()
        .flex()
        .flex_col()
        .gap(m.spacing6())
        .pb(m.spacing7())
        .child(toolbar(model, cx))
        .when(count > 0, |body| {
            body.child(select_bar(selected, count, model, cx))
        })
        .when(count == 0, |body| body.child(empty_state(model, cx)))
        .children(groups)
        .into_any_element()
}

fn select_bar(
    selected: &[&RemoteServer],
    shown: usize,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> AnyElement {
    let m = model.servers_page.metrics;
    let theme = &model.theme;
    let any = !selected.is_empty();
    let all = any && selected.len() >= shown;
    let offline = selected
        .iter()
        .any(|server| server.status == ServerStatus::Disconnected);
    let can_disconnect = selected
        .iter()
        .any(|server| model.can_disconnect_remote(server.entry.id));
    let button = |id: &'static str, label: SharedString, enabled: bool, action: Action| {
        controls::button(
            style(model),
            id,
            controls::Button::secondary(&label).enabled(enabled),
            cx.listener(move |model, _, window, cx| {
                let position = window.mouse_position();
                model.perform_server_menu(Servers::Selected, action, position, window, cx);
            }),
        )
        .debug_selector(move || id.into())
    };
    div()
        .debug_selector(|| "servers-selection".into())
        .flex()
        .flex_wrap()
        .items_center()
        .gap(m.spacing3())
        .min_h(m.control_medium() + m.spacing3() * 2.0 + px(2.0))
        .px(m.spacing6())
        .py(m.spacing3())
        .rounded(m.radius_lg())
        .border_1()
        .border_color(if any { theme.accent_soft } else { theme.border })
        .bg(if any {
            theme.accent_soft
        } else {
            theme.surface
        })
        .child(controls::checkbox(
            style(model),
            "servers-select-all",
            &tr!("Select all"),
            all,
            any && !all,
            cx.listener(|model, _, _, cx| model.tick_all_servers(cx)),
        ))
        .child(
            div()
                .id("servers-select-all-label")
                .debug_selector(|| "servers-select-all-label".into())
                .flex_1()
                .min_w(px(0.0))
                .pl(m.spacing2())
                .when(any, |label| label.font_weight(FontWeight::MEDIUM))
                .when(!any, |label| {
                    label
                        .text_color(theme.fg_muted)
                        .cursor_pointer()
                        .on_click(cx.listener(|model, _, _, cx| model.tick_all_servers(cx)))
                })
                .child(if any {
                    tr!("%lld selected", selected.len())
                } else {
                    tr!("Select all")
                }),
        )
        .when(any, |bar| {
            bar.child(button(
                "servers-connect",
                tr!("Connect"),
                offline,
                Action::Connect,
            ))
            .child(button(
                "servers-disconnect",
                tr!("Disconnect"),
                can_disconnect,
                Action::Disconnect,
            ))
            .child(
                controls::button(
                    style(model),
                    "servers-move",
                    controls::Button::secondary(&tr!("Move to Group…")),
                    cx.listener(|model, _, window, cx| {
                        let position = window.mouse_position();
                        model.open_move_menu(Servers::Selected, position, window, cx);
                    }),
                )
                .debug_selector(|| "servers-move".into()),
            )
            .child(button(
                "servers-remove",
                tr!("Remove…"),
                true,
                Action::Remove,
            ))
        })
        .into_any_element()
}

fn empty_state(model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
    let m = model.servers_page.metrics;
    let theme = &model.theme;
    let none = model.settings.servers.is_empty();
    let (title, description) = if none {
        (
            tr!("No remote servers yet"),
            tr!(
                "Pair with another Muxy server using its link, or add one you reach over SSH, to work with its projects here."
            ),
        )
    } else {
        (
            tr!("No matching servers"),
            tr!("Try a different name or clear your search."),
        )
    };
    card(model)
        .items_center()
        .gap(m.spacing6())
        .p(m.spacing9())
        .child(IconGlyph::new(Icon::Network, m.icon_xxl(), theme.fg_muted))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(accessibility::label("servers-empty-title", title)),
        )
        .child(
            div()
                .text_color(theme.fg_muted)
                .text_center()
                .child(accessibility::label(
                    "servers-empty-description",
                    description,
                )),
        )
        .when(none, |empty| {
            empty.child(controls::button(
                style(model),
                "servers-empty-add",
                controls::Button::secondary(&tr!("Add Server…")),
                cx.listener(|model, _, _, cx| model.open_server_form(None, cx)),
            ))
        })
        .into_any_element()
}

struct Section<'a> {
    group: Option<&'a str>,
    members: &'a [&'a RemoteServer],
    whole: &'a [&'a RemoteServer],
    selection: &'a [ServerId],
}

fn group_section(section: &Section<'_>, model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
    let selected = |server: &RemoteServer| section.selection.contains(&server.entry.id);
    let rows = section
        .members
        .iter()
        .enumerate()
        .map(|(index, server)| row(server, index == 0, selected(server), model, cx));
    div()
        .flex()
        .flex_col()
        .gap(model.servers_page.metrics.spacing4())
        .child(heading(section, model, cx))
        .child(card(model).overflow_hidden().children(rows))
        .into_any_element()
}

fn heading(section: &Section<'_>, model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
    let m = model.servers_page.metrics;
    let theme = &model.theme;
    let group = section.group;
    let key = group.unwrap_or_default().to_owned();
    let servers = model.group_servers(group).unwrap_or(Servers::Group(None));
    let (_, action) = connect_choice(section.whole);
    let connect = if matches!(action, Action::Reconnect) {
        tr!("Reconnect")
    } else {
        tr!("Connect")
    };
    let (menu_name, more_name) = (group.map(str::to_owned), group.map(str::to_owned));
    let hidden_name = group.map(str::to_owned);
    let title = group.map_or_else(|| tr!("Ungrouped"), |group| group.to_owned().into());
    let connect_name = if matches!(action, Action::Reconnect) {
        tr!("Reconnect %@", &title)
    } else {
        tr!("Connect %@", &title)
    };
    let owner = cx.weak_entity();
    div()
        .id(SharedString::from(format!("servers-group-{key}")))
        .debug_selector({
            let key = key.clone();
            move || format!("servers-group-{key}")
        })
        .flex()
        .items_center()
        .gap(m.spacing4())
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |model, event: &gpui::MouseDownEvent, window, cx| {
                model.open_group_menu(menu_name.as_deref(), event.position, window, cx);
                cx.stop_propagation();
            }),
        )
        .child(
            div()
                .min_w(px(0.0))
                .truncate()
                .text_size(m.font_emphasis())
                .font_weight(FontWeight::SEMIBOLD)
                .child(accessibility::label(
                    SharedString::from(format!("servers-group-title-{key}")),
                    title.clone(),
                )),
        )
        .child(
            div()
                .flex_none()
                .text_size(m.font_footnote())
                .text_color(theme.fg_muted)
                .child(section.members.len().to_string()),
        )
        .child(accessibility::hidden_button(
            format!("servers-group-actions-{key}"),
            tr!("Actions for %@", &title),
            move |position, window, cx| {
                let _ = owner.update(cx, |model, cx| {
                    model.open_group_menu(hidden_name.as_deref(), position, window, cx);
                });
            },
        ))
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(m.spacing2())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(controls::button(
                    style(model),
                    &format!("servers-group-connect-{key}"),
                    controls::Button::secondary(&connect)
                        .named(&connect_name)
                        .enabled(!section.whole.is_empty()),
                    cx.listener(move |model, _, window, cx| {
                        let position = window.mouse_position();
                        model.perform_server_menu(servers, action, position, window, cx);
                    }),
                ))
                .child(icon_button(
                    format!("servers-group-more-{key}"),
                    Icon::Ellipsis,
                    tr!("Group Actions"),
                    tr!("Group Actions for %@", &title),
                    model,
                    cx.listener(move |model, _, window, cx| {
                        let position = window.mouse_position();
                        model.open_group_menu(more_name.as_deref(), position, window, cx);
                    }),
                )),
        )
        .into_any_element()
}

fn row(
    server: &RemoteServer,
    first: bool,
    selected: bool,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> AnyElement {
    let m = model.servers_page.metrics;
    let theme = &model.theme;
    let id = server.entry.id;
    let group = SharedString::from(format!("servers-row-{id}"));
    let owner = cx.weak_entity();
    div()
        .id(group.clone())
        .role(Role::Group)
        .aria_label(server.entry.name.clone())
        .aria_description(format!(
            "{}, {}",
            status_label(server),
            server.entry.destination()
        ))
        .group(group.clone())
        .debug_selector(move || format!("servers-row-{id}"))
        .flex()
        .items_start()
        .gap(m.spacing5())
        .px(m.spacing6())
        .py(m.spacing5())
        .when(!first, |row| row.border_t_1().border_color(theme.border))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |model, event: &gpui::MouseDownEvent, window, cx| {
                model.open_server_menu(id, true, event.position, window, cx);
                cx.stop_propagation();
            }),
        )
        .child(
            div()
                .flex_none()
                .h(m.control_small())
                .flex()
                .items_center()
                .gap(m.spacing5())
                .child(controls::checkbox(
                    style(model),
                    &format!("server-{id}"),
                    &tr!("Select %@", server.entry.name.as_str()),
                    selected,
                    false,
                    cx.listener(move |model, event: &ClickEvent, _, cx| {
                        model.tick_server(id, event.modifiers().shift, cx);
                    }),
                ))
                .child(dot(status_color(server, model), model)),
        )
        .child(row_text(server, model))
        .child(row_actions(id, &server.entry.name, group, model, cx))
        .child(accessibility::hidden_button(
            format!("servers-actions-{id}"),
            tr!("Actions for %@", server.entry.name.as_str()),
            move |position, window, cx| {
                let _ = owner.update(cx, |model, cx| {
                    model.open_server_menu(id, true, position, window, cx);
                });
            },
        ))
        .into_any_element()
}

fn row_text(server: &RemoteServer, model: &AppModel) -> AnyElement {
    let m = model.servers_page.metrics;
    let theme = &model.theme;
    let error = super::remote_servers::install_error(server);
    let note = super::remote_servers::update_note(server);
    div()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(m.spacing1())
        .child(
            div()
                .h(m.control_small())
                .flex()
                .items_center()
                .gap(m.spacing4())
                .child(
                    div()
                        .min_w(px(0.0))
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(server.entry.name.clone()),
                )
                .child(badge(server, model)),
        )
        .child(
            div()
                .truncate()
                .text_size(m.font_footnote())
                .text_color(theme.fg_muted)
                .child(server.entry.destination().to_owned()),
        )
        .children(error.map(|error| {
            accessibility::announced(
                div()
                    .id(SharedString::from(format!(
                        "servers-row-error-{}",
                        server.entry.id
                    )))
                    .text_size(m.font_footnote())
                    .text_color(theme.danger)
                    .line_clamp(2),
                error.clone(),
                true,
            )
            .child(error)
        }))
        .children(note.map(|note| {
            div()
                .text_size(m.font_footnote())
                .text_color(theme.warning)
                .line_clamp(2)
                .child(accessibility::label(
                    SharedString::from(format!("servers-row-update-{}", server.entry.id)),
                    note,
                ))
        }))
        .into_any_element()
}

fn row_actions(
    id: ServerId,
    name: &str,
    group: SharedString,
    model: &AppModel,
    cx: &Context<AppModel>,
) -> AnyElement {
    div()
        .debug_selector(move || format!("servers-row-actions-{id}"))
        .flex()
        .flex_none()
        .items_center()
        .gap(model.servers_page.metrics.spacing1())
        .opacity(0.0)
        .group_hover(group, |style| style.opacity(1.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(icon_button(
            format!("servers-new-tab-{id}"),
            Icon::Terminal,
            tr!("New Tab"),
            tr!("New Tab on %@", name),
            model,
            cx.listener(move |model, _, _, cx| model.new_home_tab(id, cx)),
        ))
        .child(icon_button(
            format!("servers-edit-{id}"),
            Icon::Pencil,
            tr!("Edit…"),
            tr!("Edit %@", name),
            model,
            cx.listener(move |model, _, _, cx| model.open_server_form(Some(id), cx)),
        ))
        .child(icon_button(
            format!("servers-more-{id}"),
            Icon::Ellipsis,
            tr!("More Actions"),
            tr!("More Actions for %@", name),
            model,
            cx.listener(move |model, _, window, cx| {
                let position = window.mouse_position();
                model.open_server_menu(id, false, position, window, cx);
            }),
        ))
        .into_any_element()
}
