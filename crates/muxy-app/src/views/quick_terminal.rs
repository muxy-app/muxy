use crate::l10n::tr;
use crate::model::AppModel;
use crate::model::capabilities::service_error;
use crate::views::disconnected::PaneNotice;
use crate::views::terminal::pane::TerminalPane;
use muxy_app_core::ServerId;
use muxy_core::capability::Feature;
use muxy_ui::accessibility;
use muxy_ui::activity::{LampSize, lamp};
use muxy_ui::drop_down_panel::{DropDownPanel, DropDownPanelConfiguration, EffectiveAppearance};
use muxy_ui::icon::Icon;
use muxy_ui::menu::{FlatMenu, Host, Item, List, Popup};
use muxy_ui::panel::PaneHeader;
use muxy_ui::runtime::{
    self, AnyElement, App, Color, Context, Entity, FluentBuilder, FontWeight, IntoElement,
    MouseButton, Render, Role, Subscription, WeakEntity, Window,
};
use muxy_ui::theme::{Metrics, Theme};
use muxy_ui::{
    Align, Direction, Identified, Justify, Length, Paint, Radius, Sides, Space, Stack, TextStyle,
};
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Copy)]
pub(crate) enum BridgeAction {
    Close,
    OpenSettings,
    TogglePin,
    ToggleDetach,
}

pub(crate) struct QuickTerminalViewModel {
    pub configuration: DropDownPanelConfiguration,
    pub appearance: EffectiveAppearance,
    pub theme: Rc<Theme>,
    pub metrics: Metrics,
    pub status: String,
    pub lamp: Color,
    pub server: String,
    pub shortcut: String,
    pub pinned: bool,
    pub detached: bool,
}

#[derive(Clone, Copy)]
enum MenuAction {
    Copy,
    Paste,
    SelectAll,
    SelectOutput,
}

pub(crate) struct QuickTerminalView {
    panel: Result<DropDownPanel, String>,
    owner: WeakEntity<AppModel>,
    terminal: Option<Entity<TerminalPane>>,
    model: QuickTerminalViewModel,
    visible: bool,
    pub(crate) confirm_close: bool,
    closing_program: String,
    menu: Option<FlatMenu<MenuAction>>,
    menu_from_keyboard: bool,
    menu_focus: runtime::FocusHandle,
    confirmation_focus: runtime::FocusHandle,
    _activation_subscription: Subscription,
    _bounds_subscription: Subscription,
}

fn hide_for_activation_change(visible: bool, pinned: bool, active: bool) -> bool {
    visible && !pinned && !active
}

fn set_window_appearance(window: &mut Window, appearance: EffectiveAppearance) {
    window.set_background_appearance(appearance.background);
}

