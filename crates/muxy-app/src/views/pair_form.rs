use gpui::{
    AnyElement, Context, Entity, Focusable, InteractiveElement, IntoElement, ParentElement, Styled,
    Subscription, Window, div,
};
use muxy_app_core::ServerId;
use muxy_ui::controls::{self, Style};
use muxy_ui::form::{labeled, message};
use muxy_ui::l10n::tr_key;
use muxy_ui::text_input::TextInput;
use muxy_ui::tr;

use super::form;
use super::overlays::{Mark, Overlay, OverlayView, Placement};
use crate::model::{AppModel, PairingForm};

pub(crate) struct PairForm {
    server: Option<ServerId>,
    link: Entity<TextInput>,
    name: Entity<TextInput>,
    group: Entity<TextInput>,
    error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl PairForm {
    fn submitted(&self, cx: &gpui::App) -> PairingForm {
        let text = |input: &Entity<TextInput>| input.read(cx).text().to_owned();
        PairingForm {
            link: text(&self.link),
            name: text(&self.name),
            group: text(&self.group),
        }
    }
}

impl AppModel {
    pub(crate) fn open_pair_form(&mut self, server: Option<ServerId>, cx: &mut Context<Self>) {
        let entry = server.and_then(|id| self.settings.server(id));
        let link = form::input(self, "pair-link", tr_key!("Pairing Link"), cx, |input| {
            input.with_placeholder_key(if server.is_some() {
                tr_key!("Paste a new link to pair again")
            } else {
                "muxy://pair?…"
            })
        });
        let name = form::input(self, "pair-name", tr_key!("Name"), cx, |input| {
            input
                .with_placeholder_key(tr_key!("Shown in the sidebar"))
                .with_text(entry.map_or_default(|entry| entry.name.clone()))
        });
        let group = form::input(self, "pair-group", tr_key!("Group"), cx, |input| {
            input.with_placeholder_key(tr_key!("optional")).with_text(
                entry
                    .and_then(|entry| entry.group.clone())
                    .unwrap_or_default(),
            )
        });
        let subscriptions = [&link, &name, &group]
            .map(|input| form::bind(input, Self::submit_pair_form, Self::pair_form_changed, cx))
            .into();
        self.focus_owner.request(&link.focus_handle(cx));
        self.overlay_subscription = None;
        self.open_overlay(
            Overlay::PairForm(Box::new(PairForm {
                server,
                link,
                name,
                group,
                error: None,
                _subscriptions: subscriptions,
            })),
            cx,
        );
        cx.notify();
    }

    fn pair_form_changed(&mut self, _: &Entity<TextInput>, cx: &mut Context<Self>) {
        if let Some(Overlay::PairForm(form)) = &mut self.overlay {
            form.error = None;
            cx.notify();
        }
    }

    fn submit_pair_form(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::PairForm(form)) = &mut self.overlay else {
            return;
        };
        let (server, submitted) = (form.server, form.submitted(cx));
        form.error = None;
        if let Some(server) = server
            && submitted.link.trim().is_empty()
        {
            let result = self.edit_paired_server(server, &submitted, cx);
            self.finish_pair_form(result, cx);
            return;
        }
        if let Err(error) = self.start_pairing(server, submitted, cx) {
            self.finish_pair_form(Err(error), cx);
        }
        cx.notify();
    }

    pub(crate) fn finish_pair_form(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        let open = matches!(self.overlay, Some(Overlay::PairForm(_)));
        match result {
            Ok(()) if open => self.dismiss_overlay(cx),
            Ok(()) => self.show_notice(tr!("Paired with the other computer.").to_string(), cx),
            Err(error) => {
                if let Some(Overlay::PairForm(form)) = &mut self.overlay {
                    form.error = Some(error);
                } else {
                    self.show_notice(error, cx);
                }
            }
        }
        cx.notify();
    }
}

impl OverlayView for PairForm {
    fn render(
        &self,
        _: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        render(self, model, window, cx)
    }

    fn placement(&self, _: &AppModel) -> Placement {
        Placement::Modal
    }
}

fn render(
    form: &PairForm,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
    let style = Style { theme, metrics: &m };
    let text = |id: &str, input: &Entity<TextInput>| controls::text_field(style, id, input, None);
    let editing = form.server.is_some();
    let pairing = model.pairing_running();
    let ready = editing || !form.link.read(cx).text().trim().is_empty();
    let (status, color) = match &form.error {
        Some(error) => (error.clone().into(), theme.danger),
        None if pairing => (
            tr!("Pairing… It is saved when it finishes, even if you close this form."),
            theme.fg_muted,
        ),
        None if editing => (
            tr!(
                "If it was revoked, moved, or reset, copy a new pairing link from its Settings → Clients to pair again."
            ),
            theme.fg_muted,
        ),
        None => (
            tr!(
                "On the other computer, open Settings → Clients, turn on Allow clients, and copy its pairing link. Both computers must reach each other on the network or through a VPN."
            ),
            theme.fg_muted,
        ),
    };
    let heading = if editing {
        tr!("Edit Paired Server")
    } else {
        tr!("Pair with Another Computer")
    };
    let modal = form::modal(model, window, "pair-form", heading);
    form::traversal(
        modal,
        |model, cx| {
            let Some(Overlay::PairForm(form)) = &model.overlay else {
                return Vec::new();
            };
            [&form.link, &form.name, &form.group]
                .map(|input| input.focus_handle(cx))
                .into()
        },
        cx,
    )
    .child(labeled(
        style,
        &tr!("Pairing Link"),
        text("pair-link", &form.link),
    ))
    .child(labeled(style, &tr!("Name"), text("pair-name", &form.name)))
    .child(labeled(
        style,
        &tr!("Group"),
        text("pair-group", &form.group),
    ))
    .child(message(
        style,
        "pair-form-status",
        status,
        color,
        form.error.is_some(),
    ))
    .child(
        div()
            .flex()
            .items_center()
            .gap(m.spacing3())
            .pt(m.spacing3())
            .child(div().flex_1())
            .child(controls::button(
                style,
                "pair-cancel",
                controls::Button::secondary(&tr!("Cancel")),
                cx.listener(|model, _, _, cx| model.dismiss_overlay(cx)),
            ))
            .child(
                controls::button(
                    style,
                    "pair-submit",
                    controls::Button::primary(&(if editing { tr!("Save") } else { tr!("Pair") }))
                        .enabled(ready && !pairing),
                    cx.listener(|model, _, _, cx| model.submit_pair_form(cx)),
                )
                .debug_selector(|| "pair-submit".into()),
            ),
    )
    .into_any_element()
}
