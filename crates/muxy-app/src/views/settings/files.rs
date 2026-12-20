use gpui::{InteractiveElement, ParentElement, Styled, div};
use muxy_app_core::opener::FileRule;
use muxy_ui::components::v_flex;
use muxy_ui::runtime::{AnyElement, Context, FluentBuilder, Focusable, IntoElement, Window};
use muxy_ui::{controls, form};

use super::{PickerKind, SettingsEvent, SettingsView, Snapshot};
use crate::l10n::{tr, translate};
use crate::model::preferences::Change;

pub(super) struct RuleEditor {
    pub(super) previous: Option<String>,
    pub(super) rule: FileRule,
}

pub(super) fn opener_label(snapshot: &Snapshot, id: &str) -> String {
    match id {
        "ask" => tr!("Always ask").to_string(),
        "system.finder" => translate(crate::opener::FILE_MANAGER).to_string(),
        _ => snapshot
            .file_openers
            .iter()
            .find(|handler| handler.id == id)
            .map_or_else(
                || tr!("%@ (unavailable)", id).to_string(),
                |handler| handler.title.clone(),
            ),
    }
}

pub(super) fn body(
    pane: &SettingsView,
    label: &str,
    description: Option<&str>,
    rules: bool,
    cx: &mut Context<SettingsView>,
) -> gpui::Div {
    let action = if rules {
        controls::button(
            &pane.style(),
            "add-file-rule",
            controls::Button::secondary(&tr!("Add Rule")).enabled(pane.file_rule_editor.is_none()),
            cx.listener(|pane, _, window, cx| pane.edit_file_rule(None, window, cx)),
        )
        .debug_selector(|| "settings-add-file-rule".into())
        .into_any_element()
    } else {
        div().into_any_element()
    };
    let body = v_flex().child(form::row(
        &pane.layout_style(),
        label,
        description,
        action,
        pane.compact,
    ));
    if rules {
        body
                .when(pane.file_rule_editor.is_some(), |body| body.child(editor(pane, cx)))
                .children(pane.snapshot.settings.openers.file_rules.iter().enumerate().map(|(index, rule)| rule_row(pane, index, rule, cx)))
                .when(pane.snapshot.settings.openers.file_rules.is_empty(), |body| body.child(pane.note(&tr!("No custom rules. Matching extensions open automatically; overlaps show a chooser. Unmatched local files go to the file manager."), false)))
    } else {
        body.children(pane.snapshot.file_openers.iter().map(|handler| {
            let patterns = if handler.patterns.is_empty() {
                tr!("Custom rules only").to_string()
            } else {
                handler.patterns.join(", ")
            };
            form::row(
                &pane.layout_style(),
                &handler.title,
                Some(&patterns),
                div().into_any_element(),
                pane.compact,
            )
        }))
        .when(pane.snapshot.file_openers.is_empty(), |body| {
            body.child(pane.note(&tr!("No enabled extensions register file types."), false))
        })
    }
}

fn editor(pane: &SettingsView, cx: &mut Context<SettingsView>) -> AnyElement {
    let Some(editor) = &pane.file_rule_editor else {
        return div().into_any_element();
    };
    let label = tr!("Open with");
    v_flex()
        .child(form::row(
            &pane.layout_style(),
            &tr!("File pattern"),
            Some(&tr!("Examples: *.md, *.tar.gz, Dockerfile, or docs/*.txt.")),
            pane.field("file-pattern"),
            pane.compact,
        ))
        .child(form::row(
            &pane.layout_style(),
            &label,
            None,
            pane.picker(
                PickerKind::FileOpener,
                &label,
                &opener_label(&pane.snapshot, &editor.rule.opener),
                cx,
            ),
            pane.compact,
        ))
        .child(
            div()
                .flex()
                .gap(pane.layout_metrics.scaled(6.0))
                .child(
                    controls::button(
                        &pane.style(),
                        "save-file-rule",
                        controls::Button::secondary(&tr!("Save")),
                        cx.listener(|pane, _, _, cx| pane.save_file_rule(cx)),
                    )
                    .debug_selector(|| "settings-save-file-rule".into()),
                )
                .child(controls::button(
                    &pane.style(),
                    "cancel-file-rule",
                    controls::Button::secondary(&tr!("Cancel")),
                    cx.listener(|pane, _, _, cx| pane.cancel_file_rule(cx)),
                )),
        )
        .into_any_element()
}

fn rule_row(
    pane: &SettingsView,
    index: usize,
    rule: &FileRule,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let mut buttons = div()
        .flex()
        .flex_wrap()
        .gap(pane.layout_metrics.scaled(6.0));
    let enabled = pane.file_rule_editor.is_none();
    for (action, label, allowed, change) in [
        (
            "up",
            tr!("Move Up"),
            index > 0,
            Change::MoveFileRule(rule.pattern.clone(), true),
        ),
        (
            "down",
            tr!("Move Down"),
            index + 1 < pane.snapshot.settings.openers.file_rules.len(),
            Change::MoveFileRule(rule.pattern.clone(), false),
        ),
        (
            "remove",
            tr!("Remove"),
            true,
            Change::RemoveFileRule(rule.pattern.clone()),
        ),
    ] {
        buttons = buttons.child(controls::button(
            &pane.style(),
            &format!("file-rule-{action}-{index}"),
            controls::Button::secondary(&label)
                .named(&tr!("%@: %@", &rule.pattern, &label))
                .enabled(enabled && allowed),
            cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::Change(change.clone()))),
        ));
    }
    let edit = rule.clone();
    buttons = buttons.child(controls::button(
        &pane.style(),
        &format!("edit-file-rule-{index}"),
        controls::Button::secondary(&tr!("Edit"))
            .named(&tr!("Edit %@", &rule.pattern))
            .enabled(enabled),
        cx.listener(move |pane, _, window, cx| pane.edit_file_rule(Some(edit.clone()), window, cx)),
    ));
    form::row(
        &pane.layout_style(),
        &rule.pattern,
        Some(&opener_label(&pane.snapshot, &rule.opener)),
        buttons.into_any_element(),
        pane.compact,
    )
    .into_any_element()
}

impl SettingsView {
    fn edit_file_rule(
        &mut self,
        rule: Option<FileRule>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = rule.as_ref().map(|rule| rule.pattern.clone());
        let rule = rule.unwrap_or_else(|| FileRule {
            pattern: String::new(),
            opener: "ask".into(),
        });
        self.fields["file-pattern"].update(cx, |input, cx| input.set_text(&rule.pattern, cx));
        self.file_rule_editor = Some(RuleEditor { previous, rule });
        self.errors.remove("file-rules");
        self.results.dirty = true;
        self.fields["file-pattern"]
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    pub(super) fn save_file_rule(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.file_rule_editor else {
            return;
        };
        let rule = FileRule {
            pattern: self.fields["file-pattern"]
                .read(cx)
                .text()
                .trim()
                .to_owned(),
            opener: editor.rule.opener.clone(),
        };
        cx.emit(SettingsEvent::Change(Change::FileRule {
            previous: editor.previous.clone(),
            rule,
        }));
    }

    pub(super) fn cancel_file_rule(&mut self, cx: &mut Context<Self>) {
        self.file_rule_editor = None;
        self.errors.remove("file-rules");
        self.results.dirty = true;
        cx.notify();
    }
}
