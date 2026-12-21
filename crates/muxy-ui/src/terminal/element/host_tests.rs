#[path = "../../../examples/terminal/host.rs"]
mod host;
#[path = "../../../examples/terminal/source.rs"]
mod source;

use super::*;
use crate::terminal::{GraphicImage, GraphicPlacement, Graphics, ImagePixels};
use gpui::TestAppContext;
use host::Demo;

#[gpui::test]
fn the_platform_prefers_composition_before_printable_bindings(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(Demo::new);
    cx.run_until_parked();
    let mut handler = cx.update(|window, cx| {
        let host = pane.read(cx);
        assert!(host.focus().is_focused(window));
        assert!(window.pending_input().is_none());
        let handler = crate::terminal::ime::Handler {
            view: pane.clone(),
            element_bounds: host.geometry().expect("painted").0,
        };
        gpui::PlatformInputHandler::new(window.to_async(cx), Box::new(handler))
    });
    assert!(handler.query_prefers_ime_for_printable_keys());
}

#[gpui::test]
fn only_a_miss_that_shapes_a_variant_resolves_its_fallbacks(cx: &mut TestAppContext) {
    VARIANTS.set(0);
    let (pane, cx) = cx.add_window_view(|window, cx| {
        let mut pane = Demo::new(window, cx);
        let fonts = &mut pane.host.style.font;
        fonts.bold = vec!["Menlo".into(), "Monaco".into()];
        fonts.italic.clone_from(&fonts.bold);
        fonts.bold_italic.clone_from(&fonts.bold);
        pane
    });
    cx.run_until_parked();
    assert_eq!(VARIANTS.take(), 0);
    pane.update(cx, |pane, cx| {
        for run in &mut pane.rows[0] {
            run.style.bold = true;
        }
        pane.terminal_state().source_changed(pane);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(VARIANTS.take(), 1);
    let _ = host::COUNTS.take();
    pane.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(host::COUNTS.take().hits > 0);
    assert_eq!(VARIANTS.take(), 0);
}

#[gpui::test]
fn maximum_fractional_viewport_samples_each_visible_row_once(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(Demo::new);
    cx.run_until_parked();
    cx.update(|window, cx| {
        pane.update(cx, |pane, _| {
            let count = usize::from(u16::MAX) + 1;
            pane.rows = vec![Vec::new(); count];
            pane.rows[0].push("first".into());
            pane.rows[count - 1].push("last".into());
            pane.selected = None;
            let frame = pane.visible(0, u16::MAX, px(-0.5));
            let style = pane.terminal_style();
            let (base, font_size, cell) = typography(style, &style.palette, window);
            let mut surface = Surface {
                layout: padding::Frame::configured(
                    Bounds::new(
                        Point::default(),
                        size(cell.width * 80., cell.height * f32::from(u16::MAX)),
                    ),
                    cell,
                    style,
                    GridLimits {
                        max_cols: 80,
                        max_rows: u16::MAX,
                    },
                    window.scale_factor(),
                ),
                padding: Vec::new(),
                header: padding::Header::default(),
            };
            source::TEXT_READS.set(0);
            let painting = prepare(
                pane,
                Some(&frame),
                &mut surface,
                cell,
                &base,
                font_size,
                window,
            );
            assert_eq!(painting.rows.len(), count);
            assert_eq!(source::TEXT_READS.take(), 2);
        });
    });
}

#[gpui::test]
fn a_text_only_frame_clears_placements_even_if_live_pixels_remain(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(Demo::new);
    cx.run_until_parked();
    pane.update(cx, |pane, cx| {
        let image = |id| Graphics {
            images: vec![GraphicImage {
                id,
                generation: 1,
                width: 1,
                height: 1,
                pixels: ImagePixels::Inline(vec![0; 4].into()),
                ..Default::default()
            }],
            placements: vec![GraphicPlacement {
                image: id,
                id: 0,
                column: 0,
                row: 0,
                offset: [0, 0],
                size: [8, 16],
                source: [0, 0, 1, 1],
                z: 0,
            }],
            ..Default::default()
        };
        let first = image(1);
        let second = image(2);
        let paint = |graphics, live| {
            let cell = size(px(8.), px(16.));
            let mut frame = pane.visible(0, 3, px(0.));
            frame.graphics = graphics;
            frame.live_graphics = live;
            prepare_images(
                &frame,
                Point::default(),
                cell,
                1.,
                cx.background_executor().now(),
            )
        };
        let textures = &pane.terminal_state().0.images;
        for job in paint(Some(&first), None).expect("image").conversions {
            assert!(textures.borrow_mut().converted(job.run()));
        }
        assert_eq!(
            paint(Some(&first), None).expect("painted").placements.len(),
            1
        );
        textures.borrow_mut().convert(&[]);
        let cleared = paint(None, Some(&first));
        assert!(cleared.is_some_and(|p| p.placements.is_empty() && p.next.is_none()));
        assert_eq!(textures.borrow_mut().retired().count(), 0);
        let pending = paint(Some(&second), None).expect("pending");
        assert_eq!(pending.conversions.len(), 1);
        assert!(pending.placements.is_empty());
        assert_eq!(textures.borrow_mut().retired().count(), 1);
    });
}
