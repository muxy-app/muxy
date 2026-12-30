use muxy_ui::runtime::{self, AnyElement, Context, IntoElement};
use muxy_ui::task::then;
use muxy_ui::{
    Length, LiveRegion, Sides, Space, Stack,
    controls::{self, collection},
};

use super::{SettingsEvent, SettingsView, tab::SettingsTab};
use crate::l10n::tr;

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Export,
    Choose,
    Legacy,
    LegacyProjects,
    Confirm,
    Cancel,
}

#[derive(Default)]
pub(super) struct State {
    busy: bool,
    pending: bool,
    import: Option<crate::backup::PreparedImport>,
    status: String,
}

fn notes(view: &SettingsView) -> impl Iterator<Item = AnyElement> {
    let backup = &view.backup;
    let waiting = (backup.pending && backup.import.is_none()).then(|| {
        tr!(
            "Import ready. Quit and reopen Muxy to restore it. A recovery copy will be saved in Backups. Restart the server from Settings to apply server settings."
        )
        .to_string()
    });
    let latest = backup
        .import
        .as_ref()
        .map_or(&backup.status, |import| &import.summary);
    [
        ("settings-backup-waiting", waiting),
        ("settings-backup-status", Some(latest.clone())),
    ]
    .into_iter()
    .filter_map(|(id, text)| {
        let text = text.filter(|text| !text.is_empty())?;
        Some(
            view.note(&text, false)
                .padding_on(Sides::TOP, Space::S6)
                .padding_on(Sides::BOTTOM, Space::ZERO)
                .id(id)
                .label(text)
                .live_region(LiveRegion::Polite)
                .into_any_element(),
        )
    })
}

pub(super) fn actions(
    view: &SettingsView,
    id: &'static str,
    row: &str,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let actions: &[_] = match id {
        "backup-export" => &[(tr!("Export…"), Action::Export)],
        "backup-restore" => &[(tr!("Choose backup…"), Action::Choose)],
        _ => &[
            (tr!("Import installed 1.x"), Action::Legacy),
            (
                tr!("Import projects and workspaces"),
                Action::LegacyProjects,
            ),
            (tr!("Choose 1.x file…"), Action::Choose),
        ],
    };
    let mut control = collection::actions(&view.layout_style()).wrap(true);
    for (index, &(ref label, action)) in actions.iter().enumerate() {
        let selector = format!("{id}-{index}");
        control = control.child(
            controls::Button::new(
                &view.layout_style(),
                format!("settings-button-{selector}"),
                label,
            )
            .named(&tr!("%@: %@", row, label))
            .enabled(!view.backup.busy)
            .on_activate(cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::Backup(action))))
            .test_selector(move || selector.clone()),
        );
    }
    let restore = id == "backup-restore";
    if restore && view.backup.import.is_some() {
        control = control.child(
            controls::Button::new(
                &view.layout_style(),
                "settings-button-backup-confirm",
                &tr!("Restore on next launch"),
            )
            .enabled(!view.backup.busy)
            .on_activate(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::Backup(Action::Confirm))))
            .test_selector(|| "backup-confirm".into()),
        );
    }
    if restore && (view.backup.import.is_some() || view.backup.pending) {
        control = control.child(
            controls::Button::new(
                &view.layout_style(),
                "settings-button-backup-cancel",
                &tr!("Cancel import"),
            )
            .enabled(!view.backup.busy)
            .on_activate(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::Backup(Action::Cancel))))
            .test_selector(|| "backup-cancel".into()),
        );
    }
    if !restore {
        return control.into_any_element();
    }
    Stack::block(&view.layout_style())
        .min_width(Length::ZERO)
        .child(control)
        .children(notes(view))
        .into_any_element()
}

pub(super) fn files(
    view: &SettingsView,
    _: &'static str,
    _: &str,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let mut control = collection::actions(&view.layout_style()).wrap(true);
    for name in ["settings.toml", "terminal.toml", "server.toml"] {
        control = control.child(
            controls::Button::new(
                &view.layout_style(),
                format!("settings-button-backup-edit-{name}"),
                name,
            )
            .on_activate(
                cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::OpenConfiguration(name))),
            ),
        );
    }
    control.into_any_element()
}

