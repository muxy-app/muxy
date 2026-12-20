mod support;

use muxy_ui::{
    Direction, FontFamily, FontWeight, Length, Paint, Space, Span, Stack, Text, TextStyle,
};

fn main() {
    support::run(|style| {
        let summary = "The index is up to date. Open the activity log to see the files that changed during the last scan.";
        Stack::new(style)
            .direction(Direction::Column)
            .width(Length::scaled(260.0))
            .gap(Space::S5)
            .child(
                Text::new(style, "Scan complete in ")
                    .text_style(TextStyle::TITLE)
                    .span(
                        Span::new("0.4 s")
                            .family(FontFamily::Monospace)
                            .weight(FontWeight::BOLD)
                            .paint(Paint::Accent),
                    ),
            )
            .child(Text::new(style, summary).truncate())
            .child(
                Text::new(style, summary)
                    .line_clamp(2)
                    .text_paint(Paint::FgMuted),
            )
    });
}
