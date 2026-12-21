use muxy_app_core::ServerId;
use muxy_ui::components::IconGlyph;
use muxy_ui::controls::{self, Style};
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{
    self, AnyElement, AppContext, Context, Entity, FluentBuilder, FontWeight, IntoElement,
    MouseButton, Role, SharedString, Subscription, Window, px,
};
use muxy_ui::text_input::{InputEvent, TextInput};
use muxy_ui::theme::Metrics;
use muxy_ui::{
    Align, BorderWidth, ClickInfo, Cursor, Direction, Length, LiveRegion, Paint, PressInfo, Radius,
    Sides, Space, Spacer, Stack, TextStyle, accessibility,
};

use super::remote_servers::{dot, status_color, status_label};
use super::server_menu::{Action, Servers, connect_choice};

use crate::l10n::{tr, tr_key};
use crate::model::{AppModel, RemoteServer, ServerStatus};

pub(crate) struct ServersPage {
    pub(crate) metrics: Metrics,
    search: Option<(Entity<TextInput>, Subscription)>,
    port: Option<(Entity<TextInput>, Subscription)>,
    port_edited: bool,
}

impl ServersPage {
    pub(crate) fn new(metrics: Metrics) -> Self {
        Self {
            metrics: crate::views::settings::content_metrics(metrics),
            search: None,
            port: None,
            port_edited: false,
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
            let style = controls::ControlSize::Medium.input_style(&self.style());
            let port = self
                .client_access()
                .state
                .as_ref()
                .map_or_default(|state| state.settings.port.to_string());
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
        if self.servers_page.search.is_some() {
            return;
        }
        let style = controls::ControlSize::Medium.input_style(&self.style());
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

    fn servers_query(&self, cx: &runtime::App) -> String {
        self.servers_page
            .search_input()
            .map_or_default(|input| input.read(cx).text().to_owned())
    }

    fn shown_server_ids(&self, cx: &runtime::App) -> Vec<ServerId> {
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
    Stack::block(&style(model))
        .id("servers-tab")
        .test_selector(|| "servers-tab".into())
        .width(Length::FULL)
        .min_width(Length::ZERO)
        .text_paint(Paint::Fg)
        .text_style(TextStyle::BODY)
        .child(sections(&selected, &shown, groups, model, cx))
        .into_any_element()
}

pub(super) fn style(model: &AppModel) -> Style {
    Style::new(model.theme.clone(), model.servers_page.metrics)
}

fn icon_button(
    id: String,
    icon: Icon,
    tooltip: SharedString,
    name: SharedString,
    model: &AppModel,
    on_click: impl Fn(&ClickInfo, &mut Window, &mut runtime::App) + 'static,
) -> AnyElement {
    let theme = &model.theme;
    Stack::block(&style(model))
        .test_selector({
            let id = id.clone();
            move || id.clone()
        })
        .child(
            controls::IconButton::compact(
                &model.style(),
                SharedString::from(id),
                tooltip,
                icon,
                theme.fg_muted,
            )
            .label(name)
            .on_accessible_click(on_click),
        )
        .into_any_element()
}

fn badge(server: &RemoteServer, model: &AppModel) -> Stack {
    controls::badge(&model.style(), server.status == ServerStatus::Connected)
        .child(status_label(server))
}

pub(super) fn card(model: &AppModel) -> Stack {
    controls::card(&style(model)).flex_layout(Direction::Column)
}

fn toolbar(model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
    Stack::new(&style(model))
        .align(Align::Center)
        .wrap(true)
        .gap(Space::S4)
        .padding_on(Sides::TOP, Space::S4)
        .children(model.servers_page.search_input().map(|input| {
            Stack::new(&style(model))
                .flexible()
                .height(Length::CONTROL_LARGE)
                .align(Align::Center)
                .min_width(Length::scaled(200.0))
                .child(controls::search(&model.style(), "servers-search", input))
        }))
        .child(
            Stack::new(&style(model))
                .gap(Space::S3)
                .child(
                    controls::Button::new(
                        &model.style(),
                        "settings-button-servers-pair",
                        &tr!("Pair with Link…"),
                    )
                    .on_activate(cx.listener(|model, _, _, cx| model.open_pair_form(None, cx)))
                    .test_selector(|| "servers-pair".into()),
                )
                .child(
                    controls::Button::new(
                        &model.style(),
                        "settings-button-servers-add",
                        &tr!("Add Server…"),
                    )
                    .on_activate(cx.listener(|model, _, _, cx| model.open_server_form(None, cx)))
                    .test_selector(|| "servers-add".into()),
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
    let count: usize = shown.iter().map(|(_, members)| members.len()).sum();
    Stack::new(&style(model))
        .direction(Direction::Column)
        .gap(Space::S6)
        .padding_on(Sides::BOTTOM, Space::S7)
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
    let select_all = tr!("Select all");
    let id = "checkbox-servers-select-all";
    let checkbox = controls::Checkbox::new(&model.style(), id, &select_all, all)
        .mixed(any && !all)
        .on_activate(cx.listener(|model, _, _, cx| model.tick_all_servers(cx)))
        .size(m.icon_lg());
    let offline = selected
        .iter()
        .any(|server| server.status == ServerStatus::Disconnected);
    let can_disconnect = selected
        .iter()
        .any(|server| model.can_disconnect_remote(server.entry.id));
    let button = |id: &'static str, label: SharedString, enabled: bool, action: Action| {
        controls::Button::new(&model.style(), format!("settings-button-{id}"), &label)
            .enabled(enabled)
            .on_activate(cx.listener(move |model, _, window, cx| {
                let position = window.mouse_position();
                model.perform_server_menu(Servers::Selected, action, position, window, cx);
            }))
            .test_selector(move || id.into())
    };
    Stack::new(&style(model))
        .align(Align::Center)
        .test_selector(|| "servers-selection".into())
        .wrap(true)
        .gap(Space::S3)
        .min_height(m.control_medium() + m.spacing3() * 2.0 + px(2.0))
        .padding_on(Sides::HORIZONTAL, Space::S6)
        .padding_on(Sides::VERTICAL, Space::S3)
        .radius(Radius::LG)
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(if any { theme.accent_soft } else { theme.border })
        .background(if any {
            theme.accent_soft
        } else {
            theme.surface
        })
        .child(checkbox)
        .child(
            Stack::block(&style(model))
                .id("servers-select-all-label")
                .test_selector(|| "servers-select-all-label".into())
                .flexible()
                .min_width(Length::ZERO)
                .padding_on(Sides::LEFT, Space::S2)
                .when(any, |label| {
                    label.text_style(TextStyle::default().weight(FontWeight::MEDIUM))
                })
                .when(!any, |label| {
                    label
                        .text_paint(Paint::FgMuted)
                        .cursor(Cursor::PointingHand)
                        .on_click(cx.listener(|model, _, _, cx| model.tick_all_servers(cx)))
                })
                .child(if any {
                    tr!("%lld selected", selected.len())
                } else {
                    select_all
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
                controls::Button::new(
                    &model.style(),
                    "settings-button-servers-move",
                    &tr!("Move to Group…"),
                )
                .on_activate(cx.listener(|model, _, window, cx| {
                    let position = window.mouse_position();
                    model.open_move_menu(Servers::Selected, position, window, cx);
                }))
                .test_selector(|| "servers-move".into()),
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
        .align(Align::Center)
        .gap(Space::S6)
        .padding(Space::S9)
        .child(IconGlyph::new(Icon::Network, m.icon_xxl(), theme.fg_muted))
        .child(
            Stack::block(&style(model))
                .text_style(TextStyle::default().weight(FontWeight::SEMIBOLD))
                .child(accessibility::label("servers-empty-title", title)),
        )
        .child(
            Stack::block(&style(model))
                .text_paint(Paint::FgMuted)
                .text_style(TextStyle::default().align(muxy_ui::TextAlign::Center))
                .child(accessibility::label(
                    "servers-empty-description",
                    description,
                )),
        )
        .when(none, |empty| {
            empty.child(
                controls::Button::new(
                    &model.style(),
                    "settings-button-servers-empty-add",
                    &tr!("Add Server…"),
                )
                .on_activate(cx.listener(|model, _, _, cx| model.open_server_form(None, cx))),
            )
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
    Stack::new(&style(model))
        .direction(Direction::Column)
        .gap(Space::S4)
        .child(heading(section, model, cx))
        .child(card(model).clip(true).children(rows))
        .into_any_element()
}

fn heading(section: &Section<'_>, model: &AppModel, cx: &Context<AppModel>) -> AnyElement {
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
    Stack::new(&style(model))
        .align(Align::Center)
        .id(SharedString::from(format!("servers-group-{key}")))
        .test_selector({
            let key = key.clone();
            move || format!("servers-group-{key}")
        })
        .gap(Space::S4)
        .on_press(
            MouseButton::Right,
            cx.listener(move |model, event: &PressInfo, window, cx| {
                model.open_group_menu(menu_name.as_deref(), event.position, window, cx);
                cx.stop_propagation();
            }),
        )
        .child(
            Stack::block(&style(model))
                .min_width(Length::ZERO)
                .truncate()
                .text_style(TextStyle::EMPHASIS.weight(FontWeight::SEMIBOLD))
                .child(accessibility::label(
                    SharedString::from(format!("servers-group-title-{key}")),
                    title.clone(),
                )),
        )
        .child(
            Stack::block(&style(model))
                .fixed()
                .text_style(TextStyle::FOOTNOTE)
                .text_paint(Paint::FgMuted)
                .child(section.members.len().to_string()),
        )
        .child(accessibility::action(
            &style(model),
            format!("servers-group-actions-{key}"),
            tr!("Actions for %@", &title),
            cx.listener(
                move |model, position: &runtime::Point<runtime::Pixels>, window, cx| {
                    model.open_group_menu(hidden_name.as_deref(), *position, window, cx);
                },
            ),
        ))
        .child(Spacer::new(&style(model)))
        .child(
            Stack::new(&style(model))
                .align(Align::Center)
                .fixed()
                .gap(Space::S2)
                .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    controls::Button::new(
                        &model.style(),
                        format!("settings-button-servers-group-connect-{key}"),
                        &connect,
                    )
                    .named(&connect_name)
                    .enabled(!section.whole.is_empty())
                    .on_activate(cx.listener(move |model, _, window, cx| {
                        let position = window.mouse_position();
                        model.perform_server_menu(servers, action, position, window, cx);
                    })),
                )
                .child(icon_button(
                    format!("servers-group-more-{key}"),
                    Icon::More,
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
    let id = server.entry.id;
    let group = SharedString::from(format!("servers-row-{id}"));
    Stack::new(&style(model))
        .id(group.clone())
        .role(Role::Group)
        .label(server.entry.name.clone())
        .description(format!(
            "{}, {}",
            status_label(server),
            server.entry.destination()
        ))
        .group(group.clone())
        .test_selector(move || format!("servers-row-{id}"))
        .align(Align::Start)
        .gap(Space::S5)
        .padding_on(Sides::HORIZONTAL, Space::S6)
        .padding_on(Sides::VERTICAL, Space::S5)
        .when(!first, |row| {
            row.border_width(Sides::TOP, BorderWidth::Hairline)
                .border_paint(Paint::Border)
        })
        .on_press(
            MouseButton::Right,
            cx.listener(move |model, event: &PressInfo, window, cx| {
                model.open_server_menu(id, true, event.position, window, cx);
                cx.stop_propagation();
            }),
        )
        .child(
            Stack::new(&style(model))
                .align(Align::Center)
                .fixed()
                .height(m.control_small())
                .gap(Space::S5)
                .child(
                    controls::Checkbox::new(
                        &model.style(),
                        format!("checkbox-server-{id}"),
                        &tr!("Select %@", server.entry.name.as_str()),
                        selected,
                    )
                    .on_activate(cx.listener(move |model, event: &ClickInfo, _, cx| {
                        model.tick_server(id, event.modifiers.shift, cx);
                    }))
                    .size(m.icon_lg()),
                )
                .child(dot(status_color(server, model), model)),
        )
        .child(row_text(server, model))
        .child(row_actions(id, &server.entry.name, group, model, cx))
        .child(accessibility::action(
            &style(model),
            format!("servers-actions-{id}"),
            tr!("Actions for %@", server.entry.name.as_str()),
            cx.listener(
                move |model, position: &runtime::Point<runtime::Pixels>, window, cx| {
                    model.open_server_menu(id, true, *position, window, cx);
                },
            ),
        ))
        .into_any_element()
}

fn row_text(server: &RemoteServer, model: &AppModel) -> AnyElement {
    let m = model.servers_page.metrics;
    let error = super::remote_servers::install_error(server);
    let note = super::remote_servers::install_note(server, model);
    Stack::new(&style(model))
        .direction(Direction::Column)
        .flexible()
        .min_width(Length::ZERO)
        .gap(Space::S1)
        .child(
            Stack::new(&style(model))
                .align(Align::Center)
                .height(m.control_small())
                .gap(Space::S4)
                .child(
                    Stack::block(&style(model))
                        .min_width(Length::ZERO)
                        .truncate()
                        .text_style(TextStyle::default().weight(FontWeight::SEMIBOLD))
                        .child(server.entry.name.clone()),
                )
                .child(badge(server, model)),
        )
        .child(
            Stack::block(&style(model))
                .truncate()
                .text_style(TextStyle::FOOTNOTE)
                .text_paint(Paint::FgMuted)
                .child(server.entry.destination().to_owned()),
        )
        .children(error.map(|error| {
            Stack::block(&style(model))
                .id(SharedString::from(format!(
                    "servers-row-error-{}",
                    server.entry.id
                )))
                .text_style(TextStyle::FOOTNOTE)
                .text_paint(Paint::Danger)
                .line_clamp(2)
                .label(error.clone())
                .live_region(LiveRegion::Assertive)
                .child(error)
        }))
        .children(note.map(|(note, color)| {
            Stack::block(&style(model))
                .text_style(TextStyle::FOOTNOTE)
                .text_paint(color)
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
    Stack::new(&style(model))
        .align(Align::Center)
        .test_selector(move || format!("servers-row-actions-{id}"))
        .fixed()
        .gap(Space::S1)
        .opacity(0.0)
        .group_hover(group, |style| style.opacity(1.0))
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
            Icon::More,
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
