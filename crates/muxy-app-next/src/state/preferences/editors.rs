use super::{
    Category, Change, Desktop, El, Key, Kit, Metrics, Msg, S, Session, TextEdit, TextInput, Tx,
    catalog, col, dispatch, fields, row, searchable, section, text, tr, tr_key, translate,
};
use muxy_app_core::{
    opener::FileRule,
    settings::{CustomCommand, FontMap, KeyChord, TerminalEdit},
};
use muxy_ui_next::{Button, ButtonKind, Field, PickerRow, ShortcutRecorder, State};
const MAP: Key = "font-codepoint-map";
const BIND: Key = "terminal-keybindings";
const FILE: Key = "file-rules";
const CMD: Key = "commands";
const QUICK: Key = "quick-shortcut";
const KEY: Key = "keybind-chord";
const ACTIONS: [(&str, &str); 17] = [
    ("text", tr_key!("Send text")),
    ("esc", tr_key!("Send Escape sequence")),
    ("csi", tr_key!("Send CSI sequence")),
    ("copy_to_clipboard", tr_key!("Copy")),
    ("paste_from_clipboard", tr_key!("Paste")),
    ("select_all", tr_key!("Select all")),
    ("clear_screen", tr_key!("Clear screen")),
    ("scroll_to_top", tr_key!("Scroll to top")),
    ("scroll_to_bottom", tr_key!("Scroll to bottom")),
    ("scroll_page_up", tr_key!("Scroll page up")),
    ("scroll_page_down", tr_key!("Scroll page down")),
    ("increase_font_size", tr_key!("Increase font size")),
    ("decrease_font_size", tr_key!("Decrease font size")),
    ("reset_font_size", tr_key!("Reset font size")),
    ("reload_config", tr_key!("Reload terminal settings")),
    ("ignore", tr_key!("Ignore key")),
    ("unbind", tr_key!("Remove built-in binding")),
];
fn takes_parameter(action: &str) -> bool {
    matches!(
        action,
        "text" | "esc" | "csi" | "increase_font_size" | "decrease_font_size"
    )
}

pub(super) fn button(
    k: &Kit,
    key: impl Into<String>,
    label: impl Into<String>,
    enabled: bool,
) -> El {
    Button::new(ButtonKind::Secondary, label)
        .state(if enabled {
            State::Rest
        } else {
            State::Disabled
        })
        .build(k)
        .key(key.into())
}

fn change(d: &mut Desktop, id: Key, c: Change, tx: &mut Tx) {
    dispatch(d, Msg::Modify(id, Box::new(c)), tx);
}

pub(super) fn line(k: &Kit, compact: bool) -> impl Fn(&str, Option<&str>, El) -> El + '_ {
    move |name, help, buttons| {
        Field {
            help,
            ..Field::new(name)
        }
        .row(k, buttons, compact)
    }
}

pub(super) fn group(k: &Kit) -> El {
    row()
        .center_y()
        .gap(k.ext::<Metrics>().space_6())
        .flex_wrap()
}

pub(super) fn note(k: &Kit, value: impl Into<String>) -> El {
    text(value.into())
        .font(k.ext::<Metrics>().form_text(k.caption()))
        .color(k.c.text_muted)
        .wrap()
        .py(k.ext::<Metrics>().space_16())
}

pub(super) fn pick(d: &mut Desktop, id: Key, value: String, tx: &mut Tx) {
    if id == "font-fallbacks" {
        let mut names = d.model.fallbacks();
        if !names.contains(&value) {
            names.push(value);
            change(d, id, Change::Terminal(TerminalEdit::Fallbacks(names)), tx);
        }
    } else if let Some(editor) = &mut d.model.preferences.editor {
        editor.choice = value;
    }
}

#[derive(Default, Clone)]
pub(super) struct Editor {
    pub(super) id: Key,
    original: Option<String>,
    map: Option<FontMap>,
    choice: String,
    first: String,
    second: String,
}

