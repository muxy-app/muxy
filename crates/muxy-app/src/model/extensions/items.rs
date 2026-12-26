use std::path::PathBuf;
use std::sync::Arc;

use muxy_app_core::extensions::{Action, Extension, Icon, Side};
use muxy_ui::runtime::{Context, Window};
use muxy_ui::task::then;

use super::AppModel;

const MAX_ICON_BYTES: u64 = 256 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Placement {
    Topbar,
    Rail,
    StatusBar,
}

#[derive(Clone, Debug)]
pub(crate) struct Item {
    pub key: String,
    pub placement: Placement,
    pub owner: String,
    pub id: String,
    pub icon: Icon,
    pub declared_icon: Icon,
    pub text: Option<String>,
    pub tooltip: String,
    pub command: String,
    pub root: PathBuf,
}

fn svg_path(extension: &Extension, icon: &Icon) -> Option<(PathBuf, PathBuf)> {
    let Icon::Svg(svg) = icon else {
        return None;
    };
    extension
        .resource(svg)
        .ok()
        .filter(|_| svg.to_ascii_lowercase().ends_with(".svg"))
        .map(|file| (extension.directory.join(svg), file))
}

impl AppModel {
    pub(crate) fn topbar_items(&self) -> Vec<Item> {
        let mut items = Vec::new();
        for extension in self.extensions.registry.active() {
            self.bar_items(extension, "top", Placement::Topbar, &mut items);
            if !self.appearance.rail_enabled {
                self.bar_items(extension, "rail", Placement::Topbar, &mut items);
            }
        }
        items
    }

    pub(crate) fn rail_items(&self) -> Vec<Item> {
        let mut items = Vec::new();
        if self.appearance.rail_enabled {
            for extension in self.extensions.registry.active() {
                self.bar_items(extension, "rail", Placement::Rail, &mut items);
            }
        }
        items
    }

    pub(crate) fn rail_shown(&self) -> bool {
        self.appearance.rail_expanded && !self.rail_items().is_empty()
    }

    pub(crate) fn toggle_rail(&mut self, cx: &mut Context<Self>) {
        self.appearance.rail_expanded = !self.appearance.rail_expanded;
        self.save_appearance(cx);
        cx.notify();
    }

    pub(crate) fn extension_item_shown(&self, key: &str, placement: Placement) -> bool {
        let items = match placement {
            Placement::Topbar => self.topbar_items(),
            Placement::Rail if self.rail_shown() => self.rail_items(),
            Placement::StatusBar if self.appearance.status_bar_visible => [Side::Left, Side::Right]
                .into_iter()
                .flat_map(|side| self.status_items(side))
                .collect(),
            Placement::Rail | Placement::StatusBar => Vec::new(),
        };
        items.iter().any(|item| item.key == key)
    }

    fn bar_items(
        &self,
        extension: &Extension,
        list: &str,
        placement: Placement,
        items: &mut Vec<Item>,
    ) {
        let (declared, changes) = if list == "rail" {
            (&extension.manifest.rail_items, &self.extensions.items.rail)
        } else {
            (
                &extension.manifest.topbar_items,
                &self.extensions.items.topbar,
            )
        };
        for item in declared {
            let change = changes.get(&(extension.name.clone(), item.id.clone()));
            if change
                .and_then(|change| change.visible)
                .unwrap_or(item.visible)
            {
                items.push(Item {
                    key: format!("{list}:{}:{}", extension.name, item.id),
                    placement,
                    owner: extension.name.clone(),
                    id: item.id.clone(),
                    icon: change
                        .and_then(|change| change.icon.clone())
                        .unwrap_or_else(|| item.icon.clone()),
                    declared_icon: item.icon.clone(),
                    text: None,
                    tooltip: item.tooltip.clone().unwrap_or_else(|| item.id.clone()),
                    command: item.command.clone(),
                    root: extension.directory.clone(),
                });
            }
        }
    }

