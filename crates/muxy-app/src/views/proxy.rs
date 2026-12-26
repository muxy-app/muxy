use muxy_app_core::settings::{DEFAULT_PROXY_BYPASS, ProxyKind, ProxySettings};
use muxy_ui::bars::StatusItem;
use muxy_ui::components::IconGlyph;
use muxy_ui::controls::{self, Choice};
use muxy_ui::form::Form;
use muxy_ui::icon::Icon;
use muxy_ui::popover::Popover;
use muxy_ui::runtime::{
    self, AnyElement, Context, Entity, FluentBuilder, Focusable, IntoElement, MouseButton, Role,
    SharedString, Subscription, Window, px,
};
use muxy_ui::text_input::TextInput;
use muxy_ui::{Length, Paint, Space, Spacer, Stack, TextStyle, accessibility};

use super::form;
use super::overlays::{Mark, Overlay, OverlayView, Placement};
use crate::l10n::{tr, tr_key};
use crate::model::AppModel;

pub(crate) struct ProxyForm {
    kind: ProxyKind,
    host: Entity<TextInput>,
    port: Entity<TextInput>,
    username: Entity<TextInput>,
    password: Entity<TextInput>,
    bypass: Entity<TextInput>,
    global: bool,
    error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl ProxyForm {
    fn submitted(&self, cx: &runtime::App) -> Result<ProxySettings, String> {
        let text = |input: &Entity<TextInput>| input.read(cx).text().trim().to_owned();
        let port = text(&self.port);
        let settings = ProxySettings {
            kind: self.kind,
            host: text(&self.host),
            port: port
                .parse()
                .map_err(|_| tr!("Enter a port from 1 to 65535").to_string())?,
            username: text(&self.username),
            password: self.password.read(cx).text().to_owned(),
            bypass: text(&self.bypass),
            global: self.global,
        };
        settings.validate().map_err(|_| {
            if settings.host.is_empty() || settings.host.contains(['/', '@', ' ']) {
                tr!("Enter the proxy's host name or address, without http://").to_string()
            } else if settings.port == 0 {
                tr!("Enter a port from 1 to 65535").to_string()
            } else if settings.username.is_empty() {
                tr!("Enter the user name for this password").to_string()
            } else {
                tr!("The proxy settings contain characters that can't be used").to_string()
            }
        })?;
        Ok(settings)
    }
}

pub(crate) fn control(
    model: &AppModel,
    labelled: bool,
    cx: &mut Context<AppModel>,
) -> impl IntoElement {
    let theme = &model.theme;
    let global = model.proxy.global();
    let label = if global {
        tr!("Proxy · On")
    } else {
        tr!("Proxy")
    };
    let glyph = |color| IconGlyph::new(Icon::Network, model.metrics.icon_xs(), color);
    let item = StatusItem::new(&model.style(), "proxy-status", label.clone())
        .anchor(model.proxy.anchor.clone())
        .when(labelled, |item| item.label(label.clone()))
        .when(!labelled, |item| item.tooltip(label))
        .gap(Space::scaled(5.0))
        .open(matches!(model.overlay, Some(Overlay::Proxy(_))))
        .on_activate(cx.listener(|model, _, window, cx| {
            model.toggle_proxy_popover(window, cx);
        }));
    if global {
        item.mark(glyph(theme.accent)).tone(Paint::Fg)
    } else {
        item.template(glyph(theme.fg))
    }
}

impl OverlayView for ProxyForm {
    fn render(
        &self,
        _: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        render(self, model, window, cx)
    }

    fn placement(&self, model: &AppModel) -> Placement {
        if model.appearance.status_bar_visible {
            Placement::Above(model.proxy.anchor.clone())
        } else {
            Placement::Modal
        }
    }

    fn marks_bounds(&self, model: &AppModel) -> bool {
        model.appearance.status_bar_visible
    }