impl Session {
    fn editing(&self, id: Key) -> bool {
        self.editor.as_ref().is_some_and(|e| e.id == id)
    }
}

impl Editor {
    pub(super) fn terminal(&self) -> bool {
        matches!(self.id, MAP | BIND)
    }
    fn add(k: &Kit, id: Key, label: impl Into<String>, choice: Key, enabled: bool) -> El {
        button(k, id, label, enabled).on_press(move |d: &mut Desktop, tx: &mut Tx| {
            Self {
                id,
                choice: choice.into(),
                ..Self::default()
            }
            .start(d, tx);
        })
    }

    fn actions(self, k: &Kit, key: &str, label: &str, enabled: bool) -> El {
        let id = self.id;
        let edit = self.clone();
        let mut buttons = group(k).child(
            button(k, format!("edit-{key}"), tr!("Edit"), enabled)
                .label(tr!("Edit %@", label))
                .on_press(move |d: &mut Desktop, tx: &mut Tx| edit.clone().start(d, tx)),
        );
        if id != FILE {
            buttons.push_child(
                button(k, format!("delete-{key}"), tr!("Delete"), enabled)
                    .label(tr!("Delete %@", label))
                    .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                        change(d, id, self.update(&d.model.preferences, true), tx);
                    }),
            );
        }
        buttons
    }
    fn start(mut self, d: &mut Desktop, tx: &mut Tx) {
        let f = &mut d.model.preferences;
        f.recorder = ShortcutRecorder::default();
        let key = match self.id {
            CMD => {
                f.show(Category::Commands, None);
                f.edits.insert("command-text", TextEdit::new(&self.second));
                "command-name"
            }
            FILE => "file-pattern",
            MAP => "codepoint-range",
            _ => {
                f.edits
                    .insert("keybind-parameter", TextEdit::new(&self.second));
                if self.first.is_empty() {
                    f.recording = KEY.into();
                    f.recorder.begin();
                }
                KEY
            }
        };
        if key != KEY {
            f.edits.insert(key, TextEdit::new(&self.first));
        }
        if self.id == CMD && self.original.is_none() {
            self.original = Some(CustomCommand::new(String::new(), String::new()).id);
        }
        f.errors.remove(self.id);
        f.editor = Some(self);
        tx.focus_when_shown(key, false);
        tx.scroll_into_view(key);
    }
    fn update(&self, f: &Session, remove: bool) -> Change {
        let draft = |key: Key| f.edits.get(key).map(|v| v.text.clone()).unwrap_or_default();
        let previous = self.original.clone();
        match self.id {
            FILE => Change::Rule(
                previous,
                FileRule {
                    pattern: draft("file-pattern"),
                    opener: self.choice.clone(),
                },
            ),
            CMD => Change::Command(
                CustomCommand {
                    id: previous.unwrap_or_default(),
                    name: draft("command-name").trim().into(),
                    command: draft("command-text").trim().into(),
                },
                remove,
            ),
            MAP => Change::Terminal(TerminalEdit::CodepointMap {
                previous: self.map.clone(),
                map: (!remove).then(|| (draft("codepoint-range"), self.choice.clone())),
            }),
            _ => {
                let param = draft("keybind-parameter");
                let action = match self.choice.as_str() {
                    "esc" => format!("text:\\e{param}"),
                    "csi" => format!("text:\\e[{param}"),
                    v if takes_parameter(v) => format!("{v}:{param}"),
                    v => v.into(),
                };
                Change::Terminal(TerminalEdit::Binding {
                    previous: previous.and_then(|v| v.parse().ok()),
                    binding: if remove {
                        None
                    } else {
                        self.first.parse().ok().map(|key| (key, action))
                    },
                })
            }
        }
    }
}

