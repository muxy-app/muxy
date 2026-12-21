use muxy_ui::components::IconGlyph;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{Color, FluentBuilder, FontWeight, SharedString};
use muxy_ui::{
    Align, BorderWidth, Direction, Justify, Length, Radius, Sides, Space, Stack, TextStyle,
};

use super::kit::{
    AMBER, CYAN, Frame, GREEN, INDIGO, PINK, RAISED, TEXT, VIOLET, app_window, card, cursor, dim,
    line, mono, muted, place, solid, text, tint,
};
use super::timeline::{cycle, ease_in_out, lerp, progress, rise};
use crate::l10n::tr;
use crate::model::onboarding::OfferState;

pub(super) const STILL: f32 = 3.2;

const PERIOD: f32 = 10.5;
const WINDOW_X: f32 = 28.0;
const WINDOW_Y: f32 = 67.0;
const WINDOW_WIDTH: f32 = 436.0;
const WINDOW_HEIGHT: f32 = 354.0;
const PANEL: f32 = 184.0;
const BAR: f32 = 28.0;

pub(super) fn scene(frame: &Frame) -> Stack {
    let local = cycle(frame.t, PERIOD);
    let slid = rise(local, 0.7, 0.55) * (1.0 - ease_in_out(progress(local, PERIOD - 0.8, 0.55)));
    let on_git = ease_in_out(progress(local, 5.2, 0.45));
    Stack::block(frame.style)
        .fill()
        .relative()
        .child(
            app_window(frame, WINDOW_X, WINDOW_Y, WINDOW_WIDTH, WINDOW_HEIGHT)
                .child(toolbar(frame, slid, on_git))
                .child(terminal(frame, local))
                .child(panel(frame, slid, on_git)),
        )
        .child(status_card(
            frame,
            WINDOW_X,
            "files",
            Icon::Folder,
            tr!("Files"),
        ))
        .child(status_card(
            frame,
            WINDOW_X + WINDOW_WIDTH / 2.0 + 6.0,
            "git",
            Icon::Branch,
            tr!("Git"),
        ))
}

fn toolbar(frame: &Frame, slid: f32, on_git: f32) -> Stack {
    let lit = |on: bool| if on && slid > 0.5 { solid(CYAN) } else { dim() };
    let highlight = |on: bool, glyph: Stack| {
        glyph
            .flex_layout(Direction::Row)
            .align(Align::Center)
            .justify(Justify::Center)
            .size(Length::scaled(20.0))
            .radius(Radius::scaled(5.0))
            .when(on && slid > 0.5, |glyph| glyph.background(tint(CYAN, 0.14)))
    };
    place(frame, WINDOW_WIDTH - 60.0, 4.0, 52.0, 20.0)
        .flex_layout(Direction::Row)
        .gap(Space::S2)
        .child(highlight(
            on_git < 0.5,
            Stack::block(frame.style).child(IconGlyph::new(
                Icon::Folder,
                frame.px(12.0),
                lit(on_git < 0.5),
            )),
        ))
        .child(highlight(
            on_git >= 0.5,
            Stack::block(frame.style).child(IconGlyph::new(
                Icon::Branch,
                frame.px(12.0),
                lit(on_git >= 0.5),
            )),
        ))
}

fn terminal(frame: &Frame, local: f32) -> Stack {
    let lines = [
        ("❯ git status", TEXT, 0.2),
        ("modified: checkout.ts", AMBER, 0.7),
        ("modified: checkout.test.ts", AMBER, 0.9),
        ("❯ npm test", TEXT, 1.6),
        ("✓ 128 tests passed", GREEN, 2.3),
    ];
    place(frame, 0.0, BAR, WINDOW_WIDTH, WINDOW_HEIGHT - BAR)
        .border_width(Sides::TOP, BorderWidth::Hairline)
        .border_paint(line())
        .padding(Space::S6)
        .flex_layout(Direction::Column)
        .gap(Space::scaled(5.0))
        .children(lines.map(|(content, hex, at)| {
            mono(frame, 10.0, tint(hex, 0.9), content).opacity(progress(local, at, 0.2))
        }))
        .child(cursor(frame, 10.0, muted()))
}