impl QuickTerminalView {
    pub(crate) fn new(
        owner: WeakEntity<AppModel>,
        model: QuickTerminalViewModel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        set_window_appearance(window, model.appearance);
        let activation_subscription = cx.observe_window_activation(window, |view, window, cx| {
            let active = view.panel.as_ref().map_or_else(
                |_| window.is_window_active(),
                |panel| panel.is_active(window),
            );
            let owner = view.owner.clone();
            cx.defer(move |cx| {
                let _ = owner.update(cx, |model, cx| {
                    model.quick_terminal_focus_changed(active, cx);
                });
            });
            if hide_for_activation_change(
                view.visible,
                view.model.pinned || view.model.detached,
                active,
            ) {
                view.visible = false;
                let owner = view.owner.clone();
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |model, cx| model.hide_quick_terminal(false, cx));
                });
            } else if view.visible
                && !active
                && let Ok(panel) = &mut view.panel
            {
                panel.forget_previous_focus();
            }
        });
        let panel = DropDownPanel::configure(window)
            .map_err(|error| service_error(Feature::QuickTerminal, error));
        let bounds_subscription = cx.observe_window_bounds(window, |view, _, cx| {
            if let Ok(panel) = &view.panel {
                panel.sync_bounds(view.visible);
                if view.model.detached
                    && view.visible
                    && let Some(placement) = panel.placement()
                {
                    let owner = view.owner.clone();
                    cx.defer(move |cx| {
                        let _ = owner.update(cx, |model, cx| {
                            model.quick_terminal_placed(placement, cx);
                        });
                    });
                }
            }
        });
        Self {
            panel,
            owner,
            terminal: None,
            model,
            visible: false,
            confirm_close: false,
            closing_program: String::new(),
            menu: None,
            menu_from_keyboard: false,
            menu_focus: cx.focus_handle(),
            confirmation_focus: cx.focus_handle(),
            _activation_subscription: activation_subscription,
            _bounds_subscription: bounds_subscription,
        }
    }

    pub(crate) fn update_model(
        &mut self,
        model: QuickTerminalViewModel,
        terminal: Option<Entity<TerminalPane>>,
        window: &mut Window,
    ) {
        set_window_appearance(window, model.appearance);
        if let Ok(panel) = &mut self.panel {
            panel.set_pinned(model.pinned);
        }
        self.model = model;
        self.terminal = terminal;
    }

    pub(crate) fn placement(&self) -> Option<muxy_ui::drop_down_panel::PanelPlacement> {
        self.panel.as_ref().ok().and_then(DropDownPanel::placement)
    }

    fn begin_drag(&self) {
        if self.model.detached
            && let Ok(panel) = &self.panel
        {
            panel.begin_drag();
        }
    }

    pub(crate) fn prepare(
        &mut self,
        configuration: DropDownPanelConfiguration,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.model.configuration = configuration;
        let panel = self.panel.as_mut().map_err(|error| error.clone())?;
        panel.prepare(self.model.configuration, window)?;
        if self.model.detached && !panel.is_detached() {
            self.update_owner(AppModel::quick_terminal_docked, cx);
        }
        Ok(())
    }

    fn update_owner(
        &self,
        action: fn(&mut AppModel, &mut Context<AppModel>),
        cx: &mut Context<Self>,
    ) {
        let owner = self.owner.clone();
        cx.defer(move |cx| {
            let _ = owner.update(cx, action);
        });
    }

    pub(crate) fn show_close_confirmation(
        &mut self,
        program: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.confirm_close = true;
        self.closing_program = program;
        self.menu = None;
        self.confirmation_focus.focus(window, cx);
        if let Some(terminal) = &self.terminal {
            terminal.update(cx, |pane, cx| pane.set_focused(false, cx));
        }
        cx.notify();
    }

    pub(crate) fn open_menu(
        &mut self,
        position: runtime::Point<runtime::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = vec![
            Item::action(tr!("Copy"), MenuAction::Copy),
            Item::action(tr!("Paste"), MenuAction::Paste),
            Item::action(tr!("Select All"), MenuAction::SelectAll),
            Item::action(tr!("Select Command Output"), MenuAction::SelectOutput),
        ];
        self.menu = Some(FlatMenu::new(items, position).highlight_first());
        self.menu_from_keyboard = false;
        self.menu_focus.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn focus_terminal(&self, window: &mut Window, cx: &mut App) {
        if let Some(terminal) = &self.terminal {
            terminal.update(cx, |pane, cx| {
                pane.set_focused(true, cx);
                pane.focus.focus(window, cx);
            });
        }
    }

    pub(crate) fn begin_show(&mut self, duration: Duration, window: &mut Window, _cx: &mut App) {
        self.visible = true;
        if let Ok(panel) = &mut self.panel {
            panel.show(duration);
            return;
        }
        window.activate_window();
    }

    pub(crate) fn begin_hide(&mut self, duration: Duration, _window: &mut Window) {
        self.visible = false;
        self.confirm_close = false;
        self.menu = None;
        if let Ok(panel) = &mut self.panel {
            panel.begin_hide(duration);
        }
    }

    pub(crate) fn finish_hide(&mut self, restores_focus: bool) {
        if let Ok(panel) = &mut self.panel {
            panel.finish_hide(restores_focus);
        }
    }
}

