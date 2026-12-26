use muxy_app_core::{Pane, PaneContent, Tab};
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{AnyElement, App, Color, IntoElement, SharedString};
use muxy_ui::tabs::{self, Behind, PaneIcon};
use muxy_ui::{Length, Sides, Stack};

use super::tab_activity::{self, Status};
use crate::l10n::tr;
use crate::model::AppModel;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Place {
    Strip,
    Sidebar,
}

impl Place {
    fn logo_color(self, foreground: Color, model: &AppModel) -> Color {
        match self {
            Self::Strip => model.theme.fg,
            Self::Sidebar => foreground,
        }
    }
}

pub(super) fn rings(tab: &Tab, model: &AppModel, cx: &App) -> bool {
    tab.panes.iter().any(|pane| {
        model
            .terminal(&pane.id)
            .is_some_and(|pane| pane.view.read(cx).bell_flashing)
    })
}

pub(super) fn tab_icon(
    tab: &Tab,
    place: Place,
    foreground: Color,
    model: &AppModel,
    cx: &App,
) -> AnyElement {
    let style = model.style();
    let behind = behind(tab, place, foreground, model, cx);
    let size = style.metrics.scaled(if behind.is_some() {
        tabs::STACK_FRONT
    } else {
        14.0
    });
    let status = match place {
        Place::Strip => tab_activity::tab_status(tab, model),
        Place::Sidebar => Status::None,
    };
    let front = if matches!(status, Status::Progress(_)) {
        tab_activity::status_glyph(format!("tab-{}", tab.id), status, size, model)
    } else {
        let (icon, selector) = front(tab, place, foreground, model, cx);
        icon.whole(&style, size)
            .test_selector(move || selector.clone())
            .into_any_element()
    };
    let stacked = behind.is_some();
    let glyph = match behind {
        Some(behind) => tabs::pane_stack(&style, front, behind).child(
            Stack::block(&style)
                .id(SharedString::from(format!("tab-panes-{}", tab.id)))
                .absolute()
                .inset(Sides::ALL, Length::ZERO)
                .tooltip(pane_names(tab, model, cx)),
        ),
        None => Stack::new(&style)
            .relative()
            .fixed()
            .size(size)
            .child(front),
    };
    tab_activity::with_lamp(glyph, ("tab", tab.id), status, stacked, model).into_any_element()
}

pub(crate) fn front(
    tab: &Tab,
    place: Place,
    foreground: Color,
    model: &AppModel,
    cx: &App,
) -> (PaneIcon, String) {
    let accent = model.theme.accent;
    let bell = rings(tab, model, cx);
    let icon = |icon, color, selector: &str| (PaneIcon::tinted(icon, color), selector.to_owned());
    if place == Place::Strip && tab.pinned {
        return if bell {
            icon(Icon::Bell, accent, "tab-bell")
        } else {
            icon(Icon::Pin, foreground, "tab-pin")
        };
    }
    let pane = tab.displayed_pane(model.state.shown_pane(tab));
    if let Some(page) = pane.and_then(|pane| model.page_icon(pane, foreground, cx)) {
        return (page, "tab-page".into());
    }
    if let Some(agent) = pane.and_then(|pane| model.pane_agent(pane.id)) {
        let provider = agent.provider;
        return (
            tab_activity::agent_icon(provider, place.logo_color(foreground, model)),
            format!("tab-provider-{}-{provider:?}", tab.id),
        );
    }
    if bell {
        icon(Icon::Bell, accent, "tab-bell")
    } else if pane.is_some_and(|pane| pane.content == PaneContent::Settings) {
        icon(Icon::Settings, foreground, "tab-settings")
    } else if tab.uses_proxy() {
        icon(Icon::Network, accent, "tab-proxy")
    } else {
        icon(Icon::Terminal, foreground, "tab-terminal")
    }
}

pub(crate) fn behind(
    tab: &Tab,
    place: Place,
    foreground: Color,
    model: &AppModel,
    cx: &App,
) -> Option<Behind> {
    let shown = tab.displayed_pane(model.state.shown_pane(tab))?.id;
    match tab.panes.len() {
        0 | 1 => None,
        2 => tab
            .panes
            .iter()
            .find(|pane| pane.id != shown)
            .map(|pane| Behind::Pane(pane_icon(pane, place, foreground, model, cx))),
        count => Some(Behind::Count(count, foreground)),
    }
}

fn pane_icon(pane: &Pane, place: Place, foreground: Color, model: &AppModel, cx: &App) -> PaneIcon {
    if let Some(page) = model.page_icon(pane, foreground, cx) {
        return page;
    }
    if let Some(agent) = model.pane_agent(pane.id) {
        return tab_activity::agent_icon(agent.provider, place.logo_color(foreground, model));
    }
    match pane.content {
        PaneContent::Settings => PaneIcon::tinted(Icon::Settings, foreground),
        PaneContent::Servers => PaneIcon::tinted(Icon::Network, foreground),
        PaneContent::Terminal { .. } if pane.proxy => {
            PaneIcon::tinted(Icon::Network, model.theme.accent)
        }
        _ => PaneIcon::tinted(Icon::Terminal, foreground),
    }
}

pub(super) fn pane_count(tab: &Tab) -> Option<SharedString> {
    (tab.panes.len() > 1).then(|| tr!("%lld Panes", tab.panes.len()))
}

fn pane_names(tab: &Tab, model: &AppModel, cx: &App) -> SharedString {
    let names: Vec<_> = tab
        .panes
        .iter()
        .map(|pane| {
            let name = super::move_drag::label(super::move_drag::Moving::Pane(pane.id), model, cx);
            if name.is_empty() {
                tr!("Terminal")
            } else {
                name
            }
        })
        .collect();
    let panes = tr!("%lld Panes: %@", tab.panes.len(), names.join(", "));
    match &tab.custom_title {
        Some(title) => format!("{title}\n{panes}").into(),
        None => panes,
    }
}