fn save(d: &mut Desktop, tx: &mut Tx) {
    let f = &mut d.model.preferences;
    if let Some(e) = &f.editor {
        let id = e.id;
        if id == BIND && e.first.parse::<KeyChord>().is_err() {
            f.errors.insert(id, tr!("Record a key first.").into_owned());
            return;
        }
        let c = e.update(f, false);
        change(d, id, c, tx);
    }
}

impl S {
    fn fallbacks(&self) -> Vec<String> {
        self.terminal
            .font_families
            .get(1..)
            .unwrap_or_default()
            .to_vec()
    }
    fn opener_options(&self) -> Vec<PickerRow> {
        let mut rows = vec![
            PickerRow::new("ask", tr!("Always ask")),
            PickerRow::new(
                "system.finder",
                translate(muxy_desktop_core::opener::FILE_MANAGER),
            ),
        ];
        rows.extend(
            self.file_handlers()
                .into_iter()
                .map(|h| PickerRow::new(h.id, h.title)),
        );
        rows
    }

    fn edit_form(&self, id: Key, l: &Kit, k: &Kit) -> Option<El> {
        let f = &self.preferences;
        let e = f.editor.as_ref().filter(|e| e.id == id)?;
        let row = line(l, f.compact);
        let plain = |el: El| {
            el.border(0., l.c.border_base)
                .pb(l.ext::<Metrics>().space_22())
        };
        let field = |key: Key, help: Option<&str>| {
            let name = translate(catalog::control_label(key).unwrap_or(key));
            let input = TextInput::new(key, &f.edits[key], move |d: &mut Desktop| {
                d.model.preferences.edits.entry(key).or_default()
            })
            .label(name.as_ref())
            .on_submit(save)
            .build(k)
            .w(k.ext::<Metrics>().settings_field());
            plain(row(&name, help, input))
        };
        let pick = |key: Key, label: Key, rows| {
            let name = translate(label);
            let control = fields::dropdown(k, key, &name, rows, &e.choice);
            plain(row(&name, None, control))
        };
        let body = match id {
            CMD => col().child(field("command-name", None)).child(field(
                "command-text",
                Some(&tr!(
                    "A single-line shell command, such as cargo test or npm run dev."
                )),
            )),
            FILE => col()
                .child(field(
                    "file-pattern",
                    Some(&tr!("Examples: *.md, *.tar.gz, Dockerfile, or docs/*.txt.")),
                ))
                .child(pick(
                    "file-opener",
                    tr_key!("Open with"),
                    self.opener_options(),
                )),
            MAP => col()
                .child(field(
                    "codepoint-range",
                    Some(&tr!("A Unicode range, such as U+E000-U+F8FF.")),
                ))
                .child(pick("codepoint-font", tr_key!("Font"), vec![])),
            _ => {
                let key = tr!("Key");
                let mut body = col()
                    .child(plain(row(&key, None, self.record(k, KEY, &key, &e.first))))
                    .child(pick(
                        "keybind-action",
                        tr_key!("Action"),
                        ACTIONS
                            .iter()
                            .map(|(key, label)| PickerRow::new(*key, translate(label)))
                            .collect(),
                    ));
                if takes_parameter(&e.choice) {
                    let hint = if e.choice.ends_with("font_size") {
                        tr!("Points to change the font size by, such as 1.")
                    } else {
                        tr!(
                            "Text to send. Write special keys as escapes, such as \\e for Escape or \\x01 for Control-A."
                        )
                    };
                    body.push_child(field("keybind-parameter", Some(&hint)));
                }
                body
            }
        };
        let actions = group(l)
            .child(button(k, format!("save-{id}"), tr!("Save"), true).on_press(save))
            .child(
                button(k, format!("cancel-{id}"), tr!("Cancel"), true).on_press(
                    move |d: &mut Desktop, tx: &mut Tx| {
                        let f = &mut d.model.preferences;
                        f.editor = None;
                        f.recorder = ShortcutRecorder::default();
                        f.errors.remove(id);
                        tx.focus(id, false);
                    },
                ),
            );
        Some(body.key(format!("editor-{id}")).child(actions))
    }

