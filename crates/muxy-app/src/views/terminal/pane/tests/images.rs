use super::*;

fn graphics(id: u32, generation: u64, pixels: bool) -> muxy_protocol::Graphics {
    muxy_protocol::Graphics {
        images: vec![muxy_protocol::GraphicImage {
            id,
            generation,
            width: 1,
            height: 1,
            rgba: if pixels {
                vec![0; 4].into()
            } else {
                std::sync::Arc::default()
            },
            ..muxy_protocol::GraphicImage::default()
        }],
        ..muxy_protocol::Graphics::default()
    }
}

fn frame(pane: &TerminalPane, seq: u64, graphics: muxy_protocol::Graphics) -> ScreenFrame {
    let grid = pane.grid.as_ref().unwrap();
    ScreenFrame {
        size: grid.size,
        graphics: Some(graphics),
        seq,
        reset: false,
        rows: Vec::new(),
        cursor: grid.cursor,
        modes: Modes::default(),
    }
}

#[muxy_ui::test]
fn a_frame_that_brings_pixels_is_acknowledged_once_they_can_be_drawn(cx: &mut TestAppContext) {
    let pane = cx.new(live_pane);
    let cx = cx.add_empty_window();
    let acks = record(&pane, cx, |event| match event {
        PaneEvent::Ack(_, seq) => Some(*seq),
        _ => None,
    });
    pane.update(cx, |pane, cx| {
        assert_eq!(pane.apply(&frame(pane, 1, graphics(1, 1, true)), cx), None);
    });
    cx.run_until_parked();
    assert_eq!(*acks.borrow(), [1]);

    pane.update(cx, |pane, cx| {
        assert_eq!(
            pane.apply(&frame(pane, 2, graphics(1, 1, false)), cx),
            Some(2)
        );
        let grid = pane.displayed_grid().unwrap();
        assert!(!grid.graphics.images[0].rgba.is_empty());
    });
    cx.run_until_parked();
    assert_eq!(*acks.borrow(), [1]);
    pane.update(cx, |pane, cx| {
        assert_eq!(pane.apply(&frame(pane, 3, graphics(2, 1, true)), cx), None);
        pane.set_state(PaneState::Disconnected, cx);
        prepare_mouse(pane);
        assert!(pane.unacked.is_none());
    });
    cx.run_until_parked();
    assert_eq!(*acks.borrow(), [1]);
    pane.update(cx, |pane, cx| {
        assert!(!pane.renderer.has_frame(2, 1));
        assert_eq!(pane.apply(&frame(pane, 4, graphics(2, 1, true)), cx), None);
    });
    cx.run_until_parked();
    assert_eq!(*acks.borrow(), [1, 4]);
}

#[muxy_ui::test]
fn a_frame_that_arrives_while_pixels_are_converting_waits_for_them(cx: &mut TestAppContext) {
    let pane = cx.new(live_pane);
    let cx = cx.add_empty_window();
    let acks = record(&pane, cx, |event| match event {
        PaneEvent::Ack(_, seq) => Some(*seq),
        _ => None,
    });
    pane.update(cx, |pane, cx| {
        let first = pane.apply(&frame(pane, 1, graphics(1, 1, true)), cx);
        assert_eq!(first, None);
        let text_only = ScreenFrame {
            graphics: None,
            ..frame(pane, 2, graphics(1, 1, false))
        };
        assert_eq!(pane.apply(&text_only, cx), None);
    });
    assert!(acks.borrow().is_empty());
    cx.run_until_parked();
    assert_eq!(*acks.borrow(), [2]);
    pane.update(cx, |pane, _| assert!(pane.renderer.has_frame(1, 1)));
}

