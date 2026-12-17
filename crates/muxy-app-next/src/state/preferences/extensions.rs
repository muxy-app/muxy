use super::{
    BODY, Desktop, Effect, Effects, El, Icon, Kit, Metrics, S, Tx, Win, action, col, dispatch,
    editors::group, row, text, tr, tr_key,
};
use crate::state::{
    messages::{Answer, change},
    projects::Prompt,
};
use muxy_app_core::extensions::{Extension, Marketplace, SettingKind, Settings};
use muxy_app_core::settings::ExtensionsLayout;
use muxy_desktop_core::extensions::{
    authoring::AgentTask,
    logs::log_file,
    marketplace::{ExtensionDetails, Sort},
    pictures::Source,
};
use muxy_ui_next::{Button, ButtonKind, Dialog, card, segmented_row};

fn run(d: &mut Desktop, tx: &mut Tx, f: impl FnOnce(&mut S, &mut Effects) + Send + 'static) {
    dispatch(d, change(f), tx);
}

fn select(d: &mut Desktop, name: &str, tx: &mut Tx) {
    name.clone_into(&mut d.model.preferences.extension);
    d.model.host.store.clear_detail();
    tx.scroll_to_instant(BODY, 0., 0.);
}
fn caption(k: &Kit, label: impl Into<String>) -> El {
    text(label.into())
        .font(k.ext::<Metrics>().help())
        .color(k.c.text_muted)
        .wrap()
}
fn header(l: &Kit, k: &Kit) -> El {
    let m = l.ext::<Metrics>();
    let mut bar = group(l)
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
            .key(label);
        bar.push_child(
            button.on_press(move |d: &mut Desktop, tx: &mut Tx| match icon {
                Icon::FolderOpen => tx.open_folder(
                    rune::FileDialogOptions::new(),
                    |d: &mut Desktop, r: rune::FileDialogResult, tx: &mut Tx| {
                        if let Ok(Some(path)) = r {
                            run(d, tx, move |s, out| {
                                if let Err(e) = s.load_folder(&path, out) {
                                    s.fail(e, out);
                                }
                            });
                        }
                    },
                ),
                Icon::Refresh => run(d, tx, |s, out| {
                    let names: Vec<_> = s.extensions.extensions.keys().cloned().collect();
                    for name in names {
                        if let Err(e) = s.manage("extension.reload", &name, out) {
                            s.fail(e, out);
                        }
                    }
                }),
                _ => run(d, tx, S::check_market),
            }),
        );
    }
    bar
}

pub(super) fn search(d: &mut Desktop, tx: &mut Tx) {
    d.model.prune_selection();
    if d.model.preferences.category == super::Category::Extensions && d.model.host.store.browse {
        run(d, tx, |s, out| s.browse(1, out));
    }
}
fn agent(k: &Kit, label: impl Into<String>, task: AgentTask) -> El {
    let label = label.into();
    action(k, label.clone(), label, move |d, tx| {
        let task = task.clone();
        run(d, tx, move |s, out| {
            s.extension_agents(Win::Main, task, out);
        });
    })
}
fn input(
    s: &mut S,
    label: String,
    value: String,
    f: impl FnOnce(&mut S, String, &mut Effects) -> Result<(), String> + 'static,
) {
    let mut dialog = Dialog::form(label, tr!("Save"), tr!("Cancel"));
    dialog.input = Some((value, String::new()));
    s.ask(
        Win::Main,
        Prompt::Extension(
            Box::new(dialog),
            Box::new(move |s, a, out| {
                if let Answer::Name(value) = a
                    && let Err(e) = f(s, value, out)
                {
                    s.fail(e, out);
                }
            }),
        ),
    );
}

