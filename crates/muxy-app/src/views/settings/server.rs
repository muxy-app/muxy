use super::{Category, SettingsEvent, SettingsView, Snapshot, fields};
use crate::l10n::{tr, tr_key, translate};
use muxy_ui::runtime::{self, AnyElement, Context, IntoElement};
use muxy_ui::{Space, Stack, controls};

pub(super) fn loaded(snapshot: &Snapshot) -> bool {
    snapshot.server.is_some()
}

pub(super) fn connected(snapshot: &Snapshot) -> bool {
    snapshot.connected
}

pub(super) fn supports_resume(snapshot: &Snapshot) -> bool {
    snapshot
        .server
        .as_ref()
        .is_some_and(|doc| doc.resume_programs.is_some())
}

pub(super) fn resume_allowlist(pane: &SettingsView, _: &mut Context<SettingsView>) -> AnyElement {
    pane.text_field("resume-allowlist", None)
}

pub(super) fn update_note(pane: &SettingsView) -> Option<&str> {
    pane.snapshot
        .server_update
        .as_deref()
        .filter(|_| pane.matches(Category::LocalServer, tr_key!("Server update version")))
}

pub(super) fn status_note(pane: &SettingsView) -> Option<runtime::SharedString> {
    if !pane.snapshot.connected {
        pane.matches(Category::LocalServer, tr_key!("Server disconnected")).then(|| tr!(
            "Server disconnected. App preferences still work. Connect to edit server settings."
        ))
    } else if pane.snapshot.server.is_none()
        && pane.matches(Category::LocalServer, tr_key!("Loading settings"))
    {
        Some(tr!("Loading the local server's settings…"))
    } else {
        None
    }
}

pub(super) fn rows(pane: &SettingsView, cx: &mut Context<SettingsView>) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    if let Some(description) = update_note(pane) {
        rows.push(pane.note(description, false).into_any_element());
    }
    rows.extend(fields::matching(pane, Category::LocalServer).map(|field| field.row(pane, cx)));
    if let Some(note) = status_note(pane) {
        rows.push(pane.note(&note, false).into_any_element());
    }
    rows
}

pub(super) fn server_controls(
    pane: &SettingsView,
    _: &'static str,
    _: &str,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let enabled = !pane.snapshot.server_busy;
    if !pane.snapshot.connected {
        return controls::Button::new(
            &pane.layout_style(),
            "settings-button-server-connect",
            &tr!("Connect"),
        )
        .enabled(enabled)
        .on_activate(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::Connect)))
        .into_any_element();
    }
    let control = |label: &'static str, restart: bool, cx: &mut Context<SettingsView>| {
        controls::Button::new(
            &pane.layout_style(),
            format!("settings-button-{label}"),
            &translate(label),
        )
        .enabled(enabled)
        .on_activate(cx.listener(move |_, _, _, cx| {
            cx.emit(SettingsEvent::ServerControl { restart });
        }))
    };
    Stack::new(&pane.style())
        .wrap(true)
        .gap(Space::S3)
        .child(control(tr_key!("Restart Server…"), true, cx))
        .child(control(tr_key!("Stop Server…"), false, cx))
        .into_any_element()
}

pub(super) fn background_activity(
    pane: &SettingsView,
    id: &'static str,
    _: &str,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    controls::Button::new(
        &pane.layout_style(),
        format!("settings-button-{id}"),
        &translate(crate::views::confirm::OPEN_LOGIN_ITEMS),
    )
    .on_activate(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::OpenLoginItems)))
    .into_any_element()
}

#[allow(
    clippy::cast_precision_loss,
    reason = "The budget is at most 65536 MiB"
)]
pub(super) fn history_budget(snapshot: &Snapshot) -> f32 {
    snapshot
        .server
        .as_ref()
        .map_or(0.0, |doc| (doc.history_budget_bytes / (1024 * 1024)) as f32)
}
