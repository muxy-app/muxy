use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, div,
};
use muxy_ui::components::v_flex;
use muxy_ui::{controls, tr};

use super::{SettingsEvent, SettingsView, Snapshot};
use crate::model::preferences::Change;
use muxy_desktop_core::repository_actions::Action;

pub(super) fn provider_id(action: Action) -> &'static str {
    match action {
        Action::Commit => "ai-commit-provider",
        Action::CreatePullRequest => "ai-create-pr-provider",
    }
}

pub(crate) fn prompt_action(id: &str) -> Option<Action> {
    match id {
        "ai-commit-prompt" => Some(Action::Commit),
        "ai-create-pr-prompt" => Some(Action::CreatePullRequest),
        _ => None,
    }
}

pub(super) fn provider_label(snapshot: &Snapshot, key: &str) -> (String, Option<SharedString>) {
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
    (label.to_string(), None)
}

pub(super) fn prompt(
    view: &SettingsView,
    id: &'static str,
    label: &'static str,
    default_prompt: &'static str,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let input = &view.fields[id];
    let edited = input.read(cx).text().trim() != default_prompt;
    let restore = controls::button(
        view.style(),
        &format!("{id}-restore"),
        controls::Button::secondary(&tr!("Restore Default"))
            .named(&tr!("Restore Default %@", &muxy_ui::l10n::translate(label)))
            .enabled(edited),
        cx.listener(move |_, _, _, cx| {
            cx.emit(SettingsEvent::Change(Change::Field(
                id,
                default_prompt.into(),
            )));
        }),
    )
    .debug_selector(move || format!("{id}-restore"));
    v_flex()
        .items_end()
        .gap(view.metrics.spacing3())
        .child(
            div()
                .w_full()
                .child(controls::text_area(view.style(), id, input, Some(88.0))),
        )
        .child(restore)
        .into_any_element()
}
