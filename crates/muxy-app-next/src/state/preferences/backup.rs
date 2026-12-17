use super::{
    Desktop, El, Key, Kit, Msg, Tx, Win, alert, dispatch,
    editors::{button, group},
    tr, tr_key, translate,
};
use crate::state::messages::ProjectCmd;
use muxy_desktop_core::backup::{self, PreparedImport};
use std::path::PathBuf;

#[derive(Default)]
pub(in crate::state) struct Backup {
    busy: bool,
    review: Option<PreparedImport>,
    pub status: String,
}

impl Backup {
    pub(super) fn controls(&self, k: &Kit, id: Key, name: &str) -> El {
        let mut buttons = group(k).key(id).shrink();
        let mut add = |key: Key, label: Key| {
            let title = translate(label);
            let enabled = !self.busy && (key != "confirm" || self.review.is_some());
            let action = button(k, format!("{id}-{key}"), title.clone(), enabled)
                .label(tr!("%@: %@", name, &title));
            buttons
                .push_child(action.on_press(move |d: &mut Desktop, tx: &mut Tx| start(d, key, tx)));
        };
        match id {
            "backup-export" => add("export", tr_key!("Export…")),
            "backup-restore" => {
                add("choose", tr_key!("Choose file…"));
                add("confirm", tr_key!("Restore on next launch"));
                add("cancel", tr_key!("Cancel import"));
            }
            "backup-legacy" => {
                add("legacy", tr_key!("Import installed 1.x"));
                add("projects", tr_key!("Import projects and workspaces"));
                add("choose", tr_key!("Choose file…"));
            }
            _ => {
                for file in ["settings.toml", "terminal.toml", "server.toml"] {
                    add(file, file);
                }
            }
        }
        buttons
    }
}
pub(super) fn start(d: &mut Desktop, key: Key, tx: &mut Tx) {
    if d.model.backup.busy {
        return;
    }
    for (id, v) in d.model.preferences.pending() {
        dispatch(d, Msg::Preference(id, v), tx);
    }
    let save = key == "export";
    if save || key == "choose" {
        let mut options = rune::FileDialogOptions::default();
        let picked = move |d: &mut Desktop, r: rune::FileDialogResult, _: &mut Tx| match r {
            Ok(Some(p)) => run(d, key, p),
            Ok(None) => {}
            Err(e) => d.model.backup.status = e.to_string(),
        };
        if save {
            options.directory = d.runner.state_path.parent().map(PathBuf::from);
            options.file_name = Some("Muxy-backup.muxy".into());
            tx.save_file(options, picked);
        } else {
            tx.open_file(options, picked);
        }
    } else {
        run(d, key, d.runner.state_path.with_file_name(key));
    }
}
fn run(d: &mut Desktop, key: Key, mut file: PathBuf) {
    let Some(handle) = d.runner.handle.clone() else {
        return;
    };
    let mut root = d.runner.state_path.clone();
    root.pop();
    let state = d.model.state.clone();
    let b = &mut d.model.backup;
    b.busy = true;
    let reviewing = matches!(key, "confirm" | "cancel" | "choose" | "legacy" | "projects");
    let review = reviewing.then(|| b.review.take()).flatten();
    std::thread::spawn(move || {
        let mut prepared = None;
        let mut projects = None;
        let operation = || -> muxy_app_core::backup::Result<String> {
            let message = match key {
                "export" => {
                    if file.extension().is_none() {
                        file.set_extension("muxy");
                    }
                    backup::export(&root, &file, &state)?;
                    tr!("Backup exported.")
                }
                "projects" => {
                    let p = backup::installed_projects()?;
                    let merged = p.state.merge_configuration(&state)?;
                    let summary = p.summary(
                        merged.projects().len() - state.projects().len(),
                        merged.workspaces().len() - state.workspaces().len(),
                    )?;
                    projects = Some(Box::new(p));
                    return Ok(summary);
                }
                "choose" | "legacy" => {
                    let p = if key == "choose" {
                        backup::prepare(&root, &file)?
                    } else {
                        backup::prepare_installed(&root)?
                    };
                    let summary = p.summary.clone();
                    prepared = Some(p);
                    return Ok(summary);
                }
                "cancel" => {
                    backup::cancel_pending(&root)?;
                    tr!("Import cancelled.")
                }
                "confirm" => {
                    backup::stage(
                        &root,
                        &review.ok_or_else(|| tr!("No import selected").into_owned())?,
                    )?;
                    tr!(
                        "Import ready. Quit and reopen Muxy to restore it. A recovery copy will be saved in Backups. Restart the server from Settings to apply server settings."
                    )
                }
                _ => {
                    std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&file)?;
                    muxy_desktop_core::opener::open_in_text_editor(&file)?;
                    return Ok(String::new());
                }
            };
            Ok(message.into_owned())
        };
        let result = operation().map_err(|e| e.to_string());
        handle.update(move |d, tx| {
            let b = &mut d.model.backup;
            b.busy = false;
            if reviewing {
                b.review = prepared;
            }
            match result {
                Ok(v) if !v.is_empty() => b.status = v,
                Err(e) => alert(d, tx, e),
                _ => {}
            }
            if let Some(p) = projects {
                dispatch(d, Msg::Project(Win::Main, ProjectCmd::Import(p)), tx);
            }
        });
    });
}
