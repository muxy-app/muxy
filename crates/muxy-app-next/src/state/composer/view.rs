#[cfg(target_os = "macos")]
use super::menu;
use super::{ComposerPresentation, Effect, Effects, FIELD, S, change, tr};
use crate::desktop::{Desktop, dispatch};
use muxy_app_core::settings::{ComposerPosition, ComposerSettings};
use muxy_core::shortcuts::ShortcutId as Id;
use muxy_ui_next::{
    Button, ButtonKind, Icon, Kit, Menu, MenuEntry, MenuItem, MenuMark, OverlayStack, Panel,
    PanelPlacement, Text, TextArea, motion::Token, theme::Metrics,
};
use rune::{ClipboardContent, Cx, El, Tx, col, row};

fn act(
    d: &mut Desktop,
    tx: &mut Tx,
    f: impl FnOnce(&mut S, &mut Effects) -> Result<(), String> + Send + 'static,
) {
    dispatch(
        d,
        change(move |s, out| {
            if let Err(e) = f(s, out) {
                s.composer.editor.error = Some(e);
            }
            out.push(Effect::RedrawShared);
        }),
        tx,
    );
}
fn button(k: &Kit, icon: Icon, name: impl Into<String>) -> El {
    let m = k.ext::<Metrics>();
    Button::toolbar(k, icon, name, m.control_small(), m.icon_sm())
}
pub(super) struct Item {
    pub(super) label: String,
    pub(super) enabled: bool,
    pub(super) checked: bool,
    pub(super) separator: bool,
}
fn more(s: &S, k: &Kit, stack: &mut OverlayStack<Desktop>) -> El {
    let a = &s.settings.composer;
    let floating = a.presentation == ComposerPresentation::Floating;
    let mut items = Vec::new();
    let mut add = |name: std::borrow::Cow<'static, str>, separator, checked, enabled| {
        items.push(Item {
            label: name.into_owned(),
            separator,
            checked,
            enabled,
        });
    };
    add(
        if a.broadcast {
            tr!("Send to Active Pane")
        } else {
            tr!("Send to All Split Panes")
        },
        false,
        false,
        true,
    );
    add(
        tr!("Send Without Enter"),
        false,
        false,
        s.composer.delivery.is_none(),
    );
    add(
        tr!("Clear After Sending"),
        true,
        a.clear_after_sending,
        true,
    );
    add(tr!("Clear on Close"), false, a.clear_on_close, true);
    add(
        if floating {
            tr!("Use Composer Panel")
        } else {
            tr!("Use Floating Composer")
        },
        true,
        false,
        true,
    );
    if floating {
        add(tr!("Reset Composer Size"), false, false, true);
    }
    let name = tr!("More Composer Actions");
    let trigger = button(k, Icon::Ellipsis, name.as_ref()).key("composer-more");
    let serial = s.composer.serial;
    #[cfg(target_os = "macos")]
    if let Some((handle, _)) = s
        .windows
        .get(&super::Win::Main)
        .and_then(|u| u.parent.as_ref())
    {
        let handle = handle.clone();
        let items = std::rc::Rc::new(items);
        return trigger.on_press(move |_: &mut Desktop, tx: &mut Tx| {
            let items = items.clone();
            let handle = handle.clone();
            tx.read_layout("composer-more", move |d: &mut Desktop, rect, tx| {
                let result = rect.and_then(|r| menu::show(&handle, &items, r));
                choose(d, tx, serial, result);
            });
        });
    }
    let mut entries = Vec::new();
    for (i, item) in items.into_iter().enumerate() {
        if item.separator {
            entries.push(MenuEntry::Separator);
        }
        let mut row = MenuItem::new(i.to_string(), item.label);
        row.disabled = !item.enabled;
        if item.checked {
            row.mark = Some(MenuMark::Check(true));
        }
        entries.push(MenuEntry::Item(row));
    }
    stack.menu(
        Menu {
            key: "composer-menu",
            name: &name,
            entries,
            context: false,
        },
        trigger,
        &s.composer.editor.menu,
        |d| &mut d.model.composer.editor.menu,
        move |d, id, tx| choose(d, tx, serial, id.parse().ok()),
    )
}
fn choose(d: &mut Desktop, tx: &mut Tx, serial: u64, code: Option<usize>) {
    act(d, tx, move |s, out| {
        if !s.composer.open() || s.composer.serial != serial {
            return Ok(());
        }
        out.push(Effect::FocusField(FIELD.into()));
        let a = &mut s.settings.composer;
        match code {
            Some(0) => a.broadcast = !a.broadcast,
            Some(1) => return s.submit(false, out),
            Some(2) => a.clear_after_sending = !a.clear_after_sending,
            Some(3) => a.clear_on_close = !a.clear_on_close,
            Some(4) => {
                a.presentation = if a.presentation == ComposerPresentation::Panel {
                    ComposerPresentation::Floating
                } else {
                    ComposerPresentation::Panel
                };
                s.open_editor(out);
            }
            Some(5) => {
                let defaults = ComposerSettings::default();
                a.expanded = false;
                a.floating_width = defaults.floating_width;
                a.floating_height = defaults.floating_height;
            }
            _ => return Ok(()),
        }
        out.push(Effect::SaveComposer);
        Ok(())
    });
}
fn attach(d: &mut Desktop, tx: &mut Tx) {
    let serial = d.model.composer.serial;
    tx.open_files(
        rune::FileDialogOptions::default(),
        move |d: &mut Desktop, files, tx| {
            if d.model.composer.serial == serial
                && d.model.composer.open()
                && let Ok(Some(paths)) = files
            {
                act(d, tx, move |s, out| {
                    s.paste_draft(&ClipboardContent::default().with_files(paths), out)
                });
            }
        },
    );
}
fn toolbar(s: &S, k: &Kit, stack: &mut OverlayStack<Desktop>) -> El {
    let m = k.ext::<Metrics>();
    let title = if s.settings.composer.broadcast {
        tr!("All split panes")
    } else {
        tr!("Active pane")
    };
    row()
        .w_full()
        .gap(m.space_4())
        .items_center()
        .child(button(k, Icon::Plus, tr!("Attach File")).on_press(attach))
        .child(more(s, k, stack))
        .child(button(k, Icon::Sparkles, tr!("Enhance Prompt")).on_press(
            |d: &mut Desktop, tx: &mut Tx| {
                act(d, tx, |s, out| {
                    s.enhance_after_save(out);
                    Ok(())
                });
            },
        ))
        .child(Text::Caption.truncated(k, title).grow(1.).min_w(0.))
        .child(
            Button::icon_only(ButtonKind::Primary, Icon::ArrowUp, tr!("Send"))
                .build(k)
                .key("composer-send")
                .disabled(s.composer.delivery.is_some())
                .on_press(|d: &mut Desktop, tx: &mut Tx| act(d, tx, |s, out| s.submit(true, out))),
        )
}
fn input(s: &S, k: &Kit, height: f32) -> El {
    let mut kit = k.clone();
    let a = &s.settings.composer;
    let mut metrics = muxy_ui_next::TextAreaMetrics::kit(k);
    metrics.style.size = a.font_size * k.ext::<Metrics>().multiplier();
    metrics.style.line_height = metrics.style.size * a.line_height;
    metrics.style.family = rune::Family::intern(&a.font_family);
    kit.metrics.text_area = Some(metrics);
    let mut field = TextArea::new(&s.composer.editor.text)
        .plain()
        .width(None)
        .rows(1)
        .max_height(height)
        .scroll_bar(true)
        .return_inserts_newline(true)
        .label(tr!("Rich Input"))
        .on_edit(|d: &mut Desktop| &mut d.model.composer.editor.text)
        .on_change(|d: &mut Desktop, tx: &mut Tx| act(d, tx, S::edited))
        .on_input_paste(|d: &mut Desktop, c, tx| {
            if c.files().is_empty() && c.image().is_none() {
                return false;
            }
            let data = c.clone();
            act(d, tx, move |s, out| s.paste_draft(&data, out));
            true
        })
        .build(&kit)
        .key(FIELD)
        .key_context("Composer")
        .key_context("MultilineInput")
        .grow(1.)
        .min_h(0.)
        .flex_basis(0.)
        .clip_soft(0.);
    for (id, delta) in [(Id::IncreaseFontSize, 1.), (Id::DecreaseFontSize, -1.)] {
        field = field.on_action_id(id.name(), move |d: &mut Desktop, tx| {
            act(d, tx, move |s, out| {
                let size = &mut s.settings.composer.font_size;
                *size = (*size + delta).clamp(9., 32.);
                out.push(Effect::SaveComposer);
                Ok(())
            });
            true
        });
    }
    for id in [Id::ComposerClose, Id::ComposerSubmit, Id::ComposerInsert] {
        field = field.on_action_id(id.name(), move |d: &mut Desktop, tx| {
            if d.model.composer.editor.text.preedit().is_some() {
                return false;
            }
            act(d, tx, move |s, out| {
                if id == Id::ComposerClose {
                    s.close_editor(true, out);
                    Ok(())
                } else {
                    s.submit(id == Id::ComposerSubmit, out)
                }
            });
            true
        });
    }
    field
}
fn body(s: &S, k: &Kit, height: f32, stack: &mut OverlayStack<Desktop>) -> El {
    let c = &s.composer;
    let m = k.ext::<Metrics>();
    let mut body = col()
        .grow(1.)
        .min_h(0.)
        .flex_basis(0.)
        .padding(m.space_8())
        .gap(m.space_4());
    body = body.child(input(s, k, height));
    if let Some(error) = &c.editor.error {
        body = body.child(Text::Caption.truncated(k, error).color(k.c.danger.fg));
    }
    if let Some(key) = &c.editor.key {
        if c.running.as_ref().is_some_and(|r| &r.1 == key) {
            body = body.child(Text::Caption.truncated(k, tr!("Rewriting prompt…")));
        }
        if let Some(text) = c.previews.get(key) {
            let mut controls = row().gap(m.space_4());
            for (name, append) in [
                (tr!("Discard"), None),
                (tr!("Append Below"), Some(true)),
                (tr!("Replace"), Some(false)),
            ] {
                controls = controls.child(
                    Button::new(
                        if append == Some(false) {
                            ButtonKind::Primary
                        } else {
                            ButtonKind::Secondary
                        },
                        name,
                    )
                    .build(k)
                    .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                        act(d, tx, move |s, out| s.apply_preview(append, out));
                    }),
                );
            }
            body = body
                .child(Text::Label.truncated(k, tr!("Enhanced Prompt")))
                .child(
                    col()
                        .grow(1.)
                        .min_h(0.)
                        .flex_basis(0.)
                        .scroll(rune::ScrollSpec::default())
                        .child(rune::text(text.clone()).wrap()),
                )
                .child(controls);
        }
    }
    for (i, path) in c.editor.files.iter().enumerate() {
        let name = std::path::Path::new(path)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        body = body.child(
            row()
                .items_center()
                .child(Text::Caption.truncated(k, name.as_ref()).grow(1.))
                .child(
                    button(k, Icon::X, tr!("Remove %@", name.as_ref())).on_press(
                        move |d: &mut Desktop, tx: &mut Tx| {
                            act(d, tx, move |s, out| {
                                s.composer.editor.files.remove(i);
                                s.edited(out)
                            });
                        },
                    ),
                ),
        );
    }
    body.child(toolbar(s, k, stack))
        .on_drop_files(|d: &mut Desktop, paths, tx| {
            let data = ClipboardContent::default().with_files(paths.to_vec());
            act(d, tx, move |s, out| s.paste_draft(&data, out));
        })
}
#[allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "Panel size, position, controls and grips use the same scaled bounds"
)]
pub(crate) fn panel(
    s: &S,
    k: &Kit,
    cx: &Cx<Desktop>,
    workspace: El,
    stack: &mut OverlayStack<Desktop>,
) -> El {
    if !s.composer.open() {
        return workspace;
    }
    let m = k.ext::<Metrics>();
    let scale = m.multiplier();
    let a = &s.settings.composer;
    let floating = a.presentation == ComposerPresentation::Floating;
    let right = a.position == ComposerPosition::Right;
    let max = [
        cx.window_width() - m.panel_margin(),
        cx.window_height() - m.control_large() - m.panel_margin(),
    ];
    let (placement, size, min, max) = if floating {
        let [w, h] = if a.expanded {
            max
        } else {
            [
                (a.floating_width * scale).min(max[0]),
                (a.floating_height * scale).min(max[1]),
            ]
        };
        (
            PanelPlacement::Floating {
                x: (max[0] - w) / 2.,
                y: (max[1] - h) / 2.,
            },
            [w, h],
            Metrics::AGENTS_MIN,
            max,
        )
    } else {
        let mut max = max;
        if a.pinned {
            max[usize::from(!right)] *= 0.65;
        }
        (
            if right {
                PanelPlacement::Right
            } else {
                PanelPlacement::Bottom
            },
            [a.width * scale, a.height * scale],
            Metrics::COMPOSER_MIN.map(|x| x * scale),
            std::array::from_fn(|i| max[i].min(Metrics::COMPOSER_MAX[i] * scale)),
        )
    };
    let frame = Panel {
        placement,
        size,
        min,
        max,
    };
    let mut actions = row().items_center();
    if floating {
        actions = actions.child(button(k, Icon::Maximize, tr!("Expand")).on_press(
            |d: &mut Desktop, tx: &mut Tx| {
                act(d, tx, |s, out| {
                    s.settings.composer.expanded ^= true;
                    out.push(Effect::SaveComposer);
                    Ok(())
                });
            },
        ));
    } else {
        actions = actions
            .child(
                button(
                    k,
                    if right {
                        Icon::PanelBottom
                    } else {
                        Icon::PanelRight
                    },
                    if right {
                        tr!("Move to Bottom")
                    } else {
                        tr!("Move to Right")
                    },
                )
                .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                    act(d, tx, move |s, out| {
                        s.settings.composer.position = if right {
                            ComposerPosition::Bottom
                        } else {
                            ComposerPosition::Right
                        };
                        out.push(Effect::SaveComposer);
                        Ok(())
                    });
                }),
            )
            .child(
                button(
                    k,
                    if a.pinned { Icon::PinOff } else { Icon::Pin },
                    if a.pinned {
                        tr!("Float Panel")
                    } else {
                        tr!("Dock Panel")
                    },
                )
                .on_press(|d: &mut Desktop, tx: &mut Tx| {
                    act(d, tx, |s, out| {
                        s.settings.composer.pinned ^= true;
                        out.push(Effect::SaveComposer);
                        Ok(())
                    });
                }),
            );
    }
    actions = actions.child(button(k, Icon::X, tr!("Close")).on_press(
        |d: &mut Desktop, tx: &mut Tx| {
            act(d, tx, |s, out| {
                s.close_editor(true, out);
                Ok(())
            });
        },
    ));
    let height = if !floating && right { max[1] } else { size[1] };
    let body = body(s, k, height - m.control_large() * 2., stack);
    let panel = frame
        .build(
            k,
            &tr!("Rich Input"),
            actions,
            body,
            move |d: &mut Desktop, [w, h], done, tx| {
                let a = &mut d.model.settings.composer;
                if floating {
                    a.floating_width = w / scale;
                    a.floating_height = h / scale;
                    a.expanded = false;
                } else if right {
                    a.width = w / scale;
                } else {
                    a.height = h / scale;
                }
                if done {
                    dispatch(d, change(|_, out| out.push(Effect::SaveComposer)), tx);
                } else {
                    tx.instant();
                }
            },
        )
        .key("composer");
    let panel = Token::Standard.apply(panel, cx);
    if floating {
        return workspace.child(col().w_full().h_full().absolute(0., 0.).hit().child(panel));
    }
    if !a.pinned {
        return workspace.child(if right {
            panel.pin(None, Some(0.), Some(0.), Some(0.))
        } else {
            panel.pin(Some(0.), None, Some(0.), Some(0.))
        });
    }
    let group = if right { row() } else { col() };
    group
        .grow(1.)
        .min_h(0.)
        .min_w(0.)
        .flex_basis(0.)
        .child(workspace.grow(1.).min_w(0.).min_h(0.).flex_basis(0.))
        .child(panel)
}
