use muxy_app_core::browser::SearchEngine;
use muxy_ui::accessibility;
use muxy_ui::controls::{Button, ButtonKind};
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{AnyElement, Context, IntoElement};
use muxy_ui::shortcuts::key_for;
use muxy_ui::{
    Align, Direction, FontFamily, Length, LiveRegion, Paint, Space, Stack, TextStyle, empty_state,
    find,
};

use super::{BrowserView, LoadError};
use crate::l10n::tr;
use crate::views::workspace::BrowserFocusAddress;

pub(super) fn start(
    engine: SearchEngine,
    style: &muxy_ui::Style,
    cx: &mut Context<BrowserView>,
) -> AnyElement {
    let search = find::search_link(
        style,
        "browser-start-search",
        tr!("Search or enter address"),
        key_for(&BrowserFocusAddress, cx),
    )
    .on_click(cx.listener(|view, _, window, cx| view.focus_address(window, cx)));
    let message = empty_state::message(
        style,
        Icon::Globe,
        accessibility::label("browser-start-title", tr!("New Tab")),
        accessibility::label(
            "browser-start-hint",
            tr!("Search with %@ or enter a website address.", engine.name()),
        ),
        vec![search.into_any_element()],
    );
    empty_state::pane(style, "browser-start", message)
        .absolute()
        .test_selector(|| "browser-start".into())
        .into_any_element()
}

pub(super) fn error(
    error: &LoadError,
    style: &muxy_ui::Style,
    cx: &mut Context<BrowserView>,
) -> AnyElement {
    let title = tr!("This page can't be opened");
    let detail = Stack::new(style)
        .direction(Direction::Column)
        .align(Align::Center)
        .gap(Space::S2)
        .child(error.message.clone())
        .child(
            Stack::block(style)
                .max_width(Length::FULL)
                .truncate()
                .text_style(TextStyle::CAPTION.family(FontFamily::Monospace))
                .text_paint(Paint::FgMuted)
                .child(error.url.clone()),
        );
    let retry = Button::new(
        style,
        "settings-button-browser-try-again",
        &tr!("Try Again"),
    )
    .kind(ButtonKind::Primary)
    .on_activate(cx.listener(|view, _, _, cx| view.reload(cx)));
    let label = format!("{title}\n{}", error.message);
    let message = empty_state::failure(style, title, detail, vec![retry.into_any_element()]);
    empty_state::pane(style, "browser-error", message)
        .absolute()
        .accessibility_id("browser-error")
        .test_selector(|| "browser-error".into())
        .label(label)
        .live_region(LiveRegion::Assertive)
        .into_any_element()
}
