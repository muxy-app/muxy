mod support;

use muxy_ui::runtime::FluentBuilder;
use muxy_ui::{Align, Anchor, Anchored, Cursor, Justify, Paint, Radius, Space, Stack};
use std::cell::Cell;
use std::rc::Rc;

fn main() {
    let position = Rc::new(Cell::new(None));
    support::run(move |style| {
        let open = position.clone();
        let close = position.clone();
        Stack::new(style)
            .id("surface")
            .fill()
            .align(Align::Center)
            .justify(Justify::Center)
            .on_click(move |click, window, _| {
                open.set(Some(click.position));
                window.refresh();
            })
            .child("Click anywhere, including near a window edge")
            .when_some(position.get(), |surface, point| {
                let popup = Stack::new(style)
                    .id("popup")
                    .occlude(true)
                    .padding(Space::S5)
                    .background(Paint::Accent)
                    .text_paint(Paint::AccentForeground)
                    .radius(Radius::MD)
                    .cursor(Cursor::PointingHand)
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        close.set(None);
                        window.refresh();
                    })
                    .child("Click to dismiss");
                surface.child(
                    Anchored::new(popup)
                        .position(point)
                        .anchor(Anchor::TopLeft)
                        .offset(Space::S1, Space::S1)
                        .snap_to_window(Space::S3),
                )
            })
    });
}
