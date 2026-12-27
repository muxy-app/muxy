use gpui::{
    AppContext, Context, DevicePixels, HeadlessAppContext, HeadlessAtlas, IntoElement, Keystroke,
    NoopTextSystem, PlatformAtlas, PlatformHeadlessRenderer, Quad, Render, Scene, Shadow, Size,
    Window, px, size,
};
use muxy_ui::controls::{FOCUS_ROOM, collection};
use muxy_ui::theme::{ColorScheme, Metrics, Theme};
use muxy_ui::{BorderWidth, Length, Radius, Sides, Stack, Style};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

const WIDTH: f32 = 300.0;

type Painted = Arc<Mutex<(Vec<Shadow>, Vec<Quad>)>>;

struct Recorder {
    atlas: Arc<HeadlessAtlas>,
    painted: Painted,
}

impl PlatformHeadlessRenderer for Recorder {
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.atlas.clone()
    }

    fn render_scene(&mut self, _: &Scene, _: Size<DevicePixels>) -> gpui::Result<()> {
        Ok(())
    }

    fn render_scene_to_image(
        &mut self,
        scene: &Scene,
        _: Size<DevicePixels>,
    ) -> gpui::Result<image::RgbaImage> {
        if let Ok(mut painted) = self.painted.lock() {
            *painted = (scene.shadows.clone(), scene.quads.clone());
        }
        Ok(image::RgbaImage::new(1, 1))
    }
}

fn style() -> Style {
    Style::new(
        Rc::new(Theme::from_scheme(&ColorScheme::default())),
        Metrics::new(1.5),
    )
}

struct Rows;

impl Render for Rows {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let style = style();
        Stack::block(&style)
            .width(Length::px(WIDTH))
            .padding_on(Sides::HORIZONTAL, FOCUS_ROOM)
            .children(["first", "second"].map(|id| {
                collection::row_frame(&style, id).child(
                    collection::Entry::Row
                        .button(&style, id)
                        .on_activate(|_, _, _| {})
                        .child(Stack::new(&style).height(Length::px(40.0))),
                )
            }))
    }
}

#[test]
fn the_ring_of_a_focused_row_is_rounded_and_stays_between_its_separators() {
    let painted = Painted::default();
    let recorded = painted.clone();
    let mut cx =
        HeadlessAppContext::with_platform(Arc::new(NoopTextSystem), Arc::new(()), move || {
            Ok(Some(Box::new(Recorder {
                atlas: Arc::default(),
                painted: recorded.clone(),
            })))
        });
    let window = cx
        .open_window(size(px(400.0), px(300.0)), |_, cx| cx.new(|_| Rows))
        .expect("headless window");
    cx.run_until_parked();
    let scale = cx
        .update_window(window.into(), |_, window, cx| {
            window.draw(cx).clear(cx);
            window.focus_next(cx);
            window.focus_next(cx);
            window.dispatch_keystroke(Keystroke::parse("f18").expect("keystroke"), cx);
            window.draw(cx).clear(cx);
            window.scale_factor()
        })
        .expect("focus the second row");
    cx.capture_screenshot(window.into()).expect("inspect scene");

    let style = style();
    let (shadows, quads) = &*painted.lock().expect("painted scene");
    let ring = shadows
        .iter()
        .find(|shadow| shadow.color == style.theme.focus())
        .expect("focus ring");
    let (outer, radii) = if ring.inset == true.into() {
        (ring.bounds, ring.corner_radii)
    } else {
        (ring.shape_bounds, ring.shape_corner_radii)
    };
    let radius = style.radius(Radius::MD).scale(scale);
    assert_eq!(
        [
            radii.top_left,
            radii.top_right,
            radii.bottom_right,
            radii.bottom_left
        ],
        [radius; 4]
    );

    let hairline = style.border_width(BorderWidth::Hairline).scale(scale);
    let mut separators: Vec<_> = quads
        .iter()
        .map(|quad| quad.bounds.intersect(&quad.content_mask.bounds))
        .filter(|painted| painted.size.height == hairline)
        .collect();
    separators.sort_by(|a, b| a.top().0.total_cmp(&b.top().0));
    let [above, below] = separators.as_slice() else {
        panic!("a separator under each row, not {separators:?}");
    };
    assert!(outer.top() >= above.bottom());
    assert!(outer.bottom() <= below.top());
    assert!(outer.left() >= px(0.0).scale(scale));
    assert!(outer.right() <= px(WIDTH).scale(scale));
}
