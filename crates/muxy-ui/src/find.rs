use crate::components::{IconGlyph, TooltipCover, covering_tooltip, h_flex, tooltip};
use crate::composer::input_area;
use crate::controls::{ControlSize, DISABLED, choice_surface, field_surface, state_surface};
use crate::fills::{Fills, Strengths};
use crate::icon::Icon;
use crate::popover::surface_color;
use crate::text_input::{InputStyle, TextInput};
use crate::theme::{Metrics, Theme};
use crate::{
    Align, BorderWidth, Cursor, Direction, Identified, Justify, Length, Paint, Radius, Responsive,
    Sides, Space, Stack, Style, TextAlign, TextStyle,
};
use gpui::prelude::FluentBuilder;
use gpui::{
    Entity, Hsla, InteractiveElement, IntoElement, MouseButton, Role, SharedString, Styled,
};

const SPELLED_OUT_WIDTH: f32 = 200.0;
const PATH_ROOM: f32 = 20.0;

pub struct ToolbarButton<'a> {
    style: &'a Style,
    id: &'static str,
    name: SharedString,
    face: Face,
    text: Option<SharedString>,
    shortcut: Option<SharedString>,
    cover: Option<TooltipCover>,
    enabled: bool,
    open: Option<bool>,
    engaged: bool,
}

enum Face {
    Icon(Icon),
    Text(SharedString),
}

impl std::fmt::Debug for ToolbarButton<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolbarButton")
            .field("id", &self.id)
            .field("enabled", &self.enabled)
            .field("open", &self.open)
            .field("engaged", &self.engaged)
            .finish_non_exhaustive()
    }
}

impl<'a> ToolbarButton<'a> {
    #[must_use]
    pub fn new(
        style: &'a Style,
        id: &'static str,
        name: impl Into<SharedString>,
        icon: Icon,
    ) -> Self {
        Self::with_face(style, id, name, Face::Icon(icon))
    }

    #[must_use]
    pub fn lettered(
        style: &'a Style,
        id: &'static str,
        name: impl Into<SharedString>,
        letters: impl Into<SharedString>,
    ) -> Self {
        Self::with_face(style, id, name, Face::Text(letters.into()))
    }

    fn with_face(
        style: &'a Style,
        id: &'static str,
        name: impl Into<SharedString>,
        face: Face,
    ) -> Self {
        Self {
            style,
            id,
            name: name.into(),
            face,
            text: None,
            shortcut: None,
            cover: None,
            enabled: true,
            open: None,
            engaged: false,
        }
    }

    #[must_use]
    pub fn text(mut self, text: impl Into<SharedString>) -> Self {
        self.text = Some(text.into());
        self
    }

    #[must_use]
    pub fn shortcut(mut self, shortcut: Option<SharedString>) -> Self {
        self.shortcut = shortcut;
        self
    }

    #[must_use]
    pub fn cover(mut self, cover: TooltipCover) -> Self {
        self.cover = Some(cover);
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub fn open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }

    #[must_use]
    pub fn engaged(mut self, engaged: bool) -> Self {
        self.engaged = engaged;
        self
    }
}

