use super::super::{Effect, TimerKey, update};
use super::*;
use muxy_protocol::{GraphicFrame, GraphicImage, GraphicPlacement, ImageFrame, PlaybackState};

fn setup() -> (Harness, PaneId) {
    let (state, id) = terminal();
    let mut h = ready(state, &[42]);
    h.session(viewport(id));
    h.attached(LOCAL, id, session(42), false);
    h.take_work(LOCAL);
    (h, id)
}

fn still(id: u32, key: u8) -> Graphics {
    let image = GraphicImage {
        id,
        generation: key.into(),
        width: 1,
        height: 1,
        rgba: [key, 2, 3, 255].into(),
        ..Default::default()
    };
    let p = GraphicPlacement {
        image: id,
        id: 0,
        column: 0,
        row: 0,
        offset: [0, 0],
        size: [8, 16],
        source: [0, 0, 1, 1],
        z: 0,
    };
    Graphics {
        images: vec![image],
        placements: vec![p],
        ..Default::default()
    }
}

fn frame(seq: u64, graphics: Option<Graphics>) -> Msg {
    let mut frame = row_frame(seq, 1, "text");
    frame.graphics = graphics;
    event(frame)
}

fn event(frame: muxy_protocol::ScreenFrame) -> Msg {
    let channel = ChannelId(1);
    Msg::ingress(
        LOCAL,
        1,
        Update::Event(ClientEvent::Frame { channel, frame }),
    )
}

fn shown(h: &Harness) -> Vec<u8> {
    h.runtime(h.active())
        .images
        .iter()
        .flat_map(|i| &i.pictures)
        .map(|p| p.pixels.rgba()[0])
        .collect()
}

fn reply(h: &mut Harness, image: u32, keys: &[u64], received: &[u8]) {
    let frames = received
        .iter()
        .map(|&k| ImageFrame {
            key: k.into(),
            width: 1,
            height: 1,
            rgba: [k, 2, 3, 255].into(),
        })
        .collect();
    h.local(Update::ImageFrames {
        pane: h.active(),
        image,
        keys: keys.into(),
        result: Ok(frames),
    });
}

