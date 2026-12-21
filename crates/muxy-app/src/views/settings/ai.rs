use muxy_ui::runtime::{AnyElement, Context, IntoElement, SharedString};
use muxy_ui::{Align, Direction, Length, Space, Stack, controls};

use super::{SettingsEvent, SettingsView, Snapshot};
use crate::l10n::tr;
use crate::model::preferences::Change;
use muxy_desktop_core::repository_actions::Action;

pub(super) fn provider_id(action: Action) -> &'static str {
    match action {
        Action::Commit => "ai-commit-provider",
        Action::CreatePullRequest => "ai-create-pr-provider",
    }
}

pub(super) fn provider_label(
    snapshot: &Snapshot,
    key: &str,
) -> (SharedString, Option<SharedString>) {
    let installed = |id: &str| snapshot.ai_installed.contains(&id);
    let label: SharedString = match snapshot
        .settings
        .ai
        .providers
        .get(key)
        .map(|id| id.trim())
        .filter(|id| !id.is_empty())
    {
        Some(id) => match crate::ai::provider(id) {
            Some(provider) if installed(provider.id) => provider.name.into(),
            Some(provider) => tr!("%@ · Not installed", provider.name),
            None => tr!("%@ · Unsupported", id),
        },
        None => snapshot
            .ai_installed
            .first()
            .and_then(|id| crate::ai::provider(id))
            .map_or_else(
                || tr!("Auto · None installed"),
                |provider| tr!("Auto · %@", provider.name),
            ),
    };
    (label, None)
}

pub(super) fn prompt(
    view: &SettingsView,
    id: &'static str,
    label: &str,
    default_prompt: &'static str,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let input = &view.fields[id];
    let edited = input.read(cx).text().trim() != default_prompt;
    let restore = controls::Button::new(
        &view.layout_style(),
        format!("settings-button-{id}-restore"),
        &tr!("Restore Default"),
    )
    .named(&tr!("Restore Default %@", label))
    .enabled(edited)
    .on_activate(cx.listener(move |_, _, _, cx| {
        cx.emit(SettingsEvent::Change(Change::Field(
            id,
            default_prompt.into(),
        )));
    }))
    .test_selector(move || format!("{id}-restore"));
    Stack::new(&view.style())
        .direction(Direction::Column)
        .align(Align::End)
        .gap(Space::S3)
        .child(
            Stack::block(&view.style()).width(Length::FULL).child(
                controls::text_area(
                    &view.layout_style(),
                    id,
                    input,
                    Some(view.metrics.scaled(104.0)),
                )
                .invalid(view.errors.contains_key(id)),
            ),
        )
        .child(restore)
        .into_any_element()
}
