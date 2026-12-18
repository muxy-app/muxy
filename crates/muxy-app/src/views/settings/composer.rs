use super::{Category, SettingsEvent, SettingsView, fields};
use crate::model::preferences::{Change, ComposerToggle};
use gpui::{AnyElement, Context, IntoElement};
use muxy_app_core::composer::submission::ImageSubmissionStrategy;
use muxy_core::capability::Feature;
use muxy_ui::controls::{self, Choice};
use muxy_ui::tr;

pub(super) fn rows(view: &SettingsView, cx: &mut Context<SettingsView>) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    let mut image = None;
    for field in fields::matching(view, Category::Composer) {
        if field.setting.id == "composer-images" {
            image = Some(field);
        } else {
            rows.push(field.row(view, cx));
        }
    }
    if let Some(field) = image {
        rows.push(field.row(view, cx));
        if let Some(reason) = view
            .snapshot
            .capabilities
            .unsupported(Feature::ClipboardImages)
        {
            rows.push(
                view.note(
                    &tr!("%@ Images are sent as inline file paths.", reason.as_ref()),
                    false,
                )
                .into_any_element(),
            );
        }
    }
    rows
}

pub(super) fn images(view: &SettingsView, cx: &mut Context<SettingsView>) -> AnyElement {
    let settings = &view.snapshot.settings.composer;
    controls::segmented(
        view.style(),
        ComposerToggle::Images.id(),
        &tr!("Image submission"),
        &[
            Choice {
                enabled: view
                    .snapshot
                    .capabilities
                    .has_backend(Feature::ClipboardImages),
                ..Choice::new("clipboard", tr!("Clipboard paste"))
            },
            Choice::new("path", tr!("Inline file path")),
        ],
        if settings.image_strategy == ImageSubmissionStrategy::Clipboard {
            "clipboard"
        } else {
            "path"
        },
        cx.listener(|_, selected: &gpui::SharedString, _, cx| {
            cx.emit(SettingsEvent::Change(Change::Composer(
                ComposerToggle::Images,
                selected.as_ref() == "clipboard",
            )));
        }),
    )
}
