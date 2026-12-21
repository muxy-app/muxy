use muxy_core::shortcuts::ShortcutId;
use muxy_ui::runtime::{FluentBuilder, FontWeight, SharedString};
use muxy_ui::{Align, BorderWidth, Direction, Length, Radius, Sides, Space, Stack, TextStyle};

use super::key_caps;
use super::kit::{
    CYAN, Frame, GREEN, H, RAISED, TEXT, VIOLET, W, app_window, card, cursor, dim, keycap, line,
    mono, muted, place, solid, text, tint,
};
use super::timeline::{cycle, ease_in_out, lerp, progress, span};
use crate::l10n::tr;

pub(super) const STILL: f32 = 6.4;

const PERIOD: f32 = 12.0;
const WINDOW_X: f32 = 34.0;
const WINDOW_Y: f32 = 76.0;
const WINDOW_WIDTH: f32 = 424.0;
const WINDOW_HEIGHT: f32 = 300.0;
const SIDEBAR: f32 = 96.0;
const BAR: f32 = 26.0;

pub(super) struct Beat {
    pub(super) start: f32,
    pub(super) end: f32,
    pub(super) press: f32,
    pub(super) shortcut: ShortcutId,
}

const BEATS: [Beat; 4] = [
    Beat {
        start: 0.3,
        end: 3.0,
        press: 0.9,
        shortcut: ShortcutId::SplitRight,
    },
    Beat {
        start: 3.0,
        end: 5.7,
        press: 3.6,
        shortcut: ShortcutId::SplitDown,
    },
    Beat {
        start: 5.7,
        end: 8.4,
        press: 6.3,
        shortcut: ShortcutId::ToggleCommandPalette,
    },
    Beat {
        start: 8.4,
        end: 11.1,
        press: 9.0,
        shortcut: ShortcutId::ToggleSidebar,
    },
];

pub(super) fn scene(frame: &Frame) -> Stack {
    let local = cycle(frame.t, PERIOD);
    let done = 1.0 - progress(local, PERIOD - 0.7, 0.6);
    let arrive = |at: f32| ease_in_out(progress(local, at + 0.08, 0.32));
    let split_right = arrive(BEATS[0].press);
    let split_down = arrive(BEATS[1].press);
    let palette = span(local, BEATS[2].press + 0.08, BEATS[2].end + 0.2, 0.2);
    let hidden = arrive(BEATS[3].press);
    let labels = [
        tr!("Split right"),
        tr!("Split down"),
        tr!("Command palette"),
        tr!("Show or hide the sidebar"),
    ];
    Stack::block(frame.style)
        .fill()
        .relative()
        .child(
            app_window(frame, WINDOW_X, WINDOW_Y, WINDOW_WIDTH, WINDOW_HEIGHT)
                .child(panes(frame, split_right, split_down, hidden, done))
                .child(sidebar(frame, hidden, done))
                .child(palette_card(frame, palette)),
        )
        .children(
            BEATS.iter().zip(labels).map(|(beat, label)| {
                keys(frame, beat, label, local, WINDOW_Y + WINDOW_HEIGHT + 26.0)
            }),
        )
}

fn sidebar(frame: &Frame, hidden: f32, done: f32) -> Stack {
    let width = SIDEBAR * (1.0 - hidden * done);
    let names: [SharedString; 4] = [tr!("Home"), "web-app".into(), "api".into(), "docs".into()];
    Stack::block(frame.style)
        .absolute()
        .top(Length::ZERO)
        .left(Length::ZERO)
        .bottom(Length::ZERO)
        .width(Length::scaled(width))
        .clip(true)
        .background(tint(RAISED, 0.7))
        .border_width(Sides::RIGHT, BorderWidth::Hairline)
        .border_paint(line())
        .child(
            place(frame, 0.0, 30.0, SIDEBAR, 120.0)
                .flex_layout(Direction::Column)
                .gap(Space::scaled(3.0))
                .padding_on(Sides::HORIZONTAL, Space::S3)
                .children(names.iter().enumerate().map(|(index, name)| {
                    Stack::new(frame.style)
                        .align(Align::Center)
                        .height(Length::scaled(20.0))
                        .padding_on(Sides::HORIZONTAL, Space::S3)
                        .radius(Radius::SM)
                        .when(index == 1, |row| row.background(tint(0xff_ff_ff, 0.08)))
                        .child(text(frame, 9.5, tint(TEXT, 0.82), name.clone()))
                })),
        )
}

