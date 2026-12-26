use super::{Category, SettingsEvent, SettingsView, fields};
use crate::l10n::tr;
use crate::model::preferences::{Change, ComposerToggle};
use muxy_app_core::composer::submission::ImageSubmissionStrategy;
use muxy_core::capability::Feature;
use muxy_ui::controls::{self, Choice};
use muxy_ui::runtime::{self, AnyElement, Context, IntoElement};

pub(super) fn rows(view: &SettingsView, cx: &mut Context<SettingsView>) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    for field in fields::matching(view, Category::Composer) {
        rows.push(field.row(view, cx));
        if field.setting.id == ComposerToggle::Images.id()
            && let Some(reason) = view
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

pub(super) fn images(
    view: &SettingsView,
    id: &'static str,
    label: &str,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let settings = &view.snapshot.settings.composer;
    controls::segmented(
        &view.layout_style(),
        controls::ControlSize::Medium,
        id,
        label,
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
        cx.listener(|_, selected: &runtime::SharedString, _, cx| {
            cx.emit(SettingsEvent::Change(Change::Composer(
                ComposerToggle::Images,
                selected.as_ref() == "clipboard",
            )));
        }),
    )
    .max_height(view.metrics.control_medium())
    .into_any_element()
}
