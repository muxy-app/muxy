use muxy_app_core::extensions::{Extension, Setting, SettingKind};
use muxy_desktop_core::extensions::logs::log_file;
use muxy_ui::form::Form;
use muxy_ui::runtime::{
    AppContext, Context, FluentBuilder, Focusable, IntoElement, SharedString, Window,
};
use muxy_ui::task::then;
use muxy_ui::{
    Align, Direction, FontFamily, LiveRegion, Paint, Sides, Space, Stack, TextStyle, controls,
    text_input::{InputEvent, TextInput},
};
use serde_json::{Map, Value};

use super::ExtensionsView;
use crate::l10n::{tr, tr_key};

fn number(text: &str) -> Option<Value> {
    let text = text.trim();
    text.parse::<i64>().map(Value::from).ok().or_else(|| {
        text.parse::<f64>()
            .ok()
            .and_then(|number| serde_json::Number::from_f64(number).map(Value::Number))
    })
}

fn setting_id(extension: &str, key: &str) -> String {
    format!("extension-setting-{extension}-{key}")
}

fn display(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

type SettingKey = (String, String);

pub(super) type SettingEdit = (String, String, Option<Value>);

impl ExtensionsView {
    pub(super) fn sync_setting_inputs(
        &mut self,
        extension: &Extension,
        stored: &Map<String, Value>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for setting in &extension.manifest.settings {
            if setting.kind == SettingKind::Bool {
                continue;
            }
            let key = (extension.name.clone(), setting.key.clone());
            if self.declared_settings.get(&key) != Some(setting) {
                self.setting_edits.remove(&key);
                self.invalid_settings.remove(&key);
                self.setting_blurs.remove(&key);
                self.add_setting_input(&key, setting, stored, cx);
                self.declared_settings.insert(key.clone(), setting.clone());
            }
            self.commit_setting_on_blur(key, window, cx);
        }
    }

    fn add_setting_input(
        &mut self,
        key: &SettingKey,
        setting: &Setting,
        stored: &Map<String, Value>,
        cx: &mut Context<Self>,
    ) {
        let value = stored.get(&setting.key).unwrap_or(&setting.default_value);
        let input = cx.new(|cx| {
            let mut input = TextInput::new(
                controls::ControlSize::Medium.input_style(&self.layout_style()),
                cx,
            )
            .with_accessibility_id(format!("settings-field-{}", setting_id(&key.0, &key.1)))
            .with_text(display(value));
            input.set_accessible_name(setting.title.clone());
            input
        });
        let (edited, setting) = (key.clone(), setting.clone());
        self.subscriptions
            .push(
                cx.subscribe(&input, move |view: &mut Self, _, event, cx| match event {
                    InputEvent::Changed => {
                        view.setting_edits.insert(edited.clone(), setting.clone());
                    }
                    InputEvent::Submitted => view.commit_setting(&edited, cx),
                    InputEvent::Cancelled => view.revert_setting(&edited, &setting, cx),
                }),
            );
        self.setting_inputs.insert(key.clone(), input);
    }

    fn commit_setting_on_blur(
        &mut self,
        key: SettingKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = window.window_handle().window_id();
        if self
            .setting_blurs
            .get(&key)
            .is_some_and(|(watched, _)| *watched == shown)
        {
            return;
        }
        let focus = self.setting_inputs[&key].focus_handle(cx);
        let left = key.clone();
        let blur = cx.on_blur(&focus, window, move |_, window, cx| {
            let left = left.clone();
            cx.defer_in(window, move |view, window, cx| {
                let cleared = view
                    .setting_inputs
                    .get(&left)
                    .is_some_and(|input| input.read(cx).text().trim().is_empty());
                if window.is_window_active() || !cleared {
                    view.commit_setting(&left, cx);
                }
            });
        });
        self.setting_blurs.insert(key, (shown, blur));
    }

    fn take_setting_edit(
        &mut self,
        key: &SettingKey,
        cx: &mut Context<Self>,
    ) -> Option<SettingEdit> {
        let setting = self.setting_edits.remove(key)?;
        let input = self.setting_inputs.get(key)?.clone();
        let text = input.read(cx).text().to_owned();
        cx.notify();
        let value = if setting.kind != SettingKind::Number {
            Some(Value::String(text))
        } else if text.trim().is_empty() {
            input.update(cx, |input, cx| {
                input.set_text(display(&setting.default_value), cx);
            });
            None
        } else if let Some(number) = number(&text) {
            Some(number)
        } else {
            self.invalid_settings.insert(key.clone());
            return None;
        };
        self.invalid_settings.remove(key);
        Some((key.0.clone(), key.1.clone(), value))
    }

    pub(in crate::views::settings) fn take_setting_edits(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Vec<SettingEdit> {
        let edited: Vec<_> = self.setting_edits.keys().cloned().collect();
        edited
            .iter()
            .filter_map(|key| self.take_setting_edit(key, cx))
            .collect()
    }

    fn commit_setting(&mut self, key: &SettingKey, cx: &mut Context<Self>) {
        if let Some((owner, name, value)) = self.take_setting_edit(key, cx) {
            self.store_setting(&owner, &name, value, cx);
        }
    }

    fn revert_setting(&mut self, key: &SettingKey, setting: &Setting, cx: &mut Context<Self>) {
        self.setting_edits.remove(key);
        self.invalid_settings.remove(key);
        let stored = self.model.upgrade().and_then(|model| {
            let settings = &model.read(cx).extensions.settings;
            settings.get(&key.0)?.get(&key.1).cloned()
        });
        let text = display(stored.as_ref().unwrap_or(&setting.default_value));
        if let Some(input) = self.setting_inputs.get(key) {
            input.update(cx, |input, cx| input.set_text(text, cx));
        }
        cx.notify();
    }

    fn store_setting(
        &mut self,
        owner: &str,
        key: &str,
        value: Option<Value>,
        cx: &mut Context<Self>,
    ) {
        let task = self.model.update(cx, |model, cx| {
            model.set_extension_setting(owner, key, value, cx)
        });
        then(cx, super::settled(task), move |view, result, cx| {
            if let Err(error) = result {
                view.error = Some(error);
                cx.notify();
            }
        })
        .detach();
    }

    pub(super) fn settings_section(
        &self,
        extension: &Extension,
        stored: &Map<String, Value>,
        compact: bool,
        cx: &Context<Self>,
    ) -> Option<Stack> {
        if extension.manifest.settings.is_empty() {
            return None;
        }
        let layout = self.layout_style();
        let form = Form::new(&layout);
        let title = tr!("Settings");
        let mut rows = Stack::block(&layout).fixed().child(form.section_heading(
            SharedString::from(format!("extension-section-{title}")),
            &title,
        ));
        for setting in &extension.manifest.settings {
            let id = setting_id(&extension.name, &setting.key);
            let key = (extension.name.clone(), setting.key.clone());
            let invalid = self.invalid_settings.contains(&key);
            let control = if setting.kind == SettingKind::Bool {
                let on = stored
                    .get(&setting.key)
                    .unwrap_or(&setting.default_value)
                    .as_bool()
                    .unwrap_or(false);
                let (owner, key) = (extension.name.clone(), setting.key.clone());
                controls::Switch::new(&layout, format!("settings-toggle-{id}"), &setting.title, on)
                    .on_activate(cx.listener(move |view, _, _, cx| {
                        view.store_setting(&owner, &key, Some(Value::Bool(!on)), cx);
                    }))
                    .into_any_element()
            } else if let Some(input) = self.setting_inputs.get(&key) {
                controls::TextField::new(&layout, &id, input)
                    .width(self.metrics.scaled(controls::CONTROL_WIDTH))
                    .invalid(invalid)
                    .into_any_element()
            } else {
                continue;
            };
            let row = form.framed_row(
                &setting.title,
                setting.description.as_deref(),
                control,
                compact,
            );
            rows = rows.child(row.when(invalid, |row| {
                let error = tr!("Enter a number");
                let selector = format!("extension-setting-error-{}-{}", key.0, key.1);
                row.child(
                    form.note(&error, true)
                        .padding_on(Sides::TOP, Space::ZERO)
                        .id(SharedString::from(selector.clone()))
                        .test_selector(move || selector.clone())
                        .label(error.to_string())
                        .live_region(LiveRegion::Assertive),
                )
            }));
        }
        Some(rows)
    }

    pub(super) fn logs_section(
        &self,
        extension: &Extension,
        lines: &[String],
        background: Option<bool>,
        cx: &Context<Self>,
    ) -> Stack {
        let file = log_file(&extension.directory);
        let shown = file.clone();
        self.section_with_actions(
            &tr!("Logs"),
            self.button(
                "extension-reveal-log",
                tr_key!("Reveal log"),
                move |view, _, cx| view.reveal(shown.clone(), cx),
                cx,
            ),
            Stack::new(&self.style())
                .direction(Direction::Column)
                .gap(Space::S4)
                .when_some(background, |logs, running| {
                    logs.child(
                        Stack::new(&self.style())
                            .align(Align::Center)
                            .gap(Space::S4)
                            .child(tr!("Background script"))
                            .child(self.badge(
                                if running {
                                    tr!("Running")
                                } else {
                                    tr!("Stopped")
                                },
                                running,
                            )),
                    )
                })
                .child(
                    Stack::new(&self.style())
                        .direction(Direction::Column)
                        .text_style(
                            TextStyle::default()
                                .family(FontFamily::Named(".SystemUIFontMonospaced")),
                        )
                        .text_style(TextStyle::FOOTNOTE)
                        .text_paint(Paint::FgMuted)
                        .children(lines.iter().map(|line| {
                            Stack::block(&self.style())
                                .child(line.clone())
                                .into_any_element()
                        }))
                        .when(lines.is_empty(), |logs| {
                            logs.child(tr!(
                                "No output yet. Logs are also written to %@.",
                                file.display().to_string()
                            ))
                        }),
                ),
        )
    }
}
