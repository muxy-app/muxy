use std::path::{Path, PathBuf};

use muxy_app_core::{AppState, ProjectId, ProjectStatus, ServerId, backup, settings::Settings};
use muxy_core::{files::canonicalize, paths::path_eq, tr};
use muxy_desktop_core::boot::Work;
use muxy_protocol::ProjectPatch;

use super::messages::{Answer, Picker, ProjectCmd};
use super::window::DialogId;
use super::{Effect, Msg, Quitting, S, Then, Win};

pub(super) enum Prompt {
    Close,
    Create(PathBuf),
    Remove(ProjectId),
    Recovery,
}

impl S {
    pub(super) fn project_command(&mut self, win: Win, cmd: ProjectCmd, effects: &mut Vec<Effect>) {
        use ProjectCmd::{
            Add, CreateFolder, Edit, Import, Move, OpenFolder, OpenFolders, PickFolder, PickLogo,
            Recovery, Refresh, Remove, Restore, Select,
        };
        if self.quitting != Quitting::Idle {
            return;
        }
        let local = ServerId::local();
        match cmd {
            Select(project) => {
                if let Some(id) = self.state.project_server(project)
                    && self.servers.contains_key(&id)
                    && self.state.select_project(project).is_ok()
                {
                    self.state.reveal_current_project();
                    effects.push(self.save());
                    self.sync_visible(effects);
                    if !id.is_local() {
                        self.connect(id, Work::Connect, effects);
                    }
                }
            }
            Refresh => {
                self.state.refresh_project_statuses();
                self.sync_visible(effects);
            }
            OpenFolders(paths) => {
                self.pending_folders
                    .extend(paths.into_iter().filter(|p| p.is_dir()));
                let server = &self.servers[&local];
                if server.catalog.identified || server.disconnected() {
                    self.resume_folders(effects);
                }
            }
            OpenFolder(path) => self.open_folder(local, path, true, effects),
            Add(id, path) => self.open_folder(id, path, false, effects),
            CreateFolder(path) if path.exists() => self.open_folder(local, path, false, effects),
            CreateFolder(path) => self.ask(win, Prompt::Create(path)),
            Remove(project) if self.state.project(project).is_some() => {
                self.ask(win, Prompt::Remove(project));
            }
            Remove(_) => {}
            Recovery => self.ask(win, Prompt::Recovery),
            Restore(index) => {
                if let Some(removed) = self.state.removed_projects().get(index) {
                    self.transact(
                        Then::Project(Some(removed.server_id)),
                        |state| {
                            let id = state.restore_removed_project(index)?;
                            state.open_terminal_tab(id).map(drop)
                        },
                        effects,
                    );
                }
            }
            Edit(id, patch) => self.transact(
                Then::Project(None),
                |state| match patch {
                    ProjectPatch::Name(name) => state.rename_project(id, &name),
                    ProjectPatch::Icon(icon) => state.set_project_icon(id, icon),
                    ProjectPatch::Logo(logo) => state.set_project_logo(id, logo),
                    ProjectPatch::Color(color) => state.set_project_color(id, color.parse()?),
                },
                effects,
            ),
            Move(from, to) => {
                if let Some(index) = self.state.projects().iter().position(|p| p.id == to) {
                    self.transact(
                        Then::Project(None),
                        |s| s.move_project(from, index),
                        effects,
                    );
                }
            }
            PickFolder => effects.push(Effect::Pick(
                win,
                Picker::Folder,
                self.settings.projects.search_root.clone(),
            )),
            PickLogo(id) => {
                if let Some(p) = self
                    .state
                    .project(id)
                    .filter(|p| p.status() == ProjectStatus::Available)
                {
                    let start = p.server_id.is_local().then(|| p.directory.clone());
                    effects.push(Effect::Pick(win, Picker::Logo(id), start));
                }
            }
            Import(import) => match import.state.merge_configuration(&self.state) {
                Ok(merged) => {
                    let prefs =
                        backup::remap_project_settings(import.settings, &import.state, &merged);
                    let then = Then::Import(Box::new(self.settings.clone()), Box::new(prefs));
                    effects.push(Effect::Save(Box::new(merged), then));
                }
                Err(error) => self.fail(error.to_string(), effects),
            },
        }
    }

    pub(super) fn resume_folders(&mut self, effects: &mut Vec<Effect>) {
        for path in self.pending_folders.drain(..) {
            let cmd = Msg::Project(Win::Main, ProjectCmd::OpenFolder(path));
            effects.push(Effect::Dispatch(Box::new(cmd)));
        }
    }

