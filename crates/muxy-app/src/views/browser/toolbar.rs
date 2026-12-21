use muxy_ui::{
    Align, BorderWidth, Cursor, Direction, Identified, Length, LiveRegion, Paint, PressInfo,
    Radius, Sides, Space, Stack, TextStyle,
};
use std::rc::Rc;

use super::NativeBrowser;
use muxy_ui::components::{IconGlyph, Tooltip};
use muxy_ui::controls::{Glyph, IconButton};
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{
    self, AccessibleAction, AnyElement, AppContext, Context, Entity, FluentBuilder, Focusable,
    IntoElement, MouseButton, Pixels, Point, Render, Role, SharedString, Window,
};
use muxy_ui::shortcuts::key_for;

use super::{BrowserView, BrowserViewEvent, Menu};
use crate::l10n::tr;
use crate::views::workspace::{BrowserBack, BrowserForward, BrowserReload, FindNext, FindPrevious};

pub(super) fn render(
    view: &BrowserView,
    window: &mut Window,
    cx: &mut Context<BrowserView>,
) -> AnyElement {
    let metrics = view.metrics;
    let button = |id: &'static str, icon, tooltip: SharedString, enabled: bool, shortcut| {
        IconButton::glyph(
            &view.style(),
            id,
            tooltip,
            Glyph::new(icon, Length::ICON_MD).colors(
                if enabled {
                    Paint::FgMuted
                } else {
                    Paint::FgDim
                },
                if enabled { Paint::Fg } else { Paint::FgDim },
            ),
            Length::CONTROL_MEDIUM,
            shortcut,
        )
    };
    let loading = view.page.loading;
    let editing = view.address.focus_handle(cx).is_focused(window);
    let progress = view.page.progress.clamp(0.0, 1.0);
    #[allow(
        clippy::cast_possible_truncation,
        reason = "A fraction of the toolbar width"
    )]
    let progress = progress as f32;
    let address = address(view, editing, cx);
    Stack::new(&view.style())
        .direction(Direction::Column)
        .fixed()
        .child(
            Stack::new(&view.style())
                .align(Align::Center)
                .id("browser-toolbar")
                .role(Role::Group)
                .accessibility_id("browser-toolbar")
                .label(tr!("Browser"))
                .test_selector(|| "browser-toolbar".into())
                .gap(Space::S2)
                .height(metrics.header_height())
                .padding_on(Sides::HORIZONTAL, Space::S3)
                .background(Paint::Surface)
                .border_width(Sides::BOTTOM, BorderWidth::Hairline)
                .border_paint(Paint::Border)
                .child(
                    button(
                        "browser-back",
                        Icon::ChevronLeft,
                        tr!("Back"),
                        view.page.can_go_back,
                        key_for(&BrowserBack, cx),
                    )
                    .on_accessible_click(cx.listener(|view, _, _, cx| view.go_back(cx))),
                )
                .child(
                    button(
                        "browser-forward",
                        Icon::ChevronRight,
                        tr!("Forward"),
                        view.page.can_go_forward,
                        key_for(&BrowserForward, cx),
                    )
                    .on_accessible_click(cx.listener(|view, _, _, cx| view.go_forward(cx))),
                )
                .child(if loading {
                    button("browser-stop", Icon::X, tr!("Stop"), true, None)
                        .on_accessible_click(cx.listener(|view, _, _, cx| view.stop(cx)))
                } else {
                    button(
                        "browser-reload",
                        Icon::Refresh,
                        tr!("Reload"),
                        true,
                        key_for(&BrowserReload, cx),
                    )
                    .on_accessible_click(cx.listener(|view, _, _, cx| view.reload(cx)))
                })
                .child(address)
                .child(element_picker_button(view, cx))
                .child(external_button(view, cx))
                .child(profile_button(view, cx)),
        )
        .child(
            Stack::block(&view.style())
                .height(Length::scaled(2.0))
                .width(Length::FULL)
                .when(loading && progress < 1.0, |bar| {
                    bar.child(
                        Stack::block(&view.style())
                            .height(Length::FULL)
                            .width(Length::relative(progress.max(0.05)))
                            .background(Paint::Accent),
                    )
                }),
        )
        .into_any_element()
}

