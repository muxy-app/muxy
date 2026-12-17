use super::{
    BODY, Desktop, El, Icon, Kit, Metrics, Msg, S, Tx, action, alert, col, dispatch,
    editors::group, local::route, row, text, tr, tr_key,
};
use muxy_app_core::extensions::{Extension, Grants};
use muxy_ui_next::{Button, ButtonKind, card};

fn select(d: &mut Desktop, name: &str, tx: &mut Tx) {
    name.clone_into(&mut d.model.preferences.extension);
    tx.scroll_to_instant(BODY, 0., 0.);
}
fn refresh(d: &mut Desktop) {
    let s = &mut d.model;
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    d.pages.prune(s);
    s.items = crate::view::rail::items(&s.extensions);
    s.apply_language();
}
fn caption(k: &Kit, label: impl Into<String>) -> El {
    text(label.into())
        .font(k.ext::<Metrics>().help())
        .color(k.c.text_muted)
        .wrap()
}
fn header(l: &Kit, k: &Kit) -> El {
    let m = l.ext::<Metrics>();
    let mut header = group(l)
        .child(Icon::Puzzle.sized(m.icon_lg(), l.c.text_muted))
        .child(
            text(tr!("Extensions"))
                .font(m.headline())
                .color(k.c.text_base)
                .grow(1.),
        );
    for (icon, label) in [
        (Icon::FolderOpen, tr!("Load Unpacked…")),
        (Icon::Refresh, tr!("Reload")),
        (Icon::CircleCheck, tr!("Check for updates")),
    ] {
        let button = Button::icon_only(ButtonKind::Secondary, icon, label.clone())
            .build(k)
            .key(label.clone());
        header.push_child(button.on_press(move |d: &mut Desktop, tx: &mut Tx| {
            if matches!(icon, Icon::Refresh) {
                d.model.extensions.reload();
                refresh(d);
            } else {
                dispatch(d, Msg::Route(label.to_string()), tx);
            }
        }));
    }
    header
}
impl S {
    fn detail(&self, k: &Kit, e: &Extension, page: El) -> El {
        let m = k.ext::<Metrics>();
        let owner = e.name.clone();
        let enabled = self.extensions.enabled(&owner).is_some();
        let label = if enabled {
            tr!("Disable")
        } else {
            tr!("Enable")
        };
        let toggle = Button::new(ButtonKind::Primary, label)
            .build(k)
            .key("extension-toggle")
            .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                match d.model.extensions.set_enabled(&owner, !enabled) {
                    Ok(()) => refresh(d),
                    Err(e) => alert(d, tx, e),
                }
            });
        let back = action(k, "extension-back", tr!("‹  Extensions"), |d, tx| {
            select(d, "", tx);
        });
        let owner = e.name.clone();
        let clear = move |d: &mut Desktop, tx: &mut Tx| {
            let path = d.runner.state_path.with_file_name(".");
            if let Err(e) = Grants::load(&path).and_then(|mut g| g.clear(&owner)) {
                alert(d, tx, e);
            }
        };
        let reset = action(k, "extension-reset", tr!("Reset permissions"), clear);
        let mut details = col()
            .gap(m.space_8())
            .child(
                text(format!("{}  v{}", e.name, e.version))
                    .color(k.c.text_base)
                    .font(m.display()),
            )
            .child(caption(k, &e.manifest.description));
        if !enabled {
            details.push_child(caption(k, tr!("Disabled")));
        }
        let icon = Icon::Puzzle.sized(m.icon_xxl(), k.c.text_muted);
        let title = tr!("Requested permissions");
        let mut permissions = col()
            .gap(m.space_12())
            .child(text(title.clone()).color(k.c.text_base));
        for permission in &e.manifest.permissions {
            permissions.push_child(caption(k, permission));
        }
        if e.manifest.permissions.is_empty() {
            permissions.push_child(caption(k, tr!("No permissions requested.")));
        }
        let intro = row()
            .gap(m.space_16())
            .child(card(k, &e.name, icon))
            .child(details.child(row().child(toggle)));
        let version = caption(k, tr!("Version %@", &e.version));
        let updates = group(k)
            .child(text(tr!("Updates")).grow(1.).color(k.c.text_base))
            .child(route(k, "detail-check", tr!("Check for updates")));
        page.child(row().child(back))
            .child(intro)
            .child(caption(
                k,
                tr!("Commands and file or Git changes ask for permission when used."),
            ))
            .child(card(k, &tr!("Version"), version))
            .child(card(k, &tr!("Updates"), updates))
            .child(card(k, &title, permissions.child(row().child(reset))))
    }
    pub(super) fn extension_page(&self, layout: &Kit, k: &Kit) -> El {
        let f = &self.preferences;
        let registry = &self.extensions;
        let m = layout.ext::<Metrics>();
        let mut page = col().gap(m.space_14()).py(m.space_16());
        if let Some(e) = registry.extensions.get(&f.extension) {
            return self.detail(k, e, page);
        }
        let count = registry.extensions.len();
        let installed = if count == 0 {
            tr!("Installed")
        } else {
            tr!("Installed (%@)", count.to_string())
        };
        page.push_child(header(layout, k));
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
        page.push_child(row().child(tabs));
        page.push_child(self.filter(layout, "extension-search", tr_key!("Search extensions…")));
        for error in &registry.errors {
            page.push_child(caption(layout, error));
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
            let mut title = group(layout)
                .child(
                    text(name.clone())
                        .font(m.form_text(m.headline()))
                        .color(k.c.text_base),
                )
                .child(caption(layout, format!("v{}", e.version)));
            if registry.enabled(name).is_none() {
                title.push_child(caption(layout, tr!("Disabled")));
            }
            let details = col()
                .grow(1.)
                .child(title)
                .child(caption(layout, &e.manifest.description));
            let body = row()
                .gap(m.space_12())
                .center_y()
                .child(Icon::Puzzle.sized(m.icon_xxl(), layout.c.text_muted))
                .child(details)
                .child(Icon::ChevronRight.sized(m.icon_md(), k.c.text_muted));
            let owner = name.clone();
            let entry = card(layout, name, body)
                .key(format!("extension-{name}"))
                .role("button")
                .focusable(true)
                .hover_fill(k.c.hover);
            page.push_child(
                entry.on_press(move |d: &mut Desktop, tx: &mut Tx| select(d, &owner, tx)),
            );
        }
        if empty {
            let label = if count == 0 {
                tr!("No extensions installed")
            } else {
                tr!("No matching extensions")
            };
            page.push_child(caption(k, label));
            let browse = route(k, "extension-browse", tr!("Browse extensions"));
            let create = route(k, "extension-create", tr!("Create Extension…"));
            page.push_child(group(k).child(browse).child(create));
        }
        page
    }
}
