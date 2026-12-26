use muxy_ui::runtime::{AnyElement, Context, IntoElement, Pixels, Window, px};
use muxy_ui::webview::Cover;
use muxy_ui::{BorderWidth, Direction, EdgeEvent, Length, Measure, Radius, Sides, Stack};

use crate::model::AppModel;

const EDGE: f32 = 20.0;
const NATIVE_EDGE: f32 = 8.0;

pub(crate) fn layer(
    model: &AppModel,
    window: &Window,
    cx: &Context<AppModel>,
) -> Option<AnyElement> {
    if !model.sidebar_auto_hides() {
        return None;
    }
    let m = model.metrics;
    let top = m.title_bar_height() + px(1.0);
    let margin = m.spacing4();
    let bottom = if model.appearance.status_bar_visible {
        m.status_bar_height()
    } else {
        px(0.0)
    };
    let width = px(model.sidebar_natural_width());
    Some(
        Stack::block(&model.style())
            .absolute()
            .left(Length::ZERO)
            .right(Length::ZERO)
            .top(top)
            .bottom(bottom)
            .child(edge(model, margin + width + margin, cx))
            .children(card(model, margin, width, window))
            .into_any_element(),
    )
}

fn edge(model: &AppModel, reach: Pixels, cx: &Context<AppModel>) -> AnyElement {
    let owner = cx.weak_entity();
    let occlusions = model.webviews.occlusions.clone();
    Measure::sidebar_edge(
        &model.style(),
        &model.sidebar_peek.edge,
        Length::px(EDGE),
        reach,
        move |mut area| {
            area.size.width = area.size.width.min(px(NATIVE_EDGE));
            occlusions.borrow_mut().push((
                None,
                Cover {
                    bounds: area,
                    pointer_only: true,
                    ..Cover::default()
                },
            ));
        },
        move |event, cx| {
            let _ = owner.update(cx, |model, cx| match event {
                EdgeEvent::PressOutside => model.press_outside_sidebar_peek(cx),
                _ => model.track_sidebar_peek(cx),
            });
        },
    )
    .into_any_element()
}

fn card(model: &AppModel, margin: Pixels, width: Pixels, window: &Window) -> Option<AnyElement> {
    let motion = model.sidebar_peek.motion.as_ref()?;
    let progress = if model.quick.reduce_motion() {
        1.0
    } else {
        motion.sample(window)
    };
    let m = model.metrics;
    let theme = &model.theme;
    let travel = width + margin * 2.0 + m.spacing9();
    let radius = m.radius_xl();
    let shadows = muxy_ui::theme::Elevation::Modal.shadow(theme.bg);
    let occlusions = model.webviews.occlusions.clone();
    let owner = model
        .webviews
        .sidebar
        .as_ref()
        .map(|sidebar| sidebar.surface.view.entity_id());
    let surface = Stack::new(&model.style())
        .direction(Direction::Column)
        .fill()
        .clip(true)
        .radius(Radius::px(f32::from(radius)))
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(muxy_ui::popover::edge_color(theme))
        .background(muxy_ui::popover::surface_color(theme))
        .shadow(muxy_ui::Elevation::Modal)
        .child(model.cached_sidebar());
    Some(
        Stack::block(&model.style())
            .id("sidebar-island")
            .test_selector(|| "sidebar-island".into())
            .occlude(true)
            .absolute()
            .top(margin)
            .bottom(margin)
            .left(margin - travel * (1.0 - progress))
            .width(width)
            .child(Measure::new(&model.style(), move |bounds| {
                occlusions.borrow_mut().push((
                    owner,
                    Cover {
                        bounds,
                        radius,
                        shadows,
                        ..Cover::default()
                    },
                ));
            }))
            .child(surface)
            .into_any_element(),
    )
}
