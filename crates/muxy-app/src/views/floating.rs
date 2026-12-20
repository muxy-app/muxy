use gpui::{InteractiveElement, ParentElement, Styled, div};
use muxy_ui::runtime::{self, AnyElement, Context, FluentBuilder, IntoElement, Window};

use std::collections::HashMap;

use muxy_app_core::TabWindowId;
use muxy_ui::drag::{Pointer, drag_tracker};

use crate::model::AppModel;

pub(crate) fn layer(
    model: &AppModel,
    mut floats: HashMap<TabWindowId, AnyElement>,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let members = model.floating_members();
    let dragging = model.floating.drag.is_some()
        || matches!(
            model.agents_panel.drag,
            Some(crate::model::agents_panel::Drag::Floating(_))
        );
    let cursor = model.floating.drag.as_ref().map(|(_, drag)| {
        if drag.is_resize() {
            runtime::CursorStyle::Arrow
        } else {
            runtime::CursorStyle::ClosedHand
        }
    });
    div()
        .absolute()
        .inset_0()
        .children(members.iter().filter_map(|id| {
            if id.as_str() == crate::model::agents_panel::PANEL {
                super::agents_panel::floating(model, window, cx)
            } else if id.as_str() == crate::model::agent_sessions::PANEL {
                super::agent_sessions::floating(model, window, cx)
            } else if let Some(float) = crate::model::tab_windows::floating::panel_float(id) {
                floats.remove(&float)
            } else {
                model.detached_webview_panel(id, window, cx)
            }
        }))
        .children(super::floating_tab::minimized(model, window, cx))
        .when(dragging, |layer| {
            layer.child(
                div()
                    .id("floating-drag-cover")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .when_some(cursor, Styled::cursor),
            )
        })
        .child(drag_tracker(cx.processor(AppModel::floating_pointer)))
        .into_any_element()
}

impl AppModel {
    fn floating_pointer(
        &mut self,
        pointer: Pointer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.floating.drag.is_none() {
            return false;
        }
        match pointer {
            Pointer::Moved(at) => self.move_floating_drag(at, window, cx),
            Pointer::Released(at) => {
                self.move_floating_drag(at, window, cx);
                self.finish_floating_drag(cx);
            }
            Pointer::Lost => self.finish_floating_drag(cx),
        }
        true
    }
}