fn panes(frame: &Frame, right: f32, down: f32, hidden: f32, done: f32) -> Stack {
    let left = SIDEBAR * (1.0 - hidden * done);
    let area = WINDOW_WIDTH - left;
    let height = WINDOW_HEIGHT - BAR;
    let right_width = area * 0.5 * right * done;
    let main_width = area - right_width;
    let lower_height = height * 0.5 * down * done;
    let upper_height = height - lower_height;
    Stack::block(frame.style)
        .absolute()
        .top(Length::scaled(BAR))
        .left(Length::scaled(left))
        .width(Length::scaled(area))
        .height(Length::scaled(height))
        .border_width(Sides::TOP, BorderWidth::Hairline)
        .border_paint(line())
        .child(pane(frame, 0.0, 0.0, main_width, height, "❯ nvim", true))
        .when(right_width > 1.0, |panes| {
            panes.child(pane(
                frame,
                main_width,
                0.0,
                right_width,
                upper_height,
                "❯ npm run dev",
                false,
            ))
        })
        .when(lower_height > 1.0 && right_width > 1.0, |panes| {
            panes.child(pane(
                frame,
                main_width,
                upper_height,
                right_width,
                lower_height,
                "❯ claude",
                false,
            ))
        })
}

fn pane(
    frame: &Frame,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    command: &'static str,
    focused: bool,
) -> Stack {
    place(frame, x, y, width, height)
        .clip(true)
        .border_width(Sides::LEFT, BorderWidth::Hairline)
        .border_width(Sides::TOP, BorderWidth::Hairline)
        .border_paint(line())
        .padding(Space::scaled(9.0))
        .child(
            Stack::new(frame.style)
                .align(Align::Center)
                .gap(Space::S2)
                .child(mono(frame, 9.5, tint(CYAN, 0.92), command))
                .when(focused, |row| row.child(cursor(frame, 9.5, muted()))),
        )
}

fn palette_card(frame: &Frame, shown: f32) -> Stack {
    let rows = [
        tr!("New Tab"),
        tr!("Split Right"),
        tr!("Toggle Composer"),
        tr!("Settings…"),
    ];
    card(
        frame,
        WINDOW_WIDTH / 2.0 - 124.0,
        30.0 + (1.0 - shown) * -8.0,
        248.0,
        150.0,
    )
    .background(solid(RAISED))
    .opacity(shown)
    .clip(true)
    .flex_layout(Direction::Column)
    .child(
        Stack::new(frame.style)
            .align(Align::Center)
            .fixed()
            .height(Length::scaled(32.0))
            .padding_on(Sides::HORIZONTAL, Space::S5)
            .border_width(Sides::BOTTOM, BorderWidth::Hairline)
            .border_paint(line())
            .child(text(frame, 10.0, dim(), tr!("Search commands…"))),
    )
    .children(rows.into_iter().enumerate().map(|(index, row)| {
        Stack::new(frame.style)
            .align(Align::Center)
            .fixed()
            .height(Length::scaled(28.0))
            .padding_on(Sides::HORIZONTAL, Space::S5)
            .when(index == 0, |line| line.background(tint(VIOLET, 0.18)))
            .child(text(frame, 10.0, tint(TEXT, 0.92), row))
    }))
}

pub(super) fn keys(frame: &Frame, beat: &Beat, label: SharedString, local: f32, top: f32) -> Stack {
    let shown = span(local, beat.start, beat.end, 0.25);
    let pressed = span(local, beat.press - 0.02, beat.press + 0.46, 0.08);
    let caps = key_caps(beat.shortcut, frame.model);
    if caps.is_empty() {
        return Stack::block(frame.style);
    }
    let result = progress(local, beat.press + 0.1, 0.25);
    let y = top + lerp(10.0, 0.0, shown);
    place(frame, 0.0, y, W, H - y)
        .opacity(shown)
        .flex_layout(Direction::Column)
        .align(Align::Center)
        .gap(Space::scaled(14.0))
        .child(
            Stack::new(frame.style)
                .align(Align::Center)
                .height(Length::scaled(58.0))
                .gap(Space::S4)
                .children(
                    caps.into_iter()
                        .map(|cap| keycap(frame, 52.0, pressed, cap)),
                ),
        )
        .child(
            Stack::new(frame.style)
                .align(Align::Center)
                .opacity(result)
                .gap(Space::S3)
                .child(
                    Stack::block(frame.style)
                        .size(Length::scaled(6.0))
                        .radius(Radius::FULL)
                        .background(solid(GREEN)),
                )
                .child(
                    text(frame, 12.0, tint(TEXT, 0.92), label)
                        .text_style(TextStyle::default().weight(FontWeight::MEDIUM)),
                ),
        )
}
