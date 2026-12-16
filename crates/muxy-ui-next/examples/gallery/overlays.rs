use muxy_ui_next::{
    Button, ButtonKind, OverlayStack, Placement, Popover, Text, motion, theme::Metrics,
};
use rune::{Cx, El, col, row};

use super::Gallery;

#[derive(Default)]
pub(super) struct Samples {
    popover: Option<Placement>,
}

pub(super) fn samples(s: &Gallery, stack: &mut OverlayStack<Gallery>) -> El {
    let k = &s.kit;
    let m = k.ext::<Metrics>();
    let mut bar = row().w_full().center_y().gap(m.space_8()).flex_wrap();
    for (key, side) in [
        ("Below", Placement::BottomStart),
        ("Above", Placement::Top),
        ("Left", Placement::Left),
    ] {
        let trigger = Button::new(ButtonKind::Secondary, key)
            .build(k)
            .on_press(move |s: &mut Gallery| s.samples.popover = Some(side));
        let popup = (s.samples.popover == Some(side)).then(|| Popover {
            name: "Current project",
            placement: side,
            boundary: Some("samples"),
            body: col()
                .gap(m.space_8())
                .child(Text::Title.truncated(k, "Current project"))
                .child(
                    Text::Mono
                        .truncated(k, "~/Projects/muxy")
                        .color(k.c.text_muted),
                )
                .child(
                    Button::new(ButtonKind::Primary, "Done")
                        .build(k)
                        .on_press(|s: &mut Gallery| s.samples.popover = None),
                ),
        });
        bar.push_child(stack.popover(key, trigger, popup, |s, _| s.samples.popover = None));
    }
    bar
}

pub(super) fn preview(s: &Gallery, cx: &mut Cx<Gallery>) -> El {
    let k = &s.kit;
    let root = motion::root(col(), cx, false)
        .key("samples")
        .w_full()
        .h_full()
        .center()
        .padding(k.ext::<Metrics>().space_32())
        .fill(k.c.bg_base);
    let mut stack = OverlayStack::new(k, cx);
    let bar = samples(s, &mut stack);
    stack.mount(root.child(bar))
}
