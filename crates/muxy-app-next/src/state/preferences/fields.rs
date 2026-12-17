use super::super::{command_palette::themes, font_picker::FontPicker};
use super::bindings::{Choices, Control, Kind, binding};
use super::{
    Category, Desktop, El, Key, Kit, Metrics, Msg, S, Setting, TextEdit, TextInput, Tx, catalog,
    col, dispatch, row, text, tr, translate,
};
use muxy_core::capability::Feature;
use muxy_ui_next::{
    Button, ButtonKind, Field, NumberFieldState, OverlayStack, Picker, PickerEvent, PickerFilter,
    PickerLayout, PickerRow, PickerState, Placement, Popover, State, segmented_row, toggle,
};

fn save(d: &mut Desktop, id: Key, value: String, tx: &mut Tx) {
    d.model.preferences.drag = None;
    d.model.preferences.numbers.remove(id);
    dispatch(d, Msg::Preference(id, value), tx);
}

fn submit(d: &mut Desktop, id: Key, tx: &mut Tx) {
    let f = &mut d.model.preferences;
    if f.dirty.remove(id) {
        let value = f.edits[&id].text.clone();
        save(d, id, value, tx);
    }
}

fn edit(s: &S, k: &Kit, id: Key, name: &str, v: String) -> El {
    let initial = TextEdit::new(&v);
    TextInput::new(
        id,
        s.preferences.edits.get(id).unwrap_or(&initial),
        move |d: &mut Desktop| {
            d.model
                .preferences
                .edits
                .entry(id)
                .or_insert_with(|| TextEdit::new(&v))
        },
    )
    .label(name)
    .on_change(move |d, _| {
        d.model.preferences.dirty.insert(id);
    })
    .on_submit(move |d, tx| submit(d, id, tx))
    .build(k)
    .w(k.ext::<Metrics>().settings_field())
    .on_focus_within_change(move |d: &mut Desktop, inside, tx| {
        if !inside {
            submit(d, id, tx);
        }
    })
}

fn choose(d: &mut Desktop, id: Key, mut v: String, tx: &mut Tx) {
    if id.starts_with("adjust-") {
        let current = binding(id, &d.model.settings, &d.model.terminal)
            .1
            .parse::<f64>()
            .unwrap_or_default();
        v = if v == "percent" {
            format!("{}%", current.clamp(-50., 200.))
        } else {
            current.round().clamp(-5., 20.).to_string()
        };
    }
    if v == themes::SAME {
        v.clear();
    }
    dismiss(d, tx);
    save(d, id, v, tx);
}

fn dismiss(d: &mut Desktop, tx: &mut Tx) {
    if let Some(id) = d.model.preferences.popup.take() {
        tx.focus(id, false);
    }
    d.model.preferences.font = None;
}

pub(super) fn select(k: &Kit, id: Key, name: &str, items: Choices, selected: &str) -> El {
    let rows = items
        .iter()
        .map(|(key, label)| PickerRow::new(*key, translate(label)))
        .collect();
    dropdown(k, id, name, rows, selected)
}

pub(super) fn dropdown(
    k: &Kit,
    id: Key,
    name: &str,
    mut rows: Vec<PickerRow>,
    selected: &str,
) -> El {
    let m = k.ext::<Metrics>();
    for r in &mut rows {
        r.current = r.id == selected;
    }
    let current = rows.iter().find(|r| r.current);
    let fallback = match id {
        "font-fallbacks" => tr!("Add Font…"),
        "codepoint-font" if selected.is_empty() => tr!("Choose Font…"),
        "font-family" if selected.is_empty() => "Menlo".into(),
        _ if selected.is_empty() => tr!("Default"),
        _ if !rows.is_empty() && current.is_none() => tr!("%@ (unavailable)", selected),
        _ => selected.into(),
    };
    let label = current.map_or(fallback.as_ref(), |r| r.title.as_str());
    let width = if id.starts_with("adjust-") {
        m.settings_unit()
    } else {
        m.settings_field()
    };
    let value = selected.to_owned();
    Field::new(name)
        .picker_trigger(k, id, label, width)
        .on_press(move |d: &mut Desktop, tx: &mut Tx| {
            let f = &mut d.model.preferences;
            f.popup = Some(id);
            if rows.is_empty() {
                f.font = Some(FontPicker::new(id, &value));
                tx.focus_when_shown("font-browser-query", false);
            } else {
                f.font = None;
                f.choices = PickerState::new(PickerFilter::Substring, rows.clone());
                tx.focus_when_shown("setting-choice-query", false);
            }
        })
}