fn panel(frame: &Frame, slid: f32, on_git: f32) -> Stack {
    let height = WINDOW_HEIGHT - BAR;
    place(
        frame,
        lerp(WINDOW_WIDTH, WINDOW_WIDTH - PANEL, slid),
        BAR,
        PANEL,
        height,
    )
    .background(solid(RAISED))
    .border_width(Sides::LEFT, BorderWidth::Hairline)
    .border_width(Sides::TOP, BorderWidth::Hairline)
    .border_paint(line())
    .clip(true)
    .child(
        place(frame, -PANEL * on_git, 0.0, PANEL, height)
            .opacity(1.0 - on_git)
            .child(files(frame)),
    )
    .child(
        place(frame, PANEL * (1.0 - on_git), 0.0, PANEL, height)
            .opacity(on_git)
            .child(source_control(frame)),
    )
}

fn files(frame: &Frame) -> Stack {
    let rows = [
        (0.0, Icon::FolderOpen, "src", false),
        (1.0, Icon::FolderOpen, "checkout", false),
        (2.0, Icon::File, "checkout.ts", true),
        (2.0, Icon::File, "checkout.test.ts", false),
        (1.0, Icon::File, "main.ts", false),
        (0.0, Icon::Folder, "docs", false),
        (0.0, Icon::Folder, "tests", false),
        (0.0, Icon::File, "package.json", false),
        (0.0, Icon::File, "README.md", false),
    ];
    Stack::new(frame.style)
        .direction(Direction::Column)
        .fill()
        .padding(Space::S5)
        .gap(Space::S2)
        .child(
            Stack::block(frame.style)
                .padding_on(Sides::BOTTOM, Space::scaled(5.0))
                .child(
                    text(frame, 10.5, tint(TEXT, 0.95), tr!("Files"))
                        .text_style(TextStyle::default().weight(FontWeight::SEMIBOLD)),
                ),
        )
        .children(rows.map(|(depth, icon, name, selected)| {
            Stack::new(frame.style)
                .align(Align::Center)
                .gap(Space::S3)
                .height(Length::scaled(20.0))
                .padding_on(Sides::LEFT, Space::scaled(6.0 + depth * 11.0))
                .radius(Radius::SM)
                .when(selected, |row| row.background(tint(0xff_ff_ff, 0.08)))
                .child(IconGlyph::new(icon, frame.px(11.0), solid(VIOLET)))
                .child(text(frame, 10.0, tint(TEXT, 0.88), name))
        }))
}

fn source_control(frame: &Frame) -> Stack {
    let changes = [
        ("checkout.ts", "+24", "−8"),
        ("checkout.test.ts", "+61", "−2"),
        ("cart.ts", "+3", "−1"),
    ];
    Stack::new(frame.style)
        .direction(Direction::Column)
        .fill()
        .padding(Space::S5)
        .gap(Space::scaled(7.0))
        .child(
            text(frame, 10.5, tint(TEXT, 0.95), tr!("Source Control"))
                .text_style(TextStyle::default().weight(FontWeight::SEMIBOLD)),
        )
        .child(
            Stack::new(frame.style)
                .align(Align::Center)
                .gap(Space::scaled(5.0))
                .child(IconGlyph::new(Icon::Branch, frame.px(10.0), solid(PINK)))
                .child(mono(frame, 9.5, muted(), "feature/login")),
        )
        .child(
            Stack::block(frame.style)
                .height(Length::scaled(40.0))
                .padding(Space::scaled(7.0))
                .radius(Radius::scaled(5.0))
                .border_width(Sides::ALL, BorderWidth::Hairline)
                .border_paint(line())
                .child(text(frame, 9.5, dim(), tr!("Commit message"))),
        )
        .child(
            Stack::new(frame.style)
                .align(Align::Center)
                .justify(Justify::Center)
                .height(Length::scaled(22.0))
                .radius(Radius::scaled(5.0))
                .background(solid(INDIGO))
                .child(text(frame, 10.0, solid(0xff_ff_ff), tr!("Commit"))),
        )
        .child(
            Stack::block(frame.style)
                .padding_on(Sides::TOP, Space::scaled(3.0))
                .child(text(frame, 9.5, dim(), tr!("Changes"))),
        )
        .children(changes.map(|(name, added, removed)| {
            Stack::new(frame.style)
                .align(Align::Center)
                .gap(Space::scaled(5.0))
                .height(Length::scaled(19.0))
                .child(mono(frame, 9.5, solid(AMBER), "M"))
                .child(
                    Stack::block(frame.style)
                        .flexible()
                        .min_width(Length::ZERO)
                        .child(text(frame, 9.5, tint(TEXT, 0.88), name)),
                )
                .child(mono(frame, 9.0, solid(GREEN), added))
                .child(mono(frame, 9.0, solid(PINK), removed))
        }))
}