impl SettingsTab {
    #[allow(
        clippy::too_many_lines,
        reason = "Keep background backup actions and their completion handling together"
    )]
    pub(super) fn backup_action(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.view.read(cx).backup.busy {
            return;
        }
        let Ok((profile, state)) = self.model.update(cx, |model, cx| {
            model.flush_preferences(cx);
            (
                model
                    .configuration_path("settings.toml")
                    .parent()
                    .map(std::path::Path::to_path_buf),
                model.state.clone(),
            )
        }) else {
            return;
        };
        let Some(profile) = profile else { return };
        self.view.update(cx, |view, cx| {
            view.backup.busy = true;
            view.backup.status.clear();
            if matches!(
                action,
                Action::Choose | Action::Legacy | Action::LegacyProjects
            ) {
                view.backup.import = None;
            }
            view.set_error("backup-restore", None, cx);
        });
        match action {
            Action::Export => {
                let prompt = cx.prompt_for_new_path(&profile, Some("Muxy-backup.muxy"));
                cx.spawn(async move |root, cx| {
                    let result = async {
                        let Some(mut path) = prompt
                            .await
                            .map_err(|error| error.to_string())?
                            .map_err(|error| error.to_string())?
                        else {
                            return Ok(None);
                        };
                        if path.extension().is_none() {
                            path.set_extension("muxy");
                        }
                        cx.background_executor()
                            .spawn(async move {
                                crate::backup::export(&profile, &path, &state)
                                    .map_err(|error| error.to_string())
                            })
                            .await?;
                        Ok(Some(tr!("Backup exported.").to_string()))
                    }
                    .await;
                    let _ = root.update(cx, |root, cx| root.backup_finished(result, cx));
                })
                .detach();
            }
            Action::Choose => {
                let prompt = cx.prompt_for_paths(runtime::PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some(tr!("Choose Muxy backup or 1.x settings.json")),
                });
                cx.spawn(async move |root, cx| {
                    let result = async {
                        let paths = prompt
                            .await
                            .map_err(|error| error.to_string())?
                            .map_err(|error| error.to_string())?;
                        let Some(path) = paths.and_then(|paths| paths.into_iter().next()) else {
                            return Ok(None);
                        };
                        cx.background_executor()
                            .spawn(async move {
                                crate::backup::prepare(&profile, &path)
                                    .map(Some)
                                    .map_err(|error| error.to_string())
                            })
                            .await
                    }
                    .await;
                    let _ = root.update(cx, |root, cx| root.backup_prepared(result, cx));
                })
                .detach();
            }
            Action::Legacy => {
                let executor = cx.background_executor().clone();
                let work = async move {
                    executor
                        .spawn(async move {
                            crate::backup::prepare_installed(&profile)
                                .map(Some)
                                .map_err(|error| error.to_string())
                        })
                        .await
                };
                then(cx, work, Self::backup_prepared).detach();
            }
            Action::LegacyProjects => {
                let executor = cx.background_executor().clone();
                let work = async move {
                    executor
                        .spawn(async move {
                            crate::backup::installed_projects().map_err(|error| error.to_string())
                        })
                        .await
                };
                then(cx, work, move |root, import, cx| {
                    let result = import.and_then(|import| {
                        let (projects, workspaces) = root
                            .model
                            .update(cx, |model, cx| model.import_legacy_projects(&import, cx))
                            .map_err(|error| error.to_string())??;
                        import
                            .summary(projects, workspaces)
                            .map(Some)
                            .map_err(|error| error.to_string())
                    });
                    root.backup_finished(result, cx);
                })
                .detach();
            }
            Action::Confirm | Action::Cancel => {
                let import = self.view.update(cx, |view, _| view.backup.import.take());
                let executor = cx.background_executor().clone();
                let work = async move {
                    executor
                        .spawn(async move {
                            if matches!(action, Action::Cancel) {
                                if import.is_some() && crate::backup::is_pending(&profile) {
                                    return Ok(None);
                                }
                                crate::backup::cancel_pending(&profile)
                                    .map(|()| Some(tr!("Import cancelled.").to_string()))
                            } else if let Some(import) = import {
                                crate::backup::stage(&profile, &import).map(|()| None)
                            } else {
                                Ok(None)
                            }
                            .map_err(|error| error.to_string())
                        })
                        .await
                };
                then(cx, work, Self::backup_finished).detach();
            }
        }
    }

    fn backup_prepared(
        &mut self,
        result: Result<Option<crate::backup::PreparedImport>, String>,
        cx: &mut Context<Self>,
    ) {
        let result = result.map(|import| {
            self.view.update(cx, |view, _| view.backup.import = import);
            None
        });
        self.backup_finished(result, cx);
    }

    fn backup_finished(&mut self, result: Result<Option<String>, String>, cx: &mut Context<Self>) {
        let Ok(pending) = self.model.read_with(cx, |model, _| model.backup_pending()) else {
            return;
        };
        self.view.update(cx, |view, cx| {
            view.backup.busy = false;
            view.backup.pending = pending;
            match result {
                Ok(Some(message)) => view.backup.status = message,
                Ok(None) => (),
                Err(error) => view.set_error("backup-restore", Some(&error), cx),
            }
            view.results.dirty = true;
            cx.notify();
        });
    }
}

impl SettingsView {
    pub(crate) fn set_backup_pending(&mut self, pending: bool) {
        self.backup.pending = pending;
    }

    #[cfg(test)]
    pub(crate) fn review_import(
        &mut self,
        import: crate::backup::PreparedImport,
        cx: &mut Context<Self>,
    ) {
        self.backup.import = Some(import);
        cx.notify();
    }
}