fn chip(k: &Kit, v: &str) -> El {
    let m = k.ext::<Metrics>();
    let chip = row()
        .size(m.icon_lg(), m.icon_lg())
        .radius(m.space_3())
        .border(m.stroke(), k.c.border_base);
    if let Some(rgb) = muxy_ui_next::theme::parse_hex(v) {
        chip.fill(rgb)
    } else {
        chip
    }
}

impl S {
    pub(crate) fn setting_popup(&self, k: &Kit, stack: &mut OverlayStack<Desktop>) {
        let Some(id) = self.preferences.popup else {
            return;
        };
        let name = translate(catalog::control_label(id).unwrap_or(id));
        let body = if let Some(font) = &self.preferences.font {
            font.build(
                k,
                move |d: &mut Desktop| {
                    d.model
                        .preferences
                        .font
                        .get_or_insert_with(|| FontPicker::new(id, ""))
                },
                choose,
            )
        } else {
            Picker {
                key: "setting-choice",
                name: &name,
                trailing: if id.ends_with("-theme") {
                    Some(Box::new(themes::swatches(self.themes.clone())))
                } else {
                    None
                },
                ..Default::default()
            }
            .build_with(
                PickerLayout {
                    compact: true,
                    popover: true,
                    checkmarks: true,
                    ..Default::default()
                },
                None,
                k,
                &self.preferences.choices,
                |d: &mut Desktop| &mut d.model.preferences.choices,
                move |d, event, tx| {
                    if matches!(
                        event,
                        PickerEvent::Confirm | PickerEvent::Clicked | PickerEvent::SecondaryConfirm
                    ) && let Some(item) = d.model.preferences.choices.active()
                    {
                        let value = item.id.clone();
                        if id.ends_with("-theme") && event == PickerEvent::SecondaryConfirm {
                            let next = if value == themes::SAME {
                                String::new()
                            } else {
                                value
                            };
                            save(d, id, next, tx);
                            let rows = themes::rows(
                                &d.model,
                                id.starts_with("quick-"),
                                id.ends_with("dark-theme"),
                            );
                            d.model.preferences.choices.set_rows(rows);
                        } else {
                            choose(d, id, value, tx);
                        }
                    }
                },
            )
        };
        stack.anchored_popover(
            id,
            Popover {
                name: &name,
                body,
                width: Some(k.ext::<Metrics>().picker_popover_width()),
                placement: Placement::BottomStart,
                boundary: None,
            },
            dismiss,
        );
    }

    fn preference_options(&self, id: Key) -> Vec<PickerRow> {
        if id == "app-language" {
            let mut rows = vec![PickerRow::new("", tr!("English"))];
            rows.extend(
                muxy_app_core::localization::providers(&self.extensions)
                    .into_iter()
                    .map(|p| PickerRow::new(p.selection(), p.title)),
            );
            rows
        } else if id == "extension-sidebar" {
            let mut rows = vec![PickerRow::new("", tr!("Built-in"))];
            rows.extend(self.extensions.active().filter_map(|e| {
                let side = e.manifest.sidebar.as_ref()?;
                Some(PickerRow::new(
                    &e.name,
                    side.title.as_ref().unwrap_or(&e.name),
                ))
            }));
            rows
        } else {
            themes::rows(self, id.starts_with("quick-"), id.ends_with("dark-theme"))
        }
    }

