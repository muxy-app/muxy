use super::{
    Button, Desktop, Divider, El, Icon, Kit, Metrics, Msg, S, Text, col, dispatch, row, tr,
};
use muxy_app_core::extensions::{Extension, Icon as Source, Registry, Side};

use rune::{Cursor, Pixels, Tx, el};

#[derive(PartialEq, Copy, Clone)]
pub(crate) enum Bar {
    Top,
    Header,
    Rail,
    Status(Side),
}

pub(crate) struct Item {
    bar: Bar,
    key: String,
    label: String,
    owner: String,
    command: String,
    text: Option<String>,
    icon: Icon,
    image: Option<Pixels>,
}

pub(crate) fn image(ext: &Extension, icon: &Source) -> Option<Pixels> {
    let Source::Svg(file) = icon else { return None };
    let path = ext.resource(file).ok()?;
    if path.metadata().ok()?.len() > 256 * 1024 {
        return None;
    }
    let img = muxy_desktop_core::logo::load(&path).ok()?;
    Some(Pixels::from_rgba(img.width(), img.height(), img.into_raw()))
}

pub(crate) fn items(registry: &Registry) -> Vec<Item> {
    let mut items = Vec::new();
    for ext in registry.active() {
        let manifest = &ext.manifest;
        let mut push = |bar, id: &str, tip: &Option<String>, command: &str, icon: &Source, text| {
            let prefix = match bar {
                Bar::Top => "top",
                Bar::Header => "header",
                Bar::Rail => "rail",
                Bar::Status(_) => "status",
            };
            items.push(Item {
                bar,
                key: format!("{prefix}:{}:{id}", ext.name),
                label: tip.as_deref().unwrap_or(id).to_owned(),
                owner: ext.name.clone(),
                command: command.into(),
                text,
                icon: match icon {
                    Source::Symbol(name) => Icon::from_symbol(name),
                    Source::Svg(_) => None,
                }
                .unwrap_or(Icon::Extensions),
                image: match icon {
                    #[cfg(target_os = "macos")]
                    Source::Symbol(name) if bar == Bar::Header => {
                        muxy_ui_next::system_symbol(name, Metrics::new(1.).space_13())
                    }
                    _ => image(ext, icon),
                },
            });
        };
        for (bar, list) in [
            (Bar::Top, &manifest.topbar_items),
            (Bar::Rail, &manifest.rail_items),
        ] {
            for i in list.iter().filter(|i| i.visible) {
                push(bar, &i.id, &i.tooltip, &i.command, &i.icon, None);
            }
        }
        for panel in &manifest.panels {
            if let Some(icon) = &panel.icon {
                push(Bar::Header, &panel.id, &None, "", icon, None);
            }
            for b in &panel.header_buttons {
                push(
                    Bar::Header,
                    &format!("{}:{}", panel.id, b.id),
                    &b.tooltip,
                    &b.command,
                    &b.icon,
                    None,
                );
            }
        }
        for i in manifest.status_bar_items.iter().filter(|i| i.visible) {
            push(
                Bar::Status(i.side),
                &i.id,
                &i.tooltip,
                &i.command,
                &i.icon,
                i.text.clone(),
            );
        }
    }
    items
}

fn glyph(i: &Item, k: &Kit, pixels: f32) -> El {
    i.image.as_ref().map_or_else(
        || i.icon.glyph(pixels, k.c.icon_muted),
        |image| {
            el().size(pixels, pixels)
                .pixels_fit(image, rune::SurfaceFit::Fit)
                .pixels_tint(k.c.icon_muted)
        },
    )
}

