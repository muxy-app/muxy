mod support;

use muxy_ui::runtime::Role;
use muxy_ui::{
    Align, Cursor, Direction, Length, Paint, Radius, Scroll, ScrollState, Space, Spacer, Stack,
};

fn main() {
    let rows = ScrollState::new();
    support::run(move |style| {
        let jump = |label: &'static str, index| {
            let rows = rows.clone();
            Stack::new(style)
                .id(label)
                .role(Role::Button)
                .label(label)
                .padding(Space::S3)
                .radius(Radius::SM)
                .cursor(Cursor::PointingHand)
                .hover(|button| button.background(Paint::Hover))
                .on_click(move |_, window, _| {
                    rows.scroll_to_item(index);
                    window.refresh();
                })
                .child(label)
        };
        Stack::new(style)
            .width(Length::scaled(320.0))
            .direction(Direction::Column)
            .gap(Space::S3)
            .child(
                Stack::new(style)
                    .align(Align::Center)
                    .child("Activity")
                    .child(Spacer::new(style))
                    .child(jump("First", 0))
                    .child(jump("Last", 99)),
            )
            .child(
                Scroll::native(style, "activity", &rows)
                    .role(Role::List)
                    .label("Activity")
                    .height(Length::scaled(240.0))
                    .background(Paint::Surface)
                    .children((1..=100).map(|row| {
                        Stack::new(style)
                            .shrink(0.0)
                            .padding(Space::S4)
                            .child(format!("Entry {row}"))
                    })),
            )
    });
}
