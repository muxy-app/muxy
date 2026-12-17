use super::{
    BODY, Colors, Desktop, El, Icon, Kit, Metrics, Msg, S, TextInput, Tx, action, alert, col,
    dispatch,
    editors::{group, note},
    local::route,
    row, section, text, tr,
};
use muxy_app_core::extensions::Grants;

fn select(d: &mut Desktop, name: &str, tx: &mut Tx) {
    name.clone_into(&mut d.model.preferences.extension);
    tx.scroll_to_instant(BODY, 0., 0.);
}
fn refresh(s: &mut S) {
    s.items = crate::view::rail::items(&s.extensions);
    s.apply_language();
}
impl S {
    fn detail(&self, k: &Kit, e: &muxy_app_core::extensions::Extension, page: El) -> El {
        let registry = &self.extensions;
        let title = |v: String| {
            text(v)
                .font(k.ext::<Metrics>().headline())
                .color(k.c.text_base)
        };
        let owner = e.name.clone();
        let enabled = registry.enabled(&owner).is_some();
        let label = if enabled {
            tr!("Disable")
        } else {
            tr!("Enable")
        };
        let toggle = action(k, "extension-toggle", label, move |d, _| {
            match d.model.extensions.set_enabled(&owner, !enabled) {
                Ok(()) => refresh(&mut d.model),
                Err(e) => alert(d, e),
            }
        });
        let back = action(k, "extension-back", tr!("Back to Extensions"), |d, tx| {
            select(d, "", tx);
        });
        let mut permissions = group(k).children(e.manifest.permissions.iter().cloned().map(title));
        if e.manifest.permissions.is_empty() {
            permissions.push_child(note(k, tr!("No permissions requested.")));
        }
        let owner = e.name.clone();
        let reset = action(
            k,
            "extension-reset",
            tr!("Reset permissions"),
            move |d, _| {
                let mut path = d.runner.state_path.clone();
                path.pop();
                if let Err(e) = Grants::load(&path).and_then(|mut g| g.clear(&owner)) {
                    alert(d, e);
                }
            },
        );
        page.child(
            group(k)
                .child(back)
                .child(title(format!("{}  {}", e.name, e.version)).grow(1.))
                .child(toggle),
        )
        .child(note(k, &e.manifest.description))
        .child(section(k, &tr!("Permissions"), permissions))
        .child(note(
            k,
            tr!("Commands and file or Git changes ask for permission when used."),
        ))
        .child(group(k).child(reset))
    }
    fn extension_header(&self, k: &Kit, count: usize) -> El {
        let f = &self.preferences;
        let m = k.ext::<Metrics>();
        let installed = if count == 0 {
            tr!("Installed")
        } else {
            tr!("Installed (%@)", count.to_string())
        };
        let tabs = muxy_ui_next::segmented_row(
            k,
            tr!("Extensions"),
            &[&installed, &tr!("Browse")],
            usize::from(f.languages),
            |d: &mut Desktop, i, tx| {
                if i == 0 {
                    d.model.preferences.languages = false;
                } else {
                    dispatch(d, Msg::Route(tr!("Browse extensions").into_owned()), tx);
                }
            },
        );
        let reload = action(k, "extension-reload", tr!("Reload"), |d, _| {
            d.model.extensions.reload();
            refresh(&mut d.model);
        });
        let mut header = row()
            .gap(m.space_6())
            .center_y()
            .child(tabs.shrink())
            .child(route(k, "extension-load", tr!("Load Unpacked…")))
            .child(reload);
        if count > 0 {
            header.push_child(route(
                k,
                "extension-check-updates",
                tr!("Check for updates"),
            ));
        }
        header
    }
    pub(super) fn extension_page(&self, k: &Kit) -> El {
        let f = &self.preferences;
        let registry = &self.extensions;
        let m = k.ext::<Metrics>();
        let title = |v: String| text(v).font(m.headline()).color(k.c.text_base);
        let mut page = col().gap(m.space_12()).pt(m.space_12());
        if let Some(e) = registry.extensions.get(&f.extension) {
            return self.detail(k, e, page);
        }
        let count = registry.extensions.len();
        page.push_child(self.extension_header(k, count));
        let query = TextInput::new("extension-search", &f.filter, |d: &mut Desktop| {
            &mut d.model.preferences.filter
        })
        .icon(Icon::Search)
        .settings_search()
        .label(tr!("Search extensions"))
        .placeholder(tr!("Search extensions…"))
        .build(k);
        page.push_child(query);
        for e in &registry.errors {
            page.push_child(note(k, e));
        }
        let mut empty = true;
        let q = f.filter.text.trim().to_lowercase();
        for (name, e) in &registry.extensions {
            if f.languages && e.manifest.localizations.is_empty()
                || !format!("{name} {}", e.manifest.description)
                    .to_lowercase()
                    .contains(&q)
            {
                continue;
            }
            empty = false;
            let owner = name.clone();
            let mut heading = group(k)
                .child(Icon::Puzzle.sized(m.icon_lg(), k.c.text_muted))
                .child(title(name.clone()))
                .child(note(k, &e.version));
            if registry.enabled(name).is_none() {
                heading.push_child(note(k, tr!("Disabled")));
            }
            let card = col()
                .key(format!("extension-{name}"))
                .role("button")
                .label(name.clone())
                .focusable(true)
                .px(m.space_12())
                .py(m.space_12())
                .radius(k.radius.lg)
                .fill(k.ext::<Colors>().surface)
                .border(m.stroke(), k.c.border_base)
                .hover_fill(k.c.hover)
                .child(heading)
                .child(note(k, &e.manifest.description));
            page.push_child(
                card.on_press(move |d: &mut Desktop, tx: &mut Tx| select(d, &owner, tx)),
            );
        }
        if empty {
            let label = if count == 0 {
                tr!("No extensions installed")
            } else {
                tr!("No matching extensions")
            };
            page.push_child(title(label.into_owned()));
            page.push_child(note(
                k,
                tr!(
                    "Browse extensions to add tools to Muxy, or load an unpacked extension folder."
                ),
            ));
            page.push_child(
                group(k)
                    .child(route(k, "extension-browse", tr!("Browse extensions")))
                    .child(route(k, "extension-create", tr!("Create Extension…"))),
            );
        }
        page
    }
}
