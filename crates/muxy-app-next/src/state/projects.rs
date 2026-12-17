use std::path::{Path, PathBuf};

use muxy_app_core::{
    AppState, ProjectId, ProjectStatus, ServerId, WorkspaceId, backup, settings::Settings,
};
use muxy_core::{files::canonicalize, paths::path_eq, tr};
use muxy_desktop_core::boot::Work;
use muxy_protocol::ProjectPatch;

use super::messages::{Answer, Picker, ProjectCmd};
use super::window::DialogId;
use super::{Effect, Effects, Msg, Quitting, S, Then, Win};

pub(super) enum Prompt {
    Background,
    TerminalReset,
    Update(Box<muxy_ui_next::Dialog>, super::Epoch, String),
    Consent(Box<muxy_ui_next::Dialog>),
    Extension(Box<muxy_ui_next::Dialog>, super::extensions::Response),
    Settings(Box<muxy_ui_next::Dialog>, Option<Box<Effect>>),
    Git(Box<super::git::Confirmation>),
    Password(super::Epoch),
    Group(Vec<ServerId>),
    NewWorkspace(Option<ProjectId>),
    RenameWorkspace(WorkspaceId),
    DeleteWorkspace(WorkspaceId),
    Layout(Box<super::layouts::Replacement>),
    Rename(muxy_app_core::TabId, String),
    Close,
    Create(PathBuf),
    Remove(ProjectId),
    Recovery,
    CreatePicked(PathBuf, std::sync::Arc<std::sync::atomic::AtomicBool>),
    Server(ServerId, bool),
    ProjectName(ProjectId),
}

impl S {
    fn folder_action(&self, id: ProjectId, reveal: bool) -> Option<Effect> {
        let p = self
            .state
            .project(id)
            .filter(|p| p.status() == ProjectStatus::Available)?;
        if reveal {
            p.server_id
                .is_local()
                .then(|| Effect::Reveal(p.directory.clone()))
        } else {
            Some(Effect::Copy(p.directory.to_string_lossy().into_owned()))
        }
    }

    pub(super) fn project_command(&mut self, win: Win, cmd: ProjectCmd, out: &mut Effects) {
        use ProjectCmd::{
            Add, CreateFolder, Edit, Import, Move, OpenFolder, OpenFolders, PickFolder, PickLogo,
            Recovery, Refresh, Remove, Restore, Select,
        };
        if self.quitting != Quitting::Idle {
            return;
        }
        let local = ServerId::local();
        match cmd {
            ProjectCmd::CopyPath(id) => out.extend(self.folder_action(id, false)),
            ProjectCmd::RevealPath(id) => out.extend(self.folder_action(id, true)),
            Select(project) => {
                if let Some(id) = self.state.project_server(project)
                    && self.servers.contains_key(&id)
                    && self.state.select_project(project).is_ok()
                {
                    self.state.reveal_current_project();
                    out.push(Effect::save());
                    self.sync_visible(out);
                    if !id.is_local() {
                        self.connect(id, Work::Connect, out);
                    }
                }
            }
            Refresh => {
                self.icons.revision += 1;
                self.state.refresh_project_statuses();
                self.sync_visible(out);
            }
            OpenFolders(paths) => {
                self.pending_folders
                    .extend(paths.into_iter().filter(|p| p.is_dir()));
                let server = &self.servers[&local];
                if server.catalog.identified || server.disconnected() {
                    self.resume_folders(out);
                }
            }
            OpenFolder(path) => self.open_folder(local, path, true, out),
            Add(id, path) => self.open_folder(id, path, false, out),
            CreateFolder(path) if path.exists() => self.open_folder(local, path, false, out),
            CreateFolder(path) => {
                self.ask(win, Prompt::Create(path));
            }
            Remove(project) if self.state.project(project).is_some() => {
                self.ask(win, Prompt::Remove(project));
            }
            Remove(_) => {}
            Recovery => {
                self.ask(win, Prompt::Recovery);
            }
            Restore(index) => {
                if let Some(removed) = self.state.removed_projects().get(index) {
                    let server = removed.server_id;
                    out.push(Effect::edit(move |state| {
                        let id = state.restore_removed_project(index)?;
                        state.open_terminal_tab(id)?;
                        Ok(Then::Added(id, server))
                    }));
                }
            }
            Edit(id, patch) => {
                super::transact(out, Then::Project(None), move |state| match patch {
                    ProjectPatch::Name(name) => state.rename_project(id, &name),
                    ProjectPatch::Icon(icon) => state.set_project_icon(id, icon),
                    ProjectPatch::Logo(logo) => state.set_project_logo(id, logo),
                    ProjectPatch::Color(color) => state.set_project_color(id, color.parse()?),
                });
            }
            Move(from, to) => {
                if let Some(index) = self.state.projects().iter().position(|p| p.id == to) {
                    super::transact(out, Then::Project(None), move |s| {
                        s.move_project(from, index)
                    });
                }
            }
            PickFolder => self.pick_folder(win, out),
            PickLogo(id) => {
                if let Some(p) = self
                    .state
                    .project(id)
                    .filter(|p| p.status() == ProjectStatus::Available)
                {
                    let start = p.server_id.is_local().then(|| p.directory.clone());
                    out.push(Effect::Pick(win, Picker::Logo(id), start));
                }
            }
            Import(import) => {
                let settings = Box::new(self.settings.clone());
                out.push(Effect::edit(move |state| {
                    *state = import
                        .state
                        .merge_configuration(state)
                        .map_err(|error| super::EditError::Change(error.to_string()))?;
                    let prefs =
                        backup::remap_project_settings(import.settings, &import.state, state);
                    Ok(Then::Import(settings, Box::new(prefs)))
                }));
            }
        }
    }

