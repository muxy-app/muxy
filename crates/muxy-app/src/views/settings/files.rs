use muxy_app_core::opener::FileRule;
use muxy_ui::form::Form;
use muxy_ui::runtime::{AnyElement, Context, FluentBuilder, Focusable, IntoElement, Window};
use muxy_ui::{
    Direction, Stack,
    controls::{self, ButtonKind, collection},
};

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
) -> Stack {
    let action = if rules {
        controls::Button::new(
            &pane.layout_style(),
            "settings-button-add-file-rule",
            &tr!("Add Rule"),
        )
        .kind(ButtonKind::Ghost)
        .enabled(pane.file_rule_editor.is_none())
        .on_activate(cx.listener(|pane, _, window, cx| pane.edit_file_rule(None, window, cx)))
        .test_selector(|| "settings-add-file-rule".into())
        .into_any_element()
    } else {
        muxy_ui::empty()
    };
    let body = Stack::new(&pane.layout_style())
        .direction(Direction::Column)
        .child(Form::new(&pane.layout_style()).row(label, description, action, pane.compact));
    if rules {
        body.when(pane.file_rule_editor.is_some(), |body| {
            body.child(editor(pane, cx))
        })
        .children(
            pane.snapshot
                .settings
                .openers
                .file_rules
                .iter()
                .enumerate()
                .map(|(index, rule)| rule_row(pane, index, rule, cx)),
        )
        .when(
            pane.snapshot.settings.openers.file_rules.is_empty(),
            |body| body.child(pane.note(&tr!(
                "No custom rules. Matching extensions open automatically; overlaps show a chooser. Unmatched local files go to the file manager."
            ), false)),
        )
    } else {
        body.children(pane.snapshot.file_openers.iter().map(|handler| {
            let patterns = if handler.patterns.is_empty() {
                tr!("Custom rules only").to_string()
            } else {
                handler.patterns.join(", ")
            };
            Form::new(&pane.layout_style()).row(
                &handler.title,
                Some(&patterns),
                muxy_ui::empty(),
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
        return muxy_ui::empty();
    };
    let label = tr!("Open with");
    Stack::new(&pane.layout_style())
        .direction(Direction::Column)
        .child(Form::new(&pane.layout_style()).row(
            &tr!("File pattern"),
            Some(&tr!("Examples: *.md, *.tar.gz, Dockerfile, or docs/*.txt.")),
            pane.field("file-pattern"),
            pane.compact,
        ))
        .child(Form::new(&pane.layout_style()).row(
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
            collection::actions(&pane.layout_style())
                .child(
                    controls::Button::new(
                        &pane.layout_style(),
                        "settings-button-save-file-rule",
                        &tr!("Save"),
                    )
                    .on_activate(cx.listener(|pane, _, _, cx| pane.save_file_rule(cx)))
                    .test_selector(|| "settings-save-file-rule".into()),
                )
                .child(
                    controls::Button::new(
                        &pane.layout_style(),
                        "settings-button-cancel-file-rule",
                        &tr!("Cancel"),
                    )
                    .kind(ButtonKind::Ghost)
                    .on_activate(cx.listener(|pane, _, _, cx| pane.cancel_file_rule(cx))),
                ),
        )
        .into_any_element()
}

fn rule_row(
    pane: &SettingsView,
    index: usize,
    rule: &FileRule,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let mut buttons = collection::actions(&pane.layout_style()).wrap(true);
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
    ] {
        buttons = buttons.child(
            controls::Button::new(
                &pane.layout_style(),
                format!("settings-button-file-rule-{action}-{index}"),
                &label,
            )
            .kind(ButtonKind::Ghost)
            .size(controls::ControlSize::Small)
            .named(&tr!("%@: %@", &rule.pattern, &label))
            .enabled(enabled && allowed)
            .on_activate(
                cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::Change(change.clone()))),
            ),
        );
    }
    let (pattern, label) = (rule.pattern.clone(), tr!("Remove"));
    buttons = buttons.child(
        controls::Button::new(
            &pane.layout_style(),
            format!("settings-button-file-rule-remove-{index}"),
            &label,
        )
        .kind(ButtonKind::RowDanger)
        .size(controls::ControlSize::Small)
        .named(&tr!("%@: %@", &rule.pattern, &label))
        .enabled(enabled)
        .on_activate(cx.listener(move |pane, _, window, cx| {
            pane.confirm_removal(
                [
                    tr!("Remove the Rule for “%@”?", &pattern).to_string(),
                    tr!("Matching files open the way the remaining rules say. To get this rule back, you have to add it again.").to_string(),
                    tr!("Remove Rule").to_string(),
                ],
                Change::RemoveFileRule(pattern.clone()),
                window,
                cx,
            );
        }))
        .test_selector(move || format!("settings-file-rule-remove-{index}")),
    );
    let edit = rule.clone();
    buttons = buttons.child(
        controls::Button::new(
            &pane.layout_style(),
            format!("settings-button-edit-file-rule-{index}"),
            &tr!("Edit"),
        )
        .size(controls::ControlSize::Small)
        .named(&tr!("Edit %@", &rule.pattern))
        .enabled(enabled)
        .on_activate(cx.listener(move |pane, _, window, cx| {
            pane.edit_file_rule(Some(edit.clone()), window, cx);
        })),
    );
    Form::new(&pane.layout_style())
        .row(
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
