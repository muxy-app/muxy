use muxy_core::shortcuts::ShortcutId;
use muxy_ui::components::IconGlyph;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{FluentBuilder, FontWeight};
use muxy_ui::{
    Align, BorderWidth, Direction, Justify, Length, Radius, Sides, Space, Stack, TextStyle,
};

use super::kit::{
    CYAN, Frame, INDIGO, RAISED, TEXT, VIOLET, app_window, card, cursor, dim, line, mono, muted,
    place, solid, text, tint,
};
use super::shortcuts::{Beat, keys};
use super::timeline::{cycle, ease_in_out, progress, rise, typed};
use crate::l10n::tr;

pub(super) const STILL: f32 = 5.4;

const PERIOD: f32 = 12.0;
const WINDOW_X: f32 = 28.0;
const WINDOW_Y: f32 = 44.0;
const WINDOW_WIDTH: f32 = 436.0;
const WINDOW_HEIGHT: f32 = 372.0;
const BAR: f32 = 26.0;
const COMPOSER_X: f32 = 24.0;
const COMPOSER_WIDTH: f32 = 388.0;
const COMPOSER_HEIGHT: f32 = 168.0;
const LINE_ONE: &str = "Fix the failing checkout test.";
const LINE_TWO: &str = "Keep the API the same and add a regression test.";
const TYPING_RATE: f32 = 30.0;
const OPEN_AT: f32 = 0.9;
const TYPE_AT: f32 = 1.3;
const SECOND_LINE_AT: f32 = 2.5;
const ATTACH_AT: f32 = 4.3;
const ALL_SPLITS_AT: f32 = 5.0;
const SEND_AT: f32 = 6.5;

const BEATS: [Beat; 2] = [
    Beat {
        start: 0.2,
        end: 3.4,
        press: OPEN_AT - 0.1,
        shortcut: ShortcutId::ToggleComposer,
    },
    Beat {
        start: 5.7,
        end: 8.6,
        press: SEND_AT,
        shortcut: ShortcutId::ComposerSubmit,
    },
];

pub(super) fn scene(frame: &Frame) -> Stack {
    let local = cycle(frame.t, PERIOD);
    let opened = rise(local, OPEN_AT, 0.35);
    let sent = ease_in_out(progress(local, SEND_AT + 0.15, 0.3));
    let shown = opened * (1.0 - sent);
    let keys_y = WINDOW_Y + WINDOW_HEIGHT + 16.0;
    Stack::block(frame.style)
        .fill()
        .relative()
        .child(
            app_window(frame, WINDOW_X, WINDOW_Y, WINDOW_WIDTH, WINDOW_HEIGHT)
                .child(tab_bar(frame))
                .child(pane(frame, 0.0, "claude", local))
                .child(pane(frame, WINDOW_WIDTH / 2.0, "codex", local))
                .child(composer(frame, shown, local)),
        )
        .child(keys(
            frame,
            &BEATS[0],
            tr!("Open the composer"),
            local,
            keys_y,
        ))
        .child(keys(frame, &BEATS[1], tr!("Send it"), local, keys_y))
}

fn tab_bar(frame: &Frame) -> Stack {
    place(frame, 46.0, 0.0, WINDOW_WIDTH - 46.0, BAR)
        .flex_layout(Direction::Row)
        .align(Align::Center)
        .gap(Space::S2)
        .child(
            Stack::new(frame.style)
                .align(Align::Center)
                .height(Length::scaled(18.0))
                .padding_on(Sides::HORIZONTAL, Space::S4)
                .radius(Radius::scaled(5.0))
                .background(tint(0xff_ff_ff, 0.08))
                .child(text(frame, 9.5, tint(TEXT, 0.92), "web-app")),
        )
}

fn pane(frame: &Frame, x: f32, program: &'static str, local: f32) -> Stack {
    let arrived = progress(local, SEND_AT + 0.35, 0.2);
    let ending = 1.0 - progress(local, PERIOD - 0.6, 0.45);
    place(frame, x, BAR, WINDOW_WIDTH / 2.0, WINDOW_HEIGHT - BAR)
        .clip(true)
        .border_width(Sides::TOP, BorderWidth::Hairline)
        .when(x > 0.0, |item| {
            item.border_width(Sides::LEFT, BorderWidth::Hairline)
        })
        .border_paint(line())
        .padding(Space::S5)
        .flex_layout(Direction::Column)
        .gap(Space::S2)
        .child(
            Stack::new(frame.style)
                .align(Align::Center)
                .gap(Space::scaled(5.0))
                .child(mono(frame, 9.5, tint(CYAN, 0.92), "❯"))
                .child(mono(frame, 9.5, tint(TEXT, 0.9), program)),
        )
        .child(
            Stack::new(frame.style)
                .direction(Direction::Column)
                .gap(Space::S2)
                .opacity(arrived * ending)
                .child(mono(frame, 9.5, tint(TEXT, 0.9), LINE_ONE))
                .child(mono(
                    frame,
                    9.5,
                    tint(TEXT, 0.9),
                    "Keep the API the same and",
                ))
                .child(mono(frame, 9.5, tint(TEXT, 0.9), "add a regression test."))
                .child(mono(frame, 9.5, muted(), "[Image 1]"))
                .child(
                    mono(frame, 9.5, tint(VIOLET, 0.95), "✻ Working").opacity(progress(
                        local,
                        SEND_AT + 1.0,
                        0.2,
                    )),
                ),
        )
}

