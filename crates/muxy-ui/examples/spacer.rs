mod support;

use muxy_ui::{Align, Length, Paint, Radius, Space, Spacer, Stack, Text};

fn main() {
    support::run(|style| {
        Stack::new(style)
            .width(Length::relative(0.8))
            .align(Align::Center)
            .background(Paint::Surface)
            .radius(Radius::MD)
            .padding(Space::S7)
            .child("Downloads")
            .child(Spacer::new(style))
            .child(Text::new(style, "3 remaining").text_paint(Paint::FgMuted))
    });
}
