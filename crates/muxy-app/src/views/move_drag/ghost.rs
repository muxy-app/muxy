use muxy_ui::Style;
use muxy_ui::runtime::{
    self, AnyElement, App, AppContext, Bounds, Context, IntoElement, Pixels, Point, Render,
    WeakEntity, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, point, px, size,
};
use muxy_ui::{Align, Space, Stack};
use std::rc::Rc;

use crate::model::AppModel;
use muxy_ui::theme::{Metrics, Theme};

const PAD: f32 = 12.0;

pub(super) const GRAB: Point<Pixels> =
    point(px(PAD - super::CHIP_OFFSET), px(PAD - super::CHIP_OFFSET));

pub(super) const WIDTH: f32 = 260.0;

pub(super) struct Chip {
    pub(super) model: WeakEntity<AppModel>,
    pub(super) moving: super::Moving,
    pub(super) theme: Rc<Theme>,
    pub(super) metrics: Metrics,
}

pub(super) struct Ghost {
    chip: Chip,
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chip = &self.chip;
        let style = &Style::new(chip.theme.clone(), chip.metrics);
        Stack::new(style)
            .align(Align::Start)
            .padding(Space::px(PAD))
            .children(
                chip.model
                    .upgrade()
                    .map(|model| chip_body(chip.moving, style, model.read(cx), cx)),
            )
    }
}

pub(super) async fn open(chip: Chip, cx: &mut runtime::AsyncApp) -> Option<WindowHandle<Ghost>> {
    let cursor = super::cursor()?;
    let height = f32::from(chip.metrics.control_large());
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.0), px(0.0)),
            size(px(WIDTH + PAD * 2.0), px(height + PAD * 2.0)),
        ))),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..crate::window_options()
    };
    cx.open_window(options, move |window, cx| {
        muxy_ui::screen::set_ignores_mouse(window, true);
        muxy_ui::screen::make_bare(window);
        muxy_ui::screen::set_window_alpha(window, 0.0);
        muxy_ui::screen::move_window_to(window, cursor, GRAB);
        cx.new(|_| Ghost { chip })
    })
    .await
    .ok()
}

pub(super) fn close(handle: WindowHandle<Ghost>, cx: &mut App) {
    cx.defer(move |cx| {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    });
}

pub(super) fn chip_body(
    moving: super::Moving,
    style: &Style,
    model: &AppModel,
    cx: &App,
) -> AnyElement {
    muxy_ui::tabs::drag_preview(
        style,
        super::label(moving, model, cx),
        super::glyph(moving, model, cx),
        super::tint(moving, model),
        WIDTH,
    )
    .into_any_element()
}