    fn holds_typed_text(&self, _: &AppModel, cx: &runtime::App) -> bool {
        form::typed(
            &[
                &self.host,
                &self.port,
                &self.username,
                &self.password,
                &self.bypass,
            ],
            cx,
        )
    }
}

fn render(
    form: &ProxyForm,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let style = &model.style();
    let width = m
        .scaled(360.0)
        .min((window.viewport_size().width - px(16.0)).max(px(0.0)));
    let surface = Popover::new(style)
        .surface()
        .id("proxy-popover")
        .role(Role::Dialog)
        .accessibility_id("proxy-popover")
        .label(tr!("Proxy"))
        .test_selector(|| "proxy-popover".into())
        .key_context(form::menu_context());
    surface
        .contain_focus(&model.overlay_focus)
        .on_action(
            cx.listener(|model, _: &super::menu::DismissMenu, _, cx| model.dismiss_overlay(cx)),
        )
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .width(width)
        .max_height((window.viewport_size().height - m.status_bar_height() - px(16.0)).max(px(0.0)))
        .text_paint(Paint::Fg)
        .clip(true)
        .child(
            Popover::new(style)
                .title()
                .child(tr!("Proxy"))
                .child(super::overlays::close_button(style, "close-proxy", cx)),
        )
        .child(
            Popover::new(style)
                .scroll_body("proxy-popover-body")
                .child(fields(form, model, cx)),
        )
        .child(actions(model, cx))
        .into_any_element()
}

fn fields(form: &ProxyForm, model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let style = &model.style();
    let text = |id: &str, input: &Entity<TextInput>| {
        controls::TextField::new(style, id, input)
            .size(controls::ControlSize::Small)
            .into_any_element()
    };
    Popover::new(style)
        .body()
        .gap(Space::S6)
        .child(
            Form::new(style).labeled(
                &tr!("Type"),
                controls::segmented(
                    style,
                    controls::ControlSize::Small,
                    "proxy-kind",
                    &tr!("Type"),
                    &[Choice::new("http", "HTTP"), Choice::new("socks5", "SOCKS5")],
                    match form.kind {
                        ProxyKind::Http => "http",
                        ProxyKind::Socks5 => "socks5",
                    },
                    cx.listener(|model, selected: &SharedString, _, cx| {
                        model.set_proxy_form_kind(
                            if selected.as_ref() == "socks5" {
                                ProxyKind::Socks5
                            } else {
                                ProxyKind::Http
                            },
                            cx,
                        );
                    }),
                )
                .into_any_element(),
            ),
        )
        .child(
            Stack::new(style)
                .gap(Space::S4)
                .child(
                    Form::new(style)
                        .labeled(&tr!("Host"), text("proxy-host", &form.host))
                        .flexible(),
                )
                .child(
                    Form::new(style)
                        .labeled(&tr!("Port"), text("proxy-port", &form.port))
                        .width(Length::scaled(96.0)),
                ),
        )
        .child(
            Stack::new(style)
                .gap(Space::S4)
                .child(
                    Form::new(style)
                        .labeled(&tr!("User"), text("proxy-username", &form.username))
                        .flexible(),
                )
                .child(
                    Form::new(style)
                        .labeled(&tr!("Password"), text("proxy-password", &form.password))
                        .flexible(),
                ),
        )
        .child(Form::new(style).labeled(&tr!("No proxy for"), text("proxy-bypass", &form.bypass)))
        .child(Form::new(style).labeled_toggle(
            "settings-toggle-proxy-global",
            &tr!("Use for the whole app"),
            form.global,
            cx.listener(|model, _, _, cx| model.toggle_proxy_form_global(cx)),
        ))
        .children(notes(form, model))
}

fn notes(form: &ProxyForm, model: &AppModel) -> Vec<AnyElement> {
    let theme = &model.theme;
    let style = &model.style();
    let mut notes = vec![
        Stack::block(style)
            .text_style(TextStyle::FOOTNOTE)
            .text_paint(Paint::FgMuted)
            .child(accessibility::label(
                "proxy-scope",
                if form.global {
                    tr!(
                        "New terminals on this computer, Muxy's own downloads, and SSH to remote servers use the proxy. Terminals already running keep their settings."
                    )
                } else {
                    tr!(
                        "Right-click a terminal and choose Apply Proxy to use it there. The terminal restarts in the same folder."
                    )
                },
            ))
            .into_any_element(),
    ];
    if model.proxy_needs_newer_server() {
        let warning = tr!(
            "This computer's server is from an older Muxy and starts terminals without the proxy. Restart the server to update it."
        );
        notes.push(
            Form::new(style)
                .message("proxy-server-outdated", warning, theme.warning, false)
                .into_any_element(),
        );
    }
    if let Some(error) = form.error.clone().or_else(|| model.proxy.error.clone()) {
        notes.push(
            Form::new(style)
                .message("proxy-error", error, theme.danger, true)
                .into_any_element(),
        );
    }
    notes
}

fn actions(model: &AppModel, cx: &mut Context<AppModel>) -> Stack {
    let style = &model.style();
    Popover::new(style)
        .footer()
        .when(model.proxy.settings.is_some(), |footer| {
            footer.child(
                controls::Button::new(style, "settings-button-proxy-remove", &tr!("Remove Proxy…"))
                    .size(controls::ControlSize::Small)
                    .kind(controls::ButtonKind::Danger)
                    .on_activate(cx.listener(|model, _, _, cx| model.confirm_remove_proxy(cx)))
                    .test_selector(|| "proxy-remove".into()),
            )
        })
        .child(Spacer::new(style))
        .child(
            controls::Button::new(style, "settings-button-proxy-save", &tr!("Save"))
                .size(controls::ControlSize::Small)
                .kind(controls::ButtonKind::Primary)
                .on_activate(cx.listener(|model, _, _, cx| model.submit_proxy_form(cx)))
                .test_selector(|| "proxy-save".into()),
        )
}

impl AppModel {
    pub(crate) fn toggle_proxy_popover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialogs.is_open() {
            return;
        }
        if matches!(self.overlay, Some(Overlay::Proxy(_))) {
            self.dismiss_overlay(cx);
            return;
        }
        self.dismiss_overlay(cx);
        self.open_proxy_popover(window, cx);
    }