    fn pick_folder(&mut self, win: Win, out: &mut Effects) {
        if let Some(root) = self
            .windows
            .get(&win)
            .and_then(|ui| ui.palette.browse_root())
        {
            self.palette_event(win, None, out);
            out.push(Effect::Pick(win, Picker::Project, Some(root)));
            return;
        }
        let root = self.settings.projects.search_root.clone();
        out.push(Effect::Pick(win, Picker::Folder, root));
    }
    pub(super) fn resume_folders(&mut self, out: &mut Effects) {
        for path in self.pending_folders.drain(..) {
            let cmd = Msg::Project(Win::Main, ProjectCmd::OpenFolder(path));
            out.push(cmd.dispatch());
        }
    }

    pub(super) fn project_at(&self, id: ServerId, path: &Path) -> (Option<ProjectId>, bool) {
        let projects = || self.state.projects().iter().filter(|p| p.server_id == id);
        let exact = projects().find(|p| {
            if id.is_local() {
                path_eq(&p.directory, path)
            } else {
                p.directory == path
            }
        });
        let matched = exact
            .or_else(|| {
                if !id.is_local() {
                    return None;
                }
                let key = canonicalize(path).ok()?;
                projects().find(|p| canonicalize(&p.directory).as_ref().ok() == Some(&key))
            })
            .map(|p| p.id);
        (matched, exact.is_some())
    }

    pub(super) fn open_folder(
        &mut self,
        id: ServerId,
        path: PathBuf,
        launch: bool,
        out: &mut Effects,
    ) {
        if id.is_local() && !path.is_dir() {
            return self.fail(
                tr!("Choose an existing folder, or use Create & Add Project."),
                out,
            );
        }
        let (matched, exact) = self.project_at(id, &path);
        let select = !launch && exact;
        let connect = (!select || !id.is_local()).then_some(id);
        out.push(Effect::edit(move |state| {
            let project = if let Some(project) = matched {
                state.refresh_project_statuses();
                state.join_active_workspace(project);
                project
            } else {
                state.add_project(id, path)?
            };
            if select {
                state.select_project(project)?;
            } else {
                state.open_terminal_tab(project)?;
            }
            Ok(if matched.is_some() {
                Then::Project(connect)
            } else {
                Then::Added(project, id)
            })
        }));
    }

    pub(super) fn project_saved(
        &mut self,
        previous: &AppState,
        connect: Option<ServerId>,
        out: &mut Effects,
    ) {
        for id in self.servers.keys().copied().collect::<Vec<_>>() {
            self.replay(id, out);
            if connect == Some(id)
                || (!id.is_local()
                    && self.state.project_intents(id).len() > previous.project_intents(id).len())
            {
                self.connect(id, Work::Connect, out);
            }
        }
        self.sync_visible(out);
    }

    pub(super) fn ask(&mut self, win: Win, prompt: Prompt) -> DialogId {
        let ui = self.windows.entry(win).or_default();
        if let Some((key, _)) = ui.prompts.iter().find(|(_, p)| match (p, &prompt) {
            (Prompt::Server(a, x), Prompt::Server(b, y)) => a == b && x == y,
            (Prompt::Password(a), Prompt::Password(b)) => a == b,
            _ => false,
        }) {
            return *key;
        }
        ui.next_dialog += 1;
        let id = DialogId(ui.next_dialog);
        ui.prompts.push_back((id, prompt));
        id
    }

