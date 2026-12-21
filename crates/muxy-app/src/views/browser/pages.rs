use muxy_app_core::browser::SearchEngine;
use muxy_ui::accessibility;
use muxy_ui::components::IconGlyph;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{AnyElement, Context, IntoElement, Role};
use muxy_ui::{
    Align, BorderWidth, Cursor, Direction, FontFamily, Justify, Length, LiveRegion, Paint, Radius,
    Sides, Space, Stack, TextStyle,
};

use super::{BrowserView, LoadError};
use crate::l10n::tr;

pub(super) fn start(
    engine: SearchEngine,
    style: &muxy_ui::Style,
    cx: &mut Context<BrowserView>,
) -> AnyElement {
    let (theme, metrics) = (&style.theme, style.metrics);
    centered(style)
        .id("browser-start")
        .test_selector(|| "browser-start".into())
        .child(IconGlyph::new(
            Icon::Globe,
            metrics.icon_xxl(),
            theme.fg_muted,
        ))
        .child(
            Stack::block(style)
                .text_style(TextStyle::HEADLINE)
                .text_paint(Paint::Fg)
                .child(accessibility::label("browser-start-title", tr!("New Tab"))),
        )
        .child(
            Stack::block(style)
                .text_style(TextStyle::BODY)
                .text_paint(Paint::FgMuted)
                .child(accessibility::label(
                    "browser-start-hint",
                    tr!("Search with %@ or enter a website address.", engine.name()),
                )),
        )
        .child(
            Stack::new(style)
                .align(Align::Center)
                .id("browser-start-search")
                .role(Role::Button)
                .accessibility_id("browser-start-search")
                .label(tr!("Search or enter address"))
                .justify(Justify::SpaceBetween)
                .gap(Space::S4)
                .width(Length::scaled(320.0))
                .height(metrics.control_large())
                .padding_on(Sides::HORIZONTAL, Space::S5)
                .radius(Radius::MD)
                .border_width(Sides::ALL, BorderWidth::Hairline)
                .border_paint(Paint::Border)
                .background(Paint::Surface)
                .cursor(Cursor::IBeam)
                .text_style(TextStyle::BODY)
                .text_paint(Paint::FgDim)
                .on_click(cx.listener(|view, _, window, cx| view.focus_address(window, cx)))
                .child(tr!("Search or enter address"))
                .child(Stack::block(style).text_paint(Paint::FgDim).child("⌘L")),
        )
        .into_any_element()
}

pub(super) fn error(
    error: &LoadError,
    style: &muxy_ui::Style,
    cx: &mut Context<BrowserView>,
) -> AnyElement {
    let (theme, metrics) = (&style.theme, style.metrics);
    let title = tr!("This page can't be opened");
    centered(style)
        .id("browser-error")
        .accessibility_id("browser-error")
        .test_selector(|| "browser-error".into())
        .label(format!("{title}\n{}", error.message))
        .live_region(LiveRegion::Assertive)
        .child(IconGlyph::new(
            Icon::Alert,
            metrics.icon_xxl(),
            theme.warning,
        ))
        .child(
            Stack::block(style)
                .text_style(TextStyle::HEADLINE)
                .text_paint(Paint::Fg)
                .child(title),
        )
        .child(
            Stack::block(style)
                .max_width(Length::scaled(420.0))
                .text_style(TextStyle::BODY.align(muxy_ui::TextAlign::Center))
                .text_paint(Paint::FgMuted)
                .child(error.message.clone()),
        )
        .child(
            Stack::block(style)
                .max_width(Length::scaled(420.0))
                .truncate()
                .text_style(TextStyle::default().family(FontFamily::Named("SF Mono")))
                .text_style(TextStyle::CAPTION)
                .text_paint(Paint::FgDim)
                .child(error.url.clone()),
        )
        .child(
            muxy_ui::controls::Button::new(
                style,
                "settings-button-browser-try-again",
                &tr!("Try Again"),
            )
            .kind(muxy_ui::controls::ButtonKind::Primary)
            .on_activate(cx.listener(|view, _, _, cx| view.reload(cx)))
            .margin(Sides::TOP, Space::S4),
        )
        .into_any_element()
}

fn centered(style: &muxy_ui::Style) -> Stack {
    Stack::new(style)
        .direction(Direction::Column)
        .absolute()
        .fill()
        .align(Align::Center)
        .justify(Justify::Center)
        .gap(Space::S4)
        .padding(Space::S8)
        .min_width(Length::ZERO)
}
