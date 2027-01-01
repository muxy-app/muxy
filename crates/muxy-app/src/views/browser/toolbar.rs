use std::rc::Rc;

use muxy_app_core::browser;
use muxy_ui::components::{IconGlyph, covering_tooltip};
use muxy_ui::find::{self, ToolbarButton};
use muxy_ui::icon::Icon;
use muxy_ui::popover::Popover;
use muxy_ui::runtime::{
    self, AccessibleAction, AnyElement, Context, FluentBuilder, Focusable, IntoElement,
    MouseButton, Pixels, Point, Role, SharedString, Window,
};
use muxy_ui::shortcuts::key_for;
use muxy_ui::{Direction, Identified, LiveRegion, PressInfo, Space, Stack, Style};

use super::{BrowserView, BrowserViewEvent, Menu};
use crate::l10n::tr;
use crate::views::workspace::{BrowserBack, BrowserForward, BrowserReload, FindNext, FindPrevious};

fn button<'a>(
    view: &BrowserView,
    style: &'a Style,
    id: &'static str,
    icon: Icon,
    name: SharedString,
) -> ToolbarButton<'a> {
    let native = view.native.clone();
    ToolbarButton::new(style, id, name, icon)
        .cover(Rc::new(move |bounds| native.occlude_also(bounds)))
}

pub(super) fn render(
    view: &BrowserView,
    window: &mut Window,
    cx: &mut Context<BrowserView>,
) -> AnyElement {
    let style = &view.style();
    let loading = view.page.loading;
    let editing = view.address.focus_handle(cx).is_focused(window);
    #[allow(
        clippy::cast_possible_truncation,
        reason = "A fraction of the toolbar width"
    )]
    let progress = view.page.progress.clamp(0.0, 1.0) as f32;
    let can_go_back = view.page.can_go_back;
    let can_go_forward = view.page.can_go_forward;
    let bar = find::toolbar(
        style,
        "browser-toolbar",
        tr!("Browser"),
        Some(progress).filter(|progress| loading && *progress < 1.0),
    )
    .child(
        button(view, style, "browser-back", Icon::ChevronLeft, tr!("Back"))
            .enabled(can_go_back)
            .shortcut(key_for(&BrowserBack, cx))
            .into_element()
            .when(can_go_back, |button| {
                button.on_accessible_click(cx.listener(|view, _, _, cx| view.go_back(cx)))
            }),
    )
    .child(
        button(
            view,
            style,
            "browser-forward",
            Icon::ChevronRight,
            tr!("Forward"),
        )
        .enabled(can_go_forward)
        .shortcut(key_for(&BrowserForward, cx))
        .into_element()
        .when(can_go_forward, |button| {
            button.on_accessible_click(cx.listener(|view, _, _, cx| view.go_forward(cx)))
        }),
    )
    .child(if loading {
        button(view, style, "browser-stop", Icon::X, tr!("Stop"))
            .into_element()
            .on_accessible_click(cx.listener(|view, _, _, cx| view.stop(cx)))
    } else {
        button(view, style, "browser-reload", Icon::Refresh, tr!("Reload"))
            .shortcut(key_for(&BrowserReload, cx))
            .into_element()
            .on_accessible_click(cx.listener(|view, _, _, cx| view.reload(cx)))
    })
    .child(address(view, editing, cx))
    .child(element_picker_button(view, style, cx))
    .child(menu_button(
        button(
            view,
            style,
            "browser-external",
            Icon::External,
            tr!("Open in External Browser"),
        ),
        view,
        Menu::External,
        cx,
    ))
    .child(
        menu_button(
            button(
                view,
                style,
                "browser-profile",
                Icon::CircleUser,
                tr!("Browser Profile"),
            )
            .text(view.profile.name().to_owned()),
            view,
            Menu::Profile,
            cx,
        )
        .label(tr!("Browser Profile: %@", view.profile.name())),
    );
    bar.into_any_element()
}

fn element_picker_button(
    view: &BrowserView,
    style: &Style,
    cx: &mut Context<BrowserView>,
) -> Stack<Identified> {
    let enabled = !view.is_blank() && view.page.error.is_none();
    let name = if view.selecting_element {
        tr!("Click an element to copy its HTML and text. Press Escape to cancel")
    } else {
        tr!("Select an element to copy its HTML and text")
    };
    let button = button(view, style, "browser-copy-element", Icon::Cursor, name)
        .enabled(enabled)
        .engaged(view.selecting_element)
        .into_element()
        .selected(view.selecting_element);
    on_press(button, enabled, cx, move |view, _, cx| {
        if enabled {
            view.toggle_element_picker(cx);
        }
    })
}

fn menu_button(
    button: ToolbarButton<'_>,
    view: &BrowserView,
    menu: Menu,
    cx: &mut Context<BrowserView>,
) -> Stack<Identified> {
    on_press(
        button.open(view.open_menu == Some(menu)).into_element(),
        true,
        cx,
        move |_, position, cx| cx.emit(BrowserViewEvent::Menu(menu, position)),
    )
}

fn on_press(
    button: Stack<Identified>,
    enabled: bool,
    cx: &mut Context<BrowserView>,
    action: impl Fn(&mut BrowserView, Point<Pixels>, &mut Context<BrowserView>) + 'static,
) -> Stack<Identified> {
    let action = Rc::new(action);
    let press = action.clone();
    let owner = cx.weak_entity();
    button
        .on_press(
            MouseButton::Left,
            cx.listener(move |view, event: &PressInfo, _, cx| {
                cx.stop_propagation();
                action(view, event.position, cx);
            }),
        )
        .when(enabled, |button| {
            button.on_accessible_action(AccessibleAction::Click, move |_, window, cx| {
                let position = window.mouse_position();
                let _ = owner.update(cx, |view, cx| press(view, position, cx));
            })
        })
}

