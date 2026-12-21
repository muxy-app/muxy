use muxy_app_core::extensions::{Extension, SettingKind};
use muxy_desktop_core::extensions::logs::log_file;
use muxy_ui::form::Form;
use muxy_ui::runtime::{AppContext, Context, FluentBuilder, IntoElement};
use muxy_ui::task::then;
use muxy_ui::{
    Align, Direction, FontFamily, Paint, Space, Stack, TextStyle, controls,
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

impl ExtensionsView {
    pub(super) fn sync_setting_inputs(
        &mut self,
        extension: &Extension,
        stored: &Map<String, Value>,
        cx: &mut Context<Self>,
    ) {
        for setting in &extension.manifest.settings {
            let key = (extension.name.clone(), setting.key.clone());
            if setting.kind == SettingKind::Bool || self.setting_inputs.contains_key(&key) {
                continue;
            }
            let value = stored.get(&setting.key).unwrap_or(&setting.default_value);
            let input = cx.new(|cx| {
                let mut input = TextInput::new(
                    controls::ControlSize::Medium.input_style(&self.layout_style()),
                    cx,
                )
                .with_accessibility_id(format!(
                    "settings-field-{}",
                    setting_id(&extension.name, &setting.key)
                ))
                .with_text(display(value));
                input.set_accessible_name(setting.title.clone());
                input
            });
            let (owner, name, kind) = (key.0.clone(), key.1.clone(), setting.kind);
            self.subscriptions.push(cx.subscribe(
                &input,
                move |view: &mut Self, input, event, cx| {
                    if !matches!(event, InputEvent::Changed) {
                        return;
                    }
                    let text = input.read(cx).text().to_owned();
                    let value = if kind == SettingKind::Number {
                        number(&text)
                    } else {
                        Some(Value::String(text))
                    };
                    view.store_setting(&owner, &name, value, cx);
                },
            ));
            self.setting_inputs.insert(key, input);
        }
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
        cx: &Context<Self>,
    ) -> Option<Stack> {
        if extension.manifest.settings.is_empty() {
            return None;
        }
        let layout = self.layout_style();
        let form = Form::new(&layout);
        let title = tr!("Settings");
        let mut rows = Stack::block(&layout).fixed().child(form.section_heading(
            muxy_ui::runtime::SharedString::from(format!("extension-section-{title}")),
            &title,
        ));
        for setting in &extension.manifest.settings {
            let id = setting_id(&extension.name, &setting.key);
            let control = if setting.kind == SettingKind::Bool {
                let on = stored
                    .get(&setting.key)
                    .unwrap_or(&setting.default_value)
                    .as_bool()
                    .unwrap_or(false);
                let (owner, key) = (extension.name.clone(), setting.key.clone());
                controls::Switch::new(
                    &self.layout_style(),
                    format!("settings-toggle-{id}"),
                    &setting.title,
                    on,
                )
                .on_activate(cx.listener(move |view, _, _, cx| {
                    view.store_setting(&owner, &key, Some(Value::Bool(!on)), cx);
                }))
                .into_any_element()
            } else if let Some(input) = self
                .setting_inputs
                .get(&(extension.name.clone(), setting.key.clone()))
            {
                controls::TextField::new(&self.layout_style(), &id, input)
                    .width(self.metrics.scaled(controls::CONTROL_WIDTH))
                    .into_any_element()
            } else {
                continue;
            };
            rows = rows.child(form.framed_row(
                &setting.title,
                setting.description.as_deref(),
                control,
                false,
            ));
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