    fn move_buttons(&self, k: &Kit, id: Key, index: usize, name: &str) -> El {
        let fonts = id == "font-fallbacks";
        let count = if fonts {
            self.terminal.font_families.len().saturating_sub(1)
        } else {
            self.settings.openers.file_rules.len()
        };
        let mut buttons = group(k);
        for (by, label, enabled) in [
            (-1, tr!("Move Up"), index > 0),
            (1, tr!("Move Down"), index + 1 < count),
            (0, tr!("Remove"), true),
        ] {
            let item = name.to_owned();
            let title = if fonts && by != 0 {
                if by < 0 { "↑".into() } else { "↓".into() }
            } else {
                label.clone()
            };
            buttons.push_child(
                button(
                    k,
                    format!("{id}-{index}-{by}"),
                    title,
                    enabled && !self.preferences.editing(id),
                )
                .label(tr!("%@: %@", name, &label))
                .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                    let c = if fonts {
                        let mut names = d.model.fallbacks();
                        if names.get(index) != Some(&item) {
                            return;
                        }
                        if by == 0 {
                            names.remove(index);
                        } else if let Some(j) =
                            index.checked_add_signed(by).filter(|j| *j < names.len())
                        {
                            names.swap(index, j);
                        }
                        Change::Terminal(TerminalEdit::Fallbacks(names))
                    } else {
                        Change::Move(item.clone(), by)
                    };
                    change(d, id, c, tx);
                }),
            );
        }
        buttons
    }

    #[allow(
        clippy::too_many_lines,
        reason = "Catalog list controls share editing and ordering actions"
    )]
    pub(super) fn list_setting(&self, id: Key, field: Field<'_>, layout: &Kit, k: &Kit) -> El {
        let f = &self.preferences;
        let enabled = !f.editing(id);
        let line = line(layout, f.compact);
        let mut rows = Vec::new();
        let item = |title: String, buttons| {
            group(layout)
                .child(
                    text(title)
                        .font(k.ty.body)
                        .color(k.c.text_base)
                        .grow(1.)
                        .shrink()
                        .wrap(),
                )
                .child(buttons)
        };
        let empty = Editor {
            id,
            ..Editor::default()
        };
        let actions =
            |i, label: &str, e: Editor| e.actions(k, &format!("{id}-{i}"), label, enabled);
        let stroke = layout.ext::<Metrics>().stroke();
        let files = |header: El, rows: Vec<El>| {
            col()
                .child(header.border(0., layout.c.border_base))
                .children(rows)
                .border_sides([0., 0., stroke, 0.], layout.c.border_base)
        };
        let (add, choice) = match id {
            "font-fallbacks" => {
                for (i, font) in self.fallbacks().into_iter().enumerate() {
                    rows.push(item(font.clone(), self.move_buttons(k, id, i, &font)));
                }
                return field.list_row(
                    layout,
                    fields::select(k, id, field.label, &[], ""),
                    f.compact,
                    (!rows.is_empty())
                        .then(|| col().gap(layout.ext::<Metrics>().space_6()).children(rows)),
                );
            }
            "file-registrations" => {
                for h in self.file_handlers() {
                    let patterns = if h.patterns.is_empty() {
                        tr!("Custom rules only").into_owned()
                    } else {
                        h.patterns.join(", ")
                    };
                    rows.push(line(&h.title, Some(&patterns), row()));
                }
                if rows.is_empty() {
                    rows.push(note(k, tr!("No enabled extensions register file types.")));
                }
                return files(field.row(layout, row().key(id), f.compact), rows);
            }
            FILE => {
                let options = self.opener_options();
                for (i, r) in self.settings.openers.file_rules.iter().enumerate() {
                    let e = Editor {
                        original: Some(r.pattern.clone()),
                        first: r.pattern.clone(),
                        choice: r.opener.clone(),
                        ..empty.clone()
                    };
                    let opener = options.iter().find(|o| o.id == r.opener).map_or_else(
                        || tr!("%@ (unavailable)", &r.opener).into_owned(),
                        |o| o.title.clone(),
                    );
                    let buttons = self
                        .move_buttons(k, id, i, &r.pattern)
                        .child(actions(i, &r.pattern, e));
                    rows.push(line(&r.pattern, Some(&opener), buttons));
                }
                if rows.is_empty() {
                    rows.push(note(k,tr!("No custom rules. Matching extensions open automatically; overlaps show a chooser. Unmatched local files go to the file manager.")));
                }
                (tr!("Add Rule"), "ask")
            }
            MAP => {
                for (i, map) in self.terminal.font.codepoints.iter().enumerate() {
                    let first = if map.start == map.end {
                        format!("U+{:04X}", map.start)
                    } else {
                        format!("U+{:04X}-U+{:04X}", map.start, map.end)
                    };
                    let label = format!("{first} → {}", map.family);
                    let e = Editor {
                        first,
                        choice: map.family.clone(),
                        map: Some(map.clone()),
                        ..empty.clone()
                    };
                    rows.push(item(label.clone(), actions(i, &label, e)));
                }
                (tr!("Add Map"), "")
            }
            _ => {
                for (i, (key, action)) in self.terminal.keybindings.bindings.iter().enumerate() {
                    let v = action.to_string();
                    let (kind, param) = v.split_once(':').unwrap_or((&v, ""));
                    let title = ACTIONS
                        .iter()
                        .find(|a| a.0 == kind)
                        .map_or_else(|| kind.into(), |a| translate(a.1));
                    let label = format!("{key}  ·  {title}{}", &v[kind.len()..]);
                    let e = Editor {
                        original: Some(key.to_string()),
                        first: key.to_string(),
                        choice: kind.into(),
                        second: param.into(),
                        ..empty.clone()
                    };
                    rows.push(item(label.clone(), actions(i, &label, e)));
                }
                if rows.is_empty() && !f.editing(id) {
                    rows.push(note(k, tr!("No custom key bindings yet.")));
                }
                (tr!("Add Binding"), "text")
            }
        };
        let add = Editor::add(k, id, add, choice, enabled);
        let form = self.edit_form(id, layout, k);
        if id == FILE {
            return files(
                field.row(layout, add, f.compact),
                form.into_iter().chain(rows).collect(),
            );
        }
        rows.extend(form);
        field.list_row(
            layout,
            add,
            f.compact,
            (!rows.is_empty()).then(|| col().gap(layout.ext::<Metrics>().space_6()).children(rows)),
        )
    }
}