impl Render for QuickTerminalView {
    #[allow(
        clippy::too_many_lines,
        reason = "Declarative panel layout and terminal action wiring"
    )]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.model.metrics.apply_to_window(window);
        let terminal = self.terminal.clone();
        if let Some(terminal) = &terminal {
            let visible = self.visible && !self.confirm_close && self.menu.is_none();
            terminal.update(cx, |pane, cx| pane.set_native_visible(visible, cx));
        }
        let menu = self.render_menu(window, cx);
        let style = &muxy_ui::Style::new(self.model.theme.clone(), self.model.metrics);
        let notice = terminal.as_ref().and_then(|terminal| {
            PaneNotice::of(&"quick", terminal.read(cx), self.model.server.clone(), true)
        });
        let notice = notice.map(|notice| {
            let closes = notice.closes();
            notice
                .render(
                    style,
                    cx.listener(move |view, _, window, cx| {
                        if closes {
                            view.update_owner(AppModel::request_close_quick_terminal, cx);
                        } else {
                            view.update_owner(
                                |model, cx| model.connect_server(ServerId::local(), cx),
                                cx,
                            );
                            view.focus_terminal(window, cx);
                        }
                    }),
                )
                .on_press(
                    MouseButton::Left,
                    cx.listener(|view, _, window, cx| view.focus_terminal(window, cx)),
                )
        });
        let accessibility_nodes = window
            .is_a11y_active()
            .then(|| accessibility_nodes(style, &self.model.status))
            .into_iter()
            .flatten();
        let pinned = self.model.pinned;
        let detached = self.model.detached;
        let owner_shortcut = self.owner.clone();
        let status = self.model.status.clone();
        let shortcut = self.model.shortcut.clone();
        let theme = self.model.theme.clone();
        let mut bridge_background = theme.bg;
        bridge_background.a = f32::from(self.model.appearance.tint_alpha_percent) / 100.0;
        let bridge = PaneHeader {
            background: bridge_background,
            foreground: theme.fg,
        };
        let owner = self.owner.clone();
        let button = |id: &'static str, tooltip, name, icon, action| {
            let owner = owner.clone();
            let selected = match action {
                BridgeAction::TogglePin => pinned,
                BridgeAction::ToggleDetach => detached,
                _ => false,
            };
            bridge
                .action(style, id, name, icon, selected)
                .accessibility_id(id)
                .tooltip(tooltip)
                .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_accessible_click(move |_, _, cx| dispatch_bridge_action(&owner, action, cx))
        };
        Stack::new(style)
            .direction(Direction::Column)
            .key_context(if self.confirm_close {
                crate::shortcuts::QUICK_TERMINAL_CONFIRMATION
            } else {
                crate::shortcuts::QUICK_TERMINAL
            })
            .on_action(cx.listener(
                |view, _: &crate::views::workspace::ShowPaneMenu, window, cx| {
                    if !view.confirm_close
                        && let Some(pane) = &view.terminal
                    {
                        let position = pane.read(cx).below_cursor().unwrap_or_default();
                        view.open_menu(position, window, cx);
                        view.menu_from_keyboard = true;
                    }
                },
            ))
            .on_action(
                cx.listener(|view, _: &crate::views::workspace::CloseTab, _, cx| {
                    view.update_owner(AppModel::request_close_quick_terminal, cx);
                }),
            )
            .on_action(
                cx.listener(|view, _: &crate::views::workspace::ClosePane, _, cx| {
                    view.update_owner(AppModel::request_close_quick_terminal, cx);
                }),
            )
            .on_action(
                cx.listener(|view, _: &crate::views::workspace::Find, window, cx| {
                    let theme = view.model.theme.clone();
                    let metrics = view.model.metrics;
                    if let Some(terminal) = &view.terminal {
                        terminal.update(cx, |pane, cx| {
                            pane.open_find(&theme, metrics, window, cx);
                        });
                    }
                }),
            )
            .on_action(cx.listener(
                |view, _: &crate::views::workspace::InsertPath, window, cx| {
                    let theme = view.model.theme.clone();
                    let metrics = view.model.metrics;
                    if let Some(terminal) = &view.terminal {
                        terminal.update(cx, |pane, cx| {
                            pane.open_insert_path(&theme, metrics, window, cx);
                        });
                    }
                },
            ))
            .on_action(
                cx.listener(|view, _: &crate::views::workspace::FindNext, _, cx| {
                    if let Some(terminal) = &view.terminal {
                        terminal.update(cx, |pane, cx| {
                            pane.step_find(false, cx);
                        });
                    }
                }),
            )
            .on_action(
                cx.listener(|view, _: &crate::views::workspace::FindPrevious, _, cx| {
                    if let Some(terminal) = &view.terminal {
                        terminal.update(cx, |pane, cx| {
                            pane.step_find(true, cx);
                        });
                    }
                }),
            )
            .on_action(
                cx.listener(|view, _: &crate::views::workspace::PreviousPrompt, _, cx| {
                    if let Some(terminal) = &view.terminal {
                        terminal.update(cx, |pane, cx| {
                            pane.jump_prompt(true, cx);
                        });
                    }
                }),
            )
            .on_action(
                cx.listener(|view, _: &crate::views::workspace::NextPrompt, _, cx| {
                    if let Some(terminal) = &view.terminal {
                        terminal.update(cx, |pane, cx| {
                            pane.jump_prompt(false, cx);
                        });
                    }
                }),
            )
            .on_action(cx.listener(
                |view, _: &crate::views::workspace::SelectCommandOutput, _, cx| {
                    if let Some(terminal) = &view.terminal {
                        terminal.update(cx, |pane, cx| {
                            pane.select_command_output(None, cx);
                        });
                    }
                },
            ))
            .on_action(cx.listener(
                |view, _: &crate::views::workspace::IncreaseFontSize, _, cx| {
                    if let Some(terminal) = &view.terminal {
                        terminal.update(cx, |pane, cx| {
                            pane.terminal.zoom(1.0);
                            cx.notify();
                        });
                    }
                },
            ))
            .on_action(cx.listener(
                |view, _: &crate::views::workspace::DecreaseFontSize, _, cx| {
                    if let Some(terminal) = &view.terminal {
                        terminal.update(cx, |pane, cx| {
                            pane.terminal.zoom(-1.0);
                            cx.notify();
                        });
                    }
                },
            ))
            .on_action(
                cx.listener(|view, _: &crate::views::workspace::OpenSettings, _, cx| {
                    view.update_owner(AppModel::open_quick_terminal_settings, cx);
                }),
            )
            .on_action(
                cx.listener(|view, _: &crate::views::workspace::Quit, _, cx| {
                    view.update_owner(AppModel::quit, cx);
                }),
            )
            .on_action(cx.listener(
                |view, _: &crate::views::workspace::EndAllSessionsAndQuit, _, cx| {
                    view.update_owner(
                        |model, cx| {
                            model.hide_quick_terminal(false, cx);
                            model.in_main_window(AppModel::end_all_and_quit, cx);
                        },
                        cx,
                    );
                },
            ))
            .relative()
            .fill()
            .clip(true)
            .radius(Radius::scaled(20.0))
            .child(
                Stack::new(style)
                    .align(Align::Center)
                    .height(Length::scaled(34.0))
                    .fixed()
                    .gap(Space::S4)
                    .padding_on(Sides::HORIZONTAL, Space::S5)
                    .background(bridge_background)
                    .on_press(
                        MouseButton::Left,
                        cx.listener(|view, _: &muxy_ui::PressInfo, _, _| {
                            view.begin_drag();
                        }),
                    )
                    .child(lamp(style, LampSize::ExtraSmall, self.model.lamp))
                    .child(
                        Stack::block(style)
                            .text_style(TextStyle::BODY.weight(FontWeight::SEMIBOLD))
                            .text_paint(Paint::Fg)
                            .child(tr!("Quick Terminal")),
                    )
                    .child(
                        Stack::block(style)
                            .flexible()
                            .clip(true)
                            .ellipsis()
                            .text_style(TextStyle::FOOTNOTE.weight(FontWeight::MEDIUM))
                            .text_paint(Paint::FgMuted)
                            .child(status),
                    )
                    .child(bridge_header_button(
                        "quick-terminal-shortcut",
                        shortcut,
                        owner_shortcut,
                        bridge,
                        style,
                    ))
                    .child(button(
                        "quick-terminal-settings",
                        tr!("Settings"),
                        tr!("Open Quick Terminal settings"),
                        Icon::Settings,
                        BridgeAction::OpenSettings,
                    ))
                    .children(DropDownPanel::DETACHABLE.then(|| {
                        button(
                            "quick-terminal-detach",
                            if detached {
                                tr!("Attach")
                            } else {
                                tr!("Detach")
                            },
                            if detached {
                                tr!("Attach Quick Terminal to the top of the screen")
                            } else {
                                tr!("Detach Quick Terminal to move and resize it")
                            },
                            Icon::External,
                            BridgeAction::ToggleDetach,
                        )
                        .selected(detached)
                    }))
                    .child(
                        button(
                            "quick-terminal-pin",
                            if pinned { tr!("Unpin") } else { tr!("Pin") },
                            if pinned {
                                tr!("Unpin Quick Terminal")
                            } else {
                                tr!("Pin Quick Terminal")
                            },
                            Icon::Pin,
                            BridgeAction::TogglePin,
                        )
                        .selected(pinned),
                    )
                    .child(button(
                        "quick-terminal-close",
                        tr!("Close"),
                        tr!("Close Quick Terminal"),
                        Icon::X,
                        BridgeAction::Close,
                    )),
            )
            .child(
                Stack::block(style)
                    .relative()
                    .flexible()
                    .min_height(Length::ZERO)
                    .clip(true)
                    .children(terminal)
                    .children(notice),
            )
            .children(accessibility_nodes)
            .children(menu)
            .when(self.confirm_close, |panel| {
                panel.child(confirmation_dialog(
                    &self.owner,
                    &self.confirmation_focus,
                    &self.closing_program,
                    style,
                    window,
                ))
            })
    }
}

