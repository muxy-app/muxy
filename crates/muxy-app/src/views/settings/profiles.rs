use std::path::PathBuf;

use gpui::prelude::FluentBuilder;
use gpui::{AnyElement, Context, Focusable, IntoElement, ParentElement, Styled, Window, div};
use muxy_app_core::settings::ProfileKind;
use muxy_app_core::settings::import::{self, Import, Resolution, Source};
use muxy_ui::controls::{self, Choice};
use muxy_ui::{form, tr};

use super::{SettingsEvent, SettingsView};
use crate::model::preferences::{Change, ProfileChange};

const SHOWN_ISSUES: usize = 8;

pub(super) enum Editor {
    Duplicate,
    Rename(String),
    Delete(String),
    Import {
        source: Source,
        preview: Option<Box<Preview>>,
    },
}

pub(super) struct Preview {
    import: Import,
    resolution: Resolution,
}

#[allow(clippy::too_many_lines, reason = "One view of the profile controls")]
pub(super) fn block(pane: &SettingsView, cx: &mut Context<SettingsView>) -> AnyElement {
    let settings = &pane.snapshot.settings;
    let active = settings.active_profile().to_owned();
    let list = settings.profile_list();
    let kind = list
        .iter()
        .find(|profile| profile.id == active)
        .map_or(ProfileKind::Muxy, |profile| profile.kind);
    let gap = pane.layout_metrics.scaled(6.0);
    let mut profiles = div().flex().flex_wrap().gap(gap);
    for profile in &list {
        let id = profile.id.clone();
        let label = profile.title.clone();
        let button = if profile.id == active {
            controls::Button::primary(&label)
        } else {
            controls::Button::secondary(&label)
        };
        profiles = profiles.child(controls::button(
            pane.style(),
            &format!("profile-{}", profile.id),
            button.named(&tr!("Use profile %@", &label)),
            cx.listener(move |_, _, _, cx| {
                cx.emit(SettingsEvent::Change(Change::Profile(
                    ProfileChange::Switch(id.clone()),
                )));
            }),
        ));
    }
    let idle = pane.profile_editor.is_none();
    let mut actions = div().flex().flex_wrap().gap(gap).child(controls::button(
        pane.style(),
        "profile-duplicate",
        controls::Button::secondary(&tr!("Duplicate")).enabled(idle),
        cx.listener(|pane, _, window, cx| pane.open_profile_editor(Editor::Duplicate, window, cx)),
    ));
    if kind == ProfileKind::Custom {
        let (rename, delete) = (active.clone(), active.clone());
        actions = actions
            .child(controls::button(
                pane.style(),
                "profile-rename",
                controls::Button::secondary(&tr!("Rename")).enabled(idle),
                cx.listener(move |pane, _, window, cx| {
                    pane.open_profile_editor(Editor::Rename(rename.clone()), window, cx);
                }),
            ))
            .child(controls::button(
                pane.style(),
                "profile-delete",
                controls::Button::danger(&tr!("Delete")).enabled(idle),
                cx.listener(move |pane, _, window, cx| {
                    pane.open_profile_editor(Editor::Delete(delete.clone()), window, cx);
                }),
            ));
    }
    actions = actions.child(controls::button(
        pane.style(),
        "profile-import",
        controls::Button::secondary(&tr!("Import…")).enabled(idle),
        cx.listener(|pane, _, window, cx| {
            pane.open_profile_editor(
                Editor::Import {
                    source: Source::Tmux,
                    preview: None,
                },
                window,
                cx,
            );
        }),
    ));
    div()
        .flex()
        .flex_col()
        .gap(pane.layout_metrics.scaled(8.0))
        .child(pane.note(
            &tr!("A profile is a named set of shortcuts. tmux, Zellij and Herdr profiles are built in; duplicate one to change it, or import your own configuration."),
            false,
        ))
        .child(profiles)
        .child(actions)
        .when(kind == ProfileKind::Preset, |body| {
            body.child(pane.readable_note(
                "settings-profile-read-only",
                &tr!("This profile is built in. Duplicate it to change its shortcuts."),
            ))
        })
        .child(form::row(
            pane.layout_style(),
            &tr!("Record multi-step shortcuts"),
            Some(&tr!("With multi-step recording, press each step in turn, such as Ctrl+B then C, and pause to finish. A multi-step shortcut waits one second for its next key, then passes the typed keys to the terminal.")),
            controls::checkbox(
                pane.style(),
                "record-sequences",
                &tr!("Record multi-step shortcuts"),
                pane.sequence_recording(),
                false,
                cx.listener(|pane, _, _, cx| {
                    pane.sequence.enabled = !pane.sequence_recording();
                    cx.notify();
                }),
            ),
            false,
        ))
        .when_some(pane.profile_editor.as_ref(), |body, editor| {
            body.child(editor_view(pane, editor, cx))
        })
        .when_some(pane.errors.get("profiles"), |body, error| {
            body.child(super::announced_error(
                pane.note(error, true),
                "profiles",
                error,
            ))
        })
        .into_any_element()
}

