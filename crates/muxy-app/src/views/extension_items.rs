use muxy_app_core::extensions::{Icon, Side};
use muxy_ui::bars::{BarState, StatusItem, bar_button};
use muxy_ui::components::{SymbolGlyph, TemplateGlyph};
use muxy_ui::runtime::{self, AnyElement, Color, Context, FluentBuilder, IntoElement, Pixels};
use muxy_ui::{Length, Measure, Sides, Space};
use std::path::Path;

use crate::model::{
    AppModel,
    extensions::{Item, Placement, RunCommand},
};

const FALLBACK: &str = "puzzle";

pub(super) fn item_name(item: &Item) -> String {
    match &item.text {
        Some(text) => format!("{} · {text}", item.tooltip),
        None => item.tooltip.clone(),
    }
}

fn item_tooltip(item: &Item, name: String, cx: &runtime::App) -> runtime::SharedString {
    let name = runtime::SharedString::from(name);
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
        self.extension_glyph(root, icon)(size, color)
    }

    pub(crate) fn extension_glyph(
        &self,
        root: &Path,
        icon: &Icon,
    ) -> impl Fn(Pixels, Color) -> AnyElement + Send + Sync + 'static {
        let svg = match icon {
            Icon::Symbol(symbol) => Err(symbol.clone()),
            Icon::Svg(svg) => {
                let path = root.join(svg);
                self.extensions
                    .items
                    .icons
                    .get(&path)
                    .map(|bytes| {
                        use std::hash::{Hash, Hasher};
                        let mut hash = std::collections::hash_map::DefaultHasher::new();
                        bytes.hash(&mut hash);
                        let key = format!("extension-svg:{}:{:x}", path.display(), hash.finish());
                        (key, bytes.clone())
                    })
                    .ok_or_else(|| FALLBACK.into())
            }
        };
        move |size, color| match &svg {
            Ok((key, bytes)) => {
                TemplateGlyph::new(key.clone(), bytes.clone(), size, color, FALLBACK)
                    .into_any_element()
            }
            Err(symbol) => SymbolGlyph::new(symbol.clone(), size, color)
                .or(FALLBACK)
                .into_any_element(),
        }
    }

    fn extension_item_open(&self, item: &Item) -> bool {
        self.webviews
            .popover
            .as_ref()
            .is_some_and(|popover| popover.anchor_key == item.key)
    }

    pub(crate) fn rail_buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.rail_items()
            .into_iter()
            .map(|item| self.item_button(item, cx))
            .collect()
    }

    pub(super) fn item_button(&self, item: Item, cx: &mut Context<Self>) -> AnyElement {
        let anchor = self.extensions.items.anchor(&item.key);
        let rail = item.placement == Placement::Rail;
        let element_id = runtime::SharedString::from(format!("extension-item-{}", item.key));
        let tooltip = item_tooltip(&item, item.tooltip.clone(), cx);
        let style = self.style();
        let open = self.extension_item_open(&item);
        let state = if open { BarState::Open } else { BarState::Rest };
        bar_button(&style, element_id, tooltip, state, |size, color| {
            self.extension_icon(&item.root, &item.icon, size, color)
        })
        .label(item.tooltip.clone())
        .test_selector(move || {
            if rail {
                "rail-item".into()
            } else {
                "extension-toolbar-item".into()
            }
        })
        .when(rail, |button| button.margin(Sides::RIGHT, Space::ZERO))
        .when(open, |button| button.expanded(true))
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
        .into_any_element()
    }

    pub(crate) fn extension_status_items(
        &self,
        side: Side,
        labelled: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let style = &self.style();
        self.status_items(side)
            .into_iter()
            .map(|item| {
                let icon = self.extension_icon(
                    &item.root,
                    &item.icon,
                    style.metrics.font_caption(),
                    self.theme.fg,
                );
                let id = format!("extension-status-{}-{}", item.owner, item.id);
                let open = self.extension_item_open(&item);
                let name = if labelled {
                    item.tooltip.clone()
                } else {
                    item_name(&item)
                };
                StatusItem::new(style, id, name.clone())
                    .test_selector("extension-status-item")
                    .tooltip(item_tooltip(&item, name, cx))
                    .anchor(self.extensions.items.anchor(&item.key))
                    .template(icon)
                    .when_some(item.text.clone().filter(|_| labelled), StatusItem::label)
                    .when(open, |status| status.open(true))
                    .on_activate(cx.listener(move |model, _, window, cx| {
                        model.click_extension_item(&item, window, cx);
                    }))
                    .into_any_element()
            })
            .collect()
    }
}