fn bridge_header_button(
    id: &'static str,
    label: String,
    owner: WeakEntity<AppModel>,
    bridge: PaneHeader,
    style: &muxy_ui::Style,
) -> AnyElement {
    bridge
        .shortcut(style, id, label.clone())
        .accessibility_id(id)
        .label(tr!("Quick Terminal shortcut"))
        .value_only(label)
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, _, cx| dispatch_bridge_action(&owner, BridgeAction::OpenSettings, cx))
        .into_any_element()
}

fn dispatch_bridge_action(owner: &WeakEntity<AppModel>, action: BridgeAction, cx: &mut App) {
    let owner = owner.clone();
    cx.defer(move |cx| {
        let _ = owner.update(cx, |model, cx| match action {
            BridgeAction::Close => model.hide_quick_terminal(true, cx),
            BridgeAction::OpenSettings => model.open_quick_terminal_settings(cx),
            BridgeAction::TogglePin => model.toggle_quick_terminal_pin(cx),
            BridgeAction::ToggleDetach => model.toggle_quick_terminal_detach(cx),
        });
    });
}

fn accessibility_nodes(
    style: &muxy_ui::Style,
    status: &str,
) -> impl Iterator<Item = Stack<Identified>> {
    [
        Stack::block(style)
            .id("quick-terminal")
            .role(Role::Group)
            .accessibility_id("quick-terminal")
            .label(tr!("Quick Terminal").to_string())
            .value_only(String::new())
            .absolute()
            .inset(Sides::ALL, Length::ZERO),
        Stack::block(style)
            .id("quick-terminal-status")
            .role(Role::Status)
            .accessibility_id("quick-terminal-status")
            .label(tr!("Quick Terminal status").to_string())
            .value_only(status.to_owned())
            .absolute()
            .inset(Sides::ALL, Length::ZERO),
    ]
    .into_iter()
}

