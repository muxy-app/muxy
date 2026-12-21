use muxy_app_core::extensions::{Icon, Side};
use muxy_ui::components::{SymbolGlyph, TemplateGlyph};
use muxy_ui::controls::IconButton;
use muxy_ui::runtime::{self, AnyElement, Color, Context, FluentBuilder, IntoElement, Pixels};
use muxy_ui::{Align, Cursor, Length, Measure, Paint, Sides, Space, Stack, TextStyle};
use std::path::Path;

use crate::model::{
    AppModel,
    extensions::{Item, Placement, RunCommand},
};

const FALLBACK: &str = "puzzle";

fn item_tooltip(item: &Item, cx: &runtime::App) -> runtime::SharedString {
    let name = runtime::SharedString::from(item.tooltip.clone());
    match RunCommand::key(&item.owner, &item.command, cx) {
        Some(key) => muxy_ui::shortcuts::with_key(&name, &key),
        None => name,
    }
}

impl AppModel {
    pub(crate) fn extension_icon(
        &self,
        root: &Path,
        icon: &Icon,
        size: Pixels,
        color: Color,
    ) -> AnyElement {
        match icon {
            Icon::Symbol(symbol) => SymbolGlyph::new(symbol.clone(), size, color)
                .or(FALLBACK)
                .into_any_element(),
            Icon::Svg(svg) => {
                let path = root.join(svg);
                match self.extensions.items.icons.get(&path) {
                    Some(bytes) => {
                        use std::hash::{Hash, Hasher};
                        let mut hash = std::collections::hash_map::DefaultHasher::new();
                        bytes.hash(&mut hash);
                        TemplateGlyph::new(
                            format!("extension-svg:{}:{:x}", path.display(), hash.finish()),
                            bytes.clone(),
                            size,
                            color,
                            FALLBACK,
                        )
                        .into_any_element()
                    }
                    None => SymbolGlyph::new(FALLBACK, size, color).into_any_element(),
                }
            }
        }
    }

    pub(crate) fn extension_toolbar_width(&self) -> f32 {
        f32::from(u16::try_from(self.topbar_items().len()).unwrap_or(u16::MAX))
            * f32::from(self.metrics.control_medium() + self.metrics.spacing2())
    }

    pub(crate) fn extension_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        Stack::new(&self.style())
            .align(Align::Center)
            .fixed()
            .children(
                self.topbar_items()
                    .into_iter()
                    .map(|item| self.item_button(item, cx)),
            )
            .into_any_element()
    }

    pub(crate) fn rail_buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.rail_items()
            .into_iter()
            .map(|item| self.item_button(item, cx))
            .collect()
    }

    fn item_button(&self, item: Item, cx: &mut Context<Self>) -> AnyElement {
        let anchor = self.extensions.items.anchor(&item.key);
        let icon = self.extension_icon(
            &item.root,
            &item.icon,
            self.metrics.icon_lg(),
            self.theme.fg_muted,
        );
        let rail = item.placement == Placement::Rail;
        let element_id = runtime::SharedString::from(format!("extension-item-{}", item.key));
        let tooltip = item_tooltip(&item, cx);
        let style = self.style();
        IconButton::toolbar_surface(&style, element_id, tooltip)
            .label(item.tooltip.clone())
            .test_selector(move || {
                if rail {
                    "rail-item".into()
                } else {
                    "extension-toolbar-item".into()
                }
            })
            .when(rail, |button| button.margin(Sides::RIGHT, Space::ZERO))
            .on_activate(cx.listener(move |model, _, window, cx| {
                cx.stop_propagation();
                model.click_extension_item(&item, window, cx);
            }))
            .child(
                Measure::new(&style, move |bounds| anchor.set(Some(bounds)))
                    .into_element()
                    .inset(Sides::ALL, Length::auto())
                    .fill(),
            )
            .child(icon)
            .into_any_element()
    }

    pub(crate) fn extension_status_items(
        &self,
        side: Side,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let style = &self.style();
        let metrics = style.metrics;
        let mut elements = Vec::new();
        for item in self.status_items(side) {
            let anchor = self.extensions.items.anchor(&item.key);
            let tooltip = item_tooltip(&item, cx);
            let icon = self.extension_icon(
                &item.root,
                &item.icon,
                metrics.font_caption(),
                self.theme.fg_muted,
            );
            let text = item.text.clone();
            let element_id =
                runtime::SharedString::from(format!("extension-status-{}-{}", item.owner, item.id));
            elements.push(
                Stack::new(style)
                    .align(Align::Center)
                    .test_selector(|| "extension-status-item".into())
                    .id(element_id)
                    .relative()
                    .fixed()
                    .gap(Space::S2)
                    .height(Length::FULL)
                    .padding_on(Sides::HORIZONTAL, Space::S2)
                    .text_paint(Paint::FgMuted)
                    .cursor(Cursor::PointingHand)
                    .hover(|style| style.text_paint(Paint::Fg))
                    .tooltip(tooltip)
                    .on_press(runtime::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_activate(cx.listener(move |model, _, window, cx| {
                        model.click_extension_item(&item, window, cx);
                    }))
                    .child(
                        Measure::new(style, move |bounds| anchor.set(Some(bounds)))
                            .into_element()
                            .inset(Sides::ALL, Length::auto())
                            .fill(),
                    )
                    .child(icon)
                    .children(text.map(|text| {
                        Stack::block(style)
                            .text_style(TextStyle::FOOTNOTE.weight(runtime::FontWeight::MEDIUM))
                            .child(text)
                    }))
                    .into_any_element(),
            );
        }
        elements
    }
}
