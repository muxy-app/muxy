mod support;

use muxy_ui::{Align, Cursor, Justify, Layer, Length, Paint, Radius, Sides, Space, Stack};
use std::cell::Cell;
use std::rc::Rc;

fn main() {
    let front = Rc::new(Cell::new("Notes"));
    support::run(move |style| {
        let card = |title: &'static str, sides| {
            let active = front.get() == title;
            let front = front.clone();
            Stack::new(style)
                .id(title)
                .width(Length::scaled(192.0))
                .height(Length::scaled(112.0))
                .margin(sides, Space::S10)
                .align(Align::Center)
                .justify(Justify::Center)
                .background(if active { Paint::Accent } else { Paint::Raised })
                .text_paint(if active {
                    Paint::AccentForeground
                } else {
                    Paint::Fg
                })
                .radius(Radius::LG)
                .occlude(true)
                .cursor(Cursor::PointingHand)
                .on_click(move |_, window, _| {
                    front.set(title);
                    window.refresh();
                })
                .child(title)
        };
        Layer::new(style)
            .width(Length::scaled(300.0))
            .height(Length::scaled(220.0))
            .align(Align::Center)
            .justify(Justify::Center)
            .child_at(
                i32::from(front.get() == "Notes"),
                card("Notes", Sides::BOTTOM | Sides::RIGHT),
            )
            .child_at(
                i32::from(front.get() == "Calendar"),
                card("Calendar", Sides::TOP | Sides::LEFT),
            )
    });
}
