use super::*;
use crate::test_support::Headless;
use rune::render::{Gpu, Offscreen, Renderer};

fn window(mut h: Harness, peek: bool, opacity: Option<f32>) -> Headless {
    h.desktop.model.settings.appearance.sidebar_auto_hide = peek;
    h.desktop.model.settings.appearance.sidebar_expanded = true;
    h.desktop.model.terminal.options.background_opacity = opacity;
    let mut h = tabs::window(h);
    h.rt.set_transparent(true);
    h.frame(Duration::ZERO);
    h
}

fn drag(h: &mut Headless, key: &str, x: f32, y: f32) {
    let (from_x, from_y) = h.rt.find(key).expect("drag source");
    h.rt.pointer_down(from_x, from_y);
    h.frame(Duration::ZERO);
    h.rt.pointer_move(x, y);
}

fn workspace_motion(mut sample: impl FnMut(&mut Headless, &str)) {
    let (state, id) = terminal();
    let mut h = ready(state, &[42]);
    h.session(viewport(id));
    h.local(attached(id, session(42), 1, false));
    let mut h = window(h, false, Some(1.0));
    sample(&mut h, "rest");
    for name in ["collapse", "expand"] {
        h.click("toggle-sidebar");
        sample(&mut h, name);
    }
    h.click("project-connection-status");
    sample(&mut h, "popover open");
    assert!(h.rt.find("stop-project-server").is_some());
    h.key(rune::Key::Escape.into());
    sample(&mut h, "popover close");
    assert!(h.rt.find("stop-project-server").is_none());
    h.post(Msg::Tab(Win::Main, TabCmd::Split(id, Right)));
    sample(&mut h, "split");
    let other = active(&h.rt.state.model.state);
    assert_ne!(other, id);
    h.post(Msg::Session(Win::Main, Close(other)));
    sample(&mut h, "close split");
    assert_eq!(active(&h.rt.state.model.state), id);

    let (h, first, _) = attached_split();
    let mut h = window(h, true, None);
    h.rt.pointer_move(5.0, 100.0);
    h.frame(Duration::ZERO);
    h.frame(Duration::from_millis(110));
    sample(&mut h, "peek");
    assert!(h.rt.state.model.sidebar.peek.open());
    h.rt.pointer_leave();
    h.frame(Duration::ZERO);
    h.frame(Duration::from_millis(310));
    sample(&mut h, "unpeek");
    assert!(!h.rt.state.model.sidebar.peek.open());
    drag(&mut h, &format!("header-handle-{first}"), 650.0, 300.0);
    sample(&mut h, "pane drag");
    assert!(h.rt.find("drop-mark").is_some());
    h.rt.pointer_move(890.0, 300.0);
    sample(&mut h, "pane indicator");
    h.rt.pointer_up(890.0, 300.0);
    sample(&mut h, "pane drop");

    let (h, [first_tab, second_tab]) = tabs::fixture();
    let mut h = window(h, false, None);
    let (x, y) =
        h.rt.find(&format!("tab-cell-{second_tab}"))
            .expect("second");
    drag(&mut h, &format!("tab-cell-{first_tab}"), x + 4.0, y);
    sample(&mut h, "reorder");
    assert!(h.rt.state.model.windows[&Win::Main].tab_drag.is_some());
    h.rt.pointer_up(x + 4.0, y);
    sample(&mut h, "settle");
    drag(&mut h, &format!("tab-cell-{second_tab}"), 890.0, 300.0);
    sample(&mut h, "tab drag");
    assert!(h.rt.find("drop-mark").is_some());
    h.rt.pointer_up(890.0, 300.0);
    sample(&mut h, "tab drop");
    assert!(
        h.rt.state
            .model
            .state
            .current_project()
            .expect("home")
            .groups()
            .is_some()
    );
}

#[test]
fn workspace_motion_keeps_the_window_opaque() {
    let Some(gpu) = Gpu::test_headless() else {
        return;
    };
    let target = Offscreen::new(&gpu.device, 900, 600);
    let mut renderer = Renderer::new(&gpu.device, target.format());
    let mut capture = |h: &mut Headless, dt| {
        h.frame(Duration::from_millis(dt));
        renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut h.rt);
        target.read(&gpu.device)
    };
    workspace_motion(|h, name| {
        let mut elapsed = 0;
        for dt in [0, 16, 32, 48, 64, 200] {
            elapsed += dt;
            let pixels = capture(h, dt);
            let leak = pixels.as_chunks::<4>().0.iter().position(|p| p[3] != 255);
            assert_eq!(leak, None, "{name} at {elapsed}ms, first nonopaque pixel");
        }
    });
    let (h, first, _) = attached_split();
    let mut h = window(h, false, Some(0.5));
    let mut check = |h: &mut Headless| {
        for dt in [0, 16, 48, 64, 250] {
            let pixels = capture(h, dt);
            let alpha = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[3])
                .min()
                .expect("pixels");
            assert!((127..=128).contains(&alpha));
            assert_eq!(pixels[(400 * 900 + 325) * 4 + 3], alpha);
        }
    };
    check(&mut h);
    h.click("toggle-sidebar");
    check(&mut h);
    drag(&mut h, &format!("header-handle-{first}"), 750.0, 300.0);
    check(&mut h);
    assert!(h.rt.find("drop-mark").is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn vibrancy_works_without_transparency_and_yields_to_accessibility() {
    let (mut h, _, _) = attached_split();
    h.desktop.model.terminal.options.background_vibrancy = 60;
    assert!(crate::terminal::transparent(&h.desktop.model.terminal));
    let mut h = window(h, false, Some(1.));
    assert_eq!(h.rt.system_materials().len(), 1);
    h.rt.update(|d, _| d.model.quick.opaque = true);
    h.frame(Duration::ZERO);
    assert_eq!(h.rt.system_materials().len(), 0);
}