#[cfg(not(windows))]
pub(crate) fn header(s: &S, k: &Kit, owner: &str, panel: &str, button: Option<&str>) -> Option<El> {
    let mut key = format!("header:{owner}:{panel}");
    if let Some(id) = button {
        key.push(':');
        key.push_str(id);
    }
    let item = s.items.iter().find(|i| i.key == key && i.owner == owner)?;
    let m = k.ext::<Metrics>();
    let glyph = glyph(
        item,
        k,
        if button.is_some() {
            m.space_13()
        } else {
            m.space_11()
        },
    );
    if button.is_none() {
        return Some(glyph);
    }
    let route = item.command.clone();
    let owner = owner.to_owned();
    Some(
        Button::tool(k, &item.label, m.control_medium(), glyph)
            .radius(k.radius.xl)
            .key(key)
            .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                dispatch(
                    d,
                    crate::state::extensions::surfaces::command(owner.clone(), route.clone(), None),
                    tx,
                );
            }),
    )
}

pub(crate) fn width(s: &S, m: Metrics) -> f32 {
    if s.settings.appearance.rail_expanded && has_rail(s) {
        m.control_large()
    } else {
        0.
    }
}

fn has_rail(s: &S) -> bool {
    s.settings.appearance.rail_enabled && s.items.iter().any(|i| i.bar == Bar::Rail)
}

pub(super) fn append(mut bar: El, s: &S, k: &Kit, place: Bar) -> El {
    let m = k.ext::<Metrics>();
    for i in s.items.iter().filter(|i| {
        i.bar == place
            || (place == Bar::Top && i.bar == Bar::Rail && !s.settings.appearance.rail_enabled)
    }) {
        let status = matches!(place, Bar::Status(_));
        let pixels = if status { m.icon_xs() } else { m.icon_md() };
        let glyph = glyph(i, k, pixels);
        let route = i.command.clone();
        let owner = i.owner.clone();
        let key = i.key.clone();
        let mut button = row()
            .key(&i.key)
            .center()
            .label(&i.label)
            .role("button")
            .help(&i.label)
            .tab_always(true)
            .press_on_return()
            .cursor(Cursor::Pointer)
            .radius(k.radius.sm)
            .hover_fill(k.c.hover)
            .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                dispatch(
                    d,
                    crate::state::extensions::surfaces::command(
                        owner.clone(),
                        route.clone(),
                        Some(key.clone()),
                    ),
                    tx,
                );
            })
            .child(glyph);
        if status {
            button = button.h_full().gap(m.space_4()).px(m.space_4()).shrink();
            if let Some(text) = &i.text {
                button.push_child(
                    Text::Button
                        .truncated(k, text)
                        .color(k.c.text_muted)
                        .shrink(),
                );
            }
        } else {
            button = button.size(m.control_medium(), m.control_medium());
        }
        if place == Bar::Status(Side::Right) {
            bar.push_child(Divider::vertical().build(k).h_full());
        }
        bar.push_child(button);
        if place == Bar::Status(Side::Left) {
            bar.push_child(Divider::vertical().build(k).h_full());
        }
    }
    bar
}

pub(super) fn toggle(s: &S, k: &Kit) -> Option<El> {
    has_rail(s).then(|| {
        let m = k.ext::<Metrics>();
        Button::toolbar(
            k,
            Icon::SidebarRight,
            tr!("Toggle Rail"),
            m.control_medium(),
            m.icon_sm(),
        )
        .key("toggle-rail")
        .expanded(s.settings.appearance.rail_expanded)
        .on_press(|d: &mut Desktop, tx: &mut Tx| dispatch(d, Msg::ToggleRail, tx))
    })
}

pub(super) fn content(content: El, s: &S, k: &Kit) -> El {
    if !s.settings.appearance.rail_expanded || !has_rail(s) {
        return content;
    }
    let m = k.ext::<Metrics>();
    let rail = col()
        .key("rail")
        .h_full()
        .scroll(rune::ScrollSpec::default())
        .items_center()
        .w(m.control_large() - m.stroke())
        .py(m.space_4())
        .gap(m.space_4())
        .fill(k.c.bg_base);
    row()
        .min_h(0.0)
        .grow(1.0)
        .flex_basis(0.0)
        .child(content.min_w(0.0))
        .child(Divider::vertical().build(k))
        .child(append(rail, s, k, Bar::Rail))
}
