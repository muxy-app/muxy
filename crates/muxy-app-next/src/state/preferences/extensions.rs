use super::{
    BODY, Colors, Desktop, Effect, Effects, El, Icon, Kit, Metrics, S, Tx, Win, action, col,
    dispatch, editors::group, row, text, tr, tr_key,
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
use muxy_ui_next::{Button, ButtonKind, Dialog, card, chip, segmented_row};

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
fn badge(k: &Kit, value: impl Into<String>, active: bool) -> El {
    let m = k.ext::<Metrics>();
    let colors = k.ext::<Colors>();
    let (fill, ink) = if active {
        (colors.accent_soft, k.c.bg_accent)
    } else {
        (colors.surface, k.c.text_muted)
    };
    text(value.into())
        .font(m.form_text(k.caption()))
        .px(m.space_6())
        .py(m.space_2())
        .radius(k.radius.sm)
        .fill(fill)
        .color(ink)
}
fn header(k: &Kit) -> El {
    let m = k.ext::<Metrics>();
    col()
        .gap(m.space_14())
        .py(m.space_18())
        .border_sides([0., 0., m.stroke(), 0.], k.c.border_base)
}
fn surface(k: &Kit) -> El {
    col()
        .w_full()
        .radius(k.radius.lg)
        .fill(k.ext::<Colors>().surface)
        .border(k.ext::<Metrics>().stroke(), k.c.border_base)
}
fn icon_button(k: &Kit, icon: Icon, label: impl Into<String>) -> El {
    let label = label.into();
    let kind = if icon == Icon::Trash {
        ButtonKind::Danger
    } else {
        ButtonKind::Secondary
    };
    Button::icon_only(kind, icon, label.clone())
        .build(k)
        .key(label)
}
fn actions(k: &Kit, packaged: bool) -> El {
    let mut bar = row().gap(k.ext::<Metrics>().space_6());
    for (icon, label) in [
        (Icon::FolderOpen, tr!("Load Unpacked…")),
        (Icon::Refresh, tr!("Reload")),
        (Icon::CircleCheck, tr!("Check for updates")),
    ] {
        if icon == Icon::CircleCheck && !packaged {
            continue;
        }
        let button = icon_button(k, icon, label);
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
fn agent(k: &Kit, e: &Extension, unpacked: bool, compact: bool) -> El {
    let name = e.name.clone();
    let folder = e.directory.clone();
    let (label, task) = if unpacked {
        (tr!("Edit with Agent…"), AgentTask::Edit { name, folder })
    } else {
        (
            tr!("Clone and Modify…"),
            AgentTask::Clone {
                name,
                installed: folder,
            },
        )
    };
    let button = if compact {
        icon_button(k, Icon::Sparkles, label)
    } else {
        super::editors::button(k, format!("agent-{}", e.name), label, true)
    };
    button.on_press(move |d: &mut Desktop, tx: &mut Tx| {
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
    fn filters(&self, k: &Kit) -> (El, El) {
        let store = &self.host.store;
        let mut chips = row()
            .flex_wrap()
            .gap(k.ext::<Metrics>().space_6())
            .role("radiogroup")
            .label(tr!("Categories"));
        for (value, label) in [
            (None, tr!("All")),
            (Some("productivity"), tr!("Productivity")),
            (Some("developer-tools"), tr!("Developer tools")),
            (Some("git"), tr!("Git")),
            (Some("ai"), tr!("AI")),
            (Some("localization"), tr!("Languages")),
        ] {
            let selected = value == store.category;
            chips.push_child(chip(k, &label, selected).key(label).on_press(
                move |d: &mut Desktop, tx: &mut Tx| {
                    run(d, tx, move |s, out| {
                        s.host.store.category = value;
                        s.browse(1, out);
                    });
                },
            ));
        }
        let sorts = [Sort::Popular, Sort::Recent, Sort::Name];
        let sort = segmented_row(
            k,
            tr!("Sort"),
            &[&tr!("Popular"), &tr!("Recent"), &tr!("A–Z")],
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
        (chips, sort)
    }
    fn permission_settings(&self, k: &Kit, name: &str, mut page: El) -> El {
        let grants = match self.grants() {
            Ok(g) => g,
            Err(e) => return page.child(caption(k, e)),
        };
        let trusted = grants.trusted(name);
        let owner = name.to_owned();
        let (label, kind) = if trusted {
            (tr!("Remove trust"), ButtonKind::Secondary)
        } else {
            (tr!("Always Allow…"), ButtonKind::Danger)
        };
        let trust = Button::new(kind, label).build(k).key("trust").on_press(
            move |d: &mut Desktop, tx: &mut Tx| {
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
        let audit = self
            .settings_path
            .with_file_name(muxy_app_core::extensions::AUDIT_LOG);
        let mut line = group(k)
            .child(
                text(tr!("Permission rules"))
                    .font(k.ext::<Metrics>().heading())
                    .color(k.c.text_base)
                    .grow(1.),
            )
            .child(action(
                k,
                "audit-log",
                tr!("Reveal audit log"),
                move |d, tx| {
                    let path = audit.clone();
                    run(d, tx, move |_, out| out.push(Effect::Reveal(path)));
                },
            ))
            .child(trust);
        let rules = grants.rules(name);
        if rules.is_empty() {
            let note = tr!(
                "No saved rules. When you choose to remember an answer to a permission request, it appears here."
            );
            return page.child(line).child(caption(k, note));
        }
        line.push_child(action(
            k,
            "extension-reset",
            tr!("Clear all"),
            move |d, tx| {
                let owner = owner.clone();
                run(d, tx, move |s, out| {
                    if let Err(e) = s.grants().and_then(|mut g| g.clear(&owner)) {
                        s.fail(e, out);
                    }
                });
            },
        ));
        page.push_child(line);
        for rule in rules {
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
        let (kind, label, verb) = if enabled {
            (ButtonKind::Secondary, tr!("Disable"), "extension.disable")
        } else {
            (ButtonKind::Primary, tr!("Enable"), "extension.enable")
        };
        let toggle = Button::new(kind, label)
            .build(k)
            .key("extension-toggle")
            .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                let name = owner.clone();
                run(d, tx, move |s, out| {
                    if let Err(e) = s.manage(verb, &name, out) {
                        s.fail(e, out);
                    }
                });
            });
        let name = e.name.clone();
        let unpacked = self.extensions.is_unpacked(&name);
        let owner = name.clone();
        let reload = icon_button(k, Icon::Refresh, tr!("Reload")).on_press(
            move |d: &mut Desktop, tx: &mut Tx| {
                let owner = owner.clone();
                run(d, tx, move |s, out| {
                    if let Err(err) = s.manage("extension.reload", &owner, out) {
                        s.fail(err, out);
                    }
                });
            },
        );
        let mut line = group(k).child(reload).child(agent(k, e, unpacked, true));
        if unpacked {
            let folder = e.directory.clone();
            line.push_child(
                icon_button(k, Icon::Folder, muxy_desktop_core::opener::reveal_label()).on_press(
                    move |d: &mut Desktop, tx: &mut Tx| {
                        let path = folder.clone();
                        run(d, tx, move |_, out| out.push(Effect::Reveal(path)));
                    },
                ),
            );
            let folder = e.directory.clone();
            line.push_child(
                icon_button(k, Icon::ArrowUpCircle, tr!("Publish…")).on_press(
                    move |d: &mut Desktop, tx: &mut Tx| {
                        let folder = folder.clone();
                        run(d, tx, move |_, out| S::publish(folder, None, out));
                    },
                ),
            );
        }
        let label = if unpacked {
            tr!("Unload")
        } else {
            tr!("Remove")
        };
        line.child(
            icon_button(k, Icon::Trash, label.clone())
                .key("remove-extension")
                .on_press(move |d: &mut Desktop, tx: &mut Tx| {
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
                }),
        )
        .child(toggle)
    }
    fn artwork(&self, k: &Kit, source: Option<Source>, side: f32) -> El {
        let tile = row()
            .size(side, side)
            .center()
            .fill(k.ext::<Colors>().surface)
            .radius(k.radius.lg);
        if let Some(key) = source
            && let Some(p) = self.host.store.images.get(&key)
        {
            return tile.pixels(p);
        }
        tile.fill(k.c.hover)
            .border(k.ext::<Metrics>().stroke(), k.c.border_base)
            .child(Icon::Puzzle.symbol_glyph(
                "puzzlepiece.extension.fill",
                k.ext::<Metrics>().icon_xxl().min(side),
                k.c.text_muted,
            ))
    }
    #[allow(
        clippy::too_many_lines,
        clippy::many_single_char_names,
        reason = "Local and marketplace detail share the same controls and artwork"
    )]
    fn detail(
        &self,
        k: &Kit,
        item: &ExtensionDetails,
        e: Option<&Extension>,
        mut page: El,
    ) -> (El, El) {
        let m = *k.ext::<Metrics>();
        let store = &self.host.store;
        let name = &item.name;
        let source = &item.source;
        let installed = self.extensions.extensions.contains_key(name);
        let back = Button::new(ButtonKind::Secondary, tr!("Extensions"))
            .icon(Icon::ChevronLeft)
            .build(k)
            .label(tr!("Back to Extensions"))
            .key("extension-back")
            .on_press(|d: &mut Desktop, tx: &mut Tx| select(d, "", tx));
        let mut bar = header(k).child(row().child(back));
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
            .child(
                group(k)
                    .child(
                        text(name.clone())
                            .font(m.hero())
                            .color(k.c.text_base)
                            .min_w(0.)
                            .shrink()
                            .truncate_fade(),
                    )
                    .child(caption(k, format!("v{version}"))),
            )
            .child(caption(k, &item.description));
        let mut hero =
            row()
                .items_start()
                .gap(m.space_16())
                .child(self.artwork(k, icon, m.space_32() * 2.));
        let mut sections = vec![("overview", tr!("Overview"))];
        if let Some(e) = e {
            let enabled = self.extensions.enabled(name).is_some();
            let mut badges = group(k).child(badge(
                k,
                if enabled {
                    tr!("Enabled")
                } else {
                    tr!("Disabled")
                },
                enabled,
            ));
            if self.extensions.is_unpacked(name) {
                badges.push_child(badge(k, tr!("Unpacked"), false));
            }
            info.push_child(badges);
            hero = hero
                .child(info)
                .child(self.installed_controls(k, e).shrink());
            if !enabled {
                page.push_child(caption(
                    k,
                    tr!("Review the permissions below, then enable this extension to use it."),
                ));
            }
        } else {
            hero = hero.child(info.child(caption(k, source.as_str())));
            if installed {
                let owner = name.clone();
                hero.push_child(action(
                    k,
                    "installed",
                    tr!("View installed extension"),
                    move |d, tx| select(d, &owner, tx),
                ));
            } else if !store.busy {
                hero.push_child(install(
                    k,
                    name,
                    source.clone(),
                    tr!("Install").into_owned(),
                ));
            }
        }
        bar.push_child(hero);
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
        let mut meta = group(k).child(
            col()
                .child(caption(k, tr!("Version")))
                .child(text(version).font(m.headline()).color(k.c.text_base)),
        );
        if let Some(author) = &item.about.author {
            meta.push_child(caption(k, author));
        }
        page.push_child(surface(k).padding(m.space_18()).child(meta));
        if e.is_some() && !self.extensions.is_unpacked(name) {
            let mut updates = group(k).child(text(tr!("Updates")).grow(1.).color(k.c.text_base));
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
            sections.push(("updates", tr!("Updates")));
            page.push_child(
                surface(k)
                    .key("updates")
                    .padding(m.space_18())
                    .child(updates),
            );
        }
        sections.push(("permissions", tr!("Permissions")));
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
                permissions.push_child(group(k).children(p.iter().map(|v| badge(k, v, false))));
            }
        }
        page.push_child(surface(k).key("permissions").padding(m.space_18()).child(
            permissions.child(caption(
                k,
                tr!("Commands and file or Git changes ask for permission when used."),
            )),
        ));
        if let Some(e) = e {
            let block = || surface(k).padding(m.space_18()).gap(m.space_12());
            page.push_child(self.permission_settings(k, name, block()));
            if !e.manifest.settings.is_empty() {
                sections.push(("configuration", tr!("Settings")));
                page.push_child(
                    self.extension_settings(
                        k,
                        e,
                        block()
                            .key("configuration")
                            .child(text(tr!("Settings")).font(m.heading()).color(k.c.text_base)),
                    ),
                );
            }
            sections.push(("logs", tr!("Logs")));
            let file = log_file(&e.directory);
            let mut logs = block().key("logs").child(
                group(k)
                    .child(
                        text(tr!("Logs"))
                            .grow(1.)
                            .font(m.heading())
                            .color(k.c.text_base),
                    )
                    .child(action(
                        k,
                        "extension-log",
                        tr!("Reveal log"),
                        move |d, tx| {
                            let path = file.clone();
                            run(d, tx, move |_, out| out.push(Effect::Reveal(path)));
                        },
                    )),
            );
            let log = self.tail(name, 200);
            for line in log
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
            {
                logs.push_child(caption(k, line));
            }
            page.push_child(logs);
        }
        let mut links = group(k).role("tablist").label(tr!("Sections"));
        for (i, (key, label)) in sections.into_iter().enumerate() {
            links.push_child(
                Button::new(ButtonKind::Ghost, label)
                    .selected(store.section == i)
                    .build(k)
                    .key(format!("section-{key}"))
                    .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                        d.model.host.store.section = i;
                        if i == 0 {
                            tx.scroll_to_instant(BODY, 0., 0.);
                        } else {
                            tx.scroll_key_to(key, m.space_18());
                        }
                    }),
            );
        }
        (bar.child(links), page)
    }
    #[allow(
        clippy::too_many_lines,
        clippy::many_single_char_names,
        reason = "Both grids share the same filter and card layout"
    )]
    pub(super) fn extension_page(&self, layout: &Kit, k: &Kit) -> (El, El) {
        let f = &self.preferences;
        let registry = &self.extensions;
        let store = &self.host.store;
        let m = layout.ext::<Metrics>();
        let mut page = col().w_full().gap(m.space_18()).py(m.space_18());
        if !store.status.is_empty() {
            page.push_child(caption(k, &store.status));
        }
        if store.loading {
            page.push_child(caption(k, tr!("Loading…")));
        }
        if let Some(e) = registry.extensions.get(&f.extension) {
            return self.detail(layout, &ExtensionDetails::from(e), Some(e), page);
        }
        if let Some(details) = &store.detail {
            return self.detail(layout, details, None, page);
        }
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
        let mut heading = group(layout)
            .child(Icon::Puzzle.sized(m.icon_lg(), k.c.text_muted))
            .child(
                text(tr!("Extensions"))
                    .font(m.display())
                    .color(k.c.text_base),
            );
        let compact = f.extension_width > 0. && f.extension_width < m.settings_compact();
        let mut tools = row().center_y().child(tabs).child(row().grow(1.));
        let buttons = if store.browse {
            action(k, "sources", tr!("Marketplaces"), |d, _| {
                d.model.host.store.sources ^= true;
            })
        } else {
            let packaged = registry
                .extensions
                .keys()
                .any(|name| !registry.is_unpacked(name));
            let mut buttons = actions(layout, packaged);
            if packaged && store.checking {
                tools.push_child(caption(k, tr!("Checking for updates…")));
            } else if packaged && store.checked && store.updates.is_empty() {
                tools.push_child(caption(k, tr!("All extensions are up to date.")));
            }
            if !store.updates.is_empty() && !store.busy {
                buttons.push_child(action(k, "update-all", tr!("Update all"), |d, tx| {
                    run(d, tx, |s, out| s.install_market(None, out));
                }));
            }
            buttons
        };
        let mut bar = header(layout);
        if compact {
            heading.push_child(row().grow(1.));
            bar = bar.child(heading.child(buttons)).child(tools);
        } else {
            bar.push_child(
                row()
                    .center_y()
                    .gap(m.space_14())
                    .child(heading)
                    .child(tools.grow(1.))
                    .child(buttons),
            );
        }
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
        let mut toggle = row()
            .gap(0.)
            .padding(m.space_2())
            .fill(k.ext::<Colors>().surface)
            .radius(k.radius.sm);
        for (icon, label, choice) in [
            (Icon::Grid, tr!("Grid"), ExtensionsLayout::Grid),
            (Icon::Rows, tr!("List"), ExtensionsLayout::List),
        ] {
            let selected = grid == (choice == ExtensionsLayout::Grid);
            toggle.push_child(
                Button::icon_only(ButtonKind::Ghost, icon, label.clone())
                    .selected(selected)
                    .size(muxy_ui_next::Size::Compact)
                    .build(layout)
                    .key(label)
                    .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                        if selected {
                            return;
                        }
                        run(d, tx, move |s, out| {
                            let a = &mut s.settings.appearance;
                            let old = Box::new(a.clone());
                            if s.host.store.browse {
                                a.extensions_browse_layout = choice;
                            } else {
                                a.extensions_installed_layout = choice;
                            }
                            out.push(Effect::Appearance(old));
                        });
                    }),
            );
        }
        let toolbar = group(layout)
            .child(search)
            .on_layout(|d: &mut Desktop, [_, _, w, _]| d.model.preferences.extension_width = w);
        if store.browse {
            let (categories, sort) = self.filters(k);
            bar = bar
                .child(toolbar.child(sort).child(toggle))
                .child(categories);
        } else {
            bar.push_child(toolbar.child(toggle));
        }
        for error in &registry.errors {
            page.push_child(caption(layout, error));
        }
        let mut cards = Vec::new();
        let mut entry = |name: &str,
                         description: &str,
                         source: Option<Marketplace>,
                         icon: Option<Source>,
                         version: Option<&str>,
                         about: &muxy_desktop_core::extensions::marketplace::About,
                         shot: Option<Source>| {
            let installed = registry.extensions.get(name);
            let local = installed.filter(|_| source.is_none());
            let unpacked = local.is_some() && registry.is_unpacked(name);
            let mut title = group(layout).child(
                text(name.to_owned())
                    .font(m.heading())
                    .color(k.c.text_base)
                    .shrink()
                    .truncate_fade(),
            );
            if !grid && let Some(v) = version {
                title.push_child(caption(layout, format!("v{v}")));
            }
            let mut badges = group(layout);
            if about.official {
                badges.push_child(badge(layout, tr!("Official"), true));
            }
            let origin = source.clone().unwrap_or_else(|| registry.source(name));
            if unpacked {
                badges.push_child(badge(layout, tr!("Unpacked"), false));
            } else if !origin.is_official() {
                badges.push_child(badge(layout, tr!("from %@", origin.to_string()), false));
            }
            if installed.is_some() && registry.source(name) == origin {
                if store.updates.contains_key(name) {
                    badges.push_child(badge(layout, tr!("Update available"), true));
                } else if source.is_some() {
                    badges.push_child(badge(layout, tr!("Installed"), false));
                }
            }
            if local.is_some() && registry.enabled(name).is_none() {
                badges.push_child(badge(layout, tr!("Disabled"), false));
            }
            let (title, footer) = if grid {
                (title, Some(badges))
            } else {
                (title.child(badges), None)
            };
            let mut info = col().min_w(0.).grow(1.).gap(m.space_4()).child(title);
            if let Some(author) = &about.author {
                info.push_child(caption(layout, author));
            }
            let desc = caption(layout, description).max_lines(2);
            let mut body = row().center_y().gap(m.space_14());
            let entry = if grid {
                let mut preview = row().w_full().aspect_ratio(1.6).fill(k.c.hover);
                if let Some(key) = shot
                    && let Some(image) = store.images.get(&key)
                {
                    preview = preview.pixels(image);
                }
                body = body
                    .child(self.artwork(layout, icon, m.space_32()))
                    .child(info);
                surface(layout)
                    .clip_rounded(layout.radius.lg)
                    .hover_border(k.c.bg_accent)
                    .child(preview)
                    .child(
                        col()
                            .padding(m.space_14())
                            .gap(m.space_8())
                            .child(body)
                            .child(desc)
                            .children(footer),
                    )
            } else {
                body = body
                    .child(self.artwork(layout, icon, m.space_20() * 2.))
                    .child(info.child(desc));
                if let Some(e) = local {
                    body.push_child(agent(k, e, unpacked, false));
                }
                body.px(m.space_18())
                    .py(m.space_14())
                    .child(Icon::ChevronRight.sized(m.icon_sm(), k.c.text_muted))
                    .hover_fill(k.c.hover)
                    .focus_fill(k.ext::<Colors>().accent_soft)
            };
            let owner = name.to_owned();
            let key = source.as_ref().map_or_else(
                || format!("extension-{name}"),
                |s| format!("listing-{}-{name}", s.as_str()),
            );
            let entry = entry
                .key(key)
                .role("button")
                .label(name)
                .focusable(true)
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
                        item.version.as_deref(),
                        &item.about,
                        item.screenshots.first().cloned().map(Source::Marketplace),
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
                entry(
                    name,
                    &e.manifest.description,
                    None,
                    local_icon(e),
                    Some(&e.version),
                    &ExtensionDetails::from(e).about,
                    None,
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
        if !grid && !cards.is_empty() {
            let mut list = surface(layout).clip_rounded(layout.radius.lg);
            for (i, entry) in cards.drain(..).enumerate() {
                if i > 0 {
                    list.push_child(muxy_ui_next::Divider::horizontal().build(layout));
                }
                list.push_child(entry);
            }
            page.push_child(list);
        }
        let mut cells = cards.into_iter().map(|el| el.grow(1.).flex_basis(0.));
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
        (bar, page)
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