#[muxy_ui::test]
fn images_only_history_shows_are_drawn_while_scrolled_back(cx: &mut TestAppContext) {
    let pane = cx.new(live_pane);
    let cx = cx.add_empty_window();
    let requests = record(&pane, cx, history_request);
    pane.update(cx, |pane, cx| {
        pane.apply(&frame(pane, 1, graphics(1, 1, true)), cx);
        let grid = pane.grid.as_mut().unwrap();
        grid.history_total = 20;
        grid.history_cursor = Some(muxy_protocol::HistoryCursor(42));
        pane.scroll_to(3.0, cx);
    });
    cx.run_until_parked();
    let request = *requests.borrow().first().expect("history asked for");
    let mut history = graphics(2, 7, true);
    history.placements.push(muxy_protocol::GraphicPlacement {
        image: 2,
        id: 0,
        column: 0,
        row: 9,
        offset: [0, 0],
        size: [8, 16],
        source: [0, 0, 1, 1],
        z: 0,
    });
    pane.update(cx, |pane, cx| {
        pane.receive_history(
            request,
            Ok(HistoryPage {
                links: None,
                rows: (0..10).map(|index| row(index, "older")).collect(),
                next: None,
                total_rows: 20,
                prompts: Vec::new(),
                screen: None,
                graphics: Some(history),
            }),
            cx,
        );
        let view = pane.displayed_grid().unwrap();
        assert!(
            view.graphics
                .placements
                .iter()
                .any(|placement| placement.image == 2 && placement.row == -1),
            "placed on the history row over the screen"
        );
    });
    cx.run_until_parked();
    pane.update(cx, |pane, cx| {
        assert!(pane.renderer.has_frame(2, 7), "its texture is made");
        pane.apply(&frame(pane, 2, graphics(1, 1, false)), cx);
        assert!(
            pane.renderer.has_frame(2, 7),
            "a new screen while scrolled back keeps it"
        );
    });
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn shared_pixels_become_a_texture_and_lost_ones_are_asked_for() -> std::io::Result<()> {
    let mut textures = muxy_ui::terminal::ImageProbe::default();
    let start = std::time::Instant::now();
    let region = muxy_protocol::shared_memory::Region::create(&[1, 2, 3, 255])?;
    let shared = |id| {
        let mut picture = graphics(id, u64::from(id), false);
        picture.images[0].shared = Some(muxy_protocol::SharedPixels {
            name: region.name().to_owned(),
        });
        picture.placements.push(muxy_protocol::GraphicPlacement {
            image: id,
            id: 0,
            column: 0,
            row: 0,
            offset: [0, 0],
            size: [8, 16],
            source: [0, 0, 1, 1],
            z: 0,
        });
        super::super::graphics(&picture)
    };
    assert_eq!(textures.prepare(&shared(1), start), (1, vec![]));
    assert_eq!(textures.pixels(1, 1), Some([3, 2, 1, 255].as_slice()));
    let lost = shared(2);
    assert_eq!(textures.prepare(&lost, start), (1, vec![]));
    assert!(textures.pixels(2, 2).is_none());
    assert_eq!(textures.prepare(&lost, start), (0, vec![(2, vec![2])]));
    Ok(())
}

#[test]
fn remote_dimensions_and_history_pages_keep_the_live_image_loader() {
    use muxy_ui::terminal::ImagePixels;
    use std::sync::Arc;
    let mut cx = TestAppContext::single();
    let pane = cx.new(live_pane);
    let requests = record(&pane, &mut cx, history_request);
    let loader = |pane: &TerminalPane| {
        let ImagePixels::Shared(loader) = &pane.graphics.as_ref().unwrap().images[0].pixels else {
            panic!("missing shared image loader")
        };
        loader.clone()
    };
    let original = pane.update(&mut cx, |pane, cx| {
        let mut picture = graphics(1, 1, false);
        picture.images[0].shared = Some(muxy_protocol::SharedPixels {
            name: "/missing-muxy-test-image".into(),
        });
        pane.apply(&frame(pane, 1, picture), cx);
        let original = loader(pane);
        let mut delta = frame(pane, 2, graphics(1, 1, false));
        delta.size.cols += 1;
        delta.graphics = None;
        delta.rows = vec![row(0, "text")];
        pane.apply(&delta, cx);
        assert!(Arc::ptr_eq(&original, &loader(pane)));
        let grid = pane.grid.as_mut().unwrap();
        grid.history_total = 20;
        grid.history_cursor = Some(muxy_protocol::HistoryCursor(42));
        pane.scroll_to(3.0, cx);
        original
    });
    cx.run_until_parked();
    let request = requests.borrow()[0];
    pane.update(&mut cx, |pane, cx| {
        pane.receive_history(
            request,
            Ok(HistoryPage {
                links: None,
                rows: (0..10).map(|index| row(index, "older")).collect(),
                next: None,
                total_rows: 20,
                prompts: Vec::new(),
                screen: None,
                graphics: None,
            }),
            cx,
        );
        assert!(Arc::ptr_eq(&original, &loader(pane)));
        pane.apply(&frame(pane, 3, graphics(2, 1, false)), cx);
        assert!(matches!(
            pane.graphics.as_ref().unwrap().images[0].pixels,
            ImagePixels::Deferred
        ));
    });
}
