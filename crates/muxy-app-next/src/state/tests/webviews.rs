use super::*;
use crate::test_support::Headless;
use muxy_app_core::browser::BrowserPane;
use muxy_core::shortcuts::ShortcutId as Id;
use rune::{Env, Key, Mods};

fn show(s: AppState) -> Headless {
    let mut h = ready(s, &[42]).into_headless((960.0, 620.0), Env::default());
    h.rt.state.model.settings.browser.home_page = "https://example.test/".into();
    h.rt.window_focus(true);
    settle(&mut h);
    h
}

fn settle(h: &mut Headless) {
    for _ in 0..3 {
        h.frame(Duration::from_millis(300));
    }
}

fn tab(h: &mut Headless, action: TabCmd) {
    h.post(Msg::Tab(Win::Main, action));
    settle(h);
}

#[test]
fn hiding_retains_the_slot_and_only_a_persisted_close_releases_it() {
    let (state, terminal) = terminal();
    let first = state.pane_tab(terminal).expect("terminal");
    let mut h = show(state);
    chrome::command(&mut h, Id::NewBrowserTab);
    settle(&mut h);
    let id = active(&h.rt.state.model.state);
    let second = h.rt.state.model.state.pane_tab(id).expect("browser");
    let slot = h.rt.native_views()[0].view_id;
    tab(&mut h, TabCmd::Select(first));
    assert_eq!(h.rt.native_views().len(), 0);
    assert_eq!(h.rt.state.pages.slot(id), Some(slot));
    tab(&mut h, TabCmd::Select(second));
    assert_eq!(h.rt.native_views()[0].view_id, slot);
    h.rt.state.runner.fail_next_save = true;
    tab(&mut h, TabCmd::Close(second));
    assert_eq!(h.rt.state.pages.slot(id), Some(slot));
    tab(&mut h, TabCmd::Close(second));
    assert!(h.rt.state.model.state.pane(id).is_none());
    assert!(h.rt.state.pages.slot(id).is_none());
    assert_eq!(h.rt.native_views().len(), 0);
}

#[test]
fn resize_and_zoom_keep_the_page_in_its_split() {
    let (mut s, terminal) = terminal();
    let id = s
        .split_browser(terminal, BrowserPane::default(), true)
        .expect("split");
    let mut h = show(s);
    let draw = &h.rt.native_views()[0];
    let slot = draw.view_id;
    let before = draw.rect;
    let tab_id = h.rt.state.model.state.pane_tab(id).expect("tab");
    let (x, y) =
        h.rt.find(&format!("divider-tab-{tab_id}-[]"))
            .expect("divider");
    h.rt.pointer_down(x, y);
    h.rt.pointer_move(x + 50.0, y);
    h.frame(Duration::ZERO);
    let after = h.rt.native_views()[0].rect;
    assert!(after[0] > before[0] && after[2] < before[2]);
    h.rt.pointer_up(x + 50.0, y);
    tab(&mut h, TabCmd::Zoom(terminal));
    assert_eq!(h.rt.native_views().len(), 0);
    tab(&mut h, TabCmd::Zoom(terminal));
    assert_eq!(h.rt.native_views()[0].view_id, slot);
}

#[test]
fn server_popover_cuts_out_its_controls_and_a_modal_hides_the_page() {
    let mut h = show(terminal().0);
    chrome::command(&mut h, Id::NewBrowserTab);
    settle(&mut h);
    let slot = h.rt.native_views()[0].view_id;
    h.click("project-connection-status");
    settle(&mut h);
    let (x, y) = h.rt.find("close-server").expect("popover");
    let draw = &h.rt.native_views()[0];
    assert!(draw.inert);
    assert!(
        draw.occluders.iter().any(|o| {
            let [left, top, width, height] = o.rect;
            o.is_opaque() && x >= left && y >= top && x < left + width && y < top + height
        }),
        "{:?}",
        draw.occluders
    );
    h.click("close-server");
    settle(&mut h);
    assert!(!h.rt.native_views()[0].inert);
    assert_eq!(h.rt.native_views()[0].occluders.len(), 0);
    chrome::command(&mut h, Id::ToggleCommandPalette);
    settle(&mut h);
    assert_eq!(h.rt.native_views().len(), 0);
    input::tap(&mut h, Key::Escape, Mods::NONE);
    settle(&mut h);
    assert_eq!(h.rt.native_views()[0].view_id, slot);
}