    pub(super) fn applicable(&self, id: Key) -> bool {
        let a = &self.settings.appearance;
        match id {
            "agents-panel-project-colors" => a.agents_panel_colors_apply(),
            "agents-panel-grouped" => {
                a.agents_panel_grouping == muxy_app_core::settings::AgentsPanelGrouping::Agents
            }
            "terminal-import-notes" => !self.terminal.diagnostics.is_empty(),
            _ => true,
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "Catalog control variants share their field and validation state"
    )]
    pub(super) fn field(&self, s: &Setting, layout: &Kit, k: &Kit) -> El {
        let id = s.id;
        let name = translate(s.label);
        let m = k.ext::<Metrics>();
        let form = &self.preferences;
        let Control(kind, v, _) = binding(id, &self.settings, &self.terminal);
        let mut field = Field::new(&name);
        let help = translate(s.description);
        field.help = Some(&help);
        field.error = form.errors.get(id).map(String::as_str);
        let unsupported = match s.category {
            Category::QuickTerminal => self.capabilities.reason(Feature::QuickTerminal),
            Category::Browser => self.capabilities.reason(Feature::BrowserPanes),
            _ => None,
        };
        if let Some(reason) = &unsupported {
            field.state = State::Disabled;
            field.help = Some(reason);
        }
        let reset = |label: Key| {
            Button::new(ButtonKind::Secondary, translate(label))
                .state(if v.is_empty() {
                    State::Disabled
                } else {
                    State::Rest
                })
                .build(k)
                .on_press(move |d: &mut Desktop, tx: &mut Tx| save(d, id, String::new(), tx))
        };
        let lm = layout.ext::<Metrics>();
        let group = || row().center_y().gap(lm.space_8());
        let custom = |label: String| {
            Button::new(ButtonKind::Secondary, label.clone())
                .build(k)
                .key(id)
                .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                    dispatch(d, Msg::Route(label.clone()), tx);
                })
        };
        let control = match kind {
            Kind::Picker => {
                let rows = self.preference_options(id);
                let current = if v.is_empty() && id.ends_with("-theme") {
                    themes::SAME
                } else {
                    &v
                };
                let missing = !rows.iter().any(|r| r.id == current);
                let note = match id {
                    "app-language" if missing => Some(tr!(
                        "The selected language extension is unavailable, so Muxy is temporarily using English."
                    )),
                    "extension-sidebar" if missing => Some(tr!(
                        "The selected sidebar's extension is unavailable, so Muxy is showing the built-in sidebar."
                    )),
                    "extension-sidebar" if rows.len() == 1 => Some(tr!(
                        "No enabled extension provides a sidebar. Install or enable one in Extensions."
                    )),
                    _ => None,
                };
                let button = dropdown(k, id, &name, rows, current);
                if let Some(note) = note {
                    field.help = Some(&note);
                    return field.row(layout, button, form.compact);
                }
                button
            }
            Kind::Custom if id == "more-languages" => {
                Button::new(ButtonKind::Secondary, tr!("Browse language extensions…"))
                    .build(k)
                    .key(id)
                    .on_press(|d: &mut Desktop, tx: &mut Tx| {
                        d.model.preferences.select(Category::Extensions, None, tx)
                    })
            }
            Kind::Custom if id == "terminal-reset" => {
                Button::new(ButtonKind::Secondary, tr!("Reset"))
                    .state(
                        if self.terminal == Default::default()
                            && self.settings.panes == Default::default()
                        {
                            State::Disabled
                        } else {
                            State::Rest
                        },
                    )
                    .build(k)
                    .key(id)
                    .label(name.as_ref())
                    .on_press(|d: &mut Desktop, tx: &mut Tx| {
                        d.model.ask(
                            super::Win::key(tx.window_key()),
                            super::super::projects::Prompt::TerminalReset,
                        );
                    })
            }
            Kind::Custom if id == "terminal-import-notes" => {
                let notes = self.terminal.diagnostics.iter().map(|v| {
                    text(v.split_once(": ").map_or(v.as_str(), |p| p.1).to_owned())
                        .wrap()
                        .font(k.ty.body)
                        .color(k.c.text_base)
                });
                let button = Button::new(ButtonKind::Secondary, tr!("Dismiss"))
                    .build(k)
                    .key(id)
                    .on_press(move |d: &mut Desktop, tx: &mut Tx| save(d, id, String::new(), tx));
                return field.row(
                    layout,
                    col()
                        .gap(lm.space_8())
                        .children(notes)
                        .child(row().child(button)),
                    true,
                );
            }
            Kind::Custom if id == "palette" => {
                let palette = row().key(id).flex_wrap().gap(lm.space_8()).children(
                    PALETTE.iter().zip(0_u8..).map(|(&key, index)| {
                        let v = self
                            .terminal
                            .options
                            .palette
                            .get(&index)
                            .map_or_else(String::new, |rgb| format!("#{rgb:06x}"));
                        row()
                            .center_y()
                            .gap(lm.space_4())
                            .child(
                                text(index.to_string())
                                    .w(lm.space_18())
                                    .color(k.c.text_muted)
                                    .font(layout.ty.body),
                            )
                            .child(chip(layout, &v))
                            .child(
                                edit(self, k, key, &format!("{name} {index}"), v)
                                    .w(m.settings_color()),
                            )
                    }),
                );
                field.error = PALETTE
                    .iter()
                    .find_map(|key| form.errors.get(key))
                    .map(String::as_str);
                return field.row(layout, palette, true);
            }
            Kind::Custom
                if matches!(id, "window-padding-x" | "window-padding-y" | "quick-size") =>
            {
                let pair = match id {
                    "quick-size" => [
                        ("quick-width", tr!("Width")),
                        ("quick-height", tr!("Height")),
                    ],
                    "window-padding-x" => [
                        ("padding-left", tr!("Left")),
                        ("padding-right", tr!("Right")),
                    ],
                    _ => [
                        ("padding-top", tr!("Top")),
                        ("padding-bottom", tr!("Bottom")),
                    ],
                };
                let mut sliders = col().key(id).gap(lm.space_8());
                for (key, label) in pair {
                    let Control(Kind::Slider(range, unit), val, _) =
                        binding(key, &self.settings, &self.terminal)
                    else {
                        continue;
                    };
                    let slider = self.slider(
                        k,
                        key,
                        &translate(catalog::control_label(key).unwrap_or(key)),
                        range,
                        unit,
                        &val,
                    );
                    sliders.push_child(
                        group()
                            .child(
                                text(label)
                                    .w(lm.settings_axis())
                                    .color(k.c.text_base)
                                    .font(k.ty.body),
                            )
                            .child(slider),
                    );
                }
                if id == "quick-size" {
                    sliders.push_child(row().child(reset_button(k, id, &name)));
                }
                sliders
            }
            Kind::Toggle => {
                let checked = v == "true";
                toggle(k, name.clone(), checked, field.state)
                    .key(id)
                    .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                        save(d, id, (!checked).to_string(), tx);
                    })
            }
            Kind::Select(items) if s.category == Category::Terminal => {
                select(k, id, &name, items, &v)
            }
            Kind::Select(items) => {
                let names: Vec<_> = items.iter().map(|p| translate(p.1)).collect();
                let labels: Vec<_> = names.iter().map(AsRef::as_ref).collect();
                let selected = items.iter().position(|p| p.0 == v).unwrap_or_default();
                let no_images = id == "composer-images"
                    && self
                        .capabilities
                        .unsupported(Feature::ClipboardImages)
                        .is_some();
                segmented_row(
                    k,
                    name.clone(),
                    &labels,
                    selected,
                    move |d: &mut Desktop, i, tx| {
                        if !no_images || i != 0 {
                            save(d, id, items[i].0.into(), tx);
                            if id == "interface-size" {
                                tx.scroll_into_view(id);
                            }
                        }
                    },
                )
                .key(id)
            }
            Kind::Text => edit(self, k, id, &name, v),
            Kind::Font => {
                let font = select(k, id, &name, &[], &v);
                if id == "font-family" {
                    font
                } else {
                    group().child(font).child(reset("Use Default"))
                }
            }
            Kind::Color => group()
                .child(chip(layout, &v))
                .child(edit(self, k, id, &name, v.clone()))
                .child(reset("Use Theme")),
            Kind::Slider(range, unit) => {
                let slider = self.slider(k, id, &name, range, unit, &v);
                if id == "quick-blur" {
                    group().child(slider).child(reset_button(
                        k,
                        "quick-appearance",
                        &tr!("Appearance"),
                    ))
                } else {
                    slider
                }
            }
            Kind::List => {
                let (action, items) = match id {
                    "file-rules" => (
                        custom(tr!("Add Rule").into_owned()),
                        self.settings
                            .openers
                            .file_rules
                            .iter()
                            .map(|r| r.pattern.clone())
                            .collect(),
                    ),
                    "file-registrations" => (col().key(id), Vec::new()),
                    "font-fallbacks" => (
                        custom(tr!("Add Font").into_owned()),
                        self.terminal
                            .font_families
                            .iter()
                            .skip(1)
                            .cloned()
                            .collect(),
                    ),
                    _ => (custom(tr!("Add").into_owned()), Vec::new()),
                };
                let mut rows = col();
                if items.is_empty() && id.starts_with("file-") {
                    let note = if id == "file-rules" {
                        tr!(
                            "No custom rules. Matching extensions open automatically; overlaps show a chooser. Unmatched local files go to the file manager."
                        )
                    } else {
                        tr!("No enabled extensions register file types.")
                    };
                    rows.push_child(text(note).font(k.ty.body).wrap().color(k.c.text_muted));
                }
                let rows = rows.children(
                    items
                        .into_iter()
                        .map(|label| text(label).font(k.ty.body).color(k.c.text_base)),
                );
                return field.list_row(layout, action, form.compact, Some(rows));
            }
            Kind::Custom => custom(name.to_string()),
        };
        let row = field.row(layout, control, form.compact);
        let note = match id {
            "quick-enabled" if !self.settings.quick_terminal.enabled => Some(tr!(
                "The Quick Terminal shortcut listener and shell are off. Your shortcut, size, and appearance settings are preserved."
            )),
            "composer-images" => self
                .capabilities
                .reason(Feature::ClipboardImages)
                .map(|reason| tr!("%@ Images are sent as inline file paths.", reason)),
            _ => None,
        };
        if let Some(note) = note {
            col().child(row).child(
                text(note)
                    .font(k.caption())
                    .wrap()
                    .color(k.c.text_muted)
                    .py(m.space_16()),
            )
        } else {
            row
        }
    }

    fn slider(
        &self,
        k: &Kit,
        id: Key,
        name: &str,
        mut range: muxy_ui_next::NumberRange,
        unit: Key,
        v: &str,
    ) -> El {
        let m = k.ext::<Metrics>();
        let lm = m.times(1. / 1.15);
        let form = &self.preferences;
        let group = || row().center_y().gap(lm.space_8());
        let adjusting = id.starts_with("adjust-");
        let value = form
            .drag
            .as_ref()
            .filter(|(key, _)| *key == id)
            .map_or(v, |p| p.1.as_str())
            .trim_end_matches('%')
            .parse::<f64>()
            .unwrap_or_default();
        range.min = range.min.min(value);
        range.max = range.max.max(value);
        let terminal = id.starts_with("padding-")
            || catalog::setting(id).is_some_and(|s| s.category == Category::Terminal);
        let change = move |d: &mut Desktop, v: f64, done, tx: &mut Tx| {
            if d.model.state.settings_tab().is_none() {
                return;
            }
            let value = if adjusting {
                format!("{v}{unit}")
            } else {
                v.to_string()
            };
            if done {
                return save(d, id, value, tx);
            }
            let model = &mut d.model;
            let form = &mut model.preferences;
            form.drag = Some((id, value.clone()));
            if terminal {
                form.preview
                    .get_or_insert_with(|| Box::new(model.terminal.clone()));
                let _ = model.terminal.set_preference(id, &value);
            }
        };
        if matches!(id, "width" | "height") {
            let new = move || NumberFieldState::new(Some(value));
            range
                .slider_field(
                    k,
                    id,
                    name,
                    form.numbers.get(id).unwrap_or(&new()),
                    move |d: &mut Desktop| {
                        d.model.preferences.numbers.entry(id).or_insert_with(new)
                    },
                    change,
                )
                .w(m.slider_width() + lm.space_8() + m.number_width())
        } else {
            let slider_key = format!("{id}-slider");
            let mut slider = group()
                .child(range.slider(
                    k,
                    if adjusting { &slider_key } else { id },
                    name,
                    value,
                    change,
                ))
                .child(
                    text(format!("{value}{unit}"))
                        .font(k.ty.body)
                        .color(k.c.text_base)
                        .w(lm.settings_value()),
                );
            if adjusting {
                slider.push_child(select(
                    k,
                    id,
                    &tr!("%@ unit", &name),
                    &[("pixels", "Pixels"), ("percent", "Percent")],
                    if unit == "%" { "percent" } else { "pixels" },
                ));
            }
            slider
        }
    }
}
fn reset_button(k: &Kit, id: Key, name: &str) -> El {
    Button::new(ButtonKind::Secondary, tr!("Reset"))
        .build(k)
        .label(tr!("Reset %@", name))
        .key(format!("reset-{id}"))
        .on_press(move |d: &mut Desktop, tx: &mut Tx| save(d, id, String::new(), tx))
}
const PALETTE: [&str; 16] = [
    "palette-0",
    "palette-1",
    "palette-2",
    "palette-3",
    "palette-4",
    "palette-5",
    "palette-6",
    "palette-7",
    "palette-8",
    "palette-9",
    "palette-10",
    "palette-11",
    "palette-12",
    "palette-13",
    "palette-14",
    "palette-15",
];
