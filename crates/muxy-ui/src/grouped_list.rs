use crate::components::{IconGlyph, h_flex};
use crate::controls::{ControlSize, emphasis, focus_ring};
use crate::icon::Icon;
use crate::navigation::State;
use crate::navigation::surface::{Fill, paint, paint_unhovered};
use crate::{
    Align, BorderWidth, Direction, Identified, Justify, Length, Paint, Radius, Sides, Space, Stack,
    Style, TextAlign, TextStyle, accessibility,
};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, ElementId, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Role, SharedString, StatefulInteractiveElement, Styled,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "Independent row states")]
pub struct RowState {
    pub current: bool,
    pub highlighted: bool,
    pub focused: bool,
    pub follows_pointer: bool,
}

pub fn row(style: &Style, id: impl Into<ElementId>, state: RowState) -> Stack<Identified> {
    let theme = &style.theme;
    let mut fills = Fill::Selection.states(theme, State::current(state.current));
    if state.highlighted && !state.current {
        fills.rest = fills.hover;
    }
    let element = h_flex()
        .id(id)
        .role(Role::TreeItem)
        .relative()
        .flex_none()
        .w_full()
        .min_w(gpui::px(0.0))
        .rounded(style.metrics.radius_md())
        .text_size(style.metrics.font_body())
        .text_color(theme.fg)
        .when(state.focused, |row| row.shadow(focus_ring(style, true)));
    let element = if state.follows_pointer {
        paint_unhovered(style, element, &fills)
    } else {
        paint(style, element, &fills)
    };
    Stack::from_element(style, element).gap(Space::S3)
}

pub fn title(style: &Style) -> Stack {
    Stack::block(style)
        .min_width(Length::ZERO)
        .truncate()
        .text_style(TextStyle::BODY)
}

pub fn detail(style: &Style) -> Stack {
    Stack::block(style)
        .min_width(Length::ZERO)
        .truncate()
        .text_style(TextStyle::FOOTNOTE)
        .text_paint(Paint::FgMuted)
}

pub fn labels(style: &Style, title: impl IntoElement, detail: impl IntoElement) -> Stack {
    Stack::new(style)
        .direction(Direction::Column)
        .flexible()
        .min_width(Length::ZERO)
        .child(title)
        .child(detail)
}

