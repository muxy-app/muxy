use super::{SettingsView, Snapshot};
use gpui::{AnyElement, Context, InteractiveElement, IntoElement, SharedString};
use muxy_app_core::localization;
use muxy_ui::{controls, tr};

pub(super) fn browse_languages(pane: &SettingsView, cx: &mut Context<SettingsView>) -> AnyElement {
    controls::button(
        pane.style(),
        "browse-languages",
        controls::Button::secondary(&tr!("Browse language extensions…")),
        cx.listener(|pane, _, _, cx| pane.browse_languages(cx)),
    )
    .debug_selector(|| "settings-browse-languages".into())
    .into_any_element()
}

pub(super) fn sidebar(snapshot: &Snapshot) -> (SharedString, Option<SharedString>) {
    let selected = &snapshot.settings.appearance.extension_sidebar;
    let unavailable =
        !selected.is_empty() && !snapshot.sidebars.iter().any(|(id, _)| id == selected);
    let note = if !snapshot.extensions_loaded {
        None
    } else if unavailable {
        Some(tr!(
            "The selected sidebar's extension is unavailable, so Muxy is showing the built-in sidebar."
        ))
    } else if snapshot.sidebars.is_empty() {
        Some(tr!(
            "No enabled extension provides a sidebar. Install or enable one in Extensions."
        ))
    } else {
        None
    };
    (sidebar_label(snapshot, selected).into(), note)
}

pub(super) fn sidebar_label(snapshot: &Snapshot, selected: &str) -> String {
    if selected.is_empty() {
        return tr!("Built-in").to_string();
    }
    snapshot
        .sidebars
        .iter()
        .find(|(id, _)| id == selected)
        .map_or_else(
            || {
                if snapshot.extensions_loaded {
                    tr!("%@ (unavailable)", selected).to_string()
                } else {
                    selected.to_owned()
                }
            },
            |(_, label)| label.clone(),
        )
}

pub(super) fn language(snapshot: &Snapshot) -> (SharedString, Option<SharedString>) {
    let selected = &snapshot.settings.appearance.language;
    let unavailable =
        !selected.is_empty() && !snapshot.languages.iter().any(|(id, _)| id == selected);
    let note = unavailable.then(|| {
        tr!("The selected language extension is unavailable, so Muxy is temporarily using English.")
    });
    (language_label(snapshot, selected).into(), note)
}

pub(super) fn language_label(snapshot: &Snapshot, selected: &str) -> String {
    if selected.is_empty() {
        return tr!("English").to_string();
    }
    snapshot
        .languages
        .iter()
        .find(|(id, _)| id == selected)
        .map_or_else(
            || match localization::parse_selection(selected) {
                Some((extension, id)) => tr!("%@ (%@, unavailable)", extension, id).to_string(),
                None => tr!("Unavailable language").to_string(),
            },
            |(_, label)| label.clone(),
        )
}
