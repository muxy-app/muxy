use muxy_app_core::{PaneId, ProjectStatus, TabId, closing::runs_program, settings::CloseBehavior};
use muxy_core::tr;
use muxy_desktop_core::boot::{CloseCheckId, Work, missing_session};
use muxy_protocol::{ForegroundProcess, SessionId};

use super::{
    CloseRequest, EditError, Effect, Effects, Epoch, Msg, Quitting, Reply, S, Win,
    active::tab_project, messages::Answer, projects::Prompt,
};
use crate::desktop::dispatch;
use muxy_ui_next::DialogAnswer;

impl S {
    fn targets(&self, tabs: &[TabId], pane: Option<PaneId>, restart: bool) -> Option<Vec<PaneId>> {
        let p = tab_project(&self.state, *tabs.first()?)?;
        if p.status() == ProjectStatus::Missing {
            return None;
        }
        let mut panes = Vec::new();
        for id in tabs {
            let t = p.tabs.iter().find(|t| t.id == *id)?;
            if !restart && t.pinned && !t.detached() && (pane.is_none() || t.panes.len() == 1) {
                return None;
            }
            match pane {
                Some(id) if t.layout.contains(id) => panes.push(id),
                Some(_) => return None,
                None => panes.extend(t.layout.leaves()),
            }
        }
        Some(panes)
    }

    pub(super) fn begin_close(
        &mut self,
        window: Win,
        tabs: Vec<TabId>,
        pane: Option<PaneId>,
        restart: Option<bool>,
        out: &mut Effects,
    ) {
        if self.quitting != Quitting::Idle || self.close_request.is_some() {
            return;
        }
        let Some(panes) = (if window == Win::Quick {
            self.active(window).map(|p| vec![p])
        } else {
            self.targets(&tabs, pane, restart.is_some())
        }) else {
            return;
        };
        let ending = self.state.sessions_ended_by_closing(&panes);
        let behavior = if window == Win::Quick || restart.is_some() {
            CloseBehavior::CloseSession
        } else {
            self.settings.window.close_behavior
        };
        let request = CloseRequest {
            window,
            tabs,
            panes,
            whole_tab: pane.is_none(),
            ending,
            checking: 0,
            check: None,
            dialog: None,
            behavior,
            restart,
        };
        self.ask_pages(request.panes.clone(), Some(request), out);
    }

    pub(super) fn check_next(&mut self, mut r: CloseRequest, out: &mut Effects) {
        if r.behavior == CloseBehavior::CloseSession && self.settings.window.confirm_running_process
        {
            while let Some(&(pane, id, session)) = r.ending.get(r.checking) {
                let runtime = self.pane_runtime.get(&pane);
                if let Some(server) = self.servers.get(&id).filter(|s| s.ready())
                    && !runtime.is_some_and(|p| p.retained)
                {
                    let check = CloseCheckId::new();
                    out.push(server.epoch(id).send(Work::CheckClose {
                        check,
                        session,
                        size: self.size(pane),
                    }));
                    r.check = Some(check);
                    self.close_request = Some(r);
                    return;
                }
                if runtime.is_some_and(|p| p.live().is_some() && runs_program(p.process.as_ref())) {
                    return self.ask_close(r);
                }
                r.checking += 1;
            }
        }
        self.confirmed(r, out);
    }

    fn ask_close(&mut self, mut r: CloseRequest) {
        r.dialog = Some(self.ask(r.window, Prompt::Close));
        self.close_request = Some(r);
    }

    pub(super) fn checked(
        &mut self,
        epoch: Epoch,
        check: CloseCheckId,
        session: SessionId,
        result: Reply<Option<ForegroundProcess>>,
        out: &mut Effects,
    ) {
        let matches =
            |r: &mut CloseRequest| r.check == Some(check) && r.ending[r.checking].1 == epoch.server;
        let Some(mut r) = self.close_request.take_if(matches) else {
            return;
        };
        let (pane, id, target) = r.ending[r.checking];
        if session != target || self.state.pane_session(pane) != Some((id, target)) {
            return;
        }
        r.check = None;
        match result {
            Ok(p) if runs_program(p.as_ref()) => return self.ask_close(r),
            Err(e) if !missing_session(&e) => {
                let msg = tr!("Could not check the running process: %@", e.to_string());
                return self.fail(msg, out);
            }
            _ => {}
        }
        r.checking += 1;
        self.check_next(r, out);
    }

