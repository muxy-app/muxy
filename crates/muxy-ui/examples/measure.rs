mod support;

use muxy_ui::{Align, Cursor, Justify, Length, Measure, Paint, Radius, Stack};
use std::cell::Cell;
use std::rc::Rc;

fn main() {
    let measured = Rc::new(Cell::new(None));
    let sampled = Rc::new(Cell::new(None));
    support::run(move |style| {
        let report = measured.clone();
        let latest = measured.clone();
        let sample = sampled.clone();
        let label = sampled.get().map_or_else(
            || "Click to measure this panel".to_owned(),
            |(width, height): (f32, f32)| format!("Last measurement  {width:.0} × {height:.0} px"),
        );
        Stack::new(style)
            .relative()
            .width(Length::relative(0.65))
            .height(Length::relative(0.4))
            .background(Paint::Surface)
            .radius(Radius::LG)
            .align(Align::Center)
            .justify(Justify::Center)
            .id("panel")
            .cursor(Cursor::PointingHand)
            .on_click(move |_, window, _| {
                sample.set(latest.get());
                window.refresh();
            })
            .child(label)
            .child(Measure::new(style, move |bounds| {
                report.set(Some((bounds.size.width.into(), bounds.size.height.into())));
            }))
    });
}
