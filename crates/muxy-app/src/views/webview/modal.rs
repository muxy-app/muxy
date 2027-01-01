use crate::l10n::tr;
use crate::model::AppModel;
use crate::views::menu::DismissMenu;
use crate::views::overlays::{Dismissal, Mark, OverlayView, Placement};
use muxy_ui::components::{TooltipCover, covering_tooltip};
use muxy_ui::controls::IconButton;
use muxy_ui::icon::Icon;
use muxy_ui::popover::{MODAL_TOP, Popover, modal_backdrop};
use muxy_ui::runtime::{
    self, AnyElement, Context, IntoElement, MouseButton, SharedString, Window, px,
};
use muxy_ui::shortcuts::tooltip_text;
use muxy_ui::{Align, Identified, Justify, Length, Sides, Space, Stack};
use std::rc::Rc;

const BORDERS: runtime::Pixels = px(2.0);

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
    let style = &model.style();
    let (width, height) = page_size(&request.options, model.metrics, window.viewport_size());
    let outside = request.options.dismiss_on_outside_click;
    let page = request.surface.view.read(cx);
    let name = SharedString::from(page.source.owner.clone());
    let native = Rc::downgrade(&page.native);
    let cover: TooltipCover = Rc::new(move |bounds| {
        if let Some(native) = native.upgrade() {
            native.occlude_also(bounds);
        }
    });
    let popover = Popover::new(style);
    let header = popover
        .pinned_header()
        .child(
            Stack::block(style)
                .flexible()
                .min_width(Length::ZERO)
                .truncate()
                .child(popover.modal_title(name.clone())),
        )
        .child(close_button(model, cover, cx));
    let card = popover
        .modal_frame(
            window.viewport_size(),
            "extension-modal",
            name,
            width + BORDERS,
        )
        .test_selector(|| "extension-modal".into())
        .accessibility_id("extension-modal")
        .child(header)
        .child(
            Stack::block(style)
                .height(height)
                .min_height(Length::ZERO)
                .clip(true)
                .child(request.surface.view.clone()),
        );
    Stack::new(style)
        .absolute()
        .inset(Sides::ALL, Length::ZERO)
        .justify(Justify::Center)
        .align(Align::Start)
        .padding_on(Sides::TOP, Space::scaled(MODAL_TOP))
        .key_context(muxy_ui::menu::KEY_CONTEXT)
        .track_focus(&model.overlay_focus)
        .on_action(cx.listener(|model, _: &DismissMenu, _, cx| {
            model.dismiss_webview_modal(cx);
        }))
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
        .child(card)
        .into_any_element()
}

fn close_button(
    model: &AppModel,
    cover: TooltipCover,
    cx: &mut Context<AppModel>,
) -> Stack<Identified> {
    let close = tr!("Close");
    let hint = tooltip_text(close.clone(), &DismissMenu, cx);
    IconButton::new(&model.style(), "close-extension-modal", close, Icon::X)
        .on_activate(cx.listener(|model, _, _, cx| model.dismiss_webview_modal(cx)))
        .test_selector(|| "close-extension-modal".into())
        .on_press(MouseButton::Left, |_, window, _| window.prevent_default())
        .tooltip_view(covering_tooltip(hint, &model.theme, cover))
}

fn page_size(
    options: &muxy_app_core::webview::ModalOptions,
    metrics: muxy_ui::theme::Metrics,
    viewport: runtime::Size<runtime::Pixels>,
) -> (runtime::Pixels, runtime::Pixels) {
    let margin = metrics.scaled(20.0);
    let chrome = metrics.scaled(80.0) + metrics.header_height() + BORDERS;
    #[allow(clippy::cast_possible_truncation)]
    let width = metrics
        .scaled(options.width as f32)
        .min((viewport.width - margin * 2.0 - BORDERS).max(px(0.0)));
    #[allow(clippy::cast_possible_truncation)]
    let height = metrics
        .scaled(options.height as f32)
        .min((viewport.height - chrome).max(px(0.0)));
    (width, height)
}