impl IntoElement for ToolbarButton<'_> {
    type Element = Stack<Identified>;

    fn into_element(self) -> Self::Element {
        let Self {
            style,
            id,
            name,
            face,
            text,
            shortcut,
            cover,
            enabled,
            open,
            engaged,
        } = self;
        let theme = &style.theme;
        let fills = Fills::new(theme);
        let raised = open == Some(true);
        let square = text.is_none() && matches!(face, Face::Icon(_));
        let fill = if engaged && square {
            Some(theme.raised().blend(theme.accent_soft))
        } else {
            raised.then(|| theme.raised().blend(fills.hover))
        };
        let (rest, lifted) = if engaged {
            let accent = accent(theme);
            (accent, accent)
        } else if raised {
            (theme.fg, theme.fg)
        } else {
            (theme.fg_muted, theme.fg)
        };
        let size = ControlSize::Small;
        let surface = h_flex().id(id).group(id);
        let surface = if enabled {
            state_surface(
                style,
                surface,
                size.radius(),
                fill,
                fills.hover,
                fills.pressed,
            )
        } else {
            surface.opacity(DISABLED)
        };
        let hint = match &shortcut {
            Some(key) => crate::shortcuts::with_key(&name, key),
            None => name.clone(),
        };
        let tint = move |text: Stack| text.when(engaged, |text| text.text_paint(rest));
        let button = Stack::from_element(style, surface)
            .role(Role::Button)
            .accessibility_id(id)
            .label(name)
            .disabled(!enabled)
            .when_some(open, Stack::expanded)
            .test_selector(|| id.into())
            .fixed()
            .justify(Justify::Center)
            .gap(Space::S2)
            .height(size.height())
            .text_paint(rest)
            .map(|button| {
                if square {
                    button.width(size.height())
                } else {
                    button.padding_on(Sides::HORIZONTAL, Space::S3)
                }
            })
            .child(match face {
                Face::Icon(icon) => IconGlyph::new(icon, style.length(size.icon()), rest)
                    .when(enabled, |glyph| glyph.hover_in_group(id, lifted))
                    .into_any_element(),
                Face::Text(letters) => tint(Stack::block(style).text_style(TextStyle::BODY))
                    .child(letters)
                    .into_any_element(),
            })
            .children(text.map(|text| {
                tint(
                    Stack::block(style)
                        .max_width(Length::scaled(122.0))
                        .truncate()
                        .text_style(TextStyle::CAPTION),
                )
                .child(text)
            }));
        match cover {
            Some(cover) => button.tooltip_view(covering_tooltip(hint, theme, cover)),
            None => button.tooltip_view(tooltip(hint, theme)),
        }
    }
}

fn accent(theme: &Theme) -> Hsla {
    theme.readable_over(theme.accent, theme.raised().blend(theme.accent_soft))
}

pub fn input_style(theme: &Theme, metrics: &Metrics) -> InputStyle {
    InputStyle::compact(theme, metrics)
}

pub fn toolbar(
    style: &Style,
    id: &'static str,
    name: impl Into<SharedString>,
    progress: Option<f32>,
) -> Stack<Identified> {
    Stack::new(style)
        .align(Align::Center)
        .id(id)
        .role(Role::Group)
        .accessibility_id(id)
        .label(name)
        .test_selector(|| id.into())
        .relative()
        .fixed()
        .gap(Space::S2)
        .height(style.metrics.header_height() + style.metrics.scaled(2.0))
        .padding_on(Sides::HORIZONTAL, Space::S3)
        .background(Paint::Surface)
        .border_width(Sides::BOTTOM, BorderWidth::Hairline)
        .border_paint(Paint::Border)
        .children(progress.map(|progress| {
            Stack::block(style)
                .absolute()
                .left(Length::ZERO)
                .bottom(Length::ZERO)
                .height(Length::scaled(2.0))
                .width(Length::relative(progress.clamp(0.05, 1.0)))
                .background(Paint::Accent)
        }))
}

#[derive(Debug)]
pub struct Site {
    pub host: SharedString,
    pub rest: SharedString,
    pub warning: Option<SharedString>,
}

pub fn address(
    style: &Style,
    id: &'static str,
    input: &Entity<TextInput>,
    mark: impl IntoElement,
    site: Option<Site>,
) -> Stack<Identified> {
    let slot = ControlSize::Small.icon();
    input_area(style, id, input)
        .direction(Direction::Row)
        .align(Align::Center)
        .flexible()
        .min_width(Length::ZERO)
        .cursor(Cursor::IBeam)
        .relative()
        .height(Length::CONTROL_MEDIUM)
        .gap(Space::S3)
        .padding_on(Sides::HORIZONTAL, Space::S4)
        .radius(Radius::MD)
        .background(Paint::Bg)
        .child(
            Stack::new(style)
                .align(Align::Center)
                .justify(Justify::Center)
                .fixed()
                .size(slot)
                .child(mark),
        )
        .child(match site {
            Some(site) => Stack::block(style)
                .flexible()
                .min_width(Length::ZERO)
                .relative()
                .child(Stack::block(style).opacity(0.0).child(input.clone()))
                .child(
                    Stack::new(style)
                        .absolute()
                        .inset(Sides::ALL, Length::ZERO)
                        .child(site_line(style, site)),
                ),
            None => text(style, input),
        })
}