fn element_picker_button(view: &BrowserView, cx: &mut Context<BrowserView>) -> AnyElement {
    let enabled = !view.is_blank() && view.page.error.is_none();
    let color = if view.selecting_element {
        view.theme.accent
    } else if enabled {
        view.theme.fg_muted
    } else {
        view.theme.fg_dim
    };
    let glyph = IconGlyph::new(Icon::Copy, view.metrics.icon_md(), color);
    let tooltip = if view.selecting_element {
        tr!("Click an element to copy its HTML and text. Press Escape to cancel")
    } else {
        tr!("Select an element to copy its HTML and text")
    };
    toolbar_button(
        view,
        "browser-copy-element",
        Stack::block(&view.style()).child(glyph),
        tooltip,
        enabled,
        view.selecting_element,
        move |view, _, cx| {
            if enabled {
                view.toggle_element_picker(cx);
            }
        },
        cx,
    )
    .into_any_element()
}

fn external_button(view: &BrowserView, cx: &mut Context<BrowserView>) -> AnyElement {
    let glyph = IconGlyph::new(Icon::External, view.metrics.icon_md(), view.theme.fg_muted);
    toolbar_button(
        view,
        "browser-external",
        Stack::block(&view.style()).child(glyph),
        tr!("Open in External Browser"),
        true,
        false,
        |_, position, cx| cx.emit(BrowserViewEvent::Menu(Menu::External, position)),
        cx,
    )
    .into_any_element()
}

fn profile_button(view: &BrowserView, cx: &mut Context<BrowserView>) -> AnyElement {
    let (theme, metrics) = (&view.theme, view.metrics);
    let content = Stack::new(&view.style())
        .align(Align::Center)
        .gap(Space::S2)
        .max_width(Length::scaled(140.0))
        .child(IconGlyph::new(
            Icon::CircleUser,
            metrics.icon_md(),
            theme.fg_muted,
        ))
        .child(
            Stack::block(&view.style())
                .truncate()
                .text_style(TextStyle::CAPTION)
                .text_paint(Paint::FgMuted)
                .child(view.profile.name().to_owned()),
        );
    toolbar_button(
        view,
        "browser-profile",
        content,
        tr!("Browser Profile"),
        true,
        false,
        |_, position, cx| cx.emit(BrowserViewEvent::Menu(Menu::Profile, position)),
        cx,
    )
    .label(tr!("Browser Profile: %@", view.profile.name()))
    .into_any_element()
}

fn address(view: &BrowserView, editing: bool, cx: &mut Context<BrowserView>) -> Stack<Identified> {
    let theme = &view.theme;
    let metrics = view.metrics;
    Stack::new(&view.style())
        .align(Align::Center)
        .id("browser-address")
        .test_selector(|| "browser-address".into())
        .relative()
        .flexible()
        .min_width(Length::ZERO)
        .gap(Space::S3)
        .height(metrics.control_medium())
        .padding_on(Sides::HORIZONTAL, Space::S4)
        .radius(Radius::MD)
        .border_width(Sides::ALL, BorderWidth::Hairline)
        .border_paint(if editing { theme.accent } else { theme.border })
        .background(Paint::Bg)
        .child(match view.favicon.clone().filter(|_| !editing) {
            Some(favicon) => muxy_ui::Image::bitmap(&view.style(), favicon)
                .size(metrics.icon_md())
                .into_element()
                .fixed()
                .into_any_element(),
            None => IconGlyph::new(Icon::Globe, metrics.icon_sm(), theme.fg_dim).into_any_element(),
        })
        .child(
            Stack::block(&view.style())
                .flexible()
                .min_width(Length::ZERO)
                .child(view.address.clone()),
        )
        .child({
            let anchor = view.address_bounds.clone();
            muxy_ui::Measure::new(&view.style(), move |bounds| anchor.set(bounds))
        })
        .capture_key_down(cx.listener(|view, event: &runtime::KeyDownEvent, _, cx| {
            let keystroke = &event.keystroke;
            if keystroke.modifiers.number_of_modifiers() == 0
                && matches!(keystroke.key.as_str(), "up" | "down")
                && view.move_suggestion(keystroke.key == "down", cx)
            {
                cx.stop_propagation();
            }
        }))
}

