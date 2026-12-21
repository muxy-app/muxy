mod support;

use muxy_ui::controls::{self, Button, ButtonKind, IconButton, Switch};
use muxy_ui::form::Form;
use muxy_ui::icon::Icon;
use muxy_ui::motion::{Animate, Easing};
use muxy_ui::popover::Popover;
use muxy_ui::runtime::{IntoElement, Point, px};
use muxy_ui::scrollbar::{ScrollGrab, Scrollbar};
use muxy_ui::{Drawing, Grid, Length, Paint, Scroll, ScrollState, Space, Stack, navigation};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

fn scroll_track(
    style: &muxy_ui::Style,
    scroll: &ScrollState,
    drag: &Rc<Cell<Option<(ScrollGrab, muxy_ui::runtime::Pixels)>>>,
) -> impl IntoElement {
    let start = drag.clone();
    let active = drag.clone();
    let moving = drag.clone();
    let finish = drag.clone();
    let initial = scroll.clone();
    let state = scroll.clone();
    Scrollbar::new(style, "track", scroll)
        .on_grab(move |grab, window, _| {
            start.set(Some((*grab, initial.offset().y)));
            window.refresh();
        })
        .track_drag(
            move |_| active.get().is_some(),
            move |at, window, _| {
                if let Some((grab, offset)) = moving.get() {
                    let y = offset - (at.y - grab.pointer) * grab.ratio;
                    state.set_offset(Point::new(
                        state.offset().x,
                        y.clamp(-state.max_offset().y, px(0.0)),
                    ));
                    window.refresh();
                }
            },
            move |(), _, _| finish.set(None),
        )
        .absolute()
        .right(Length::ZERO)
        .height(Length::FULL)
}

fn main() {
    let scroll = ScrollState::new();
    let drag = Rc::new(Cell::new(None));
    let filled = Rc::new(Cell::new(false));
    support::run(move |style| {
        let toggle = filled.clone();
        let enabled = filled.get();
        let reset = scroll.clone();
        let header = navigation::item(style, "first", "First item", false, move |_, window, _| {
            reset.scroll_to_top_of_item(0);
            window.refresh();
        })
        .child("First item");
        let control =
            Switch::new(style, "fill", "Fill", enabled).on_activate(move |_, window, _| {
                toggle.set(!enabled);
                window.refresh();
            });
        let clear = filled.clone();
        let position = scroll.clone();
        let reset_button = Button::new(style, ("reset", 1usize), "Reset")
            .kind(ButtonKind::Outlined)
            .on_activate(move |_, window, _| {
                clear.set(false);
                position.set_offset_preserving_target(Point::default());
                window.refresh();
            });
        let last = scroll.clone();
        let end = IconButton::toolbar(style, "last", "Last item", Icon::ChevronDown).on_activate(
            move |_, window, _| {
                last.reveal_item(39);
                window.refresh();
            },
        );
        let items = Scroll::with_state(style, "items", &scroll)
            .fill()
            .children((0_usize..40).map(|row| {
                Grid::new(style, 4)
                    .width(Length::FULL)
                    .fixed()
                    .gap(Space::S3)
                    .children((0..4).map(move |col| {
                        let index = row * 4 + col;
                        let drawing = Drawing::new(style, move |bounds, canvas| {
                            if enabled {
                                canvas.rect(bounds, px(4.0), Paint::AccentSoft);
                            }
                            canvas.stroke(
                                [bounds.origin, bounds.bottom_right()],
                                px(2.0),
                                None,
                                Paint::Accent,
                            );
                        })
                        .size(Length::scaled(30.0));
                        Stack::new(style)
                            .padding(Space::S2)
                            .child(drawing)
                            .child(format!("{}", index + 1))
                            .animate(
                                ("tile", index),
                                Duration::from_millis(240),
                                Easing::EaseOutQuint,
                                Stack::opacity,
                            )
                    }))
            }));
        Popover::new(style)
            .surface()
            .width(Length::scaled(420.0))
            .child(
                controls::card(style)
                    .flex_layout(muxy_ui::Direction::Row)
                    .align(muxy_ui::Align::Center)
                    .child(header)
                    .child(controls::badge(style, enabled).child(if enabled {
                        "Filled"
                    } else {
                        "Outline"
                    }))
                    .child(reset_button)
                    .child(end),
            )
            .child(Form::new(style).row("Fill", None, control.into_any_element(), false))
            .child(
                Stack::new(style)
                    .relative()
                    .height(Length::scaled(260.0))
                    .child(items)
                    .child(scroll_track(style, &scroll, &drag)),
            )
            .child(Drawing::matrix(style, 9, 1, |x, y| x == y || x + y == 8).size(px(44.0)))
    });
}