fn site_line(style: &Style, site: Site) -> Responsive {
    let content = style.clone();
    Responsive::new(
        style,
        move |size, _| {
            let style = &content;
            let roomy = size.width >= style.metrics.scaled(SPELLED_OUT_WIDTH);
            let warning = site.warning.filter(|_| roomy).map(|warning| {
                Stack::block(style)
                    .fixed()
                    .text_style(TextStyle::CAPTION)
                    .text_paint(style.theme.readable(style.theme.warning))
                    .child(warning)
            });
            let host = Stack::block(style)
                .test_selector(|| "address-site".into())
                .min_width(Length::ZERO)
                .no_wrap()
                .clip(true)
                .ellipsis_start()
                .text_style(TextStyle::COMPACT.align(TextAlign::Right))
                .text_paint(Paint::Fg)
                .child(site.host);
            let rest = (!site.rest.is_empty()).then(|| {
                Stack::block(style)
                    .flexible()
                    .min_width(Length::ZERO)
                    .height(style.metrics.line_height_compact())
                    .child(path_line(style, site.rest))
            });
            Stack::new(style)
                .align(Align::Center)
                .fill()
                .gap(Space::S3)
                .children(warning)
                .child(
                    Stack::new(style)
                        .flexible()
                        .min_width(Length::ZERO)
                        .child(host)
                        .children(rest),
                )
                .into_any_element()
        },
        || {},
    )
}

fn path_line(style: &Style, path: SharedString) -> Responsive {
    let content = style.clone();
    Responsive::new(
        style,
        move |size, _| {
            let style = &content;
            if size.width < style.metrics.scaled(PATH_ROOM) {
                return crate::empty().into_any_element();
            }
            Stack::block(style)
                .test_selector(|| "address-path".into())
                .truncate()
                .text_style(TextStyle::COMPACT)
                .text_paint(Paint::FgMuted)
                .child(path)
                .into_any_element()
        },
        || {},
    )
}

fn text(style: &Style, input: &Entity<TextInput>) -> Stack {
    Stack::block(style)
        .flexible()
        .min_width(Length::ZERO)
        .child(input.clone())
}

pub fn strip(
    style: &Style,
    id: &'static str,
    name: impl Into<SharedString>,
    input: &Entity<TextInput>,
    status: Option<impl IntoElement>,
    actions: impl IntoIterator<Item = Stack<Identified>>,
) -> Stack<Identified> {
    input_area(style, id, input)
        .direction(Direction::Row)
        .align(Align::Center)
        .role(Role::Group)
        .accessibility_id(id)
        .label(name)
        .fixed()
        .gap(Space::S2)
        .padding(Space::S2)
        .padding_on(Sides::LEFT, Space::S4)
        .background(Paint::Surface)
        .border_width(Sides::BOTTOM, BorderWidth::Hairline)
        .border_paint(Paint::Border)
        .cursor(Cursor::IBeam)
        .child(IconGlyph::new(
            Icon::Search,
            style.metrics.icon_sm(),
            style.theme.fg_muted,
        ))
        .child(
            text(style, input)
                .min_width(Length::scaled(32.0))
                .padding_on(Sides::HORIZONTAL, Space::S2),
        )
        .children(status)
        .children(actions.into_iter().map(|action| {
            action.on_press(MouseButton::Left, |_, window, _| window.prevent_default())
        }))
}