    pub(crate) fn status_items(&self, side: Side) -> Vec<Item> {
        let mut items = Vec::new();
        for extension in self.extensions.registry.active() {
            for item in extension
                .manifest
                .status_bar_items
                .iter()
                .filter(|item| item.side == side)
            {
                let change = self
                    .extensions
                    .items
                    .status
                    .get(&(extension.name.clone(), item.id.clone()));
                if change
                    .and_then(|change| change.visible)
                    .unwrap_or(item.visible)
                {
                    items.push(Item {
                        key: format!("status:{}:{}", extension.name, item.id),
                        placement: Placement::StatusBar,
                        owner: extension.name.clone(),
                        id: item.id.clone(),
                        icon: change
                            .and_then(|change| change.icon.clone())
                            .unwrap_or_else(|| item.icon.clone()),
                        declared_icon: item.icon.clone(),
                        text: change
                            .and_then(|change| change.text.clone())
                            .or_else(|| item.text.clone())
                            .filter(|text| !text.is_empty()),
                        tooltip: item.tooltip.clone().unwrap_or_else(|| item.id.clone()),
                        command: item.command.clone(),
                        root: extension.directory.clone(),
                    });
                }
            }
        }
        items
    }

    pub(super) fn load_extension_icons(&mut self, cx: &mut Context<Self>) {
        let mut paths: Vec<(PathBuf, PathBuf)> = Vec::new();
        for extension in self.extensions.registry.active() {
            let manifest = &extension.manifest;
            let icons = manifest
                .topbar_items
                .iter()
                .chain(&manifest.rail_items)
                .map(|item| &item.icon)
                .chain(manifest.status_bar_items.iter().map(|item| &item.icon))
                .chain(
                    manifest
                        .panels
                        .iter()
                        .filter_map(|panel| panel.icon.as_ref()),
                )
                .chain(
                    manifest
                        .panels
                        .iter()
                        .flat_map(|panel| panel.header_buttons.iter().map(|button| &button.icon)),
                )
                .chain(
                    manifest
                        .sidebar
                        .iter()
                        .filter_map(|sidebar| sidebar.icon.as_ref()),
                );
            paths.extend(icons.filter_map(|icon| svg_path(extension, icon)));
            for ((owner, _), change) in self
                .extensions
                .items
                .topbar
                .iter()
                .chain(&self.extensions.items.rail)
                .chain(&self.extensions.items.status)
            {
                if *owner == extension.name {
                    paths.extend(
                        change
                            .icon
                            .as_ref()
                            .and_then(|icon| svg_path(extension, icon)),
                    );
                }
            }
        }
        paths.retain(|(key, _)| !self.extensions.items.icons.contains_key(key));
        paths.sort();
        paths.dedup();
        if paths.is_empty() {
            return;
        }
        let load = crate::extensions::io::run(move || {
            Ok(paths
                .into_iter()
                .filter_map(|(key, file)| {
                    use std::io::Read;
                    let mut bytes = Vec::new();
                    std::fs::File::open(&file)
                        .and_then(|file| file.take(MAX_ICON_BYTES + 1).read_to_end(&mut bytes))
                        .ok()
                        .filter(|size| *size as u64 <= MAX_ICON_BYTES)
                        .map(|_| (key, Arc::<[u8]>::from(bytes)))
                })
                .collect::<Vec<_>>())
        });
        then(cx, load, move |model, result, cx| {
            let Ok(icons) = result else {
                return;
            };
            model.extensions.items.icons.extend(icons);
            cx.notify();
        })
        .detach();
    }

    pub(crate) fn click_extension_item(
        &mut self,
        item: &Item,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let popover = self
            .extensions
            .registry
            .enabled(&item.owner)
            .filter(|extension| extension.allows("panels:write"))
            .and_then(|extension| extension.manifest.command(&item.command))
            .and_then(|command| match &command.action {
                Action::OpenPopover { popover } => Some(popover.clone()),
                _ => None,
            });
        match popover {
            Some(popover) => {
                self.toggle_extension_popover(
                    &item.owner,
                    &popover,
                    &item.key,
                    item.placement,
                    window,
                    cx,
                );
            }
            None => self.run_extension_command(&item.owner, &item.command, window, cx),
        }
    }
}