#[test]
fn overlapping_menu_and_popover_both_cut_through_the_page() {
    let mut h = show(terminal().0);
    chrome::command(&mut h, Id::NewBrowserTab);
    settle(&mut h);
    h.click("project-connection-status");
    settle(&mut h);
    let draw = &h.rt.native_views()[0];
    let pop = draw
        .occluders
        .iter()
        .find(|r| r.is_opaque())
        .expect("popover")
        .rect;
    let id = h.rt.state.model.main_tab().expect("tab").id;
    let ui =
        h.rt.state
            .model
            .windows
            .get_mut(&Win::Main)
            .expect("window");
    ui.menu_tab = Some(id);
    ui.tab_menu.open(Some(rune::PointerPress {
        x: pop[0],
        y: pop[1] + pop[3] * 0.5,
    }));
    h.post(Msg::Window(Win::Main, WindowCmd::RefreshFocus));
    settle(&mut h);
    let covers = &h.rt.native_views()[0].occluders;
    let rounded = covers
        .iter()
        .filter(|o| o.is_opaque() && o.radii.iter().any(|&r| r > 0.0));
    let same = |rect: [f32; 4]| {
        rect.iter()
            .zip(pop)
            .all(|(a, b)| (a - b).abs() < f32::EPSILON)
    };
    assert!(rounded.clone().any(|o| same(o.rect)), "{covers:?}");
    assert!(
        rounded.clone().any(|o| {
            let [x, y, w, h] = o.rect;
            !same(o.rect)
                && x < pop[0] + pop[2]
                && y < pop[1] + pop[3]
                && x + w > pop[0]
                && y + h > pop[1]
        }),
        "{covers:?}"
    );
}

#[test]
fn a_page_moves_to_the_detached_window_and_back_without_replacement() {
    use crate::state::moves::{Destination, Moving};
    let mut h = show(terminal().0);
    chrome::command(&mut h, Id::NewBrowserTab);
    settle(&mut h);
    let id = active(&h.rt.state.model.state);
    let slot = h.rt.native_views()[0].view_id;
    let browser = h.rt.state.model.main_tab().expect("browser").id;
    tab(
        &mut h,
        TabCmd::Drop(Moving::Tab(browser), Destination::Window(None)),
    );
    let window = h.rt.state.model.state.pane_window(id).expect("detached");
    assert_eq!(h.rt.native_views().len(), 0);
    h.rt.with_window(&window.to_string(), |w| {
        w.frame(0.);
        w.frame(0.35);
        assert_eq!(w.native_views()[0].view_id, slot);
        w.click(&format!("bar-return-{id}"));
    })
    .expect("shared window");
    settle(&mut h);
    assert_eq!(h.rt.shared_window_keys(), [] as [&str; 0]);
    assert_eq!(h.rt.native_views()[0].view_id, slot);
}

#[test]
fn browser_title_and_redirect_follow_only_the_current_page() {
    use polybrowser::BrowserEvent as E;
    let mut h = show(terminal().0);
    chrome::command(&mut h, Id::NewBrowserTab);
    settle(&mut h);
    let id = active(&h.rt.state.model.state);
    let d = &mut h.rt.state;
    let mut emit = |e| super::super::webview::simulate(d, id, e);
    let url = "https://example.test/redirect";
    emit(E::UrlChanged { url: url.into() });
    emit(E::TitleChanged {
        title: "E2E Home".into(),
    });
    assert_eq!(d.model.browser_title(id), Some("E2E Home"));
    let saved = muxy_app_core::store::load(&d.runner.state_path).expect("saved");
    assert_eq!(
        saved.browser(id).expect("redirected").url.as_deref(),
        Some(url)
    );
    super::super::webview::simulate(d, id, E::LoadStarted { url: url.into() });
    assert_ne!(d.model.browser_title(id), Some("E2E Home"));
}

#[test]
fn address_shortcut_replaces_the_current_url() {
    let mut h = show(terminal().0);
    chrome::command(&mut h, Id::NewBrowserTab);
    settle(&mut h);
    let id = active(&h.rt.state.model.state);
    chrome::command(&mut h, Id::BrowserFocusAddress);
    settle(&mut h);
    h.rt.paste("127.0.0.1:8765/next.html");
    settle(&mut h);
    input::tap(&mut h, Key::Enter, Mods::NONE);
    settle(&mut h);
    assert_eq!(
        h.rt.state
            .model
            .state
            .browser(id)
            .expect("tab")
            .url
            .as_deref(),
        Some("http://127.0.0.1:8765/next.html")
    );
}