#[allow(
    clippy::too_many_arguments,
    reason = "One toolbar button and its state"
)]
fn toolbar_button(
    view: &BrowserView,
    id: &'static str,
    content: Stack,
    tooltip: SharedString,
    enabled: bool,
    selected: bool,
    action: impl Fn(&mut BrowserView, Point<Pixels>, &mut Context<BrowserView>) + 'static,
    cx: &mut Context<BrowserView>,
) -> Stack<Identified> {
    let theme = &view.theme;
    let metrics = view.metrics;
    let style = view.style();
    let content_tooltip = Tooltip::themed(tooltip.clone(), theme);
    let native = view.native.clone();
    let action = Rc::new(action);
    let press = action.clone();
    let owner = cx.weak_entity();
    let button = Stack::new(&view.style())
        .align(Align::Center)
        .id(id)
        .role(Role::Button)
        .accessibility_id(id)
        .label(tooltip)
        .selected(selected)
        .disabled(!enabled)
        .fixed()
        .height(metrics.control_medium())
        .padding_on(Sides::HORIZONTAL, Space::S3)
        .radius(Radius::SM)
        .cursor(Cursor::PointingHand)
        .hover(|style| style.background(Paint::Hover))
        .when(selected, |button| button.background(Paint::AccentSoft))
        .tooltip_view(move |_, cx| {
            let content = cx.new(|_| content_tooltip.clone());
            cx.new(|_| BrowserTooltip {
                style: style.clone(),
                content,
                native: native.clone(),
            })
            .into()
        });
    button
        .on_press(
            MouseButton::Left,
            cx.listener(move |view, event: &PressInfo, _, cx| {
                cx.stop_propagation();
                action(view, event.position, cx);
            }),
        )
        .on_accessible_action(AccessibleAction::Click, move |_, window, cx| {
            let position = window.mouse_position();
            let _ = owner.update(cx, |view, cx| press(view, position, cx));
        })
        .child(content)
}

struct BrowserTooltip {
    style: muxy_ui::Style,
    content: Entity<Tooltip>,
    native: Rc<NativeBrowser>,
}

impl Render for BrowserTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let native = self.native.clone();
        Stack::block(&self.style)
            .relative()
            .child(self.content.clone())
            .child(
                muxy_ui::Measure::new(&self.style, move |bounds| native.occlude_also(bounds))
                    .into_element()
                    .fill(),
            )
    }
}

pub(super) fn suggestions(view: &BrowserView, cx: &mut Context<BrowserView>) -> Option<AnyElement> {
    if !view.suggestions.open || view.suggestions.entries.is_empty() {
        return None;
    }

    let rows = view
        .suggestions
        .entries
        .iter()
        .enumerate()
        .map(|(index, suggestion)| {
            let selected = view.suggestions.selected == Some(index);
            let url = suggestion.url.clone();
            let pressed_url = url.clone();
            let owner = cx.weak_entity();
            Stack::new(&view.style())
                .direction(Direction::Column)
                .id(("browser-suggestion", index))
                .role(Role::Button)
                .label(suggestion.title.clone().unwrap_or_else(|| url.clone()))
                .description(url.clone())
                .selected(selected)
                .fixed()
                .padding_on(Sides::HORIZONTAL, Space::S4)
                .padding_on(Sides::VERTICAL, Space::S2)
                .radius(Radius::SM)
                .cursor(Cursor::PointingHand)
                .when(selected, |row| row.background(Paint::AccentSoft))
                .hover(|style| style.background(Paint::Hover))
                .on_press(
                    MouseButton::Left,
                    cx.listener(move |view, _, window, cx| {
                        cx.stop_propagation();
                        view.submit(&url, window, cx);
                    }),
                )
                .on_accessible_action(AccessibleAction::Click, move |_, window, cx| {
                    let _ = owner.update(cx, |view, cx| view.submit(&pressed_url, window, cx));
                })
                .children(suggestion.title.clone().map(|title| {
                    Stack::block(&view.style())
                        .width(Length::FULL)
                        .truncate()
                        .text_style(TextStyle::BODY)
                        .text_paint(Paint::Fg)
                        .child(title)
                }))
                .child(
                    Stack::block(&view.style())
                        .width(Length::FULL)
                        .truncate()
                        .text_style(TextStyle::CAPTION)
                        .text_paint(Paint::FgMuted)
                        .child(suggestion.url.clone()),
                )
        });
    let menu = muxy_ui::Scroll::with_state(
        &view.style(),
        "browser-suggestions",
        &view.suggestions.scroll,
    )
    .role(Role::Group)
    .label(tr!("Suggestions"))
    .test_selector(|| "browser-suggestions".into())
    .occlude(true)
    .padding(Space::S2)
    .radius(Radius::MD)
    .border_width(Sides::ALL, BorderWidth::Hairline)
    .border_paint(Paint::Border)
    .background(Paint::Raised)
    .children(rows)
    .into_element()
    .large_shadow();
    Some(below_address(view, menu))
}