impl S {
    fn browse(&mut self, page: u32, out: &mut Effects) {
        self.browse_market(self.preferences.filter.text.clone(), page, out);
    }
    fn repositories(&self, k: &Kit) -> El {
        let mut list = col().gap(k.ext::<Metrics>().space_8());
        for source in self.extensions.marketplaces() {
            let mut line = group(k).child(
                text(source.as_str().to_owned())
                    .color(k.c.text_base)
                    .grow(1.),
            );
            if source.is_official() {
                line.push_child(caption(k, tr!("Official")));
            } else {
                line.push_child(action(
                    k,
                    source.as_str().to_owned(),
                    tr!("Remove"),
                    move |d, tx| {
                        let source = source.clone();
                        run(d, tx, move |s, out| {
                            match s.extensions.remove_marketplace(&source) {
                                Ok(()) => s.browse(1, out),
                                Err(e) => s.fail(e, out),
                            }
                        });
                    },
                ));
            }
            list.push_child(line);
        }
        let add = action(k, "add-source", tr!("Add Marketplace…"), |d, tx| {
            run(d, tx, |s, _| {
                input(
                    s,
                    tr!("GitHub repository (owner/repo)").into_owned(),
                    String::new(),
                    |s, value, out| {
                        s.extensions.add_marketplace(Marketplace::parse(&value)?)?;
                        s.browse(1, out);
                        Ok(())
                    },
                );
            });
        });
        card(k, &tr!("Marketplaces"), list.child(row().child(add)))
    }
    fn filters(&self, k: &Kit) -> El {
        let store = &self.host.store;
        let categories = [
            None,
            Some("productivity"),
            Some("developer-tools"),
            Some("git"),
            Some("ai"),
            Some("localization"),
        ];
        let sorts = [Sort::Popular, Sort::Recent, Sort::Name];
        let categories = segmented_row(
            k,
            tr!("Category"),
            &[
                &tr!("All"),
                &tr!("Productivity"),
                &tr!("Developer tools"),
                &tr!("Git"),
                &tr!("AI"),
                &tr!("Languages"),
            ],
            categories
                .iter()
                .position(|v| *v == store.category)
                .unwrap_or_default(),
            move |d: &mut Desktop, i, tx| {
                run(d, tx, move |s, out| {
                    s.host.store.category = categories[i];
                    s.browse(1, out);
                });
            },
        );
        let sort = segmented_row(
            k,
            tr!("Sort"),
            &[&tr!("Popular"), &tr!("Recent"), &tr!("Name")],
            sorts
                .iter()
                .position(|v| *v == store.sort)
                .unwrap_or_default(),
            move |d: &mut Desktop, i, tx| {
                run(d, tx, move |s, out| {
                    s.host.store.sort = sorts[i];
                    s.browse(1, out);
                });
            },
        );
        group(k).child(categories).child(sort)
    }
    fn permission_settings(&self, k: &Kit, name: &str, mut page: El) -> El {
        let grants = match self.grants() {
            Ok(g) => g,
            Err(e) => return page.child(caption(k, e)),
        };
        let trusted = grants.trusted(name);
        let owner = name.to_owned();
        let trust = action(
            k,
            "trust",
            if trusted {
                tr!("Remove trust")
            } else {
                tr!("Trust extension…")
            },
            move |d, tx| {
                let owner = owner.clone();
                run(d, tx, move |s, out| {
                    let title = tr!("Trust %@?", &owner);
                    let apply = move |s: &mut S, out: &mut Effects| {
                        if let Err(e) = s.grants().and_then(|mut g| g.set_trusted(&owner, !trusted))
                        {
                            s.fail(e, out);
                        }
                    };
                    if trusted {
                        apply(s, out);
                    } else {
                        s.confirm(
                            Win::Main,
                            Dialog::confirm(
                                title,
                                tr!("Allow all sensitive actions without asking?"),
                                tr!("Trust"),
                                tr!("Cancel"),
                            )
                            .danger(),
                            change(apply).dispatch(),
                        );
                    }
                });
            },
        );
        let owner = name.to_owned();
        page.push_child(group(k).child(trust).child(action(
            k,
            "extension-reset",
            tr!("Reset permissions"),
            move |d, tx| {
                let owner = owner.clone();
                run(d, tx, move |s, out| {
                    if let Err(e) = s.grants().and_then(|mut g| g.clear(&owner)) {
                        s.fail(e, out);
                    }
                });
            },
        )));
        let audit = self
            .settings_path
            .with_file_name(muxy_app_core::extensions::AUDIT_LOG);
        page.push_child(row().child(action(
            k,
            "audit-log",
            tr!("Reveal audit log"),
            move |d, tx| {
                let path = audit.clone();
                run(d, tx, move |_, out| out.push(Effect::Reveal(path)));
            },
        )));
        for rule in grants.rules(name) {
            let owner = name.to_owned();
            let label = format!("{:?} {} {:?}", rule.gate, rule.pattern, rule.consent);
            let remove = action(k, rule.id(), tr!("Remove"), move |d, tx| {
                let (owner, rule) = (owner.clone(), rule.clone());
                run(d, tx, move |s, out| {
                    if let Err(e) = s.grants().and_then(|mut g| g.remove(&owner, &rule)) {
                        s.fail(e, out);
                    }
                });
            });
            page.push_child(group(k).child(caption(k, label)).child(remove));
        }
        page
    }
    fn extension_settings(&self, k: &Kit, e: &Extension, mut page: El) -> El {
        let settings = Settings::new(&self.settings_path.with_file_name("."));
        let values = match settings.values(&e.name) {
            Ok(v) => v,
            Err(e) => return page.child(caption(k, e)),
        };
        if e.manifest.settings.is_empty() {
            return page.child(caption(k, tr!("No settings.")));
        }
        for field in &e.manifest.settings {
            let value = values.get(&field.key).unwrap_or(&field.default_value);
            let name = e.name.clone();
            let key = field.key.clone();
            let current = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned);
            let title = field.title.clone();
            let edit = action(k, key.clone(), tr!("Edit"), move |d, tx| {
                let (owner, key, title, current) =
                    (name.clone(), key.clone(), title.clone(), current.clone());
                run(d, tx, move |s, _| {
                    input(s, title, current, move |s, value, out| {
                        let e = s
                            .extensions
                            .extensions
                            .get(&owner)
                            .ok_or_else(|| tr!("extension removed").into_owned())?;
                        let field = e
                            .manifest
                            .setting(&key)
                            .ok_or_else(|| tr!("setting removed").into_owned())?;
                        let value = match field.kind {
                            SettingKind::String => value.into(),
                            SettingKind::Bool => serde_json::Value::Bool(
                                value.parse().map_err(|_| tr!("expected true or false"))?,
                            ),
                            SettingKind::Number => serde_json::Value::Number(
                                value.parse().map_err(|_| tr!("expected a number"))?,
                            ),
                        };
                        Settings::new(&s.settings_path.with_file_name(".")).set(
                            e,
                            &key,
                            Some(value),
                        )?;
                        let _ = s.emit(
                            &owner,
                            "settings.changed",
                            &serde_json::json!({"key":key}),
                            out,
                        );
                        Ok(())
                    });
                });
            });
            let body = group(k)
                .child(text(field.title.clone()).grow(1.).color(k.c.text_base))
                .child(caption(k, value.to_string()))
                .child(edit);
            page.push_child(card(
                k,
                &field.key,
                col()
                    .child(body)
                    .child(caption(k, field.description.clone().unwrap_or_default())),
            ));
        }
        page
    }
    fn installed_controls(&self, k: &Kit, e: &Extension) -> El {
        let owner = e.name.clone();
        let enabled = self.extensions.enabled(&owner).is_some();
        let toggle = Button::new(
            ButtonKind::Primary,
            if enabled {
                tr!("Disable")
            } else {
                tr!("Enable")
            },
        )
        .build(k)
        .key("extension-toggle")
        .on_press(move |d: &mut Desktop, tx: &mut Tx| {
            let name = owner.clone();
            run(d, tx, move |s, out| {
                if let Err(e) = s.manage(
                    if enabled {
                        "extension.disable"
                    } else {
                        "extension.enable"
                    },
                    &name,
                    out,
                ) {
                    s.fail(e, out);
                }
            });
        });
        let name = e.name.clone();
        let mut line = group(k).child(toggle);
        let unpacked = self.extensions.is_unpacked(&name);
        if unpacked {
            let folder = e.directory.clone();
            line.push_child(agent(
                k,
                tr!("Edit with Agent…"),
                AgentTask::Edit {
                    name: name.clone(),
                    folder: folder.clone(),
                },
            ));
            line.push_child(action(k, "publish", tr!("Publish…"), move |d, tx| {
                let folder = folder.clone();
                run(d, tx, move |_, out| S::publish(folder, None, out));
            }));
        } else {
            line.push_child(agent(
                k,
                tr!("Clone with Agent…"),
                AgentTask::Clone {
                    name: name.clone(),
                    installed: e.directory.clone(),
                },
            ));
        }
        let label = if unpacked {
            tr!("Unload")
        } else {
            tr!("Remove")
        };
        line.child(action(
            k,
            "remove-extension",
            label.clone(),
            move |d, tx| {
                let name = name.clone();
                let dialog = Dialog::confirm(
                    tr!("Remove %@?", &name),
                    if unpacked {
                        tr!("The source folder will be kept.")
                    } else {
                        tr!("This deletes the installed extension.")
                    },
                    label.clone(),
                    tr!("Cancel"),
                )
                .danger();
                run(d, tx, move |s, _| {
                    s.confirm(
                        Win::Main,
                        dialog,
                        change(move |s, out| {
                            if let Err(e) = s.manage("remove", &name, out) {
                                s.fail(e, out);
                            }
                        })
                        .dispatch(),
                    );
                });
            },
        ))
    }
    fn artwork(&self, k: &Kit, source: Option<Source>) -> El {
        let side = k.ext::<Metrics>().icon_xxl();
        if let Some(key) = source
            && let Some(p) = self.host.store.images.get(&key)
        {
            return row().size(side, side).pixels(p);
        }
        Icon::Puzzle.sized(side, k.c.text_muted)
    }
    #[allow(
        clippy::too_many_lines,
        clippy::many_single_char_names,
        reason = "Local and marketplace detail share the same controls and artwork"
    )]
    fn detail(&self, k: &Kit, item: &ExtensionDetails, e: Option<&Extension>, mut page: El) -> El {
        let m = k.ext::<Metrics>();
        let store = &self.host.store;
        let name = &item.name;
        let source = &item.source;
        let installed = self.extensions.extensions.contains_key(name);
        let back = action(k, "extension-back", tr!("‹  Extensions"), |d, tx| {
            select(d, "", tx);
        });
        page.push_child(row().child(back));
        let icon = e
            .and_then(local_icon)
            .or_else(|| item.icon.clone().map(Source::Marketplace));
        let version = item
            .current_version
            .as_ref()
            .or(item.version.as_ref())
            .cloned()
            .unwrap_or_default();
        let mut info = col()
            .grow(1.)
            .min_w(0.)
            .gap(m.space_4())
            .child(text(name.clone()).font(m.display()).color(k.c.text_base))
            .child(caption(k, &item.description))
            .child(caption(
                k,
                format!(
                    "{}  {}",
                    version,
                    item.about.author.as_deref().unwrap_or_default()
                ),
            ));
        if let Some(e) = e {
            info.push_child(caption(
                k,
                if self.extensions.enabled(name).is_some() {
                    tr!("Enabled")
                } else {
                    tr!("Disabled")
                },
            ));
            info.push_child(caption(
                k,
                if self.extensions.is_unpacked(name) {
                    tr!("Unpacked · %@", e.directory.display().to_string()).into_owned()
                } else {
                    self.extensions.source(name).as_str().to_owned()
                },
            ));
        } else {
            info.push_child(caption(k, source.as_str()));
        }
        page.push_child(
            row()
                .gap(m.space_16())
                .child(self.artwork(k, icon))
                .child(info),
        );
        if let Some(e) = e {
            page.push_child(self.installed_controls(k, e));
            let tabs = segmented_row(
                k,
                tr!("Extension"),
                &[
                    &tr!("Overview"),
                    &tr!("Settings"),
                    &tr!("Permissions"),
                    &tr!("Logs"),
                ],
                store.section,
                |d: &mut Desktop, i, _| d.model.host.store.section = i,
            );
            page.push_child(row().child(tabs));
            match store.section {
                1 => return self.extension_settings(k, e, page),
                2 => return self.permission_settings(k, name, page),
                3 => {
                    let file = log_file(&e.directory);
                    page.push_child(row().child(action(
                        k,
                        "extension-log",
                        tr!("Reveal log"),
                        move |d, tx| {
                            let path = file.clone();
                            run(d, tx, move |_, out| out.push(Effect::Reveal(path)));
                        },
                    )));
                    let log = self.tail(name, 200);
                    for line in log
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|v| v.as_str())
                    {
                        page.push_child(caption(k, line));
                    }
                    return page;
                }
                _ => {}
            }
            if !self.extensions.is_unpacked(name) {
                let mut updates =
                    group(k).child(text(tr!("Updates")).grow(1.).color(k.c.text_base));
                if let Some(v) = store.updates.get(name) {
                    updates.push_child(install(
                        k,
                        name,
                        self.extensions.source(name),
                        tr!("Update to %@", v).into_owned(),
                    ));
                } else {
                    updates.push_child(action(
                        k,
                        "detail-check",
                        tr!("Check for updates"),
                        |d, tx| run(d, tx, S::check_market),
                    ));
                }
                page.push_child(card(k, &tr!("Updates"), updates));
            }
        } else if installed {
            let owner = name.clone();
            page.push_child(row().child(action(
                k,
                "installed",
                tr!("View installed extension"),
                move |d, tx| select(d, &owner, tx),
            )));
        } else if !store.busy {
            page.push_child(row().child(install(
                k,
                name,
                source.clone(),
                tr!("Install").into_owned(),
            )));
        }
        let title = tr!("Requested permissions");
        let mut permissions = col()
            .gap(m.space_8())
            .child(text(title.clone()).color(k.c.text_base));
        match &item.permissions {
            None => {
                permissions.push_child(caption(k, tr!("Permissions unavailable.")));
            }
            Some(p) if p.is_empty() => {
                permissions.push_child(caption(k, tr!("No permissions requested.")));
            }
            Some(p) => {
                for permission in p {
                    permissions.push_child(caption(k, permission));
                }
            }
        }
        page.push_child(card(
            k,
            &title,
            permissions.child(caption(
                k,
                tr!("Commands and file or Git changes ask for permission when used."),
            )),
        ));
        if let Some(url) = item.screenshots.get(store.picture) {
            if let Some(image) = store.images.get(&Source::Marketplace(url.clone())) {
                let (w, h) = image.size();
                page.push_child(
                    row()
                        .w_full()
                        .aspect_ratio(
                            f32::from(u16::try_from(w).unwrap_or_default())
                                / f32::from(u16::try_from(h).unwrap_or(1)),
                        )
                        .pixels(image),
                );
            }
            let mut buttons = group(k);
            for i in 0..item.screenshots.len() {
                buttons.push_child(action(
                    k,
                    format!("picture-{i}"),
                    (i + 1).to_string(),
                    move |d, _| d.model.host.store.picture = i,
                ));
            }
            page.push_child(buttons);
        }
        page
    }
    #[allow(
        clippy::too_many_lines,
        clippy::many_single_char_names,
        reason = "Both grids share the same filter and card layout"
    )]
    pub(super) fn extension_page(&self, layout: &Kit, k: &Kit) -> El {
        let f = &self.preferences;
        let registry = &self.extensions;
        let store = &self.host.store;
        let m = layout.ext::<Metrics>();
        let mut page = col().gap(m.space_14()).py(m.space_16());
        if !store.status.is_empty() {
            page.push_child(caption(k, &store.status));
        }
        if store.checking || store.loading {
            page.push_child(caption(
                k,
                if store.checking {
                    tr!("Checking for updates…")
                } else {
                    tr!("Loading…")
                },
            ));
        }
        if let Some(e) = registry.extensions.get(&f.extension) {
            return self.detail(k, &ExtensionDetails::from(e), Some(e), page);
        }
        if let Some(details) = &store.detail {
            return self.detail(k, details, None, page);
        }
        page.push_child(header(layout, k));
        let count = registry.extensions.len();
        let installed = if count == 0 {
            tr!("Installed")
        } else {
            tr!("Installed (%@)", count.to_string())
        };
        let tabs = segmented_row(
            k,
            tr!("Extensions"),
            &[&installed, &tr!("Browse")],
            usize::from(store.browse),
            |d: &mut Desktop, i, tx| {
                select(d, "", tx);
                d.model.preferences.languages = false;
                if i == 0 {
                    d.model.host.store.browse = false;
                } else {
                    run(d, tx, |s, out| s.browse(1, out));
                }
            },
        );
        let mut bar = group(k).child(tabs).child(row().grow(1.));
        if store.browse {
            bar.push_child(action(k, "sources", tr!("Marketplaces"), |d, _| {
                d.model.host.store.sources ^= true;
            }));
        } else {
            if !store.updates.is_empty() && !store.busy {
                bar.push_child(action(k, "update-all", tr!("Update all"), |d, tx| {
                    run(d, tx, |s, out| s.install_market(None, out));
                }));
            }
            bar.push_child(agent(k, tr!("Create Extension…"), AgentTask::Create));
        }
        page.push_child(bar);
        if store.browse && store.sources {
            page.push_child(self.repositories(k));
        }
        let appearance = &self.settings.appearance;
        let grid = if store.browse {
            appearance.extensions_browse_layout
        } else {
            appearance.extensions_installed_layout
        } == ExtensionsLayout::Grid;
        let search = self
            .filter(layout, "extension-search", tr_key!("Search extensions…"))
            .grow(1.)
            .min_w(0.);
        let toggle = action(
            k,
            "extension-layout",
            if grid { tr!("List") } else { tr!("Grid") },
            move |d, tx| {
                run(d, tx, move |s, out| {
                    let a = &mut s.settings.appearance;
                    let old = Box::new(a.clone());
                    let layout = if s.host.store.browse {
                        &mut a.extensions_browse_layout
                    } else {
                        &mut a.extensions_installed_layout
                    };
                    *layout = if grid {
                        ExtensionsLayout::List
                    } else {
                        ExtensionsLayout::Grid
                    };
                    out.push(Effect::Appearance(old));
                });
            },
        );
        page.push_child(
            row()
                .center_y()
                .gap(m.space_8())
                .child(search)
                .child(toggle)
                .on_layout(|d: &mut Desktop, [_, _, w, _]| d.model.preferences.extension_width = w),
        );
        if store.browse {
            page.push_child(self.filters(k));
        }
        for error in &registry.errors {
            page.push_child(caption(layout, error));
        }
        let mut cards = Vec::new();
        let mut entry = |name: &str,
                         description: &str,
                         source: Option<Marketplace>,
                         icon: Option<Source>,
                         badge: String| {
            let title = text(name.to_owned())
                .font(m.form_text(m.headline()))
                .color(k.c.text_base);
            let details = col()
                .grow(1.)
                .min_w(0.)
                .gap(m.space_4())
                .child(title)
                .child(caption(layout, badge))
                .child(caption(layout, description));
            let body = row()
                .gap(m.space_12())
                .child(self.artwork(layout, icon))
                .child(details);
            let owner = name.to_owned();
            let key = source.as_ref().map_or_else(
                || format!("extension-{name}"),
                |s| format!("listing-{}-{name}", s.as_str()),
            );
            let entry = card(layout, name, body)
                .key(key)
                .role("button")
                .focusable(true)
                .hover_fill(k.c.hover)
                .grow(1.)
                .flex_basis(0.)
                .min_w(0.);
            cards.push(entry.on_press(move |d: &mut Desktop, tx: &mut Tx| {
                if let Some(source) = source.clone() {
                    let name = owner.clone();
                    select(d, "", tx);
                    run(d, tx, move |s, out| s.market_detail(name, source, out));
                } else {
                    select(d, &owner, tx);
                }
            }));
        };
        if store.browse {
            if let Some(result) = &store.page {
                for source in &result.unavailable {
                    page.push_child(caption(k, tr!("%@ is unavailable.", source.as_str())));
                }
                for item in &result.items {
                    entry(
                        &item.name,
                        &item.description,
                        Some(item.source.clone()),
                        item.icon.clone().map(Source::Marketplace),
                        if registry.extensions.contains_key(&item.name) {
                            if store.updates.contains_key(&item.name)
                                && registry.source(&item.name) == item.source
                            {
                                tr!("Update available").into_owned()
                            } else {
                                tr!("Installed").into_owned()
                            }
                        } else {
                            item.source.as_str().into()
                        },
                    );
                }
            }
        } else {
            let q = f.filter.text.trim().to_lowercase();
            for (name, e) in &registry.extensions {
                if f.languages && e.manifest.localizations.is_empty()
                    || !format!("{name} {}", e.manifest.description)
                        .to_lowercase()
                        .contains(&q)
                {
                    continue;
                }
                let status = if store.updates.contains_key(name) {
                    tr!("Update available")
                } else if registry.enabled(name).is_some() {
                    tr!("Enabled")
                } else {
                    tr!("Disabled")
                };
                entry(
                    name,
                    &e.manifest.description,
                    None,
                    local_icon(e),
                    format!("v{} · {}", e.version, status),
                );
            }
        }
        if cards.is_empty() && !store.loading {
            page.push_child(caption(
                k,
                if count == 0 && !store.browse {
                    tr!("No extensions installed")
                } else {
                    tr!("No matching extensions")
                },
            ));
            if !store.browse {
                page.push_child(row().child(action(
                    k,
                    "extension-browse",
                    tr!("Browse extensions"),
                    |d, tx| run(d, tx, |s, out| s.browse(1, out)),
                )));
            }
        }
        let columns = if grid {
            (1u16..=4)
                .rev()
                .find(|&n| {
                    f32::from(n) * m.slider_width() + f32::from(n - 1) * m.space_12()
                        <= f.extension_width
                })
                .map_or(1, usize::from)
        } else {
            1
        };
        let mut cells = cards.into_iter();
        while let Some(left) = cells.next() {
            let mut line = row().gap(m.space_12()).child(left);
            for _ in 1..columns {
                line.push_child(
                    cells
                        .next()
                        .unwrap_or_else(|| row().grow(1.).flex_basis(0.)),
                );
            }
            page.push_child(line);
        }
        if store.browse {
            let n = store.number;
            let mut buttons = group(k);
            if n > 1 {
                buttons.push_child(action(k, "previous-page", tr!("Previous"), move |d, tx| {
                    run(d, tx, move |s, out| s.browse(n - 1, out));
                }));
            }
            if store.page.as_ref().is_some_and(|p| p.has_next) {
                buttons.push_child(action(k, "next-page", tr!("Next"), move |d, tx| {
                    run(d, tx, move |s, out| s.browse(n + 1, out));
                }));
            }
            page.push_child(buttons);
        }
        page
    }
}
fn local_icon(e: &Extension) -> Option<Source> {
    e.resource(e.manifest.marketplace.icon.as_deref()?)
        .ok()
        .map(Source::File)
}
fn install(k: &Kit, name: &str, source: Marketplace, label: String) -> El {
    let name = name.to_owned();
    action(k, "install-package", label, move |d, tx| {
        let target = (name.clone(), source.clone());
        run(d, tx, move |s, out| s.install_market(Some(target), out));
    })
}