fn confirmation_dialog(
    owner: &WeakEntity<AppModel>,
    focus: &runtime::FocusHandle,
    program: &str,
    style: &muxy_ui::Style,
    window: &Window,
) -> AnyElement {
    let popover = muxy_ui::popover::Popover::new(style);
    let title = tr!("Close the Quick Terminal?");
    let message = if program.is_empty() {
        tr!("A program is still running in the Quick Terminal. Closing it ends the program.")
    } else {
        tr!(
            "“%@” is still running in the Quick Terminal. Closing it ends the program.",
            program
        )
    };
    let cancel_owner = owner.clone();
    let return_owner = owner.clone();
    let cancel_click = owner.clone();
    let confirm_click = owner.clone();
    Stack::new(style)
        .align(Align::Center)
        .contain_focus(focus)
        .on_action(move |_: &muxy_ui::picker::Dismiss, _, cx| {
            resolve_confirmation(&cancel_owner, false, cx);
        })
        .on_action(move |_: &muxy_ui::picker::Confirm, _, cx| {
            if !cfg!(target_os = "macos") {
                resolve_confirmation(&return_owner, false, cx);
            }
        })
        .absolute()
        .inset(Sides::ALL, Length::ZERO)
        .justify(Justify::Center)
        .occlude(true)
        .background(muxy_ui::popover::modal_backdrop(&style.theme))
        .child(
            popover
                .modal_frame(
                    window.viewport_size(),
                    "quick-terminal-confirmation",
                    title.clone(),
                    Length::scaled(420.0),
                )
                .child(
                    popover
                        .modal_body("quick-terminal-confirmation-body")
                        .child(popover.modal_title(title))
                        .child(
                            Stack::block(style)
                                .text_style(TextStyle::HEADLINE)
                                .text_paint(Paint::FgMuted)
                                .child(accessibility::label(
                                    "quick-terminal-confirm-message",
                                    message,
                                )),
                        ),
                )
                .child(
                    popover
                        .pinned_footer()
                        .child(
                            muxy_ui::controls::Button::new(
                                style,
                                "settings-button-quick-terminal-confirm-cancel",
                                &tr!("Cancel"),
                            )
                            .on_activate(move |_, _, cx| {
                                resolve_confirmation(&cancel_click, false, cx);
                            }),
                        )
                        .child(
                            muxy_ui::controls::Button::new(
                                style,
                                "settings-button-quick-terminal-confirm-approve",
                                &tr!("Close and End Program"),
                            )
                            .kind(muxy_ui::controls::ButtonKind::Danger)
                            .on_activate(move |_, _, cx| {
                                resolve_confirmation(&confirm_click, true, cx);
                            }),
                        ),
                ),
        )
        .into_any_element()
}

