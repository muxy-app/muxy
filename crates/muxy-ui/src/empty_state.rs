use crate::components::IconGlyph;
use crate::controls::{Button, ButtonKind, ControlSize, emphasis};
use crate::icon::Icon;
use crate::{
    Align, BorderWidth, ClickInfo, Direction, FontWeight, Identified, Justify, Length, Paint,
    Radius, Scroll, Sides, Space, Stack, Style, TextAlign, TextStyle,
};
use gpui::prelude::FluentBuilder;
use gpui::{AnyElement, App, ElementId, Hsla, IntoElement, Window};

pub fn message(
    style: &Style,
    icon: Icon,
    title: impl IntoElement,
    detail: impl IntoElement,
    actions: Vec<AnyElement>,
) -> Stack {
    layout(style, icon, style.theme.fg_muted, title, detail, actions)
}

pub fn failure(
    style: &Style,
    title: impl IntoElement,
    detail: impl IntoElement,
    actions: Vec<AnyElement>,
) -> Stack {
    let theme = &style.theme;
    let color = emphasis(theme, theme.warning, theme.raised());
    layout(style, Icon::Alert, color, title, detail, actions)
}

pub fn pane(style: &Style, id: impl Into<ElementId>, message: Stack) -> Scroll {
    Scroll::new(style, id).block().fill().child(
        Stack::new(style)
            .direction(Direction::Column)
            .align(Align::Center)
            .justify(Justify::Center)
            .min_height(Length::FULL)
            .padding_on(Sides::HORIZONTAL, Space::S8)
            .padding_on(Sides::VERTICAL, Space::S4)
            .child(message),
    )
}

fn layout(
    style: &Style,
    icon: Icon,
    color: Hsla,
    title: impl IntoElement,
    detail: impl IntoElement,
    actions: Vec<AnyElement>,
) -> Stack {
    Stack::new(style)
        .direction(Direction::Column)
        .align(Align::Center)
        .gap(Space::S4)
        .max_width(Length::FULL)
        .child(
            Stack::new(style)
                .align(Align::Center)
                .justify(Justify::Center)
                .fixed()
                .size(ControlSize::Large.height())
                .margin(Sides::BOTTOM, Space::S2)
                .radius(Radius::LG)
                .border_width(Sides::ALL, BorderWidth::Hairline)
                .border_paint(Paint::Border)
                .background(Paint::Surface)
                .child(IconGlyph::new(icon, style.metrics.icon_lg(), color)),
        )
        .child(
            Stack::block(style)
                .max_width(Length::FULL)
                .text_style(
                    TextStyle::TITLE_LARGE
                        .weight(FontWeight::SEMIBOLD)
                        .align(TextAlign::Center),
                )
                .text_paint(Paint::Fg)
                .child(title),
        )
        .child(
            Stack::block(style)
                .max_width(Length::scaled(360.0))
                .text_style(
                    TextStyle::HEADLINE
                        .align(TextAlign::Center)
                        .line_height(Length::scaled(20.0)),
                )
                .text_paint(Paint::FgMuted)
                .child(detail),
        )
        .when(!actions.is_empty(), |view| {
            view.child(
                Stack::new(style)
                    .align(Align::Center)
                    .justify(Justify::Center)
                    .margin(Sides::TOP, Space::S4)
                    .gap(Space::S4)
                    .max_width(Length::FULL)
                    .wrap(true)
                    .children(actions),
            )
        })
}

pub fn action(
    style: &Style,
    id: impl Into<ElementId>,
    label: &str,
    kind: ButtonKind,
    shortcut: Option<String>,
    on_click: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
) -> Stack<Identified> {
    Button::new(style, id, label)
        .kind(kind)
        .surface()
        .on_click(on_click)
        .when_some(shortcut, |button, hint| {
            button.child(
                Stack::block(style)
                    .fixed()
                    .text_style(TextStyle::FOOTNOTE)
                    .opacity(0.8)
                    .child(hint),
            )
        })
}

#[cfg(all(test, debug_assertions, feature = "test-support"))]
mod tests {
    use super::*;
    use crate::theme::{ColorScheme, Metrics, Theme};
    use gpui::{Context, Modifiers, Render, ScrollDelta, ScrollEvent, TestAppContext, point, px};

    struct Page {
        style: Style,
        retries: usize,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let retry = action(
                &self.style,
                "retry",
                "Try Again",
                ButtonKind::Primary,
                None,
                cx.listener(|page, _, _, _| page.retries += 1),
            )
            .test_selector(|| "retry".into())
            .into_any_element();
            let message = failure(&self.style, "Failed", "The server is offline.", vec![retry]);
            Stack::new(&self.style)
                .relative()
                .width(Length::px(200.0))
                .height(Length::px(90.0))
                .clip(true)
                .child(
                    pane(&self.style, "pane", message)
                        .absolute()
                        .test_selector(|| "pane".into()),
                )
        }
    }

    #[gpui::test]
    #[allow(clippy::expect_used)]
    fn a_short_pane_scrolls_to_the_whole_message_and_its_action(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, _| Page {
            style: Style::new(
                Theme::from_scheme(&ColorScheme::default()).into(),
                Metrics::new(1.0),
            ),
            retries: 0,
        });
        cx.run_until_parked();
        let pane = cx.debug_bounds("pane").expect("pane");
        let retry = cx.debug_bounds("retry").expect("retry");
        assert!(retry.bottom() > pane.bottom());

        cx.simulate_event(ScrollEvent {
            position: pane.center(),
            delta: ScrollDelta::Pixels(point(px(0.0), px(-1000.0))),
            ..ScrollEvent::default()
        });
        cx.run_until_parked();
        let retry = cx.debug_bounds("retry").expect("retry");
        assert!(retry.bottom() <= pane.bottom());
        cx.simulate_click(retry.center(), Modifiers::none());
        assert_eq!(view.read_with(cx, |page, _| page.retries), 1);
    }
}
