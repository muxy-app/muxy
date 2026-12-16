use super::*;
use crate::state::window::{
    Composer::{Closing, Floating, Loose},
    Overlay::{Marked, Unmarked},
    WindowUi,
};

#[test]
fn each_layer_hides_and_blocks_what_it_covers() {
    let mut ui = WindowUi::default();
    let answers = |ui: &WindowUi| {
        [
            ui.modal(),
            ui.hides_terminal_scroll(),
            ui.hides_webviews(),
            ui.hides_overlay_webviews(),
            ui.hides_spinners(),
            ui.blocks_pane_drag(),
        ]
    };
    assert_eq!(answers(&ui), [false; 6]);
    ui.overlay = Some(Marked);
    assert_eq!(answers(&ui), [true, true, true, false, false, true]);
    ui.overlay = Some(Unmarked);
    assert_eq!(answers(&ui), [true, true, true, false, true, true]);
    ui.overlay = None;
    ui.prompts
        .push_back((DialogId(1), crate::state::projects::Prompt::Close));
    assert_eq!(answers(&ui), [true, true, true, true, false, true]);
    ui.prompts.clear();
    ui.composer = Some(Floating);
    assert_eq!(answers(&ui), [false, true, true, false, true, true]);
    ui.composer = Some(Closing);
    assert_eq!(answers(&ui), [false, true, false, false, false, true]);
    ui.composer = Some(Loose);
    assert_eq!(answers(&ui), [false, true, false, false, false, false]);
}
