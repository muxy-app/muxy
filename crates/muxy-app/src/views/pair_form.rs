use muxy_app_core::ServerId;
use muxy_ui::form::Form;
use muxy_ui::runtime::{
    self, AnyElement, Context, Entity, Focusable, IntoElement, Subscription, Window,
};
use muxy_ui::text_input::TextInput;
use muxy_ui::{Identified, Spacer, Stack, controls};

use super::form;
use super::overlays::{Mark, Overlay, OverlayView, Placement};
use crate::l10n::{tr, tr_key};
use crate::model::{AppModel, FormError, PairField, PairingForm};

pub(crate) struct PairForm {
    server: Option<ServerId>,
    link: Entity<TextInput>,
    name: Entity<TextInput>,
    group: Entity<TextInput>,
    error: Option<FormError<PairField>>,
    _subscriptions: Vec<Subscription>,
}

impl PairForm {
    fn input(&self, field: PairField) -> &Entity<TextInput> {
        match field {
            PairField::Link => &self.link,
            PairField::Name => &self.name,
            PairField::Group => &self.group,
        }
    }

    fn labeled(&self, model: &AppModel, field: PairField, id: &str, label: &str) -> Stack {
        let style = &model.style();
        let error = self
            .error
            .as_ref()
            .filter(|error| error.field == Some(field));
        let control = controls::TextField::new(style, id, self.input(field))
            .invalid(error.is_some())
            .into_any_element();
        Form::new(style)
            .labeled(label, control)
            .children(error.map(|error| form_error(model, &error.message)))
    }

    fn submitted(&self, cx: &runtime::App) -> PairingForm {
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
        let opened = Some(form.link.clone());
        form.error = None;
        if let Some(server) = server
            && submitted.link.trim().is_empty()
        {
            let result = self.edit_paired_server(server, &submitted, cx);
            self.focus_pair_field(&result, cx);
            self.finish_pair_form(opened.as_ref(), result, cx);
            return;
        }
        let started = self.start_pairing(server, submitted, cx);
        if started.is_err() {
            self.focus_pair_field(&started, cx);
            self.finish_pair_form(opened.as_ref(), started, cx);
        }
        cx.notify();
    }

    fn focus_pair_field(
        &mut self,
        result: &Result<(), FormError<PairField>>,
        cx: &mut Context<Self>,
    ) {
        if let Err(FormError {
            field: Some(field), ..
        }) = result
            && let Some(Overlay::PairForm(form)) = &self.overlay
        {
            let input = form.input(*field).clone();
            input.update(cx, TextInput::select_all_text);
            self.focus_owner.request(&input.focus_handle(cx));
        }
    }

    pub(crate) fn pair_form_link(&self) -> Option<Entity<TextInput>> {
        match &self.overlay {
            Some(Overlay::PairForm(form)) => Some(form.link.clone()),
            _ => None,
        }
    }

    pub(crate) fn finish_pair_form(
        &mut self,
        opened: Option<&Entity<TextInput>>,
        result: Result<(), FormError<PairField>>,
        cx: &mut Context<Self>,
    ) {
        let form = match &mut self.overlay {
            Some(Overlay::PairForm(form)) if opened == Some(&form.link) => Some(form),
            _ => None,
        };
        match result {
            Ok(()) if form.is_some() => self.dismiss_overlay(cx),
            Ok(()) => self.show_notice(tr!("Paired with the other computer.").to_string(), cx),
            Err(error) => {
                if let Some(form) = form {
                    form.error = Some(error);
                } else {
                    self.fail_detail(error.message, "", cx);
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

    fn holds_typed_text(&self, _: &AppModel, cx: &runtime::App) -> bool {
        form::typed(&[&self.link, &self.name, &self.group], cx)
    }
}

fn render(
    form: &PairForm,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let theme = &model.theme;
    let style = &model.style();
    let editing = form.server.is_some();
    let pairing = model.pairing_running();
    let ready = editing || !form.link.read(cx).text().trim().is_empty();
    let failed = form.error.as_ref().filter(|error| error.field.is_none());
    let (status, color) = match failed {
        Some(error) => (error.message.clone().into(), theme.danger),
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
    let body = form::body(model, "pair-form", heading.clone())
        .child(form.labeled(model, PairField::Link, "pair-link", &tr!("Pairing Link")))
        .child(form.labeled(model, PairField::Name, "pair-name", &tr!("Name")))
        .child(form.labeled(model, PairField::Group, "pair-group", &tr!("Group")))
        .child(Form::new(style).message("pair-form-status", status, color, failed.is_some()));
    form::traversal(form::frame(model, window, "pair-form", heading), model, cx)
        .child(body)
        .child(
            muxy_ui::popover::Popover::new(style)
                .pinned_footer()
                .child(Spacer::new(style))
                .child(
                    controls::Button::new(style, "settings-button-pair-cancel", &tr!("Cancel"))
                        .on_activate(cx.listener(|model, _, _, cx| model.dismiss_overlay(cx))),
                )
                .child(
                    controls::Button::new(
                        style,
                        "settings-button-pair-submit",
                        &(if editing { tr!("Save") } else { tr!("Pair") }),
                    )
                    .kind(controls::ButtonKind::Primary)
                    .enabled(ready && !pairing)
                    .on_activate(cx.listener(|model, _, _, cx| model.submit_pair_form(cx)))
                    .test_selector(|| "pair-submit".into()),
                ),
        )
        .into_any_element()
}

fn form_error(model: &AppModel, error: &str) -> Stack<Identified> {
    Form::new(&model.style()).message(
        "pair-form-error",
        error.to_owned(),
        model.theme.danger,
        true,
    )
}
