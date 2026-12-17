use super::super::font_picker::FontPicker;
use super::bindings::{Choices, Control, Kind, binding};
use super::{
    Category, Desktop, El, Key, Kit, Metrics, Msg, S, Setting, TextEdit, TextInput, Tx, catalog,
    col, dispatch, row, text, tr, translate,
};
use muxy_core::capability::Feature;
use muxy_ui_next::{
    Button, ButtonKind, Field, NumberFieldState, OverlayStack, Picker, PickerEvent, PickerFilter,
    PickerLayout, PickerRow, PickerState, Placement, Popover, State, segmented, toggle,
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
    dismiss(d, tx);
    save(d, id, v, tx);
}

fn dismiss(d: &mut Desktop, tx: &mut Tx) {
    if let Some(id) = d.model.preferences.popup.take() {
        tx.focus(id, false);
    }
    d.model.preferences.font = None;
}

fn select(k: &Kit, id: Key, name: &str, items: Choices, selected: &str) -> El {
    let label = items
        .iter()
        .find(|p| p.0 == selected)
        .map_or(selected, |p| p.1);
    let value = selected.to_owned();
    Button::new(
        ButtonKind::Secondary,
        if label.is_empty() {
            tr!("Default")
        } else {
            translate(label)
        },
    )
    .icon(super::Icon::ChevronsUpDown)
    .build(k)
    .key(id)
    .label(name)
    .on_press(move |d: &mut Desktop, tx: &mut Tx| {
        let f = &mut d.model.preferences;
        f.popup = Some(id);
        if items.is_empty() {
            f.font = Some(FontPicker::new(id, &value));
            tx.focus_when_shown("font-browser-query", false);
        } else {
            let rows = items
                .iter()
                .map(|(key, label)| {
                    let mut r = PickerRow::new(format!("v-{key}"), translate(label));
                    r.current = *key == value;
                    r
                })
                .collect();
            f.choices = PickerState::new(PickerFilter::Substring, rows);
            tx.focus_when_shown("setting-choice-query", false);
        }
    })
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
                        choose(d, id, item.id[2..].to_owned(), tx);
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
        let group = || row().center_y().gap(m.space_8());
        let custom = |label: String| {
            Button::new(ButtonKind::Secondary, label.clone())
                .build(k)
                .key(id)
                .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                    dispatch(d, Msg::Route(label.clone()), tx);
                })
        };
        let control = match kind {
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
                segmented(
                    k,
                    name.clone(),
                    &labels,
                    Some(selected),
                    field.state,
                    move |d: &mut Desktop, i, tx| {
                        if !no_images || i != 0 {
                            save(d, id, items[i].0.into(), tx);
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
            Kind::Color => {
                let mut chip = row()
                    .size(m.icon_md(), m.icon_md())
                    .radius(m.space_3())
                    .border(m.stroke(), k.c.border_base);
                if let Ok(rgb) = u32::from_str_radix(v.trim_start_matches('#'), 16) {
                    chip = chip.fill(rune::Color::srgb(rgb));
                }
                group()
                    .child(chip)
                    .child(edit(self, k, id, &name, v.clone()))
                    .child(reset("Reset"))
            }
            Kind::Slider(mut range, unit) => {
                let adjusting = id.starts_with("adjust-");
                let value = form
                    .drag
                    .as_ref()
                    .filter(|(key, _)| *key == id)
                    .map_or(v.as_str(), |p| p.1.as_str())
                    .trim_end_matches('%')
                    .parse::<f64>()
                    .unwrap_or_default();
                range.min = range.min.min(value);
                range.max = range.max.max(value);
                let terminal = s.category == Category::Terminal;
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
                            &name,
                            form.numbers.get(id).unwrap_or(&new()),
                            move |d: &mut Desktop| {
                                d.model.preferences.numbers.entry(id).or_insert_with(new)
                            },
                            change,
                        )
                        .w(m.slider_width() + m.space_8() + m.number_width())
                } else {
                    let slider_key = format!("{id}-slider");
                    let mut slider = group()
                        .child(range.slider(
                            k,
                            if adjusting { &slider_key } else { id },
                            &name,
                            value,
                            change,
                        ))
                        .child(
                            text(format!("{value}{unit}"))
                                .font(k.ty.body)
                                .color(k.c.text_base)
                                .w(m.settings_value()),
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
        field.row(layout, control, form.compact)
    }
}
