use super::PageIcon;
use crate::model::AppModel;
use muxy_app_core::{PaneContent, PaneId, Tab};
use muxy_ui::Image;
use muxy_ui::components::{IconGlyph, SymbolGlyph};
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{self, Color, IntoElement, Pixels};

impl AppModel {
    pub(crate) fn browser_glyph(
        &self,
        pane: PaneId,
        size: Pixels,
        foreground: Color,
        cx: &runtime::App,
    ) -> runtime::AnyElement {
        match self
            .browser_view(pane)
            .and_then(|view| view.read(cx).favicon.clone())
        {
            Some(favicon) => Image::bitmap(&self.style(), favicon)
                .size(size)
                .into_any_element(),
            None => IconGlyph::new(Icon::Globe, size, foreground).into_any_element(),
        }
    }

    pub(crate) fn webview_glyph(
        &self,
        tab: &Tab,
        size: Pixels,
        foreground: Color,
        cx: &runtime::App,
    ) -> Option<runtime::AnyElement> {
        let pane = tab.displayed_pane(self.state.shown_pane(tab))?;
        if tab.pinned {
            return None;
        }
        self.page_glyph(pane, size, foreground, cx)
    }

    pub(crate) fn page_glyph(
        &self,
        pane: &muxy_app_core::Pane,
        size: Pixels,
        foreground: Color,
        cx: &runtime::App,
    ) -> Option<runtime::AnyElement> {
        if matches!(pane.content, PaneContent::Browser(_)) {
            return Some(self.browser_glyph(pane.id, size, foreground, cx));
        }
        if !matches!(pane.content, PaneContent::Webview(_)) {
            return None;
        }
        let icon = self
            .webviews
            .panes
            .get(&pane.id)
            .and_then(|surface| surface.view.read(cx).icon.as_ref());
        Some(if let Some(PageIcon::Svg(image)) = icon {
            Image::encoded(&self.style(), image.clone())
                .size(size)
                .into_any_element()
        } else {
            let fallback = Icon::Puzzle.name();
            let symbol = if let Some(PageIcon::Symbol(symbol)) = icon {
                symbol.clone()
            } else {
                fallback.into()
            };
            SymbolGlyph::new(symbol, size, foreground)
                .or(fallback)
                .into_any_element()
        })
    }
}
