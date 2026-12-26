use muxy_ui::components::IconGlyph;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{self, FontWeight};
use muxy_ui::{
    Align, BorderWidth, Direction, Justify, Length, Radius, Sides, Space, Stack, TextStyle,
};

use super::kit::{
    AMBER, CYAN, Curve, Frame, GREEN, INK, Mark, RAISED, TEXT, VIOLET, card, cursor, dim, mono,
    muted, packet, paint_marks, place, solid, text, tint,
};
use super::timeline::{cycle, ease_in_out, progress, rise, span, typed};
use crate::l10n::tr;
use crate::views::clients;

pub(super) const STILL: f32 = 2.4;

const PERIOD: f32 = 10.0;
const PHONE_X: f32 = 40.0;
const PHONE_Y: f32 = 106.0;
const PHONE_WIDTH: f32 = 176.0;
const PHONE_HEIGHT: f32 = 356.0;
const SLOT_X: f32 = 252.0;
const SLOT_Y: f32 = 182.0;
const SLOT: f32 = 204.0;

pub(super) fn scene(frame: &Frame) -> Stack {
    let access = frame.model.client_access();
    let pairing = access.pairing.as_ref();
    let paired = frame
        .model
        .onboarding
        .tour
        .as_ref()
        .and_then(|tour| tour.pair.paired.clone());
    let link = Curve {
        from: (SLOT_X, SLOT_Y + SLOT / 2.0),
        a: (SLOT_X - 22.0, SLOT_Y + SLOT / 2.0),
        b: (PHONE_X + PHONE_WIDTH + 22.0, PHONE_Y + PHONE_HEIGHT / 2.0),
        to: (PHONE_X + PHONE_WIDTH, PHONE_Y + PHONE_HEIGHT / 2.0),
    };
    let live = pairing.is_some() || paired.is_some();
    let hex = if paired.is_some() { GREEN } else { VIOLET };
    let mut marks = vec![Mark::Line {
        points: link.points(1.0),
        width: 1.4,
        color: tint(hex, if live { 0.5 } else { 0.18 }),
        dash: (!live).then_some(3.0),
    }];
    if live {
        for offset in [0.0, 0.5] {
            packet(
                &mut marks,
                link,
                cycle(frame.t * 0.5 + offset, 1.0),
                2.3,
                hex,
                1.0,
            );
        }
    }
    let slot = if let Some(name) = &paired {
        paired_card(frame, name)
    } else if let Some(code) = pairing.and_then(clients::Pairing::qr) {
        code_card(frame, code)
    } else {
        waiting_card(frame)
    };
    Stack::block(frame.style)
        .fill()
        .relative()
        .child(paint_marks(frame, marks))
        .child(phone(frame))
        .child(slot)
}

fn phone(frame: &Frame) -> Stack {
    let inset = 7.0;
    let rise_in = rise(frame.t, 0.1, 0.7);
    place(
        frame,
        PHONE_X,
        PHONE_Y + (1.0 - rise_in) * 20.0,
        PHONE_WIDTH,
        PHONE_HEIGHT,
    )
    .opacity(rise_in)
    .radius(Radius::scaled(30.0))
    .background(solid(0x05_05_08))
    .border_width(Sides::ALL, BorderWidth::Thick)
    .border_paint(tint(0xff_ff_ff, 0.2))
    .child(
        place(
            frame,
            inset,
            inset,
            PHONE_WIDTH - inset * 2.0 - 4.0,
            PHONE_HEIGHT - inset * 2.0 - 4.0,
        )
        .radius(Radius::scaled(24.0))
        .background(solid(INK))
        .clip(true)
        .child(screen(frame)),
    )
    .child(
        place(frame, PHONE_WIDTH / 2.0 - 26.0, 11.0, 48.0, 13.0)
            .radius(Radius::FULL)
            .background(solid(0x05_05_08)),
    )
}