pub(super) fn matches(q: &str, cat: Category, label: &str) -> bool {
    let hay = format!("{} {}", searchable(cat.label()), searchable(label));
    q.split_whitespace().all(|word| hay.contains(word))
}

impl S {
    pub(super) fn setting_target(&self) -> Option<(Category, Option<Key>, String)> {
        let f = &self.preferences;
        let q = f.search.text.trim().to_lowercase();
        for &cat in Category::ALL {
            if let Some(s) = cat.items().find(|s| f.matches(s) && self.applicable(s.id)) {
                return Some((cat, Some(s.section), s.id.into()));
            }
            let hit = |s: &str| matches(&q, cat, s);
            let id = match cat {
                Category::Keyboard => muxy_core::shortcuts::ALL
                    .iter()
                    .find(|s| hit(&s.label()))
                    .map(|s| s.id.into())
                    .or_else(|| {
                        self.extension_keys()
                            .find(|(_, o, t, _)| hit(&format!("{o} {t}")))
                            .map(|v| v.0)
                    }),
                Category::Commands if hit("Custom commands shell terminal shortcuts") => {
                    Some(CMD.into())
                }
                Category::Commands => self
                    .settings
                    .commands
                    .iter()
                    .find(|c| hit(&format!("Custom commands {} {}", c.name, c.command)))
                    .map(CustomCommand::shortcut_id),
                _ => self.page_hits(cat, &q).next().map(|(id, _)| id.to_owned()),
            };
            if let Some(id) = id {
                return Some((cat, None, id));
            }
        }
        None
    }
    fn record(&self, k: &Kit, id: &str, name: &str, value: &str) -> El {
        let f = &self.preferences;
        let active = f.recording == id && f.recorder.recording();
        let label = match id {
            QUICK if active => tr!("Cancel Recording"),
            QUICK => tr!("Record Shortcut…"),
            KEY if active => tr!("Press a key…"),
            _ if active => tr!("Press a shortcut…"),
            _ if !value.is_empty() => value.into(),
            KEY => tr!("Record Key"),
            _ if id.starts_with("command.") => tr!("Record shortcut"),
            _ => tr!("Not assigned"),
        };
        let trigger = button(k, id, label.as_ref(), true)
            .label(tr!("%@: %@", name, &label))
            .tab_always(true)
            .press_on_return();
        let target = id.to_owned();
        let key = target.clone();
        ShortcutRecorder::listen(
            trigger,
            move |d: &mut Desktop| {
                let f = &mut d.model.preferences;
                if f.recording != target {
                    f.recording.clone_from(&target);
                    f.recorder = ShortcutRecorder::default();
                }
                &mut f.recorder
            },
            move |d, v, tx| {
                if key == KEY {
                    if let Some(e) = &mut d.model.preferences.editor {
                        e.first = v;
                    }
                } else {
                    change(
                        d,
                        if key == QUICK { QUICK } else { "shortcut" },
                        Change::Shortcut(key.clone(), Some(v)),
                        tx,
                    );
                }
            },
        )
        .on_focus_within_change(|d: &mut Desktop, inside, _| {
            if !inside {
                d.model.preferences.recorder = ShortcutRecorder::default();
            }
        })
    }