fn insecure_mark(view: &BrowserView, style: &Style, name: SharedString) -> AnyElement {
    let native = view.native.clone();
    let cover = Rc::new(move |bounds| native.occlude_also(bounds));
    Stack::new(style)
        .id("browser-not-secure")
        .role(Role::Image)
        .accessibility_id("browser-not-secure")
        .label(name.clone())
        .test_selector(|| "browser-not-secure".into())
        .tooltip_view(covering_tooltip(name, &view.theme, cover))
        .child(IconGlyph::new(
            Icon::Alert,
            view.metrics.icon_sm(),
            view.theme.readable(view.theme.warning),
        ))
        .into_any_element()
}

fn address(view: &BrowserView, editing: bool, cx: &mut Context<BrowserView>) -> Stack<Identified> {
    let style = &view.style();
    let failed = view.page.error.is_some();
    let site = (!editing)
        .then(|| browser::web_address(view.address.read(cx).text()))
        .flatten();
    let warning = site
        .filter(|site| site.insecure && !failed)
        .map(|_| tr!("Not secure"));
    let favicon = view.favicon.clone().filter(|_| !editing && !failed);
    let mark = if let Some(warning) = &warning {
        insecure_mark(view, style, warning.clone())
    } else if let Some(favicon) = favicon {
        muxy_ui::Image::bitmap(style, favicon)
            .size(view.metrics.icon_md())
            .into_any_element()
    } else {
        IconGlyph::new(Icon::Globe, view.metrics.icon_sm(), view.theme.fg_dim).into_any_element()
    };
    let site = site.map(|site| find::Site {
        host: site.host.to_owned().into(),
        port: site.port.to_owned().into(),
        rest: site.rest.to_owned().into(),
        warning,
    });
    let anchor = view.address_bounds.clone();
    find::address(style, "browser-address", &view.address, mark, site)
        .child(muxy_ui::Measure::new(style, move |bounds| {
            anchor.set(bounds);
        }))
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

pub(super) fn suggestions(view: &BrowserView, cx: &mut Context<BrowserView>) -> Option<AnyElement> {
    if !view.suggestions.open || view.suggestions.entries.is_empty() {
        return None;
    }

    let style = &view.style();
    let rows = view
        .suggestions
        .entries
        .iter()
        .enumerate()
        .map(|(index, suggestion)| {
            let url = suggestion.url.clone();
            let pressed_url = url.clone();
            let owner = cx.weak_entity();
            find::suggestion(
                style,
                ("browser-suggestion", index),
                suggestion.title.clone().map(SharedString::from),
                url.clone(),
                view.suggestions.selected == Some(index),
            )
            .on_pointer_move(
                cx.listener(move |view, _, _, cx| view.highlight_suggestion(Some(index), cx)),
            )
            .on_pointer_leave(cx.listener(move |view, (), _, cx| view.leave_suggestion(index, cx)))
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
        });
    let mut menu = Popover::new(style)
        .scroll_state(&view.suggestions.scroll)
        .scroll("browser-suggestions")
        .role(Role::Group)
        .label(tr!("Suggestions"))
        .test_selector(|| "browser-suggestions".into())
        .direction(Direction::Column)
        .children(rows)
        .into_element();
    let cutout = menu.cutout();
    let native = view.native.clone();
    Some(muxy_ui::popover::below_field(
        style,
        view.address_bounds.clone(),
        Space::S1,
        menu,
        move |bounds| native.occlude_also(cutout.cover(bounds)),
    ))
}

pub(super) fn find_bar(view: &BrowserView, cx: &mut Context<BrowserView>) -> Option<AnyElement> {
    let find = view.find.as_ref()?;
    let style = &view.style();
    let count = find.matches.map(|matches| {
        let text: SharedString = tr!("%lld of %lld", matches.number, matches.total);
        find::result(style, text.clone(), matches.total == 0)
            .id("browser-find-count")
            .label(text)
            .live_region(LiveRegion::Polite)
    });
    let steps = !find.input.read(cx).text().is_empty()
        && find.matches.is_none_or(|matches| matches.total > 0);
    Some(
        find::strip(
            style,
            "browser-find",
            tr!("Find on page"),
            &find.input,
            count,
            [
                button(
                    view,
                    style,
                    "browser-find-previous",
                    Icon::ChevronUp,
                    tr!("Previous match"),
                )
                .enabled(steps)
                .shortcut(key_for(&FindPrevious, cx))
                .into_element()
                .when(steps, |button| {
                    button
                        .on_accessible_click(cx.listener(|view, _, _, cx| view.step_find(true, cx)))
                }),
                button(
                    view,
                    style,
                    "browser-find-next",
                    Icon::ChevronDown,
                    tr!("Next match"),
                )
                .enabled(steps)
                .shortcut(key_for(&FindNext, cx))
                .into_element()
                .when(steps, |button| {
                    button.on_accessible_click(
                        cx.listener(|view, _, _, cx| view.step_find(false, cx)),
                    )
                }),
                button(
                    view,
                    style,
                    "browser-find-close",
                    Icon::X,
                    tr!("Close search"),
                )
                .into_element()
                .on_accessible_click(
                    cx.listener(|view, _, window, cx| view.close_find(window, cx)),
                ),
            ],
        )
        .into_any_element(),
    )
}
