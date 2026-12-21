use muxy_core::shortcuts::ShortcutId;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{AnyElement, Context, IntoElement};

use crate::l10n::tr;
use crate::model::AppModel;

pub(super) fn button(
    project: muxy_protocol::ProjectId,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    muxy_ui::controls::IconButton::toolbar(
        &model.style(),
        "project-layouts",
        model.tooltip(tr!("Apply Layout"), ShortcutId::ApplyLayout),
        Icon::LayoutSplit2x2,
    )
    .label(tr!("Apply Layout"))
    .accessibility_id("project-layouts-button")
    .test_selector(|| "project-layouts-button".into())
    .on_click(cx.listener(move |model, _, _, cx| {
        cx.stop_propagation();
        model.open_layout_picker(project, cx);
    }))
    .into_any_element()
}
