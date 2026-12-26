use super::{show, style};
use gpui::{
    AppContext, Bounds, DevicePixels, HeadlessAppContext, HeadlessAtlas, NoopTextSystem,
    ParentElement, PlatformAtlas, PlatformHeadlessRenderer, RenderImage, Role, Scene, Size, Styled,
    TestAppContext, div, point, px, size,
};
use muxy_ui::{
    Direction, FontFamily, FontWeight, Image, ImageFit, Length, Measure, Paint, Sides, Space,
    Spacer, Span, Stack, Text, TextStyle,
};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

#[gpui::test]
fn a_spacer_absorbs_surplus_without_shifting_fixed_content_across_the_cross_axis(
    cx: &mut TestAppContext,
) {
    let measured = Rc::new(Cell::new(None));
    let target = measured.clone();
    let height = Rc::new(Cell::new(px(120.0)));
    let available = height.clone();
    let fixed = px(21.0);
    let width = px(80.0);
    let cx = show(cx, move |style| {
        let target = target.clone();
        Stack::new(style)
            .direction(Direction::Column)
            .width(width)
            .height(available.get())
            .padding(Space::S1)
            .padding_on(Sides::HORIZONTAL, Space::S3)
            .padding_on(Sides::BOTTOM, Space::S4)
            .gap(Space::S2)
            .child(Stack::new(style).height(fixed))
            .child(Spacer::new(style).id("space"))
            .child(
                Stack::new(style)
                    .height(fixed)
                    .child(Measure::new(style, move |bounds| target.set(Some(bounds)))),
            )
    });
    let metrics = style().metrics;
    let expected = |height| {
        Bounds::new(
            point(metrics.spacing3(), height - fixed - metrics.spacing4()),
            size(width - metrics.spacing3() * 2.0, fixed),
        )
    };
    assert_eq!(measured.take(), Some(expected(height.get())));
    height.set(px(175.0));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(measured.take(), Some(expected(height.get())));
}

#[gpui::test]
fn a_measurement_is_out_of_flow_and_reports_the_allocated_bounds_after_flex(
    cx: &mut TestAppContext,
) {
    let measured = Rc::new(Cell::new(None));
    let target = measured.clone();
    let width = px(200.0);
    let height = px(60.0);
    let first = px(38.0);
    let basis = px(24.0);
    show(cx, move |style| {
        let target = target.clone();
        Stack::new(style)
            .width(width)
            .height(height)
            .gap(Space::S3)
            .child(Stack::new(style).width(first))
            .child(
                Stack::new(style)
                    .grow(1.0)
                    .basis(basis)
                    .child(Measure::new(style, move |bounds| target.set(Some(bounds))).id("probe"))
                    .child(Stack::new(style).fill()),
            )
            .child(Spacer::new(style))
    });
    let gap = style().metrics.spacing3();
    let share = (width - first - basis - gap * 2.0) / 2.0;
    assert_eq!(
        measured.get(),
        Some(Bounds::new(
            point(first + gap, px(0.0)),
            size(basis + share, height)
        ))
    );
}

#[gpui::test]
fn spans_override_inherited_paint_only_for_their_own_utf8_bytes(cx: &mut TestAppContext) {
    let tint = muxy_ui::color::hsla(0.4, 0.6, 0.3, 0.45);
    let cx = show(cx, move |style| {
        div().underline().child(
            Stack::new(style)
                .text_style(TextStyle::HEADLINE)
                .text_paint(Paint::FgMuted)
                .child(
                    Text::new(style, "α ")
                        .span(Span::new("βé").weight(FontWeight::BOLD).paint(tint))
                        .span(Span::new(""))
                        .span(Span::new("終").family(FontFamily::Monospace))
                        .span(Span::new("!").paint(Paint::Accent)),
                ),
        )
    });
    let colors = cx.update(|window, _| {
        window
            .painted_underlines()
            .into_iter()
            .map(|line| line.color)
            .collect::<Vec<_>>()
    });
    let theme = style().theme;
    let accent = theme.readable(theme.accent);
    assert_eq!(colors, [theme.fg_muted, tint, theme.fg_muted, accent]);
}

#[gpui::test]
fn truncation_and_clamping_change_the_shaped_lines_and_keep_the_inherited_type_scale(
    cx: &mut TestAppContext,
) {
    let text = "one two three four five six seven eight nine ten";
    let width = px(96.0);
    let cx = show(cx, move |style| {
        let sample = |label| div().underline().w(width).child(label);
        Stack::new(style)
            .text_style(TextStyle::COMPACT)
            .child(sample(Text::new(style, text).truncate()))
            .child(sample(Text::new(style, text).line_clamp(2)))
            .child(sample(Text::new(style, text)))
    });
    cx.update(|window, _| {
        let lines = window.painted_underlines();
        let column = width.scale(window.scale_factor());
        let first = lines
            .iter()
            .filter(|line| line.bounds.left() < column)
            .count();
        let second = lines
            .iter()
            .filter(|line| line.bounds.left() >= column && line.bounds.left() < column * 2.0)
            .count();
        assert_eq!(first, 1);
        assert_eq!(second, 2);
        assert!(lines.len() > first + second * 2);
        let expected = style()
            .metrics
            .line_height_compact()
            .scale(window.scale_factor());
        assert_eq!(lines[2].bounds.top() - lines[1].bounds.top(), expected);
    });
}