pub fn result(style: &Style, text: impl IntoElement, missing: bool) -> Stack {
    let theme = &style.theme;
    Stack::block(style)
        .min_width(Length::ZERO)
        .max_width(Length::scaled(140.0))
        .truncate()
        .text_style(TextStyle::CAPTION)
        .text_paint(if missing {
            theme.readable(theme.warning)
        } else {
            theme.fg_muted
        })
        .child(text)
}

fn suggestion_row(theme: &Theme) -> Hsla {
    surface_color(theme).blend(theme.fg_alpha(Strengths::of(theme).current))
}

fn suggestion_address(theme: &Theme, selected: bool) -> Hsla {
    if selected {
        theme.fg_at_least(theme.muted_over(&[suggestion_row(theme)]).a)
    } else {
        theme.fg_muted
    }
}

pub fn suggestion(
    style: &Style,
    id: impl Into<gpui::ElementId>,
    title: Option<SharedString>,
    address: impl Into<SharedString>,
    selected: bool,
) -> Stack<Identified> {
    let address = address.into();
    let line = |text: TextStyle, paint: Paint| {
        Stack::block(style)
            .width(Length::FULL)
            .truncate()
            .text_style(text)
            .text_paint(paint)
    };
    let theme = &style.theme;
    let strengths = Strengths::of(theme);
    let row = choice_surface(
        style,
        gpui::div().id(id).flex().flex_none(),
        Radius::SM,
        selected,
        theme.fg_alpha(strengths.hover),
        suggestion_row(theme),
    );
    Stack::from_element(style, row)
        .direction(Direction::Column)
        .align(Align::Start)
        .padding_on(Sides::HORIZONTAL, Space::S4)
        .padding_on(Sides::VERTICAL, Space::S2)
        .role(Role::Button)
        .label(title.clone().unwrap_or_else(|| address.clone()))
        .description(address.clone())
        .selected(selected)
        .children(title.map(|title| line(TextStyle::BODY, Paint::Fg).child(title)))
        .child(
            line(
                TextStyle::CAPTION,
                suggestion_address(theme, selected).into(),
            )
            .child(address),
        )
}

pub fn search_link(
    style: &Style,
    id: &'static str,
    name: impl Into<SharedString>,
    shortcut: Option<SharedString>,
) -> Stack<Identified> {
    let name = name.into();
    let size = ControlSize::Medium;
    Stack::from_element(
        style,
        field_surface(h_flex().id(id), style, size, false, false),
    )
    .role(Role::Button)
    .accessibility_id(id)
    .label(name.clone())
    .gap(Space::S3)
    .width(Length::scaled(320.0))
    .max_width(Length::FULL)
    .height(size.height())
    .cursor(Cursor::IBeam)
    .text_style(TextStyle::HEADLINE)
    .text_paint(Paint::FgMuted)
    .child(IconGlyph::new(
        Icon::Search,
        style.metrics.icon_md(),
        style.theme.fg_muted,
    ))
    .child(
        Stack::block(style)
            .flexible()
            .min_width(Length::ZERO)
            .truncate()
            .child(name),
    )
    .children(shortcut.map(|key| {
        Stack::block(style)
            .fixed()
            .text_style(TextStyle::FOOTNOTE)
            .child(key)
    }))
}

#[cfg(all(test, debug_assertions, feature = "test-support"))]
mod tests {
    use super::*;
    use crate::assets::Assets;
    use crate::theme::{ColorScheme, contrast_ratio};
    use gpui::{
        AppContext, Context, FocusHandle, Focusable, Modifiers, Render, TestAppContext, Window,
        point, px,
    };