    pub(super) fn answer(&mut self, win: Win, key: DialogId, answer: Answer, out: &mut Effects) {
        let take = |ui: &mut super::window::WindowUi| ui.prompts.pop_front_if(|(id, _)| *id == key);
        let Some((_, prompt)) = self.windows.get_mut(&win).and_then(take) else {
            return;
        };
        match (prompt, answer) {
            (Prompt::Password(epoch), answer) => {
                if matches!(answer, Answer::Confirm)
                    && let Some(server) = self.server(epoch)
                {
                    server.password_needed = false;
                    self.connect(epoch.server, Work::Connect, out);
                } else {
                    self.cancel_remote(epoch.server);
                }
            }
            (Prompt::TerminalReset, Answer::Confirm) => {
                out.push(Effect::Preference("terminal-reset", String::new()));
            }
            (Prompt::Background, Answer::Confirm) => out.push(Effect::OpenLoginItems),
            (Prompt::Layout(change), Answer::Confirm) => self.apply_layout(*change, out),
            (Prompt::Close, answer) => {
                if let Some(r) = self
                    .close_request
                    .take_if(|r| r.window == win && r.dialog == Some(key))
                    && matches!(answer, Answer::Confirm)
                {
                    self.confirmed(r, out);
                }
            }
            _ if self.quitting != Quitting::Idle => {}
            (Prompt::Group(ids), Answer::Name(name)) if !name.trim().is_empty() => {
                out.push(Effect::Manage(super::remotes::Job::List(ids, Some(name))));
            }
            (Prompt::Update(_, epoch, version), Answer::Update(index, checked)) => {
                self.choose_update(win, epoch, version, index, checked, out);
            }
            (Prompt::Consent(_), a) => self.consent(key, &a, out),
            (Prompt::Extension(_, f), a) => f(self, a, out),
            (Prompt::Settings(_, Some(effect)), Answer::Confirm) => out.push(*effect),
            (Prompt::Git(q), a @ (Answer::Confirm | Answer::Checked)) => {
                self.approve_git(*q, matches!(a, Answer::Checked), out);
            }
            (Prompt::NewWorkspace(project), Answer::Name(name)) => {
                super::transact(out, Then::Changed, move |s| {
                    let id = s.create_workspace(name.trim())?;
                    if let Some(project) = project {
                        s.set_workspace_member(id, project, true)
                    } else {
                        s.select_workspace(Some(id))
                    }
                });
                if project.is_none() {
                    self.sidebar_action(super::sidebar::Action::Focus(None), out);
                }
            }
            (Prompt::RenameWorkspace(id), Answer::Name(name)) => {
                super::transact(out, Then::Changed, move |s| {
                    s.rename_workspace(id, name.trim())
                });
            }
            (Prompt::DeleteWorkspace(id), Answer::Confirm) => {
                super::transact(out, Then::Changed, move |s| s.delete_workspace(id));
            }
            (Prompt::ProjectName(id), Answer::Name(name)) => {
                self.project_command(win, ProjectCmd::Edit(id, ProjectPatch::Name(name)), out);
            }
            (Prompt::Server(id, restart), Answer::Confirm) => {
                use super::messages::ServerCmd::{Restart, Stop};
                self.server_command(if restart { Restart(id) } else { Stop(id) }, out);
            }
            (Prompt::CreatePicked(path, token), answer) => {
                self.create_picked(win, path, &token, matches!(answer, Answer::Confirm), out);
            }
            (Prompt::Rename(id, _), Answer::Name(name)) => {
                self.tab_command(
                    win,
                    super::tabs::TabCmd::Title(id, Some(name.trim().to_owned())),
                    out,
                );
            }
            (Prompt::Create(path), Answer::Confirm) => {
                out.push(Effect::CreateFolder(win, path));
            }
            (Prompt::Recovery, Answer::Restore(index)) => {
                self.project_command(win, ProjectCmd::Restore(index), out);
            }
            (Prompt::Remove(project), Answer::Confirm) => {
                if let Some(id) = self.state.project_server(project) {
                    self.leave_child(project, out);
                    super::transact(out, Then::Removed(id), move |state| {
                        for session in state.remove_project(project)? {
                            state.queue_discard(id, session);
                        }
                        Ok(())
                    });
                }
            }
            _ => {}
        }
    }

    pub(super) fn picked(
        &mut self,
        win: Win,
        picker: Picker,
        result: Result<Option<PathBuf>, String>,
        out: &mut Effects,
    ) {
        match result {
            Ok(Some(path)) => match picker {
                Picker::Project => self.open_folder(ServerId::local(), path, true, out),
                Picker::Folder => {
                    self.project_command(win, ProjectCmd::Add(ServerId::local(), path), out);
                }
                Picker::Logo(id) => self.load_logo(win, id, path, out),
            },
            Err(error) => self.fail(error, out),
            Ok(None) => {}
        }
    }
}

pub(super) fn keep_preferences(
    path: &Path,
    current: &mut Settings,
    legacy: &Settings,
) -> Result<(), String> {
    let before = current.worktrees.clone();
    for (project, location) in &legacy.worktrees.projects {
        current
            .worktrees
            .projects
            .entry(*project)
            .or_insert_with(|| location.clone());
    }
    if before != current.worktrees {
        current.save_worktrees(path).map_err(|e| e.to_string())?;
    }
    for (project, prompt) in &legacy.ai.project_pr_prompts {
        if !current.ai.project_pr_prompts.contains_key(project) {
            current.ai = Settings::save_ai_entry(path, "project_pr_prompts", project, Some(prompt))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