struct Status {
    label: SharedString,
    color: Color,
    busy: bool,
    done: bool,
}

fn status(frame: &Frame, name: &str) -> Status {
    let plain = |label: SharedString, color: Color, busy: bool, done: bool| Status {
        label,
        color,
        busy,
        done,
    };
    if frame.model.extensions.registry.enabled(name).is_some() {
        return plain(tr!("Enabled"), solid(GREEN), false, true);
    }
    let offer = frame
        .model
        .onboarding
        .offers
        .iter()
        .find(|offer| offer.name == name);
    let installed = frame
        .model
        .extensions
        .registry
        .extensions
        .contains_key(name);
    match offer.map(|offer| &offer.state) {
        Some(OfferState::Queued) => plain(tr!("Waiting…"), muted(), true, false),
        Some(OfferState::Installing) => plain(tr!("Installing…"), solid(CYAN), true, false),
        Some(OfferState::Enabling) => plain(tr!("Enabling…"), solid(CYAN), true, false),
        Some(OfferState::Failed(_)) if installed => {
            plain(tr!("Could not enable"), solid(AMBER), false, false)
        }
        Some(OfferState::Failed(_)) => plain(tr!("Not installed"), solid(AMBER), false, false),
        _ if installed => plain(tr!("Installed, not enabled"), muted(), false, false),
        _ => plain(tr!("Not installed yet"), muted(), false, false),
    }
}

fn status_card(frame: &Frame, x: f32, name: &str, icon: Icon, title: SharedString) -> Stack {
    let width = WINDOW_WIDTH / 2.0 - 6.0;
    let status = status(frame, name);
    card(frame, x, WINDOW_Y + WINDOW_HEIGHT + 16.0, width, 64.0)
        .when(status.done, |card| card.border_paint(tint(GREEN, 0.45)))
        .clip(true)
        .flex_layout(Direction::Row)
        .align(Align::Center)
        .gap(Space::S5)
        .padding_on(Sides::HORIZONTAL, Space::S6)
        .child(
            Stack::new(frame.style)
                .align(Align::Center)
                .fixed()
                .justify(Justify::Center)
                .size(Length::scaled(32.0))
                .radius(Radius::LG)
                .background(tint(VIOLET, 0.16))
                .child(IconGlyph::new(icon, frame.px(16.0), solid(VIOLET))),
        )
        .child(
            Stack::new(frame.style)
                .direction(Direction::Column)
                .flexible()
                .gap(Space::scaled(1.0))
                .child(
                    text(frame, 11.5, tint(TEXT, 0.96), title)
                        .text_style(TextStyle::default().weight(FontWeight::SEMIBOLD)),
                )
                .child(text(frame, 10.0, status.color, status.label)),
        )
        .when(status.done, |card| {
            card.child(IconGlyph::new(
                Icon::CheckCircle,
                frame.px(16.0),
                solid(GREEN),
            ))
        })
        .when(status.busy, |card| card.child(shimmer(frame, width)))
}

fn shimmer(frame: &Frame, width: f32) -> Stack {
    let sliver = 70.0;
    let x = lerp(-sliver, width, cycle(frame.t, 1.3) / 1.3);
    Stack::block(frame.style)
        .absolute()
        .left(Length::ZERO)
        .right(Length::ZERO)
        .bottom(Length::ZERO)
        .height(Length::scaled(2.0))
        .clip(true)
        .child(
            Stack::block(frame.style)
                .absolute()
                .left(Length::scaled(x))
                .top(Length::ZERO)
                .height(Length::FULL)
                .width(Length::scaled(sliver))
                .background(solid(CYAN)),
        )
}
