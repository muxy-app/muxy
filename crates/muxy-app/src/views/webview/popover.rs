use crate::model::AppModel;
use crate::model::extensions::Placement;
use crate::views::overlays::{Mark, OverlayView};
use muxy_ui::popover::Popover;
use muxy_ui::runtime::{self, AnyElement, Context, IntoElement, Window};
use muxy_ui::{Length, Space};

pub(crate) struct ExtensionPopover;

impl OverlayView for ExtensionPopover {
    fn render(
        &self,
        _: Option<Mark>,
        model: &AppModel,
        _: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        render(model, cx)
    }

    fn on_close(&self, model: &mut AppModel, cx: &mut Context<AppModel>) {
        model.close_extension_popover(cx);
    }
}

fn render(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    let Some(popover) = &model.webviews.popover else {
        return muxy_ui::empty();
    };
    #[allow(
        clippy::cast_possible_truncation,
        reason = "Popover sizes are clamped to a few hundred points"
    )]
    let content = Popover::new(&model.style())
        .surface()
        .width(Length::scaled(popover.width as f32))
        .height(Length::scaled(popover.height as f32))
        .padding(Space::ZERO)
        .gap(Space::ZERO)
        .clip(true)
        .child(popover.surface.view.clone())
        .into_any_element();
    let anchor = model.popover_anchor(&popover.anchor_key, popover.placement);
    let weak = cx.entity().downgrade();
    if !model.extension_item_shown(&popover.anchor_key, popover.placement) {
        anchor.set(None);
        let weak = weak.clone();
        cx.defer(move |cx| {
            let _ = weak.update(cx, AppModel::close_extension_popover);
        });
    }
    let lost = move |_: &mut Window, cx: &mut runtime::App| {
        let _ = weak.update(cx, AppModel::close_extension_popover);
    };
    match popover.placement {
        Placement::Topbar => muxy_ui::popover::anchored_popover(anchor, content, lost),
        Placement::Rail => muxy_ui::popover::anchored_popover_left(anchor, content, lost),
        Placement::StatusBar => muxy_ui::popover::anchored_popover_above(anchor, content, lost),
    }
}