#[gpui::test]
fn a_cached_bitmap_reaches_the_image_atlas_and_retains_its_accessible_identity(
    cx: &mut TestAppContext,
) {
    let data = Arc::new(RenderImage::new([image::Frame::new(
        image::RgbaImage::new(4, 2),
    )]));
    let source = data.clone();
    let cx = show(cx, move |style| {
        Image::bitmap(style, source.clone())
            .id("preview")
            .role(Role::Image)
            .label("preview")
            .size(Length::scaled(30.0))
            .fit(ImageFit::Cover)
    });
    assert!(cx.update(|window, _| window.has_image_atlas_entry(&data)));
    cx.simulate_accessibility_activation();
    let json = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    let tree: serde_json::Value = serde_json::from_str(&json).expect("accessibility JSON");
    assert!(
        tree["nodes"]
            .as_object()
            .expect("nodes")
            .values()
            .any(|node| node["aria"]["label"] == "preview"
                && node["aria"]["role"] == format!("{:?}", Role::Image))
    );
}

#[derive(Default)]
struct ImageRenderer(Arc<HeadlessAtlas>);

impl PlatformHeadlessRenderer for ImageRenderer {
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.0.clone()
    }

    fn render_scene(&mut self, _: &Scene, _: Size<DevicePixels>) -> gpui::Result<()> {
        Ok(())
    }

    fn render_scene_to_image(
        &mut self,
        scene: &Scene,
        _: Size<DevicePixels>,
    ) -> gpui::Result<image::RgbaImage> {
        let mut bitmaps = scene.polychrome_sprites.iter().collect::<Vec<_>>();
        bitmaps.sort_by_key(|sprite| sprite.bounds.center().x);
        let [contained, covered, encoded] = bitmaps.as_slice() else {
            return Err(std::io::Error::other("expected both bitmaps and the decoded SVG").into());
        };
        assert_eq!(
            i32::from(covered.tile.bounds.size.width) * 2,
            i32::from(contained.tile.bounds.size.width)
        );
        assert_eq!(
            covered.tile.bounds.size.height,
            contained.tile.bounds.size.height
        );
        assert_eq!(
            covered.bounds.size.height,
            contained.bounds.size.height * 2.0
        );
        assert_eq!(
            covered.corner_radii.top_left * 2.0,
            covered.bounds.size.height
        );
        assert_eq!(encoded.bounds.size, contained.bounds.size);
        assert_eq!(
            encoded.corner_radii.bottom_right * 2.0,
            encoded.bounds.size.height
        );
        let mut masks = scene.monochrome_sprites.iter().collect::<Vec<_>>();
        masks.sort_by_key(|sprite| sprite.bounds.center().x);
        let [svg, icon, cropped, physical] = masks.as_slice() else {
            return Err(std::io::Error::other("expected all vector masks").into());
        };
        assert_eq!(svg.bounds.size.width, svg.bounds.size.height * 2.0);
        assert_eq!(icon.bounds.size.width, icon.bounds.size.height);
        assert_eq!(icon.bounds.size.height, svg.bounds.size.height);
        assert_eq!(icon.color, style().theme.accent);
        assert_eq!(cropped.bounds.size, svg.bounds.size.map(|side| side * 2.0));
        assert_eq!(physical.bounds.size, cropped.bounds.size);
        Ok(image::RgbaImage::default())
    }
}

#[test]
fn cover_crops_the_bitmap_while_contain_respects_each_source_aspect_ratio() {
    use muxy_ui::assets::{Assets, Embedded};
    use muxy_ui::icon::Icon;
    use muxy_ui::{Bitmap, Radius, Style, runtime};

    let assets = Assets::new(Embedded(&[
        ("wide.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 0.5"><rect width="1" height=".5"/></svg>"#),
        ("physical.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" width="2in" height="1in"><rect width="2in" height="1in"/></svg>"#),
    ]));
    let mut cx =
        HeadlessAppContext::with_platform(Arc::new(NoopTextSystem), Arc::new(assets), || {
            Ok(Some(Box::<ImageRenderer>::default()))
        });
    let bitmap = Bitmap::from_rgba(40, 20, vec![255; 40 * 20 * 4]).expect("bitmap");
    let encoded = Arc::new(runtime::Image::from_bytes(
        runtime::ImageFormat::Svg,
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 20"><rect width="40" height="20"/></svg>"#.to_vec(),
    ));
    let window = cx
        .open_window(size(px(460.0), px(120.0)), |_, cx| {
            cx.new(|_| {
                super::Surface(move |style: &Style| {
                    let side = px(60.0);
                    let icon = Image::named_icon(style, Icon::Terminal.name(), Paint::Accent)
                        .expect("orbit icon");
                    Stack::new(style)
                        .child(
                            Image::bitmap(style, bitmap.clone())
                                .size(side)
                                .fit(ImageFit::Contain),
                        )
                        .child(
                            Image::bitmap(style, bitmap.clone())
                                .size(side)
                                .radius(Radius::FULL)
                                .fit(ImageFit::Cover),
                        )
                        .child(
                            Image::encoded(style, encoded.clone())
                                .size(side)
                                .radius(Radius::FULL),
                        )
                        .child(Image::svg(style, "wide.svg", Paint::Fg).size(side))
                        .child(icon.width(side).height(side / 2.0))
                        .children(["wide.svg", "physical.svg"].map(|path| {
                            Image::svg(style, path, Paint::Fg)
                                .size(side)
                                .fit(ImageFit::Cover)
                        }))
                })
            })
        })
        .expect("headless window");
    cx.run_until_parked();
    cx.update_window(window.into(), |_, window, cx| {
        window.draw(cx).clear(cx);
    })
    .expect("draw");
    cx.capture_screenshot(window.into()).expect("inspect scene");
}