    pub(super) fn confirmed(&mut self, r: CloseRequest, out: &mut Effects) {
        if r.window == Win::Quick
            && self.active(Win::Quick) == r.panes.first().copied()
            && self.quitting == Quitting::Idle
        {
            return self.remove_quick(out);
        }
        let pane = (!r.whole_tab).then_some(r.panes[0]);
        if self.quitting == Quitting::Idle
            && self.targets(&r.tabs, pane, r.restart.is_some()).as_ref() == Some(&r.panes)
        {
            self.close(r, out);
        }
    }
}

impl CloseRequest {
    fn confirmation(&self) -> muxy_ui_next::Dialog {
        let (title, message, action) = if self.restart.is_some() {
            (
                tr!("Restart Terminal?"),
                tr!("A process is still running in this pane.\nRestarting the terminal ends it."),
                tr!("Restart"),
            )
        } else if self.tabs.len() > 1 {
            (
                tr!("Close Tabs?"),
                tr!(
                    "A process is still running in these tabs.\nAre you sure you want to close them?"
                ),
                tr!("Close"),
            )
        } else if !self.whole_tab {
            (
                tr!("Close Pane?"),
                tr!("A process is still running in this pane.\nAre you sure you want to close it?"),
                tr!("Close"),
            )
        } else {
            (
                tr!("Close Tab?"),
                tr!("A process is still running in this tab.\nAre you sure you want to close it?"),
                tr!("Close"),
            )
        };
        let mut dialog =
            muxy_ui_next::Dialog::confirm(title, message, action, tr!("Cancel")).danger();
        dialog.checkbox = Some(tr!("Don't ask again").into_owned());
        dialog
    }
}

impl S {
    pub(super) fn sync_tab_dialog(&mut self, out: &mut Effects) {
        for win in self.windows.keys().copied().collect::<Vec<_>>() {
            self.present_dialog(win, out);
        }
    }

    fn password_error(&self, epoch: Epoch) -> Option<String> {
        self.server_error(epoch.server)
            .filter(|_| {
                self.server_failure(epoch.server)
                    == Some(muxy_client::RemoteReason::AuthenticationFailed)
            })
            .map(str::to_owned)
    }