pub fn heading(
    style: &Style,
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    counts: Option<AnyElement>,
    expanded: bool,
    state: RowState,
) -> Stack<Identified> {
    let (id, label) = (id.into(), label.into());
    let selector = id.clone();
    let theme = &style.theme;
    let color = if state.current || state.highlighted {
        theme.fg
    } else {
        theme.fg_muted
    };
    let icon = if expanded {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    let gap = Space::S2;
    let room = style.metrics.icon_xs() + style.space(gap);
    let chevron = h_flex()
        .id("chevron")
        .flex_none()
        .justify_end()
        .overflow_hidden()
        .map(|chevron| {
            if state.highlighted {
                chevron.w(room)
            } else {
                chevron
                    .w(gpui::px(0.0))
                    .group_hover(id.clone(), move |chevron| chevron.w(room))
            }
        })
        .child(IconGlyph::new(icon, style.metrics.icon_xs(), theme.fg));
    row(style, id.clone(), state)
        .group(id)
        .label(label.clone())
        .expanded(expanded)
        .height(ControlSize::Small.height())
        .gap(Space::ZERO)
        .padding_on(Sides::LEFT, Space::S4)
        .padding_on(Sides::RIGHT, Space::S2)
        .text_style(TextStyle::FOOTNOTE)
        .text_paint(color)
        .child(
            Stack::block(style)
                .test_selector(move || selector.to_string())
                .flexible()
                .min_width(Length::ZERO)
                .truncate()
                .child(label),
        )
        .children(counts.map(|counts| {
            Stack::block(style)
                .fixed()
                .padding_on(Sides::LEFT, gap)
                .child(counts)
        }))
        .child(chevron)
}

pub fn section(style: &Style, id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stack {
    let label = label.into();
    let text = label.to_uppercase();
    Stack::block(style)
        .padding_on(Sides::HORIZONTAL, Space::S5)
        .padding_on(Sides::TOP, Space::S3)
        .padding_on(Sides::BOTTOM, Space::S1)
        .child(
            Stack::block(style)
                .id(id)
                .role(Role::Label)
                .value_only(label)
                .text_style(TextStyle::MICRO.weight(FontWeight::BOLD))
                .text_paint(Paint::FgMuted)
                .child(text),
        )
}

pub fn counts(style: &Style) -> Stack {
    Stack::new(style)
        .align(Align::Center)
        .fixed()
        .gap(Space::S3)
}

pub fn count(style: &Style, mark: impl IntoElement, count: usize, tone: impl Into<Paint>) -> Stack {
    let tone = style.theme.readable(style.paint(tone));
    Stack::new(style)
        .align(Align::Center)
        .gap(Space::S2)
        .text_style(TextStyle::FOOTNOTE)
        .text_paint(tone)
        .child(mark)
        .child(count.to_string())
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ActionState {
    pub active: bool,
    pub open: bool,
}

pub fn action(
    style: &Style,
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    icon: Icon,
    state: ActionState,
) -> Stack<Identified> {
    let id = id.into();
    let name = name.into();
    let theme = &style.theme;
    let size = ControlSize::ExtraSmall;
    let fills = Fill::Clear.states(theme, State::open(state.open));
    let element = h_flex()
        .id(id.clone())
        .group(id.clone())
        .role(Role::Button)
        .accessibility_id(id.clone())
        .aria_label(name.clone())
        .flex_none()
        .justify_center()
        .size(style.length(size.height()))
        .rounded(style.radius(Radius::SM))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    let glyph = |color| IconGlyph::new(icon, style.length(size.icon()), color);
    let glyph = if state.active {
        glyph(emphasis(theme, theme.accent, theme.bg.blend(fills.hover)))
    } else if state.open {
        glyph(theme.fg)
    } else {
        glyph(theme.fg_muted).hover_in_group(id, theme.fg)
    };
    Stack::from_element(style, paint(style, element, &fills))
        .when(!state.open, |action| action.tooltip(name))
        .child(glyph)
}

pub fn notice(
    style: &Style,
    id: impl Into<ElementId>,
    message: impl Into<SharedString>,
    tone: impl Into<Paint>,
) -> Stack {
    let theme = &style.theme;
    let tone = emphasis(theme, style.paint(tone), theme.bg);
    Stack::new(style)
        .align(Align::Start)
        .gap(Space::S3)
        .text_style(TextStyle::FOOTNOTE)
        .text_paint(Paint::FgMuted)
        .child(IconGlyph::new(Icon::Alert, style.metrics.icon_sm(), tone))
        .child(
            Stack::block(style)
                .flexible()
                .min_width(Length::ZERO)
                .child(accessibility::label(id, message)),
        )
}

pub fn notices(style: &Style) -> Stack {
    Stack::new(style)
        .direction(Direction::Column)
        .fixed()
        .gap(Space::S1)
        .padding_on(Sides::HORIZONTAL, Space::S4)
        .padding_on(Sides::VERTICAL, Space::S3)
        .border_width(Sides::TOP, BorderWidth::Hairline)
        .border_paint(Paint::Border)
}

pub fn empty(
    style: &Style,
    id: impl Into<ElementId>,
    message: impl Into<SharedString>,
    action: Option<AnyElement>,
) -> Stack {
    Stack::new(style)
        .direction(Direction::Column)
        .fill()
        .align(Align::Center)
        .justify(Justify::Center)
        .padding(Space::S6)
        .gap(Space::S4)
        .child(
            Stack::block(style)
                .text_style(TextStyle::BODY.align(TextAlign::Center))
                .text_paint(Paint::FgMuted)
                .child(accessibility::label(id, message)),
        )
        .children(action)
}