    struct Page {
        style: Style,
        input: Entity<TextInput>,
        outside: FocusHandle,
        steps: usize,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let next = ToolbarButton::new(&self.style, "next", "Next", Icon::ChevronDown)
                .into_element()
                .on_accessible_click(cx.listener(|page, _, _, _| page.steps += 1));
            Stack::new(&self.style)
                .direction(Direction::Column)
                .track_focus(&self.outside)
                .width(Length::px(400.0))
                .height(Length::px(200.0))
                .child(strip(
                    &self.style,
                    "strip",
                    "Find",
                    &self.input,
                    Some(result(&self.style, "1 of 2", false)),
                    [next],
                ))
        }
    }

    #[gpui::test]
    #[allow(clippy::expect_used)]
    fn stepping_keeps_the_keyboard_in_the_query_and_empty_space_returns_it(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = cx.add_window_view(|_, cx| {
            let style = Style::new(
                Theme::from_scheme(&ColorScheme::default()).into(),
                Metrics::new(1.0),
            );
            let input = cx.new(|cx| TextInput::new(input_style(&style.theme, &style.metrics), cx));
            Page {
                input,
                outside: cx.focus_handle(),
                steps: 0,
                style,
            }
        });
        cx.run_until_parked();
        let edge = cx.debug_bounds("strip").expect("strip").origin + point(px(2.0), px(2.0));
        let next = cx.debug_bounds("next").expect("next").center();
        let text = |cx: &mut gpui::VisualTestContext| {
            view.read_with(cx, |page, cx| page.input.read(cx).text().to_owned())
        };

        cx.simulate_click(edge, Modifiers::none());
        cx.simulate_input("a");
        assert_eq!(text(cx), "a");

        cx.simulate_click(next, Modifiers::none());
        cx.simulate_input("b");
        assert_eq!(text(cx), "ab");
        assert_eq!(view.read_with(cx, |page, _| page.steps), 1);

        view.update_in(cx, |page, window, cx| page.outside.focus(window, cx));
        cx.simulate_click(next, Modifiers::none());
        assert_eq!(view.read_with(cx, |page, _| page.steps), 2);
        view.update_in(cx, |page, window, cx| {
            assert!(!page.input.focus_handle(cx).is_focused(window));
        });
    }

    struct Address {
        style: Style,
        input: Entity<TextInput>,
        width: gpui::Pixels,
    }

    impl Render for Address {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let site = Site {
                host: "docs.example.org".into(),
                rest: "/reference".into(),
                warning: None,
            };
            Stack::new(&self.style)
                .direction(Direction::Column)
                .width(self.width)
                .child(
                    address(
                        &self.style,
                        "address",
                        &self.input,
                        crate::empty(),
                        Some(site),
                    )
                    .test_selector(|| "address".into()),
                )
        }
    }

    #[gpui::test]
    #[allow(clippy::expect_used)]
    fn the_path_never_takes_room_from_the_name_of_the_site(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, cx| {
            let style = Style::new(
                Theme::from_scheme(&ColorScheme::default()).into(),
                Metrics::new(1.0),
            );
            let input = cx.new(|cx| TextInput::new(input_style(&style.theme, &style.metrics), cx));
            Address {
                style,
                input,
                width: px(600.0),
            }
        });
        cx.run_until_parked();
        let area = cx.debug_bounds("address").expect("address");
        let site = cx.debug_bounds("address-site").expect("site");
        let path = cx.debug_bounds("address-path").expect("path");
        let around = (site.left() - area.left()) + (area.right() - path.right());

        view.update(cx, |view, cx| {
            view.width = around + site.size.width + px(5.0);
            cx.notify();
        });
        cx.run_until_parked();
        let narrow = cx.debug_bounds("address-site").expect("site");
        assert!(narrow.size.width >= site.size.width, "{narrow:?} {site:?}");
        assert_eq!(cx.debug_bounds("address-path"), None);
    }

    #[test]
    fn the_address_of_a_selected_suggestion_is_readable_in_every_bundled_theme() -> gpui::Result<()>
    {
        let faint: Vec<_> = Assets::default()
            .themes()?
            .into_iter()
            .filter_map(|(name, scheme)| {
                let theme = Theme::from_scheme(&scheme);
                let row = suggestion_row(&theme);
                let ratio = contrast_ratio(row.blend(suggestion_address(&theme, true)), row);
                (ratio < 4.5).then_some((name, ratio))
            })
            .collect();
        assert!(faint.is_empty(), "{} faint: {faint:?}", faint.len());
        Ok(())
    }
}
