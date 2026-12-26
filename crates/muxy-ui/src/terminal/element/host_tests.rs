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

#[gpui::test]
fn a_changed_row_shapes_only_words_it_has_not_shown_before(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(|window, cx| {
        let mut pane = Demo::new(window, cx);
        pane.rows = vec![vec![" alpha beta gamma ".into()]];
        pane.selected = None;
        pane
    });
    cx.run_until_parked();
    assert_eq!(SHAPED.take(), 3);
    let show = |cx: &mut gpui::VisualTestContext, text: &'static str, bold: bool| {
        pane.update(cx, |pane, cx| {
            pane.rows[0] = vec![text.into()];
            pane.rows[0][0].style.bold = bold;
            pane.terminal_state().source_changed(pane);
            cx.notify();
        });
        cx.run_until_parked();
        SHAPED.take()
    };
    assert_eq!(show(cx, " gamma alpha beta gamma ", false), 0);
    assert_eq!(show(cx, " alpha delta gamma ", false), 1);
    assert_eq!(show(cx, " alpha delta gamma ", true), 3);
}

#[test]
fn every_character_belongs_to_one_word_and_keeps_its_place() {
    for text in [
        "a",
        " a ",
        "ab  cd e",
        "   ",
        "",
        "end ",
        "== !=",
        "ل",
        "👩‍💻",
        "e\u{301}",
    ] {
        let run = Run {
            text,
            width: 1,
            style: Style::default(),
        };
        let mut seen = vec![0; text.len()];
        for (start, word) in words::split(&run) {
            assert_eq!(text.get(start..start + word.len()), Some(word));
            for (index, byte) in word.bytes().enumerate() {
                if byte != b' ' {
                    seen[start + index] += 1;
                }
            }
        }
        for (byte, seen) in text.bytes().zip(seen) {
            assert_eq!(seen, usize::from(byte != b' '), "{text:?}");
        }
    }
}

#[gpui::test]
fn terminals_with_the_same_font_share_shaped_words(cx: &mut TestAppContext) {
    let demo = |window: &mut Window, cx: &mut gpui::Context<Demo>| {
        let mut pane = Demo::new(window, cx);
        pane.rows = vec![vec![" alpha beta ".into()]];
        pane.selected = None;
        pane
    };
    let _first = cx.add_window(demo);
    cx.run_until_parked();
    assert_eq!(SHAPED.take(), 2);
    let _second = cx.add_window(demo);
    cx.run_until_parked();
    assert_eq!(SHAPED.take(), 0);
    let _larger = cx.add_window(move |window, cx| {
        let mut pane = demo(window, cx);
        pane.host.style.font_size += px(4.0);
        pane
    });
    cx.run_until_parked();
    assert_eq!(SHAPED.take(), 2);
}