    fn present_dialog(&mut self, win: Win, out: &mut Effects) {
        let Some(ui) = self.windows.get_mut(&win) else {
            return;
        };
        ui.prompts.retain(|(_, p)| match p {
            Prompt::Remove(id) | Prompt::ProjectName(id) | Prompt::NewWorkspace(Some(id)) => {
                self.state.project(*id).is_some()
            }
            Prompt::RenameWorkspace(id) | Prompt::DeleteWorkspace(id) => {
                self.state.workspace(*id).is_some()
            }
            Prompt::Password(epoch) => self
                .servers
                .get(&epoch.server)
                .is_some_and(|s| s.generation == epoch.generation && s.password_needed),
            Prompt::Server(id, _) => self.servers.contains_key(id),
            _ => true,
        });
        let front = ui.prompts.front();
        if ui.presented_tab == front.map(|(key, _)| *key)
            || (cfg!(target_os = "macos")
                && !cfg!(test)
                && !rune::is_headless()
                && ui.parent.is_none())
        {
            return;
        }
        if ui.presented_tab.take().is_some() {
            ui.tab_dialog = muxy_ui_next::DialogState::default();
        }
        let Some(&(key, _)) = front else {
            return;
        };
        let prompt = &self.windows[&win].prompts[0].1;
        let password = match prompt {
            Prompt::Password(epoch) => Some(self.password_error(*epoch)),
            _ => None,
        };
        let Some(dialog) = self.dialog(key, prompt) else {
            return;
        };
        let Some(ui) = self.windows.get_mut(&win) else {
            return;
        };
        if dialog.input.is_some() {
            out.push(Effect::FocusField("tab-dialog-input".into()));
        }
        ui.presented_tab = Some(key);
        let parent = ui.parent.as_ref().filter(|_| dialog.input.is_none());
        if let Err(error) = ui.tab_dialog.present(dialog, parent, move |d, answer, tx| {
            let front = d.model.windows.get(&win).and_then(|u| u.prompts.front());
            let Some((_, prompt)) = front.filter(|(id, _)| *id == key) else {
                return;
            };
            let reply = match answer {
                DialogAnswer::Chosen {
                    input: Some(name), ..
                } => match prompt {
                    Prompt::Password(e) if !d.model.epochs().any(|epoch| epoch == *e) => {
                        Answer::Cancel
                    }
                    Prompt::Password(epoch) => match d.runner.passwords.set(epoch.server, name) {
                        Ok(()) => Answer::Confirm,
                        Err(error) => {
                            dispatch(d, Msg::EditFailed(EditError::Change(error.to_string())), tx);
                            Answer::Cancel
                        }
                    },
                    _ => Answer::Name(name),
                },
                DialogAnswer::Chosen { index, checked, .. }
                    if matches!(prompt, Prompt::Update(..) | Prompt::Consent(_)) =>
                {
                    Answer::Update(index, checked)
                }
                DialogAnswer::Chosen { checked: true, .. } if matches!(prompt, Prompt::Git(_)) => {
                    Answer::Checked
                }
                DialogAnswer::Chosen { checked, .. } => {
                    if checked
                        && matches!(prompt, Prompt::Close)
                        && let Err(error) = d.model.settings.set_confirm_running_process(
                            false,
                            &d.runner.state_path.with_file_name("settings.toml"),
                        )
                    {
                        dispatch(d, Msg::EditFailed(EditError::Change(error.to_string())), tx);
                    }
                    Answer::Confirm
                }
                DialogAnswer::Cancelled => Answer::Cancel,
            };
            dispatch(d, Msg::Answer(win, key, reply), tx);
        }) {
            out.push(Msg::Answer(win, key, Answer::Cancel).dispatch());
            self.fail(error, out);
        } else if let Some(error) = password {
            ui.tab_dialog.secure_input(error);
        } else if ui.tab_dialog.request().is_some_and(|q| q.input.is_some()) {
            ui.tab_dialog.editor();
        }
    }