    fn open_folder(
        &mut self,
        id: ServerId,
        path: PathBuf,
        launch: bool,
        effects: &mut Vec<Effect>,
    ) {
        if id.is_local() && !path.is_dir() {
            self.fail(
                tr!("Choose an existing folder, or use Create & Add Project.").into_owned(),
                effects,
            );
            return;
        }
        let projects = || self.state.projects().iter().filter(|p| p.server_id == id);
        let exact = projects().find(|p| {
            if id.is_local() {
                path_eq(&p.directory, &path)
            } else {
                p.directory == path
            }
        });
        let matched = exact
            .or_else(|| {
                if !id.is_local() {
                    return None;
                }
                let key = canonicalize(&path).ok()?;
                projects().find(|p| canonicalize(&p.directory).as_ref().ok() == Some(&key))
            })
            .map(|p| p.id);
        let select = !launch && exact.is_some();
        let connect = (!select || !id.is_local()).then_some(id);
        self.transact(
            Then::Project(connect),
            |state| {
                let project = if let Some(project) = matched {
                    state.refresh_project_statuses();
                    state.join_active_workspace(project);
                    project
                } else {
                    state.add_project(id, path)?
                };
                if select {
                    state.select_project(project)
                } else {
                    state.open_terminal_tab(project).map(drop)
                }
            },
            effects,
        );
    }

    pub(super) fn project_saved(
        &mut self,
        previous: &AppState,
        connect: Option<ServerId>,
        effects: &mut Vec<Effect>,
    ) {
        for id in self.servers.keys().copied().collect::<Vec<_>>() {
            self.replay(id, effects);
            if connect == Some(id)
                || (!id.is_local()
                    && self.state.project_intents(id).len() > previous.project_intents(id).len())
            {
                self.connect(id, Work::Connect, effects);
            }
        }
        self.sync_visible(effects);
    }

    pub(super) fn ask(&mut self, win: Win, prompt: Prompt) {
        let ui = self.windows.entry(win).or_default();
        if ui.prompt.is_none() {
            ui.next_dialog += 1;
            ui.prompt = Some((DialogId(ui.next_dialog), prompt));
        }
    }

    pub(super) fn answer(
        &mut self,
        win: Win,
        key: DialogId,
        answer: Answer,
        effects: &mut Vec<Effect>,
    ) {
        let Some((_, prompt)) = self
            .windows
            .entry(win)
            .or_default()
            .prompt
            .take_if(|(id, _)| *id == key)
        else {
            return;
        };
        if self.quitting != Quitting::Idle {
            return;
        }
        match (prompt, answer) {
            (Prompt::Close, answer) => {
                if let Some(r) = self
                    .close_request
                    .take_if(|r| r.window == win && r.dialog == Some(key))
                    && matches!(answer, Answer::Confirm)
                {
                    self.confirmed(r, effects);
                }
            }
            (Prompt::Create(path), Answer::Confirm) => {
                effects.push(Effect::CreateFolder(win, path));
            }
            (Prompt::Recovery, Answer::Restore(index)) => {
                self.project_command(win, ProjectCmd::Restore(index), effects);
            }
            (Prompt::Remove(project), Answer::Confirm) => {
                if let Some(id) = self.state.project_server(project) {
                    self.transact(
                        Then::Removed(id),
                        |state| {
                            for session in state.remove_project(project)? {
                                state.queue_discard(id, session);
                            }
                            Ok(())
                        },
                        effects,
                    );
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
        effects: &mut Vec<Effect>,
    ) {
        match result {
            Ok(Some(path)) => match picker {
                Picker::Folder => {
                    self.project_command(win, ProjectCmd::Add(ServerId::local(), path), effects);
                }
                Picker::Logo(id) => self.windows.entry(win).or_default().logo = Some((id, path)),
            },
            Err(error) => self.fail(error, effects),
            Ok(None) => {}
        }
    }

    pub(super) fn settle_selection(&mut self) {
        let shown = |id: ServerId| id.is_local() || self.settings.server(id).is_some();
        if self
            .state
            .current_project()
            .is_some_and(|p| shown(p.server_id))
        {
            return;
        }
        if let Some(p) = self
            .state
            .projects()
            .iter()
            .find(|p| shown(p.server_id) && p.status() == ProjectStatus::Available)
        {
            let _ = self.state.select_project(p.id);
        } else {
            self.state.clear_project_selection();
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