    pub(super) fn quick_record(&self, k: &Kit, l: &Kit) -> El {
        let q = &self.settings.quick_terminal;
        let combo = q.shortcut.key_combo();
        let mut clear = button(k, "quick-unassigned", tr!("No Shortcut"), true).on_press(
            |d: &mut Desktop, tx: &mut Tx| {
                change(d, QUICK, Change::Shortcut(QUICK.into(), None), tx);
            },
        );
        if combo.is_none() {
            clear = clear.border(l.ext::<Metrics>().stroke(), l.c.bg_accent);
        }
        let status = if let Some(e) = &self.quick.error {
            e.clone().into()
        } else if q.enabled {
            combo.map_or_else(|| tr!("No shortcut assigned"), |c| c.display().into())
        } else {
            tr!("Disabled")
        };
        let record = self.record(k, QUICK, &tr!("Open Quick Terminal"), "");
        col()
            .gap(l.ext::<Metrics>().space_8())
            .child(group(l).child(clear).child(record))
            .child(note(k, status))
    }

    pub(crate) fn extension_keys(
        &self,
    ) -> impl Iterator<Item = (String, &str, &str, Option<String>)> {
        let map = &self.settings.keymap;
        self.extensions.active().flat_map(move |e| {
            e.manifest.commands.iter().filter_map(move |c| {
                let id = format!("extension.{}.{}", e.name, c.id);
                let default = self.host.keys.get(&id).or(c.default_shortcut.as_ref())?;
                let value = if map.unassigned(&id) {
                    None
                } else {
                    map.binding(&id)
                        .cloned()
                        .or_else(|| default.to_lowercase().replace('+', "-").parse().ok())
                        .map(String::from)
                };
                Some((id, e.name.as_str(), c.title.as_str(), value))
            })
        })
    }

