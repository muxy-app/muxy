use muxy_ui::runtime::{self, AnyElement, Context, IntoElement};
use muxy_ui::task::then;
use muxy_ui::{
    LiveRegion,
    controls::{self, collection},
};

use super::{Category, SettingsEvent, SettingsView, fields, tab::SettingsTab};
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

pub(super) fn rows(view: &SettingsView, cx: &mut Context<SettingsView>) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    for field in fields::matching(view, Category::Backup) {
        rows.push(field.row(view, cx));
        if field.setting.id == "backup-restore" {
            let status = view
                .backup_import
                .as_ref()
                .map_or(view.backup_status.as_str(), |import| &import.summary);
            if !status.is_empty() {
                rows.push(
                    view.note(status, false)
                        .id("settings-backup-status")
                        .label(status.to_owned())
                        .live_region(LiveRegion::Polite)
                        .into_any_element(),
                );
            }
        }
    }
    rows
}

pub(super) fn actions(
    view: &SettingsView,
    id: &'static str,
    row: &str,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let actions: &[_] = match id {
        "backup-export" => &[(tr!("Export…"), Action::Export)],
        "backup-restore" => &[(tr!("Choose file…"), Action::Choose)],
        _ => &[
            (tr!("Import installed 1.x"), Action::Legacy),
            (
                tr!("Import projects and workspaces"),
                Action::LegacyProjects,
            ),
            (tr!("Choose file…"), Action::Choose),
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
            .enabled(!view.backup_busy)
            .on_activate(cx.listener(move |_, _, _, cx| cx.emit(SettingsEvent::Backup(action))))
            .test_selector(move || selector.clone()),
        );
    }
    if id == "backup-restore" {
        control = control.child(
            controls::Button::new(
                &view.layout_style(),
                "settings-button-backup-confirm",
                &tr!("Restore on next launch"),
            )
            .enabled(!view.backup_busy && view.backup_import.is_some())
            .on_activate(
                cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::Backup(Action::Confirm))),
            ),
        );
        control = control.child(
            controls::Button::new(
                &view.layout_style(),
                "settings-button-backup-cancel",
                &tr!("Cancel import"),
            )
            .enabled(!view.backup_busy)
            .on_activate(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::Backup(Action::Cancel)))),
        );
    }
    control.into_any_element()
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
        if self.view.read(cx).backup_busy {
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
            view.backup_busy = true;
            if matches!(
                action,
                Action::Choose | Action::Legacy | Action::LegacyProjects
            ) {
                view.backup_import = None;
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
                let import = self.view.update(cx, |view, _| view.backup_import.take());
                let executor = cx.background_executor().clone();
                let work = async move {
                    executor
                        .spawn(async move {
                            if matches!(action, Action::Cancel) {
                                crate::backup::cancel_pending(&profile)
                                    .map(|()| Some(tr!("Import cancelled.").to_string()))
                            } else if let Some(import) = import {
                                crate::backup::stage(&profile, &import)
                                    .map(|()| Some(tr!(
                                        "Import ready. Quit and reopen Muxy to restore it. A recovery copy will be saved in Backups. Restart the server from Settings to apply server settings."
                                    ).to_string()))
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
            import.map(|import| {
                let summary = import.summary.clone();
                self.view
                    .update(cx, |view, _| view.backup_import = Some(import));
                summary
            })
        });
        self.backup_finished(result, cx);
    }

    fn backup_finished(&mut self, result: Result<Option<String>, String>, cx: &mut Context<Self>) {
        self.view.update(cx, |view, cx| {
            view.backup_busy = false;
            match result {
                Ok(Some(message)) => view.backup_status = message,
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
        if pending {
            self.backup_status = tr!(
                "An import is ready for the next launch. Quit and reopen Muxy to apply it, or cancel the import here."
            ).to_string();
        }
    }
}
