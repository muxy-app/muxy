use super::PageIcon;
use crate::model::AppModel;
use muxy_app_core::{Pane, PaneContent, PaneId};
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{self, Color, IntoElement, Pixels};
use muxy_ui::tabs::PaneIcon;

impl AppModel {
    fn browser_icon(&self, pane: PaneId, foreground: Color, cx: &runtime::App) -> PaneIcon {
        self.browser_view(pane)
            .and_then(|view| {
                let view = view.read(cx);
                Some(PaneIcon::Website {
                    whole: view.favicon.clone()?,
                    cut: view.cut_favicon.clone(),
                })
            })
            .unwrap_or_else(|| PaneIcon::tinted(Icon::Globe, foreground))
    }

    pub(crate) fn page_glyph(
        &self,
        pane: &Pane,
        size: Pixels,
        foreground: Color,
        cx: &runtime::App,
    ) -> Option<runtime::AnyElement> {
        let icon = self.page_icon(pane, foreground, cx)?;
        Some(icon.whole(&self.style(), size).into_any_element())
    }

    pub(crate) fn page_icon(
        &self,
        pane: &Pane,
        foreground: Color,
        cx: &runtime::App,
    ) -> Option<PaneIcon> {
        if matches!(pane.content, PaneContent::Browser(_)) {
            return Some(self.browser_icon(pane.id, foreground, cx));
        }
        if !matches!(pane.content, PaneContent::Webview(_)) {
            return None;
        }
        let icon = self
            .webviews
            .panes
            .get(&pane.id)
            .and_then(|surface| surface.view.read(cx).icon.as_ref());
        let fallback = Icon::Puzzle.name();
        let name = match icon {
            Some(PageIcon::Svg { whole, cut }) => {
                return Some(PaneIcon::Page {
                    whole: whole.clone(),
                    cut: cut.clone(),
                });
            }
            Some(PageIcon::Symbol(symbol)) => symbol.clone().into(),
            None => fallback.into(),
        };
        Some(PaneIcon::Symbol {
            name,
            fallback: fallback.into(),
            color: foreground,
        })
    }
}