fn below_address(view: &BrowserView, menu: Stack<Identified>) -> AnyElement {
    let anchor = view.address_bounds.clone();
    let native = view.native.clone();
    muxy_ui::popover::below_field(&view.style(), anchor, Space::S1, menu, move |bounds| {
        native.occlude_also(bounds);
    })
}

pub(super) fn find_bar(view: &BrowserView, cx: &mut Context<BrowserView>) -> Option<AnyElement> {
    let find = view.find.as_ref()?;
    let theme = &view.theme;
    let metrics = view.metrics;
    let button = |id: &'static str, icon, tooltip: SharedString, shortcut| {
        IconButton::glyph(
            &view.style(),
            id,
            tooltip,
            Glyph::new(icon, Length::ICON_SM),
            Length::CONTROL_MEDIUM,
            shortcut,
        )
    };
    let missing = find.found == Some(false);
    Some(
        Stack::new(&view.style())
            .align(Align::Center)
            .id("browser-find")
            .role(Role::Group)
            .accessibility_id("browser-find")
            .label(tr!("Find on page"))
            .test_selector(|| "browser-find".into())
            .fixed()
            .gap(Space::S2)
            .padding(Space::S2)
            .background(Paint::Surface)
            .border_width(Sides::BOTTOM, BorderWidth::Hairline)
            .border_paint(Paint::Border)
            .child(IconGlyph::new(
                Icon::Search,
                metrics.icon_sm(),
                theme.fg_dim,
            ))
            .child(
                Stack::block(&view.style())
                    .flexible()
                    .min_width(Length::ZERO)
                    .padding_on(Sides::HORIZONTAL, Space::S2)
                    .when(missing, |input| input.text_paint(Paint::Warning))
                    .child(find.input.clone()),
            )
            .when(missing, |bar| {
                bar.child(
                    Stack::block(&view.style())
                        .id("browser-find-missing")
                        .text_style(TextStyle::CAPTION)
                        .text_paint(Paint::Warning)
                        .label(tr!("Not found"))
                        .live_region(LiveRegion::Polite)
                        .child(tr!("Not found")),
                )
            })
            .child(
                button(
                    "browser-find-previous",
                    Icon::ChevronUp,
                    tr!("Previous match"),
                    key_for(&FindPrevious, cx),
                )
                .on_accessible_click(cx.listener(|view, _, _, cx| view.step_find(true, cx))),
            )
            .child(
                button(
                    "browser-find-next",
                    Icon::ChevronDown,
                    tr!("Next match"),
                    key_for(&FindNext, cx),
                )
                .on_accessible_click(cx.listener(|view, _, _, cx| view.step_find(false, cx))),
            )
            .child(
                button("browser-find-close", Icon::X, tr!("Close search"), None)
                    .on_accessible_click(
                        cx.listener(|view, _, window, cx| view.close_find(window, cx)),
                    ),
            )
            .into_any_element(),
    )
}
