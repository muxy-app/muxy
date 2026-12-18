use gpui::{AnyElement, Context, InteractiveElement, IntoElement, StatefulInteractiveElement};
use muxy_core::shortcuts::ShortcutId;
use muxy_ui::icon::Icon;
use muxy_ui::tr;

use crate::model::AppModel;

pub(super) fn button(
    project: muxy_protocol::ProjectId,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    super::titlebar::icon_button(
        "project-layouts",
        Icon::LayoutSplit2x2,
        model.tooltip(tr!("Apply Layout"), ShortcutId::ApplyLayout),
        model,
    )
    .aria_label(tr!("Apply Layout"))
    .accessibility_id("project-layouts-button")
    .debug_selector(|| "project-layouts-button".into())
    .on_click(cx.listener(move |model, _, window, cx| {
        cx.stop_propagation();
        model.open_layout_picker(project, window, cx);
    }))
    .into_any_element()
}