fn screen(frame: &Frame) -> Stack {
    let local = cycle(frame.t, PERIOD);
    let tapped = rise(local, 3.2, 0.2);
    let answered = local >= 3.4;
    Stack::new(frame.style)
        .direction(Direction::Column)
        .fill()
        .gap(Space::scaled(9.0))
        .padding_on(Sides::TOP, Space::scaled(30.0))
        .padding_on(Sides::HORIZONTAL, Space::S5)
        .child(
            Stack::new(frame.style)
                .align(Align::Center)
                .justify(Justify::SpaceBetween)
                .child(
                    text(frame, 11.5, tint(TEXT, 0.97), "muxy")
                        .text_style(TextStyle::default().weight(FontWeight::SEMIBOLD)),
                )
                .child(
                    Stack::block(frame.style)
                        .size(Length::scaled(6.0))
                        .radius(Radius::FULL)
                        .background(solid(GREEN)),
                ),
        )
        .child(
            Stack::new(frame.style)
                .direction(Direction::Column)
                .gap(Space::scaled(7.0))
                .padding(Space::scaled(9.0))
                .radius(Radius::XL)
                .background(solid(RAISED))
                .border_width(Sides::ALL, BorderWidth::Hairline)
                .border_paint(if answered {
                    tint(CYAN, 0.35)
                } else {
                    tint(AMBER, 0.45)
                })
                .child(
                    Stack::new(frame.style)
                        .align(Align::Center)
                        .gap(Space::scaled(5.0))
                        .child(
                            muxy_ui::Image::asset(
                                frame.style,
                                crate::assets::provider_icon_path("claude"),
                            )
                            .size(Length::scaled(11.0)),
                        )
                        .child(text(
                            frame,
                            9.5,
                            if answered { solid(CYAN) } else { solid(AMBER) },
                            if answered {
                                tr!("Working")
                            } else {
                                tr!("Waiting for you")
                            },
                        )),
                )
                .child(
                    Stack::block(frame.style)
                        .text_style(TextStyle::default().size(Length::scaled(10.0)))
                        .text_style(TextStyle::default().line_height(Length::scaled(14.0)))
                        .text_paint(tint(TEXT, 0.9))
                        .child(tr!("Run the test suite?")),
                )
                .child(answer_button(frame, tapped, answered)),
        )
        .child(output(frame, local))
}

fn answer_button(frame: &Frame, tapped: f32, answered: bool) -> Stack {
    let flash = span(tapped, 0.0, 1.0, 0.5);
    Stack::new(frame.style)
        .align(Align::Center)
        .justify(Justify::Center)
        .height(Length::scaled(24.0))
        .radius(Radius::MD)
        .background(if answered {
            tint(CYAN, 0.16)
        } else {
            tint(VIOLET, 0.75 + flash * 0.25)
        })
        .child(text(
            frame,
            10.0,
            solid(0xff_ff_ff),
            if answered {
                tr!("Allowed")
            } else {
                tr!("Allow")
            },
        ))
}

fn output(frame: &Frame, local: f32) -> Stack {
    let run = "❯ npm test";
    let finished = local > 6.6;
    Stack::new(frame.style)
        .direction(Direction::Column)
        .gap(Space::S2)
        .padding_on(Sides::TOP, Space::S2)
        .opacity(progress(local, 3.6, 0.3) * (1.0 - progress(local, PERIOD - 0.5, 0.4)))
        .child(mono(
            frame,
            9.0,
            tint(TEXT, 0.82),
            typed(run, local, 3.8, 18.0).to_owned(),
        ))
        .children((local > 4.8).then(|| mono(frame, 9.0, dim(), "running 128 tests")))
        .children((local > 5.8).then(|| mono(frame, 9.0, dim(), "checkout ✓")))
        .children(finished.then(|| mono(frame, 9.0, solid(GREEN), "128 passed")))
        .children(finished.then(|| cursor(frame, 9.0, muted())))
}