    #[allow(
        clippy::too_many_lines,
        reason = "Shared shortcut rows for built-in, extension and custom commands"
    )]
    pub(super) fn dynamic(&self, cat: Category, l: &Kit, k: &Kit) -> Option<El> {
        let f = &self.preferences;
        let q = f.search.text.trim().to_lowercase();
        if q.is_empty() && f.category != cat {
            return None;
        }
        if !matches!(cat, Category::Commands | Category::Keyboard) {
            return self.page(cat, l, k, &q);
        }
        let matches = |label: &str| matches(&q, cat, label);
        let binding = |id: &str| {
            self.settings
                .keymap
                .binding(id)
                .map_or("", KeyChord::as_str)
        };
        let reset = |id: String, unassign: bool, enabled: bool| {
            let label = if unassign || id.starts_with("command.") {
                tr!("Unassign")
            } else {
                tr!("Reset")
            };
            button(k, format!("reset-{id}-{unassign}"), label, enabled).on_press(
                move |d: &mut Desktop, tx: &mut Tx| {
                    change(
                        d,
                        "shortcut",
                        Change::Shortcut(id.clone(), unassign.then(String::new)),
                        tx,
                    );
                },
            )
        };
        let line = line(l, f.compact);
        let mut body = col().w_full();
        let mut found = false;
        if cat == Category::Keyboard {
            let mut rows = col().w_full().child(note(k,tr!("Click a shortcut to record it. Escape cancels. Conflicts in the same context must be resolved first.")));
            for s in muxy_core::shortcuts::ALL {
                let label = s.label();
                if !matches(&label) {
                    continue;
                }
                found = true;
                let name = translate(&label);
                let desc = s
                    .feature()
                    .and_then(|v| self.capabilities.reason(v))
                    .or_else(|| s.description().map(translate));
                let buttons = group(l)
                    .child(self.record(k, s.id, &name, binding(s.id)))
                    .child(reset(s.id.into(), false, true));
                rows.push_child(line(&name, desc.as_deref(), buttons));
            }
            body.push_child(section(l, &tr!("Shortcuts"), rows));
            let mut last = "";
            for (id, owner, title, value) in self.extension_keys() {
                if !matches(&format!("{owner} {title}")) {
                    continue;
                }
                found = true;
                if last != owner {
                    last = owner;
                    body.push_child(section(l, owner, col()));
                }
                let buttons = group(l)
                    .child(self.record(k, &id, title, value.as_deref().unwrap_or_default()))
                    .child(reset(id.clone(), false, true))
                    .child(reset(id, true, true));
                body.push_child(Field::new(title).row(l, buttons, f.compact));
            }
        } else {
            let enabled = !f.editing(CMD);
            body = body.gap(l.ext::<Metrics>().space_8());
            found = matches("Custom commands shell terminal shortcuts");
            let add = Editor::add(k, CMD, tr!("Add Command"), "", enabled);
            body.push_child(note(k,tr!("Run a saved shell command in a new tab in the selected project. Assign a direct shortcut or find it in the command palette.")));
            body.push_child(row().child(add));
            if let Some(form) = self.edit_form(CMD, l, k) {
                body.push_child(form);
            } else if self.settings.commands.is_empty() {
                body.push_child(note(k, tr!("No custom commands yet.")));
            }
            if let Some(error) = f.errors.get(CMD) {
                body.push_child(note(k, error).role("alert").color(k.c.danger.fg));
            }
            for c in &self.settings.commands {
                if !matches(&format!("Custom commands {} {}", c.name, c.command)) {
                    continue;
                }
                found = true;
                let id = c.shortcut_id();
                let edit = Editor {
                    id: CMD,
                    original: Some(c.id.clone()),
                    first: c.name.clone(),
                    second: c.command.clone(),
                    ..Editor::default()
                };
                let assigned = binding(&id);
                let buttons = group(l)
                    .child(self.record(k, &id, &c.name, assigned))
                    .child(reset(id.clone(), false, enabled && !assigned.is_empty()))
                    .child(edit.actions(k, &id, &c.name, enabled));
                body.push_child(line(&c.name, Some(&c.command), buttons));
            }
        }
        found.then_some(body)
    }
}
