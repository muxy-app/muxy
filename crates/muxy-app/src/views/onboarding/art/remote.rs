use muxy_ui::components::IconGlyph;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{FluentBuilder, FontWeight, SharedString};
use muxy_ui::{
    Align, BorderWidth, Direction, Justify, Length, Radius, Sides, Space, Stack, TextStyle,
};

use super::kit::{
    AMBER, CYAN, Curve, Frame, GREEN, INDIGO, Mark, ORCHID, PINK, RAISED, TEXT, VIOLET, caption,
    card, dim, letter_icon, line, muted, packet, paint_marks, solid, text, tint, units,
};
use super::timeline::{cycle, lerp, progress, rise, span};
use crate::l10n::tr;

pub(super) const STILL: f32 = 4.2;

const PERIOD: f32 = 12.0;
const LAPTOP: (f32, f32) = (40.0, 108.0);
const LAPTOP_SIZE: (f32, f32) = (132.0, 92.0);
const SERVER_X: f32 = 322.0;
const SERVER_SIZE: (f32, f32) = (130.0, 64.0);
const DEVBOX_Y: f32 = 68.0;
const PROD_Y: f32 = 172.0;
const LIST_X: f32 = 72.0;
const LIST_Y: f32 = 276.0;
const LIST_WIDTH: f32 = 348.0;
const ROW: f32 = 46.0;

pub(super) fn scene(frame: &Frame) -> Stack {
    let t = frame.t;
    let local = cycle(t, PERIOD);
    let reach = rise(t, 0.3, 0.9);
    let offline = span(local, 6.4, 9.2, 0.35);
    let link = |server_y: f32| {
        let from = (LAPTOP.0 + LAPTOP_SIZE.0, LAPTOP.1 + LAPTOP_SIZE.1 / 2.0);
        let to = (SERVER_X, server_y + SERVER_SIZE.1 / 2.0);
        Curve {
            from,
            a: (lerp(from.0, to.0, 0.55), from.1),
            b: (lerp(from.0, to.0, 0.45), to.1),
            to,
        }
    };
    let devbox = link(DEVBOX_Y);
    let prod = link(PROD_Y);
    let mut marks = vec![
        Mark::Line {
            points: devbox.points(reach),
            width: 1.5,
            color: tint(CYAN, 0.55),
            dash: None,
        },
        Mark::Line {
            points: prod.points(reach),
            width: 1.5,
            color: if offline > 0.5 {
                tint(AMBER, 0.55)
            } else {
                tint(VIOLET, 0.55)
            },
            dash: (offline > 0.5).then_some(4.0),
        },
    ];
    if reach >= 1.0 {
        for offset in [0.0, 0.33, 0.66] {
            packet(
                &mut marks,
                devbox,
                cycle(t * 0.32 + offset, 1.0),
                2.3,
                CYAN,
                1.0,
            );
            packet(
                &mut marks,
                prod,
                cycle(t * 0.27 + offset, 1.0),
                2.3,
                VIOLET,
                1.0 - offline,
            );
        }
    }
    Stack::block(frame.style)
        .fill()
        .relative()
        .child(paint_marks(frame, marks))
        .child(laptop(frame))
        .child(server(frame, DEVBOX_Y, "devbox", reach, 0.0))
        .child(server(frame, PROD_Y, "prod-1", reach, offline))
        .child(lock(frame, devbox.at(0.5), reach))
        .child(lock(frame, prod.at(0.5), reach))
        .child(list(frame, offline))
        .child(caption(
            frame,
            470.0,
            1.0 - offline,
            muted(),
            tr!("Remote projects sit beside your local ones."),
        ))
        .child(caption(
            frame,
            470.0,
            offline,
            solid(AMBER),
            tr!("Connection lost. Its terminals keep running."),
        ))
}

fn laptop(frame: &Frame) -> Stack {
    card(frame, LAPTOP.0, LAPTOP.1, LAPTOP_SIZE.0, LAPTOP_SIZE.1)
        .flex_layout(Direction::Column)
        .align(Align::Center)
        .justify(Justify::Center)
        .gap(Space::scaled(7.0))
        .child(IconGlyph::new(Icon::Window, frame.px(22.0), solid(CYAN)))
        .child(text(frame, 11.0, tint(TEXT, 0.95), tr!("Local Server")))
}