fn slot_label(frame: &Frame, content: runtime::SharedString) -> Stack {
    place(
        frame,
        SLOT_X - 20.0,
        SLOT_Y + SLOT + 12.0,
        SLOT + 40.0,
        18.0,
    )
    .flex_layout(Direction::Row)
    .justify(Justify::Center)
    .child(text(frame, 10.5, muted(), content))
}

fn waiting_card(frame: &Frame) -> Stack {
    let sweep = ease_in_out(cycle(frame.t, 2.8) / 2.8);
    let corners = |x: f32, y: f32| {
        let arm = 22.0;
        let horizontal = if x > SLOT_X { -arm } else { arm };
        let vertical = if y > SLOT_Y { -arm } else { arm };
        Mark::Line {
            points: vec![(x + horizontal, y), (x, y), (x, y + vertical)],
            width: 2.0,
            color: tint(VIOLET, 0.8),
            dash: None,
        }
    };
    Stack::block(frame.style)
        .absolute()
        .fill()
        .child(paint_marks(
            frame,
            vec![
                corners(SLOT_X, SLOT_Y),
                corners(SLOT_X + SLOT, SLOT_Y),
                corners(SLOT_X, SLOT_Y + SLOT),
                corners(SLOT_X + SLOT, SLOT_Y + SLOT),
            ],
        ))
        .child(
            place(
                frame,
                SLOT_X + 10.0,
                SLOT_Y + 10.0 + sweep * (SLOT - 22.0),
                SLOT - 20.0,
                2.0,
            )
            .radius(Radius::FULL)
            .background(tint(CYAN, 0.8))
            .shadows(vec![muxy_ui::Shadow {
                color: tint(CYAN, 0.55),
                offset: runtime::point(runtime::px(0.0), runtime::px(0.0)),
                blur: frame.px(14.0),
                spread: runtime::px(0.0),
            }]),
        )
        .child(
            place(frame, SLOT_X, SLOT_Y, SLOT, SLOT)
                .flex_layout(Direction::Column)
                .align(Align::Center)
                .justify(Justify::Center)
                .gap(Space::S4)
                .child(IconGlyph::new(
                    Icon::Grid,
                    frame.px(30.0),
                    tint(0xff_ff_ff, 0.3),
                ))
                .child(text(frame, 10.5, dim(), tr!("Your code appears here"))),
        )
        .child(slot_label(frame, tr!("No cloud, no account")))
}

fn code_card(frame: &Frame, code: std::sync::Arc<muxy_app_core::qr::QrCode>) -> Stack {
    let side = clients::CODE_SIZE;
    let inset = (SLOT - side) / 2.0;
    Stack::block(frame.style)
        .absolute()
        .fill()
        .child(
            place(frame, SLOT_X + inset, SLOT_Y + inset, side, side)
                .radius(Radius::LG)
                .clip(true)
                .child(clients::qr(frame.style, code).fill()),
        )
        .child(slot_label(frame, tr!("Scan with the Muxy app")))
}

fn paired_card(frame: &Frame, name: &str) -> Stack {
    card(frame, SLOT_X, SLOT_Y, SLOT, SLOT)
        .border_paint(tint(GREEN, 0.5))
        .flex_layout(Direction::Column)
        .align(Align::Center)
        .justify(Justify::Center)
        .gap(Space::S5)
        .child(IconGlyph::new(
            Icon::CheckCircle,
            frame.px(44.0),
            solid(GREEN),
        ))
        .child(
            text(frame, 13.0, tint(TEXT, 0.97), tr!("Paired"))
                .text_style(TextStyle::default().weight(FontWeight::SEMIBOLD)),
        )
        .child(
            Stack::block(frame.style)
                .max_width(frame.px(SLOT - 24.0))
                .truncate()
                .text_style(TextStyle::default().size(Length::scaled(11.0)))
                .text_paint(muted())
                .child(name.to_owned()),
        )
}