    fn dialog(
        &self,
        key: super::window::DialogId,
        prompt: &Prompt,
    ) -> Option<muxy_ui_next::Dialog> {
        use muxy_ui_next::Dialog;
        let form = |label: std::borrow::Cow<'_, str>, title| {
            let primary = if matches!(prompt, Prompt::NewWorkspace(_)) {
                tr!("Create")
            } else {
                tr!("Save")
            };
            let mut form = Dialog::form(label, primary, tr!("Cancel"));
            form.input = Some((title, String::new()));
            form
        };
        Some(match prompt {
            Prompt::Group(_)=>form(tr!("Group"),String::new()),
            Prompt::Password(epoch) => {
                let entry = self.settings.server(epoch.server)?;
                let mut dialog = Dialog::form(
                    tr!("Password for %@", &entry.name),
                    tr!("Connect"),
                    tr!("Cancel"),
                );
                dialog.input = Some((String::new(), String::new()));
                dialog.message =
                    tr!("%@ · Muxy keeps it in memory until it quits.", &entry.ssh).into_owned();
                dialog
            }
            Prompt::Git(q) => q.1.clone(),
            Prompt::Consent(dialog) | Prompt::Extension(dialog,_) | Prompt::Update(dialog,..) | Prompt::Settings(dialog,_) => *dialog.clone(),
            Prompt::TerminalReset => Dialog::confirm(tr!("Reset Terminal Settings?"),tr!("Every setting on the Terminal page, including key bindings, returns to its default."),tr!("Reset"),tr!("Cancel")).danger(),
            Prompt::Background => Dialog::confirm(
                tr!("Allow Muxy to Run in the Background?"),
                tr!(
                    "macOS ended your terminals when Muxy quit, because Muxy isn't allowed to run in the background. To keep them running, allow Muxy to run in the background in Login Items settings."
                ),
                tr!("Open Login Items"),
                tr!("Not Now"),
            ),
            Prompt::Layout(change) => Dialog::confirm(
                tr!("Apply Layout?"),
                change.message.clone(),
                tr!("Apply Layout"),
                tr!("Cancel"),
            )
            .danger(),
            Prompt::Remove(id) => {
                let p = self.state.project(*id)?;
                if p.parent_id.is_some() && p.status() != ProjectStatus::Available {
                    Dialog::confirm(tr!("Remove Worktree?"),tr!("Remove “%@” from every client? Its folder is already gone. All of its terminal sessions will end, including those displayed in other clients, and their saved output will be discarded.",&p.name),tr!("Remove"),tr!("Cancel")).danger()
                } else {
                    Dialog::confirm(tr!("Remove Project?"),tr!("Remove “%@” from every client? All of its terminal sessions will end, including those displayed in other clients, and their saved output will be discarded. The folder and its files will stay on disk.",&p.name),tr!("Remove"),tr!("Cancel")).danger()
                }
            }
            Prompt::Server(id, restart) => {
                server_dialog(self.settings.server(*id).map(|e| e.name.as_str()), *restart)
            }
            Prompt::Create(path) | Prompt::CreatePicked(path, _) => Dialog::confirm(
                tr!("Create Project Folder?"),
                tr!(
                    "Muxy will create \"%@\" and add it as a project.",
                    path.display().to_string()
                ),
                tr!("Create & Add"),
                tr!("Cancel"),
            ),
            Prompt::ProjectName(id) => {
                let p = self.state.project(*id)?;
                form(
                    if p.parent_id.is_some() {
                        tr!("Rename Worktree")
                    } else {
                        tr!("Rename Project")
                    },
                    p.name.clone(),
                )
            }
            Prompt::Rename(_, title) => form(tr!("Rename Tab"), title.clone()),
            Prompt::NewWorkspace(_) => form(tr!("New Workspace"), String::new()),
            Prompt::RenameWorkspace(id) | Prompt::DeleteWorkspace(id) => {
                let w = self.state.workspace(*id)?;
                if matches!(prompt, Prompt::DeleteWorkspace(_)) {
                    Dialog::confirm(
                        tr!("Delete Workspace?"),
                        tr!("Delete “%@”? Its projects will not be removed.", &w.name),
                        tr!("Delete"),
                        tr!("Cancel"),
                    )
                    .danger()
                } else {
                    form(tr!("Rename Workspace"), w.name.clone())
                }
            }
            Prompt::Close => {
                let r = self
                    .close_request
                    .as_ref()
                    .filter(|r| r.dialog == Some(key))?;
                r.confirmation()
            }
            Prompt::Recovery => return None,
        })
    }
}

fn server_dialog(name: Option<&str>, restart: bool) -> muxy_ui_next::Dialog {
    let title = match (restart, name) {
        (true, None) => tr!("Restart Server?"),
        (false, None) => tr!("Stop Server?"),
        (true, Some(name)) => tr!("Restart the Server on %@?", name),
        (false, Some(name)) => tr!("Stop the Server on %@?", name),
    };
    let action = if restart { tr!("Restart") } else { tr!("Stop") };
    let message = match name {
        Some(name) => tr!(
            "All running terminal sessions on %@ will end. Saved terminal output and settings will remain.",
            name
        ),
        None => tr!(
            "All running terminal sessions on this computer will end. Saved terminal output and settings will remain."
        ),
    };
    muxy_ui_next::Dialog::confirm(title, message, action, tr!("Cancel")).danger()
}