#[allow(clippy::too_many_lines, reason = "One view per editor")]
fn editor_view(pane: &SettingsView, editor: &Editor, cx: &mut Context<SettingsView>) -> AnyElement {
    let mut body = div().flex().flex_col();
    match editor {
        Editor::Delete(name) => {
            body = body.child(pane.note(
                &tr!("Delete the profile %@? This cannot be undone.", name),
                false,
            ));
        }
        Editor::Duplicate | Editor::Rename(_) => {
            body = body.child(form::row(
                pane.layout_style(),
                &tr!("Profile name"),
                None,
                pane.field("profile-name"),
                pane.compact,
            ));
        }
        Editor::Import { source, preview } => {
            let choices: Vec<Choice> = Source::ALL
                .iter()
                .map(|source| Choice::new(source.title(), source.title()))
                .collect();
            body = body
                .child(form::row(
                    pane.layout_style(),
                    &tr!("Import from"),
                    None,
                    controls::segmented(
                        pane.style(),
                        "profile-source",
                        &tr!("Import from"),
                        &choices,
                        source.title(),
                        cx.listener(|pane, selected: &gpui::SharedString, _, cx| {
                            if let Some(source) = Source::ALL
                                .into_iter()
                                .find(|source| source.title() == selected.as_ref())
                            {
                                pane.choose_import_source(source, cx);
                            }
                        }),
                    ),
                    pane.compact,
                ))
                .child(form::row(
                    pane.layout_style(),
                    &tr!("Configuration file"),
                    Some(tr!("The file is only read, never changed.").as_str()),
                    pane.field("profile-path"),
                    pane.compact,
                ))
                .child(form::row(
                    pane.layout_style(),
                    &tr!("Profile name"),
                    None,
                    pane.field("profile-name"),
                    pane.compact,
                ));
            if let Some(preview) = preview {
                body = body.child(preview_view(pane, preview));
            }
        }
    }
    let confirm = match editor {
        Editor::Delete(_) => tr!("Delete"),
        Editor::Import { .. } => tr!("Import"),
        Editor::Duplicate => tr!("Create"),
        Editor::Rename(_) => tr!("Rename"),
    };
    let mut buttons = div().flex().gap(pane.layout_metrics.scaled(6.0));
    if matches!(editor, Editor::Import { .. }) {
        buttons = buttons.child(controls::button(
            pane.style(),
            "profile-preview",
            controls::Button::secondary(&tr!("Preview")),
            cx.listener(|pane, _, _, cx| pane.preview_import(cx)),
        ));
    }
    let ready = match editor {
        Editor::Import { preview, .. } => preview
            .as_ref()
            .is_some_and(|preview| preview.resolution.imported() > 0),
        _ => true,
    };
    let button = if matches!(editor, Editor::Delete(_)) {
        controls::Button::danger(&confirm)
    } else {
        controls::Button::primary(&confirm)
    };
    buttons = buttons
        .child(controls::button(
            pane.style(),
            "profile-confirm",
            button.enabled(ready),
            cx.listener(|pane, _, _, cx| pane.save_profile_editor(cx)),
        ))
        .child(controls::button(
            pane.style(),
            "profile-cancel",
            controls::Button::secondary(&tr!("Cancel")),
            cx.listener(|pane, _, _, cx| pane.cancel_profile_editor(cx)),
        ));
    body.child(buttons).into_any_element()
}

fn preview_view(pane: &SettingsView, preview: &Preview) -> AnyElement {
    let import = &preview.import;
    let resolution = &preview.resolution;
    let mut body = div().flex().flex_col().child(pane.note(
        &tr!(
            "%@ shortcuts can be imported.",
            resolution.imported().to_string()
        ),
        false,
    ));
    for (title, issues, error) in [
        (tr!("Conflicts, not imported"), &resolution.conflicts, true),
        (
            tr!("Actions without a Muxy equivalent"),
            &import.unsupported_actions,
            true,
        ),
        (
            tr!("Syntax that cannot be read"),
            &import.unsupported_syntax,
            true,
        ),
        (
            tr!("Muxy shortcuts these replace"),
            &resolution.replaced,
            false,
        ),
        (tr!("Approximations"), &import.notes, false),
    ] {
        if issues.is_empty() {
            continue;
        }
        body = body.child(pane.note(&format!("{title} ({})", issues.len()), error));
        for issue in issues.iter().take(SHOWN_ISSUES) {
            body = body.child(pane.note(&format!("  {} — {}", issue.origin, issue.reason), false));
        }
        if issues.len() > SHOWN_ISSUES {
            body = body.child(pane.note(
                &tr!("  and %@ more", (issues.len() - SHOWN_ISSUES).to_string()),
                false,
            ));
        }
    }
    body.into_any_element()
}