fn composer(frame: &Frame, shown: f32, local: f32) -> Stack {
    let y = WINDOW_HEIGHT - 14.0 - COMPOSER_HEIGHT + (1.0 - shown) * 24.0;
    let first = typed(LINE_ONE, local, TYPE_AT, TYPING_RATE);
    let second = typed(LINE_TWO, local, SECOND_LINE_AT, TYPING_RATE);
    let writing = local < ATTACH_AT;
    card(frame, COMPOSER_X, y, COMPOSER_WIDTH, COMPOSER_HEIGHT)
        .background(solid(RAISED))
        .opacity(shown)
        .clip(true)
        .flex_layout(Direction::Column)
        .child(
            Stack::new(frame.style)
                .align(Align::Center)
                .fixed()
                .height(Length::scaled(30.0))
                .padding_on(Sides::HORIZONTAL, Space::S6)
                .border_width(Sides::BOTTOM, BorderWidth::Hairline)
                .border_paint(line())
                .child(
                    text(frame, 10.5, tint(TEXT, 0.95), tr!("Composer"))
                        .text_style(TextStyle::default().weight(FontWeight::SEMIBOLD)),
                ),
        )
        .child(
            Stack::new(frame.style)
                .direction(Direction::Column)
                .flexible()
                .gap(Space::scaled(5.0))
                .padding(Space::S6)
                .child(mono(frame, 10.5, tint(TEXT, 0.94), first.to_owned()))
                .child(
                    Stack::new(frame.style)
                        .align(Align::Center)
                        .gap(Space::scaled(3.0))
                        .child(mono(frame, 10.5, tint(TEXT, 0.94), second.to_owned()))
                        .when(writing && local >= TYPE_AT, |row| {
                            row.child(cursor(frame, 10.5, muted()))
                        }),
                )
                .child(attachment(frame, local)),
        )
        .child(footer(frame, local))
}

fn attachment(frame: &Frame, local: f32) -> Stack {
    let attached = rise(local, ATTACH_AT, 0.25);
    Stack::new(frame.style)
        .align(Align::Center)
        .fixed()
        .gap(Space::scaled(5.0))
        .opacity(attached)
        .child(IconGlyph::new(Icon::File, frame.px(11.0), solid(VIOLET)))
        .child(mono(frame, 10.0, tint(VIOLET, 0.95), "[Image 1]"))
}

fn footer(frame: &Frame, local: f32) -> Stack {
    let all_splits = local >= ALL_SPLITS_AT;
    Stack::new(frame.style)
        .align(Align::Center)
        .fixed()
        .justify(Justify::SpaceBetween)
        .height(Length::scaled(36.0))
        .padding_on(Sides::HORIZONTAL, Space::S6)
        .border_width(Sides::TOP, BorderWidth::Hairline)
        .border_paint(line())
        .child(
            Stack::new(frame.style)
                .align(Align::Center)
                .gap(Space::S3)
                .child(
                    Stack::new(frame.style)
                        .align(Align::Center)
                        .fixed()
                        .justify(Justify::Center)
                        .size(Length::scaled(13.0))
                        .radius(Radius::scaled(3.0))
                        .border_width(Sides::ALL, BorderWidth::Hairline)
                        .border_paint(if all_splits { solid(INDIGO) } else { dim() })
                        .when(all_splits, |tick| tick.background(solid(INDIGO)))
                        .when(all_splits, |tick| {
                            tick.child(IconGlyph::new(
                                Icon::Check,
                                frame.px(10.0),
                                solid(0xff_ff_ff),
                            ))
                        }),
                )
                .child(text(
                    frame,
                    10.0,
                    if all_splits {
                        tint(TEXT, 0.92)
                    } else {
                        muted()
                    },
                    tr!("Send to all splits"),
                )),
        )
        .child(
            Stack::new(frame.style)
                .align(Align::Center)
                .height(Length::scaled(22.0))
                .padding_on(Sides::HORIZONTAL, Space::S6)
                .radius(Radius::scaled(5.0))
                .background(solid(INDIGO))
                .child(text(frame, 10.0, solid(0xff_ff_ff), tr!("Send"))),
        )
}