impl Host<MenuAction, false> for QuickTerminalView {
    fn menu(&mut self) -> Option<&mut FlatMenu<MenuAction>> {
        self.menu.as_mut()
    }

    fn finish(&mut self, command: Option<MenuAction>, window: &mut Window, cx: &mut Context<Self>) {
        let position = self
            .menu
            .take()
            .map(|menu| menu.position)
            .filter(|_| !self.menu_from_keyboard);
        if let (Some(action), Some(terminal)) = (command, &self.terminal) {
            terminal.update(cx, |pane, cx| match action {
                MenuAction::Copy => pane.copy_selection(cx),
                MenuAction::Paste => pane.paste_clipboard(cx),
                MenuAction::SelectAll => pane.select_all(cx),
                MenuAction::SelectOutput => pane.select_command_output(position, cx),
            });
        }
        self.focus_terminal(window, cx);
        cx.notify();
    }
}

impl QuickTerminalView {
    fn render_menu(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let popup = Popup {
            theme: &self.model.theme,
            metrics: self.model.metrics,
            focus: &self.menu_focus,
        };
        Some(
            popup
                .list(
                    self.menu.as_ref()?,
                    List::Pointer("quick-context-menu"),
                    window,
                    cx,
                    |_, label, row| row.child(label),
                )
                .into_any_element(),
        )
    }
}

fn resolve_confirmation(owner: &WeakEntity<AppModel>, approved: bool, cx: &mut App) {
    let owner = owner.clone();
    cx.defer(move |cx| {
        let _ = owner.update(cx, |model, cx| {
            if approved {
                model.close_quick_terminal(cx);
            } else {
                model.quick.closing = None;
                if let Some(panel) = model.quick.panel {
                    let _ = panel.update(cx, |view, window, cx| {
                        view.confirm_close = false;
                        view.focus_terminal(window, cx);
                        cx.notify();
                    });
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::hide_for_activation_change;

    #[cfg(target_os = "macos")]
    #[muxy_ui::test]
    fn accessibility_clients_read_the_panel_status(cx: &mut muxy_ui::runtime::TestAppContext) {
        use crate::model::tests::{accessibility_tree, connect_local, launch, stub_boot};
        let (boot, _requests) = stub_boot(muxy_app_core::AppState::bootstrap().unwrap());
        let (model, cx) = launch(boot, cx);
        model.update(cx, |model, cx| {
            model.settings.quick_terminal.enabled = true;
            model.toggle_quick_terminal(cx);
            model.toggle_quick_terminal(cx);
        });
        cx.run_until_parked();
        let panel = model.read_with(cx, |model, _| model.quick.panel.unwrap());
        let mut panel_cx = muxy_ui::runtime::VisualTestContext::from_window(panel.into(), cx);
        panel_cx.simulate_accessibility_activation();
        let mut status = || {
            let tree = accessibility_tree(&mut panel_cx);
            let nodes = tree["nodes"].as_object().unwrap();
            let status = nodes
                .values()
                .find(|node| node["aria"]["role"] == "Status")
                .unwrap();
            status["aria"]["value"].as_str().unwrap().to_owned()
        };
        let before = status();
        model.update(cx, |model, cx| {
            connect_local(model, cx);
            model.refresh_quick_terminal(cx);
        });
        assert_ne!(before, status());
    }

    #[test]
    fn losing_focus_hides_only_an_unpinned_visible_panel() {
        assert!(hide_for_activation_change(true, false, false));
        assert!(!hide_for_activation_change(true, true, false));
        assert!(!hide_for_activation_change(true, false, true));
        assert!(!hide_for_activation_change(false, false, false));
    }
}