fn expand_home(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\"))
        && let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(path)
}

pub(super) fn read_source(path: &str) -> Result<String, String> {
    let path = expand_home(path.trim());
    let metadata =
        std::fs::metadata(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    if !metadata.is_file() {
        return Err(tr!("%@ is not a file", path.display().to_string()).to_string());
    }
    if metadata.len() > import::MAX_SOURCE_BYTES as u64 {
        return Err(tr!("%@ is larger than 1 MB", path.display().to_string()).to_string());
    }
    std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))
}

impl SettingsView {
    pub(super) fn sequence_recording(&self) -> bool {
        self.sequence.enabled || !self.snapshot.settings.keymap.sequences().is_empty()
    }

    fn open_profile_editor(&mut self, editor: Editor, window: &mut Window, cx: &mut Context<Self>) {
        let (name, path) = match &editor {
            Editor::Duplicate => (
                format!("{} copy", self.snapshot.settings.active_profile()),
                String::new(),
            ),
            Editor::Rename(name) => (name.clone(), String::new()),
            Editor::Delete(_) => (String::new(), String::new()),
            Editor::Import { source, .. } => (
                format!("My {}", source.title()),
                source.default_path().to_owned(),
            ),
        };
        let name = if name.starts_with("muxy ") {
            name.replacen("muxy", "Muxy", 1)
        } else {
            name
        };
        self.fields["profile-name"].update(cx, |input, cx| input.set_text(&name, cx));
        self.fields["profile-path"].update(cx, |input, cx| input.set_text(&path, cx));
        self.profile_editor = Some(editor);
        self.recording = None;
        self.errors.remove("profiles");
        self.results.reset();
        if !matches!(self.profile_editor, Some(Editor::Delete(_))) {
            self.fields["profile-name"].focus_handle(cx).focus(window);
        }
        cx.notify();
    }

    fn choose_import_source(&mut self, selected: Source, cx: &mut Context<Self>) {
        if let Some(Editor::Import { source, preview }) = &mut self.profile_editor {
            *source = selected;
            *preview = None;
        }
        self.fields["profile-path"]
            .update(cx, |input, cx| input.set_text(selected.default_path(), cx));
        self.fields["profile-name"].update(cx, |input, cx| {
            input.set_text(format!("My {}", selected.title()), cx);
        });
        self.errors.remove("profiles");
        self.results.reset();
        cx.notify();
    }

    pub(super) fn preview_import(&mut self, cx: &mut Context<Self>) {
        let Some(Editor::Import { source, .. }) = &self.profile_editor else {
            return;
        };
        let source = *source;
        let path = self.fields["profile-path"].read(cx).text().to_string();
        match read_source(&path) {
            Ok(text) => {
                let imported = import::import(source, &text);
                let resolution = imported.resolve();
                if let Some(Editor::Import { preview, .. }) = &mut self.profile_editor {
                    *preview = Some(Box::new(Preview {
                        import: imported,
                        resolution,
                    }));
                }
                self.errors.remove("profiles");
            }
            Err(error) => {
                if let Some(Editor::Import { preview, .. }) = &mut self.profile_editor {
                    *preview = None;
                }
                self.errors.insert("profiles".into(), error);
            }
        }
        self.results.reset();
        cx.notify();
    }

    pub(super) fn save_profile_editor(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &self.profile_editor else {
            return;
        };
        let name = self.fields["profile-name"]
            .read(cx)
            .text()
            .trim()
            .to_owned();
        let change = match editor {
            Editor::Duplicate => ProfileChange::Duplicate {
                source: self.snapshot.settings.active_profile().to_owned(),
                name,
            },
            Editor::Rename(from) => ProfileChange::Rename {
                from: from.clone(),
                to: name,
            },
            Editor::Delete(name) => ProfileChange::Delete(name.clone()),
            Editor::Import { preview, .. } => {
                let Some(preview) = preview else {
                    return;
                };
                ProfileChange::Import {
                    name,
                    table: preview.resolution.table.clone(),
                }
            }
        };
        cx.emit(SettingsEvent::Change(Change::Profile(change)));
    }

    pub(super) fn cancel_profile_editor(&mut self, cx: &mut Context<Self>) {
        self.profile_editor = None;
        self.errors.remove("profiles");
        self.results.reset();
        cx.notify();
    }
}
