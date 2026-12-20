use gpui::{InteractiveElement, ParentElement, Styled, div};
use muxy_ui::drag::{Pointer, drag_tracker};
use muxy_ui::runtime::{
    self, AnyElement, Context, FluentBuilder, IntoElement, MouseButton, Pixels, Window, px,
};

use crate::model::AppModel;

#[derive(Clone, Copy)]
pub(crate) struct SidebarResize {
    pointer: Pixels,
    width: Pixels,
}

impl AppModel {
    fn sidebar_resize_pointer(
        &mut self,
        pointer: Pointer,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.sidebar_resize.is_none() {
            return false;
        }
        match pointer {
            Pointer::Moved(at) => self.move_sidebar_resize(at.x, cx),
            Pointer::Released(at) => {
                self.move_sidebar_resize(at.x, cx);
                self.finish_sidebar_resize(cx);
            }
            Pointer::Lost => self.finish_sidebar_resize(cx),
        }
        true
    }

    fn move_sidebar_resize(&mut self, pointer: Pixels, cx: &mut Context<Self>) {
        let Some(resize) = self.sidebar_resize else {
            return;
        };
        let width = self.clamp_expanded_sidebar_width(resize.width + pointer - resize.pointer);
        if width != px(self.sidebar_width()) {
            self.appearance.sidebar_expanded_width =
                Some(f32::from(width) / self.metrics.multiplier());
            cx.notify();
        }
    }

    pub(crate) fn finish_sidebar_resize(&mut self, cx: &mut Context<Self>) {
        if self.sidebar_resize.take().is_none() {
            return;
        }
        if self.appearance.sidebar_expanded_width != self.settings.appearance.sidebar_expanded_width
        {
            self.save_appearance(cx);
        }
        cx.notify();
    }
}

pub(in crate::views) fn handle(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    div()
        .id("sidebar-resize")
        .debug_selector(|| "sidebar-resize".into())
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(model.sidebar_width()) - model.metrics.resize_handle_hit_area())
        .w(model.metrics.resize_handle_hit_area())
        .cursor_ew_resize()
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|model, event: &gpui::MouseDownEvent, window, cx| {
                if model.coverage().modal() {
                    return;
                }
                model.sidebar_resize = Some(SidebarResize {
                    pointer: event.position.x,
                    width: px(model.sidebar_width()),
                });
                window.prevent_default();
                cx.stop_propagation();
                cx.notify();
            }),
        )
        .when_some(model.webviews.sidebar.as_ref(), |handle, sidebar| {
            handle.child(model.webview_grip(
                Some(sidebar.surface.view.entity_id()),
                runtime::CursorStyle::ResizeLeftRight,
            ))
        })
        .child(
            div()
                .absolute()
                .right_0()
                .h_full()
                .w(px(1.0))
                .bg(model.theme.border)
                .when(model.webviews.sidebar.is_some(), |border| {
                    border.child(model.webview_occlusion())
                }),
        )
        .child(drag_tracker(cx.processor(AppModel::sidebar_resize_pointer)))
        .into_any_element()
}