    pub(crate) fn open_proxy_popover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = self
            .proxy
            .settings
            .clone()
            .unwrap_or_else(|| ProxySettings {
                bypass: DEFAULT_PROXY_BYPASS.into(),
                ..ProxySettings::default()
            });
        let port = if current.port == 0 {
            String::new()
        } else {
            current.port.to_string()
        };
        let host = form::small_input(self, "proxy-host", tr_key!("Host"), cx, |input| {
            input
                .with_placeholder_key("127.0.0.1")
                .with_text(current.host)
        });
        let port = form::small_input(self, "proxy-port", tr_key!("Port"), cx, |input| {
            input.with_placeholder_key("8080").with_text(port)
        });
        let username = form::small_input(self, "proxy-username", tr_key!("User"), cx, |input| {
            input
                .with_placeholder_key(tr_key!("optional"))
                .with_text(current.username)
        });
        let password =
            form::small_input(self, "proxy-password", tr_key!("Password"), cx, |input| {
                input
                    .secure()
                    .with_placeholder_key(tr_key!("optional"))
                    .with_text(current.password)
            });
        let bypass =
            form::small_input(self, "proxy-bypass", tr_key!("No proxy for"), cx, |input| {
                input
                    .with_placeholder_key(DEFAULT_PROXY_BYPASS)
                    .with_text(current.bypass)
            });
        let subscriptions = [&host, &port, &username, &password, &bypass]
            .map(|input| {
                form::bind(
                    input,
                    Self::submit_proxy_form,
                    |model, _, cx| {
                        if let Some(Overlay::Proxy(form)) = &mut model.overlay
                            && form.error.take().is_some()
                        {
                            cx.notify();
                        }
                    },
                    cx,
                )
            })
            .into();
        self.focus_owner.request(&host.focus_handle(cx));
        self.open_overlay(
            Overlay::Proxy(Box::new(ProxyForm {
                kind: current.kind,
                host,
                port,
                username,
                password,
                bypass,
                global: current.global,
                error: None,
                _subscriptions: subscriptions,
            })),
            cx,
        );
        self.overlay_focus.focus(window, cx);
        cx.notify();
    }

    fn set_proxy_form_kind(&mut self, kind: ProxyKind, cx: &mut Context<Self>) {
        if let Some(Overlay::Proxy(form)) = &mut self.overlay {
            form.kind = kind;
            form.error = None;
            cx.notify();
        }
    }

    fn toggle_proxy_form_global(&mut self, cx: &mut Context<Self>) {
        if let Some(Overlay::Proxy(form)) = &mut self.overlay {
            form.global = !form.global;
            form.error = None;
            cx.notify();
        }
    }

    fn submit_proxy_form(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::Proxy(form)) = &self.overlay else {
            return;
        };
        let result = form
            .submitted(cx)
            .and_then(|settings| self.set_proxy(Some(settings), cx));
        match result {
            Ok(()) => {
                self.dismiss_overlay(cx);
                self.show_notice(tr!("Proxy saved").to_string(), cx);
            }
            Err(error) => {
                if let Some(Overlay::Proxy(form)) = &mut self.overlay {
                    form.error = Some(error);
                }
                cx.notify();
            }
        }
    }

    fn confirm_remove_proxy(&mut self, cx: &mut Context<Self>) {
        self.ask_dialog(
            self.window,
            async |parent, cx| {
                crate::views::confirm::prompt_delete(
                    parent,
                    &tr!("Remove the Proxy?"),
                    &tr!(
                        "The saved proxy address, user name and password are deleted. To use a proxy again, you have to enter them again."
                    ),
                    &tr!("Remove Proxy"),
                    cx,
                )
                .await
            },
            |model, response, cx| match response {
                Ok(true) => model.remove_proxy(cx),
                Ok(false) => {}
                Err(error) => model.fail(error, cx),
            },
            cx,
        );
    }

    fn remove_proxy(&mut self, cx: &mut Context<Self>) {
        match self.set_proxy(None, cx) {
            Ok(()) => {
                self.dismiss_overlay(cx);
                self.show_notice(tr!("Proxy removed").to_string(), cx);
            }
            Err(error) => {
                if let Some(Overlay::Proxy(form)) = &mut self.overlay {
                    form.error = Some(error);
                } else {
                    self.fail(error, cx);
                }
                cx.notify();
            }
        }
    }
}
