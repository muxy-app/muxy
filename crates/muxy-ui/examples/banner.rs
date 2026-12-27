mod support;

use muxy_ui::controls::Button;
use muxy_ui::runtime::IntoElement;
use muxy_ui::toast::{Banner, ToastKind};
use std::cell::Cell;
use std::rc::Rc;

fn main() {
    let synced = Rc::new(Cell::new(false));
    support::run(move |style| {
        let retry = synced.clone();
        if synced.get() {
            return Banner::new(style, "synced", ToastKind::Success, "Backup complete", None)
                .into_element();
        }
        Banner::lasting(
            style,
            "offline",
            ToastKind::Warning,
            "Backup paused",
            Some("The external drive is offline."),
        )
        .into_element()
        .child(
            Button::new(style, "retry", "Retry")
                .named("Retry backup")
                .on_activate(move |_, window, _| {
                    retry.set(true);
                    window.refresh();
                }),
        )
    });
}
