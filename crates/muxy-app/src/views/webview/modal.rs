use crate::model::AppModel;
use crate::views::overlays::{Dismissal, Mark, OverlayView, Placement};
use muxy_ui::popover::{Popover, modal_backdrop};
use muxy_ui::runtime::{self, AnyElement, Context, IntoElement, MouseButton, Window, px};
use muxy_ui::{Align, Justify, Length, Paint, Radius, Sides, Space, Stack};

pub(crate) struct WebviewModal;

impl OverlayView for WebviewModal {
    fn render(
        &self,
        _: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        render(model, window, cx)
    }

    fn placement(&self, _: &AppModel) -> Placement {
        Placement::OwnBackdrop
    }

    fn on_dismiss(&self, model: &mut AppModel, cx: &mut Context<AppModel>) -> Dismissal {
        model.dismiss_webview_modal(cx);
        Dismissal::Stay
    }

    fn on_close(&self, model: &mut AppModel, cx: &mut Context<AppModel>) {
        model.drop_webview_modal(cx);
    }
}

fn render(model: &AppModel, window: &Window, cx: &mut Context<AppModel>) -> AnyElement {
    let Some(request) = &model.webviews.modal else {
        return muxy_ui::empty();
    };
    let metrics = model.metrics;
    let (width, height, top) = dimensions(&request.options, metrics, window.viewport_size());
    let outside = request.options.dismiss_on_outside_click;
    Stack::new(&model.style())
        .absolute()
        .inset(Sides::ALL, Length::ZERO)
        .justify(Justify::Center)
        .align(Align::Start)
        .padding_on(Sides::TOP, Space::px(f32::from(top)))
        .key_context(muxy_ui::menu::KEY_CONTEXT)
        .track_focus(&model.overlay_focus)
        .on_action(
            cx.listener(|model, _: &crate::views::menu::DismissMenu, _, cx| {
                model.dismiss_webview_modal(cx);
            }),
        )
        .background(modal_backdrop(&model.theme))
        .occlude(true)
        .on_press(
            MouseButton::Left,
            cx.listener(move |model, _, _, cx| {
                if outside {
                    model.dismiss_webview_modal(cx);
                }
                cx.stop_propagation();
            }),
        )
        .child(
            Popover::new(&model.style())
                .surface()
                .fixed()
                .width(width)
                .height(height)
                .padding(Space::ZERO)
                .gap(Space::ZERO)
                .radius(Radius::XL)
                .background(Paint::Bg)
                .clip(true)
                .shadow(muxy_ui::Elevation::Modal)
                .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(request.surface.view.clone()),
        )
        .into_any_element()
}

fn dimensions(
    options: &muxy_app_core::webview::ModalOptions,
    metrics: muxy_ui::theme::Metrics,
    viewport: runtime::Size<runtime::Pixels>,
) -> (runtime::Pixels, runtime::Pixels, runtime::Pixels) {
    let margin = metrics.scaled(20.0);
    let top = metrics.scaled(60.0).min(viewport.height / 4.0);
    #[allow(clippy::cast_possible_truncation)]
    let width = metrics
        .scaled(options.width as f32)
        .min((viewport.width - margin * 2.0).max(px(0.0)));
    #[allow(clippy::cast_possible_truncation)]
    let height = metrics
        .scaled(options.height as f32)
        .min((viewport.height - top - margin).max(px(0.0)));
    (width, height, top)
}
