use crate::l10n::tr;
use crate::model::AppModel;
use crate::model::capabilities::service_error;
use crate::views::terminal::pane::TerminalPane;
use muxy_core::capability::Feature;
use muxy_ui::accessibility;
use muxy_ui::controls::{Glyph, IconButton};
use muxy_ui::drop_down_panel::{DropDownPanel, DropDownPanelConfiguration, EffectiveAppearance};
use muxy_ui::icon::Icon;
use muxy_ui::menu::{FlatMenu, Host, Item, List, Popup};
use muxy_ui::runtime::{
    self, AnyElement, App, Color, Context, Entity, FluentBuilder, FontWeight, IntoElement, Render,
    Role, Subscription, WeakEntity, Window,
};
use muxy_ui::theme::{Metrics, Theme};
use muxy_ui::{
    Align, Cursor, Direction, Identified, Justify, Length, Paint, Radius, Sides, Space, Stack,
    TextStyle,
};
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Copy)]
pub(crate) enum BridgeAction {
    Close,
    OpenSettings,
    TogglePin,
}

pub(crate) struct QuickTerminalViewModel {
    pub configuration: DropDownPanelConfiguration,
    pub appearance: EffectiveAppearance,
    pub theme: Rc<Theme>,
    pub metrics: Metrics,
    pub status: String,
    pub shortcut: String,
    pub pinned: bool,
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
    menu: Option<FlatMenu<MenuAction>>,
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
            if hide_for_activation_change(view.visible, view.model.pinned, active) {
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
        let bounds_subscription = cx.observe_window_bounds(window, |view, _, _| {
            if let Ok(panel) = &view.panel {
                panel.sync_bounds(view.visible);
            }
        });
        Self {
            panel,
            owner,
            terminal: None,
            model,
            visible: false,
            confirm_close: false,
            menu: None,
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

    pub(crate) fn prepare(&mut self, window: &mut Window) -> Result<(), String> {
        self.panel
            .as_mut()
            .map_err(|error| error.clone())?
            .prepare(self.model.configuration, window)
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

    pub(crate) fn show_close_confirmation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_close = true;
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
        let accessibility_nodes = window
            .is_a11y_active()
            .then(|| accessibility_nodes(style, &self.model.status))
            .into_iter()
            .flatten();
        let owner_settings = self.owner.clone();
        let owner_close = self.owner.clone();
        let owner_pin = self.owner.clone();
        let pinned = self.model.pinned;
        let owner_shortcut = self.owner.clone();
        let status = self.model.status.clone();
        let shortcut = self.model.shortcut.clone();
        let theme = self.model.theme.clone();
        let mut bridge_background = theme.bg;
        bridge_background.a = f32::from(self.model.appearance.tint_alpha_percent) / 100.0;
        let bridge_foreground = theme.fg;
        let bridge_muted = theme.fg_alpha(0.58);
        let bridge_control = theme.fg_alpha(0.1);
        let ready = theme.diff_add;
        Stack::new(style)
            .direction(Direction::Column)
            .key_context(if self.confirm_close {
                crate::shortcuts::QUICK_TERMINAL_CONFIRMATION
            } else {
                crate::shortcuts::QUICK_TERMINAL
            })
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
                    view.update_owner(AppModel::end_all_and_quit, cx);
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
                    .child(
                        Stack::block(style)
                            .size(Length::scaled(6.0))
                            .radius(Radius::FULL)
                            .background(ready),
                    )
                    .child(
                        Stack::block(style)
                            .text_style(TextStyle::BODY.weight(FontWeight::SEMIBOLD))
                            .text_paint(bridge_foreground)
                            .child(tr!("Quick Terminal")),
                    )
                    .child(
                        Stack::block(style)
                            .flexible()
                            .clip(true)
                            .ellipsis()
                            .text_style(TextStyle::FOOTNOTE.weight(FontWeight::MEDIUM))
                            .text_paint(bridge_muted)
                            .child(status),
                    )
                    .child(bridge_header_button(
                        "quick-terminal-shortcut",
                        shortcut,
                        owner_shortcut,
                        style,
                        bridge_foreground,
                        bridge_muted,
                        bridge_control,
                    ))
                    .child(
                        IconButton::glyph(
                            style,
                            "quick-terminal-settings",
                            tr!("Settings"),
                            Glyph::new(Icon::Settings, Length::ICON_SM)
                                .colors(bridge_muted, bridge_foreground),
                            Length::CONTROL_MEDIUM,
                            None,
                        )
                        .label(tr!("Open Quick Terminal settings"))
                        .on_accessible_click(move |_, _, cx| {
                            dispatch_bridge_action(&owner_settings, BridgeAction::OpenSettings, cx);
                        }),
                    )
                    .child(
                        IconButton::glyph(
                            style,
                            "quick-terminal-pin",
                            if pinned { tr!("Unpin") } else { tr!("Pin") },
                            Glyph::new(Icon::Pin, Length::ICON_SM).colors(
                                if pinned {
                                    bridge_foreground
                                } else {
                                    bridge_muted
                                },
                                bridge_foreground,
                            ),
                            Length::CONTROL_MEDIUM,
                            None,
                        )
                        .label(if pinned {
                            tr!("Unpin Quick Terminal")
                        } else {
                            tr!("Pin Quick Terminal")
                        })
                        .selected(pinned)
                        .when(pinned, |button| {
                            button.background(bridge_control).radius(Radius::SM)
                        })
                        .on_accessible_click(move |_, _, cx| {
                            dispatch_bridge_action(&owner_pin, BridgeAction::TogglePin, cx);
                        }),
                    )
                    .child(
                        IconButton::glyph(
                            style,
                            "quick-terminal-close",
                            tr!("Close"),
                            Glyph::new(Icon::X, Length::ICON_SM)
                                .colors(bridge_muted, bridge_foreground),
                            Length::CONTROL_MEDIUM,
                            None,
                        )
                        .label(tr!("Close Quick Terminal"))
                        .on_accessible_click(move |_, _, cx| {
                            dispatch_bridge_action(&owner_close, BridgeAction::Close, cx);
                        }),
                    ),
            )
            .child(
                Stack::block(style)
                    .flexible()
                    .min_height(Length::ZERO)
                    .clip(true)
                    .children(terminal),
            )
            .children(accessibility_nodes)
            .children(menu)
            .when(self.confirm_close, |panel| {
                panel.child(confirmation_dialog(
                    &self.owner,
                    &self.confirmation_focus,
                    style,
                    window,
                ))
            })
    }
}

fn bridge_header_button(
    id: &'static str,
    label: impl Into<String>,
    owner: WeakEntity<AppModel>,
    style: &muxy_ui::Style,
    foreground: Color,
    muted: Color,
    background: Color,
) -> AnyElement {
    let label = label.into();
    Stack::new(style)
        .align(Align::Center)
        .id(id)
        .role(Role::Button)
        .accessibility_id(id)
        .label(tr!("Quick Terminal shortcut"))
        .value_only(label.clone())
        .height(style.metrics.control_small())
        .padding_on(Sides::HORIZONTAL, Space::S4)
        .radius(Radius::SM)
        .cursor(Cursor::PointingHand)
        .background(background)
        .text_style(TextStyle::CAPTION.weight(FontWeight::MEDIUM))
        .text_paint(muted)
        .hover(move |style| {
            let mut hover = foreground;
            hover.a = 0.16;
            style.background(hover).text_paint(foreground)
        })
        .on_click(move |_, _, cx| dispatch_bridge_action(&owner, BridgeAction::OpenSettings, cx))
        .child(label)
        .into_any_element()
}

fn dispatch_bridge_action(owner: &WeakEntity<AppModel>, action: BridgeAction, cx: &mut App) {
    let owner = owner.clone();
    cx.defer(move |cx| {
        let _ = owner.update(cx, |model, cx| match action {
            BridgeAction::Close => model.hide_quick_terminal(true, cx),
            BridgeAction::OpenSettings => model.open_quick_terminal_settings(cx),
            BridgeAction::TogglePin => model.toggle_quick_terminal_pin(cx),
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
    style: &muxy_ui::Style,
    window: &Window,
) -> AnyElement {
    let metrics = style.metrics;
    let cancel_owner = owner.clone();
    let confirm_owner = owner.clone();
    let cancel_click = owner.clone();
    let confirm_click = owner.clone();
    Stack::new(style)
        .align(Align::Center)
        .track_focus(focus)
        .on_action(move |_: &muxy_ui::picker::Dismiss, _, cx| {
            resolve_confirmation(&cancel_owner, false, cx);
        })
        .on_action(move |_: &muxy_ui::picker::Confirm, _, cx| {
            resolve_confirmation(&confirm_owner, true, cx);
        })
        .absolute()
        .inset(Sides::ALL, Length::ZERO)
        .justify(Justify::Center)
        .occlude(true)
        .background(Paint::Backdrop)
        .child(
            muxy_ui::popover::Popover::new(style)
                .modal(
                    window.viewport_size(),
                    "quick-terminal-confirmation",
                    tr!("Close active terminal?"),
                    metrics.scaled(420.0),
                )
                .child(
                    Stack::block(style)
                        .text_style(TextStyle::TITLE.weight(FontWeight::SEMIBOLD))
                        .child(tr!("Close active terminal?")),
                )
                .child(
                    Stack::block(style)
                        .text_style(TextStyle::BODY)
                        .text_paint(Paint::FgMuted)
                        .child(accessibility::label(
                            "quick-terminal-confirm-message",
                            tr!("A process is still running in this terminal."),
                        )),
                )
                .child(
                    Stack::new(style)
                        .justify(Justify::End)
                        .gap(Space::S4)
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
                                &tr!("Close"),
                            )
                            .kind(muxy_ui::controls::ButtonKind::Primary)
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
        let position = self.menu.take().map(|menu| menu.position);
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