fn server(frame: &Frame, y: f32, name: &str, reach: f32, offline: f32) -> Stack {
    let (label, color) = if offline > 0.5 {
        (tr!("Reconnecting…"), solid(AMBER))
    } else {
        (tr!("Connected"), solid(GREEN))
    };
    card(frame, SERVER_X, y, SERVER_SIZE.0, SERVER_SIZE.1)
        .opacity(progress(reach, 0.6, 0.4))
        .flex_layout(Direction::Row)
        .align(Align::Center)
        .gap(Space::S5)
        .padding_on(Sides::HORIZONTAL, Space::scaled(11.0))
        .child(IconGlyph::new(Icon::Network, frame.px(18.0), solid(VIOLET)))
        .child(
            Stack::new(frame.style)
                .direction(Direction::Column)
                .child(
                    text(frame, 11.0, tint(TEXT, 0.96), name.to_owned())
                        .text_style(TextStyle::default().weight(FontWeight::SEMIBOLD)),
                )
                .child(text(frame, 9.0, color, label)),
        )
}

fn lock(frame: &Frame, at: (f32, f32), reach: f32) -> Stack {
    Stack::new(frame.style)
        .align(Align::Center)
        .absolute()
        .left(Length::scaled(at.0 - 15.0))
        .top(Length::scaled(at.1 - 8.0))
        .height(Length::scaled(16.0))
        .padding_on(Sides::HORIZONTAL, Space::scaled(5.0))
        .radius(Radius::FULL)
        .background(solid(RAISED))
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(line())
        .opacity(progress(reach, 0.8, 0.2))
        .child(text(frame, 8.0, muted(), "SSH"))
}

fn list(frame: &Frame, offline: f32) -> Stack {
    let rows: [(&str, &str, u32, Option<SharedString>); 3] = [
        ("muxy", "M", INDIGO, None),
        ("api", "A", ORCHID, Some("devbox".into())),
        ("infra", "I", PINK, Some("prod-1".into())),
    ];
    card(frame, LIST_X, LIST_Y, LIST_WIDTH, ROW * 3.0 + 34.0)
        .clip(true)
        .flex_layout(Direction::Column)
        .child(
            Stack::new(frame.style)
                .align(Align::Center)
                .fixed()
                .height(Length::scaled(34.0))
                .padding_on(Sides::HORIZONTAL, Space::S6)
                .border_width(Sides::BOTTOM, BorderWidth::Hairline)
                .border_paint(line())
                .child(text(frame, 10.0, dim(), tr!("All Projects"))),
        )
        .children(
            rows.into_iter()
                .enumerate()
                .map(|(index, (name, letter, hex, server))| {
                    let shown = rise(frame.t, 1.2 + units(index) * 0.22, 0.5);
                    let dropped = index == 2 && offline > 0.5;
                    Stack::new(frame.style)
                        .align(Align::Center)
                        .fixed()
                        .gap(Space::S5)
                        .height(Length::scaled(ROW))
                        .padding_on(
                            Sides::LEFT,
                            Space::px(f32::from(frame.px(12.0 + (1.0 - shown) * 16.0))),
                        )
                        .padding_on(Sides::RIGHT, Space::S6)
                        .opacity(shown * if dropped { 0.55 } else { 1.0 })
                        .child(letter_icon(frame, 22.0, solid(hex), letter))
                        .child(Stack::block(frame.style).flexible().child(text(
                            frame,
                            11.5,
                            tint(TEXT, 0.96),
                            name.to_owned(),
                        )))
                        .when_some(server, |row, server| {
                            row.child(
                                Stack::new(frame.style)
                                    .align(Align::Center)
                                    .gap(Space::scaled(5.0))
                                    .padding_on(Sides::HORIZONTAL, Space::S4)
                                    .height(Length::scaled(20.0))
                                    .radius(Radius::FULL)
                                    .background(tint(0xff_ff_ff, 0.07))
                                    .child(
                                        Stack::block(frame.style)
                                            .size(Length::scaled(5.0))
                                            .radius(Radius::FULL)
                                            .background(if dropped {
                                                solid(AMBER)
                                            } else {
                                                solid(GREEN)
                                            }),
                                    )
                                    .child(text(frame, 9.5, muted(), server)),
                            )
                        })
                        .when(index == 0, |row| {
                            row.child(text(frame, 9.5, dim(), tr!("Local Server")))
                        })
                }),
        )
}