#[test]
fn replacements_keep_the_last_picture_until_ready_and_release_superseded_pixels() {
    let (mut h, _) = setup();
    let first = still(1, 1);
    let bytes = std::sync::Arc::downgrade(&first.images[0].rgba);
    h.send(frame(1, Some(first)));
    let mut same = still(1, 1);
    same.defer_pixels();
    h.send(frame(2, Some(same.clone())));
    assert_eq!(shown(&h), [1]);
    assert!(matches!(
        h.take_work(LOCAL).as_slice(),
        [(_, Work::Ack(_, 1)), (_, Work::Ack(_, 2))]
    ));
    same.images[0].generation = 2;
    h.send(frame(3, Some(same)));
    assert_eq!(shown(&h), [1]);
    reply(&mut h, 1, &[2], &[3]);
    assert_eq!(shown(&h), [3]);
    assert!(bytes.upgrade().is_none());
    let mut other = still(2, 7);
    other.defer_pixels();
    h.send(frame(4, Some(other)));
    assert_eq!(shown(&h), [3]);
    reply(&mut h, 2, &[7], &[]);
    assert_eq!(shown(&h), [] as [u8; 0]);
    let mut previous = bytes;
    for id in 3..10 {
        let image = still(id, 8);
        let current = std::sync::Arc::downgrade(&image.images[0].rgba);
        h.send(frame(id.into(), Some(image)));
        assert!(previous.upgrade().is_none());
        previous = current;
    }
    h.send(frame(10, Some(Graphics::default())));
    assert_eq!(shown(&h), [] as [u8; 0]);
    assert!(previous.upgrade().is_none());
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn shared_read_delays_the_latest_ack_and_a_lost_mapping_falls_back_to_the_server()
-> std::io::Result<()> {
    let (mut h, id) = setup();
    let region = muxy_protocol::shared_memory::Region::create(&[7, 2, 3, 255])?;
    let mut shared = still(1, 1);
    shared.defer_pixels();
    shared.images[0].shared = Some(muxy_protocol::SharedPixels {
        name: region.name().into(),
    });
    let start = |h: &mut Harness, seq| {
        let out = update(&mut h.desktop.model, frame(seq, Some(shared.clone())));
        assert!(!out.iter().any(|e| matches!(e, Effect::Send(..))));
        out.into_iter()
            .find_map(|e| match e {
                Effect::ReadPixels(_, b) => b.start(id, None),
                _ => None,
            })
            .expect("read")
    };
    let done = start(&mut h, 1);
    h.send(frame(2, None));
    assert!(h.take_work(LOCAL).is_empty());
    h.send(done);
    assert_eq!(shown(&h), [7]);
    assert!(matches!(
        h.take_work(LOCAL).as_slice(),
        [(_, Work::Ack(_, 2))]
    ));
    h.send(frame(3, Some(Graphics::default())));
    let stale = start(&mut h, 4);
    h.desktop.model.set_screen(
        id,
        Screen::Snapshot(muxy_client::RunGrid::from_saved(screen())),
        &mut vec![],
    );
    h.send(stale);
    assert!(!sent!(h, Work::Ack(_, 4) | Work::ImageFrames { .. }));
    let (mut h, _) = setup();
    h.send(frame(1, Some(shared)));
    assert!(sent!(h, Work::ImageFrames { image: 1, keys, .. } if keys == [1]));
    Ok(())
}

#[test]
fn frozen_history_keeps_its_picture_while_new_live_pixels_arrive() {
    let (mut h, id) = setup();
    h.desktop.model.terminal.options.scroll_on_output = false;
    h.send(frame(1, Some(still(1, 1))));
    let mut out = vec![];
    h.desktop.model.scroll_to(id, 3.0, &mut out);
    let request = h.runtime(id).scroll.pending.expect("page");
    let mut page = history::page(1, 10, 0);
    let mut image = still(2, 7);
    image.placements[0].row = 9;
    let bytes = std::sync::Arc::downgrade(&image.images[0].rgba);
    page.graphics = Some(image);
    h.local(Update::History {
        pane: id,
        request,
        result: Ok(page),
    });
    h.send(frame(2, Some(still(1, 2))));
    let grid = h.runtime(id).displayed().expect("history");
    assert!(
        grid.graphics
            .placements
            .iter()
            .any(|p| p.image == 2 && p.row == -1)
    );
    assert!(shown(&h).contains(&7));
    h.send(Msg::TerminalBinding(
        Win::Main,
        id,
        muxy_app_core::settings::TerminalAction::ScrollBottom,
    ));
    assert_eq!(shown(&h), [2]);
    assert!(bytes.upgrade().is_none());
}

#[test]
fn animation_resumes_after_loading_skips_empty_frames_and_stops_at_its_loop_limit() {
    let (mut h, id) = setup();
    let mut g = still(1, 1);
    g.defer_pixels();
    g.images[0].frames = [40, 0, 100]
        .into_iter()
        .zip(1..)
        .map(|(gap, key)| GraphicFrame { gap, key })
        .collect();
    g.images[0].playback.state = PlaybackState::Loading;
    h.send(frame(1, Some(g.clone())));
    h.send(frame(2, Some(g.clone())));
    reply(&mut h, 1, &[1, 2, 3], &[1]);
    let requests: Vec<_> = h
        .sent(LOCAL)
        .filter_map(|w| match w {
            Work::ImageFrames { keys, .. } => Some(keys),
            _ => None,
        })
        .collect();
    assert_eq!(requests, [vec![1, 2, 3], vec![2, 3]]);
    reply(&mut h, 1, &[2, 3], &[2, 3]);
    let tick = |h: &mut Harness, ms| {
        h.desktop.model.frame_time = f64::from(ms) / 1000.0;
        let effects = update(&mut h.desktop.model, Msg::Timer(TimerKey::Images(id)));
        let wait = effects.iter().find_map(|e| match e {
            Effect::Timer(TimerKey::Images(_), Some(d)) => Some(d.as_millis()),
            _ => None,
        });
        (shown(h), wait)
    };
    assert_eq!(tick(&mut h, 39), (vec![1], Some(1)));
    assert_eq!(tick(&mut h, 40), (vec![3], Some(100)));
    assert_eq!(tick(&mut h, 140), (vec![3], None));
    g.images[0].playback.state = PlaybackState::Running;
    g.images[0].playback.loops = 2;
    update(&mut h.desktop.model, frame(3, Some(g.clone())));
    assert_eq!(tick(&mut h, 141), (vec![1], Some(39)));
    assert_eq!(tick(&mut h, 180), (vec![3], Some(100)));
    assert_eq!(tick(&mut h, 280), (vec![3], None));
    g.images[0].playback.state = PlaybackState::Stopped;
    g.images[0].playback.frame = 1;
    h.send(frame(4, Some(g)));
    assert_eq!(tick(&mut h, 500), (vec![2], None));
}

#[test]
fn failed_requests_retry_after_a_delay_without_exceeding_the_inflight_limit() {
    let (mut h, pane) = setup();
    let mut g = Graphics::default();
    for i in 1..=6 {
        let image = still(i, 1);
        g.images.extend(image.images);
        g.placements.extend(image.placements);
    }
    g.defer_pixels();
    h.send(frame(1, Some(g)));
    let requests = |h: &mut Harness| {
        h.sent(LOCAL)
            .filter_map(|w| match w {
                Work::ImageFrames { image, .. } => Some(image),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(requests(&mut h), [1, 2, 3, 4]);
    h.local(Update::ImageFrames {
        pane,
        image: 1,
        keys: vec![1],
        result: Err(ClientError::Disconnected),
    });
    reply(&mut h, 2, &[1], &[]);
    assert_eq!(requests(&mut h), [5, 6]);
    reply(&mut h, 3, &[1], &[1]);
    assert_eq!(requests(&mut h), [] as [u32; 0]);
    h.desktop.model.frame_time = 1.0;
    let effects = update(&mut h.desktop.model, Msg::Timer(TimerKey::Images(pane)));
    assert!(effects.iter().any(
        |e| matches!(e, Effect::Send(_, w) if matches!(**w, Work::ImageFrames { image: 1, .. }))
    ));
}

#[test]
#[allow(clippy::float_cmp)]
fn cropped_images_follow_cell_offsets_clip_at_the_pane_and_straddle_fills_and_text() {
    use rune::render::Kind::{Glyph, Image, Rect};
    let mut h = input::focused();
    let viewport = input::runtime(&mut h).viewport.expect("pane");
    let (x, y) = input::grid_origin(&h);
    let (cw, ch) = (
        f32::from(viewport.cell.width),
        f32::from(viewport.cell.height),
    );
    let mut graphics = still(1, 1);
    let img = &mut graphics.images[0];
    img.width = 4;
    img.height = 4;
    img.rgba = vec![255; 64].into();
    let base = graphics.placements.remove(0);
    graphics.placements = [0, i32::MIN / 2, i32::MIN]
        .map(|z| GraphicPlacement {
            column: 1,
            row: -1,
            offset: [0, 8],
            size: [16, 40],
            source: [1, 1, 2, 2],
            z,
            ..base
        })
        .into();
    let mut screen = row_frame(1, 1, "abc");
    screen.cursor.visible = false;
    screen.size = viewport.size;
    screen.graphics = Some(graphics);
    screen.rows[0].runs[0].style.bg = muxy_protocol::Color::Indexed(4);
    h.post(event(screen));
    h.frame(Duration::ZERO);
    let scene = h.rt.instances();
    let images: Vec<_> = scene
        .iter()
        .enumerate()
        .filter(|(_, i)| i.kind() == Some(Image))
        .collect();
    assert_eq!(images.len(), 3);
    let (back, img) = images[0];
    assert_eq!(img.clip, [x + cw, y, x + 3.0 * cw, y + 2.0 * ch]);
    assert_eq!(img.rect, [x, (y - 1.75 * ch).round(), 4.0 * cw, 5.0 * ch]);
    let (middle, front) = (images[1].0, images[2].0);
    assert!(
        scene[back + 1..middle]
            .iter()
            .any(|i| i.kind() == Some(Rect))
    );
    assert!(
        scene[middle + 1..front]
            .iter()
            .any(|i| i.kind() == Some(Glyph))
    );
}
