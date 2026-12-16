use super::{
    Effect, Effects, Epoch, Msg, ProjectId, Reply, S, Win, Work, messages::ProjectCmd,
    projects::Prompt,
};
use muxy_app_core::settings::WorktreeLocation;
use muxy_core::tr;
use muxy_protocol::{
    GitAction as A, GitReply as R, GitRequest, OperationId, WorktreeAction as Tree, WorktreeHook,
    WorktreeIntent, WorktreeOptions, WorktreeRemoval,
};
use muxy_ui_next::Dialog;

pub(crate) struct Change(pub(super) Box<dyn FnOnce(&mut S, &mut Effects) + Send>);
pub(super) struct Pending {
    pub epoch: Epoch,
    pub action: A,
    from: Option<ProjectId>,
    next: Next,
}
pub(super) enum Next {
    Refresh,
    Created(WorktreeLocation),
    Inspect(Win, bool),
    Remove(Win, WorktreeRemoval),
    Base(String),
    List,
}
pub(super) struct Confirmation(pub Epoch, pub Dialog, pub ProjectId, pub A, pub Next);
pub(super) fn tree(action: Tree, name: Option<String>, hooks: Option<Vec<WorktreeHook>>) -> A {
    let options = Some(WorktreeOptions { name, hooks });
    A::Worktree(WorktreeIntent {
        action,
        options,
        operation: OperationId::new(),
    })
}

pub(super) fn hooks(list: &[WorktreeHook]) -> String {
    list.iter()
        .map(|h| {
            let source = if h.project {
                tr!("Project")
            } else {
                tr!("Per-machine")
            };
            format!("[{source}] {}", h.command)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl S {
    pub(super) fn git(&mut self, project: ProjectId, action: A, next: Next, out: &mut Effects) {
        let Some((epoch, _)) = self.project_target(project) else {
            return;
        };
        if self.pending_git.contains_key(&project) {
            return;
        }
        self.pending_git.insert(
            project,
            Pending {
                epoch,
                action: action.clone(),
                from: self.state.current_project_id(),
                next,
            },
        );
        out.push(epoch.send(Work::Git(GitRequest { project, action })));
    }

    pub(super) fn git_reply(
        &mut self,
        epoch: Epoch,
        request: GitRequest,
        result: Reply<R>,
        out: &mut Effects,
    ) {
        let id = request.project;
        if !self
            .pending_git
            .get(&id)
            .is_some_and(|p| p.action == request.action && p.epoch == epoch)
        {
            self.status.git(epoch, request, result, out);
            return;
        }
        let Some(p) = self.pending_git.remove(&id) else {
            return;
        };
        let here = self.state.current_project_id() == p.from;
        match (p.next, result) {
            (Next::List, Ok(list)) if here => self.git_list(epoch, id, list, out),
            (Next::Inspect(win, merged), Ok(R::Removal(expected))) if here || merged => {
                self.git(
                    id,
                    A::WorktreeHooks { teardown: true },
                    Next::Remove(win, expected),
                    out,
                );
            }
            (Next::Remove(win, expected), result) => {
                let Some(child) = self.state.project(id) else {
                    return;
                };
                let mut message=if expected.dirty {
                    tr!("Remove worktree “%@” and permanently discard its uncommitted changes? Local processes will stop and its files will be deleted.",&child.name)
                }else{tr!("Remove worktree “%@” and delete its files? Local processes running from this worktree will stop.",&child.name)}.into_owned();
                let mut dialog = Dialog::confirm(
                    tr!("Confirm Git Operation"),
                    "",
                    tr!("Confirm"),
                    tr!("Cancel"),
                )
                .danger();
                let commands = match result {
                    Ok(R::WorktreeHooks(list)) if !list.is_empty() => {
                        message.push_str(&format!("\n\n{}", hooks(&list)));
                        dialog.checkbox =
                            Some(tr!("Run the teardown commands shown above").into_owned());
                        Some(list)
                    }
                    Err(e) => {
                        message.push_str(&tr!("Teardown hooks could not be loaded: %@\nContinuing will remove without hooks.",e.to_string()));
                        None
                    }
                    _ => None,
                };
                dialog.message = message;
                let action = tree(Tree::Remove { expected }, None, commands);
                let question = Confirmation(epoch, dialog, id, action, Next::Refresh);
                self.ask(win, Prompt::Git(Box::new(question)));
            }
            (
                Next::Created(location),
                Ok(reply @ (R::Project(_) | R::WorktreeSetupFailed { .. })),
            ) => {
                let child = match reply {
                    R::Project(p) => p.id,
                    R::WorktreeSetupFailed { project, message } => {
                        self.fail(message, out);
                        project.id
                    }
                    _ => return,
                };
                let settings = &mut self.settings.worktrees.projects;
                if location.is_default() {
                    settings.remove(&id);
                } else {
                    settings.insert(id, location);
                }
                out.push(Effect::SaveWorktrees);
                if here {
                    self.select_child = Some((epoch, child, p.from));
                }
                self.select_created(epoch, out);
            }
            (Next::Inspect(win, true), Ok(R::Done)) => {
                self.git(id, A::InspectRemoval, Next::Inspect(win, true), out)
            }
            (Next::Base(base), Ok(R::Done)) if here => {
                self.git(id, A::SwitchToBase(base), Next::Refresh, out)
            }
            (_, Err(e)) => self.fail(e.to_string(), out),
            _ => {}
        }
        if matches!(p.action, A::Worktree(_)) {
            self.refresh_catalog(epoch, out);
        }
        self.status.refresh(epoch, id, out);
        out.push(Effect::RedrawShared);
    }

    pub(super) fn leave_child(&self, id: ProjectId, out: &mut Effects) {
        if let Some(parent) = self
            .state
            .current_project()
            .filter(|p| p.id == id)
            .and_then(|p| p.parent_id)
        {
            out.push(Msg::Project(Win::Main, ProjectCmd::Select(parent)).dispatch());
        }
    }

    pub(super) fn select_created(&mut self, epoch: Epoch, out: &mut Effects) {
        if let Some((_, id, from)) = self
            .select_child
            .take_if(|(e, id, _)| *e == epoch && self.state.project(*id).is_some())
            && self.state.current_project_id() == from
        {
            out.push(Msg::Project(Win::Main, ProjectCmd::Select(id)).dispatch());
        }
    }
}

use super::WindowUi;
use crate::desktop::{Desktop, dispatch};
use muxy_protocol::GitBranch;
use muxy_ui_next::{
    Button, ButtonKind, DialogAnswer, Field, Kit, OverlayStack, Picker, PickerEvent, PickerFilter,
    PickerRow, PickerState, State, Text, TextInput, checkbox, segmented, theme::Metrics,
};
use rune::{El, TextEdit, Tx, col};

#[derive(Default)]
pub(super) struct Form {
    worktree: Option<ProjectId>,
    tag: u64,
    inputs: [TextEdit; 4],
    suggested: String,
    existing: bool,
    mode: usize,
    branches: Vec<GitBranch>,
    branch: [String; 2],
    commands: Vec<WorktreeHook>,
    setup: bool,
    error: String,
    picker: PickerState,
    list: Option<(Epoch, ProjectId, bool)>,
    files: Vec<muxy_protocol::GitFile>,
    pub picking: bool,
}

fn form(d: &mut Desktop, win: Win) -> &mut Form {
    &mut d.model.windows.entry(win).or_default().git
}
pub(super) fn change(f: impl FnOnce(&mut S, &mut Effects) + Send + 'static) -> Msg {
    Msg::Git(Change(Box::new(f)))
}

impl Form {
    fn branch(&self) -> &str {
        if self.existing {
            &self.branch[1]
        } else {
            self.inputs[1].text.trim()
        }
    }
    fn path(&self, s: &S) -> Result<(WorktreeLocation, std::path::PathBuf), String> {
        let p = self
            .worktree
            .and_then(|id| s.state.project(id))
            .ok_or_else(|| tr!("Project is unavailable").to_string())?;
        let mut l = WorktreeLocation::default();
        match self.mode {
            1 => l.path_template = self.inputs[2].text.trim().into(),
            2 => l.parent_path = self.inputs[3].text.trim().into(),
            _ => (),
        }
        if self.mode != 0 && l.is_default() {
            return Err(tr!("Folder is required.").into_owned());
        }
        let name = self.inputs[0].text.trim();
        let home = s.state.server_home_directory(p.server_id);
        let path = s
            .settings
            .worktrees
            .directory(p, &l, name, self.branch(), home.as_deref())
            .map_err(|e| e.to_string())?;
        Ok((l, path))
    }
    fn valid(&self, s: &S) -> bool {
        !self.inputs[0].text.trim().is_empty() && !self.branch().is_empty() && self.path(s).is_ok()
    }
    fn body(&self, s: &S, win: Win, k: &Kit, id: ProjectId) -> El {
        let m = k.ext::<Metrics>();
        let input = |i: usize, label: &str| {
            TextInput::new(
                format!("git-{i}"),
                &self.inputs[i],
                move |d: &mut Desktop| &mut form(d, win).inputs[i],
            )
            .on_change(move |d, tx| validate(d, win, tx))
            .in_field(k, Field::new(label))
        };
        let segments =
            |name, labels: &[std::borrow::Cow<'_, str>], index, update: fn(&mut Form, usize)| {
                segmented(
                    k,
                    name,
                    labels,
                    Some(index),
                    State::Rest,
                    move |d: &mut Desktop, i, tx| {
                        update(form(d, win), i);
                        validate(d, win, tx);
                    },
                )
            };
        let i = usize::from(self.existing);
        let mut body = col()
            .w_full()
            .gap(m.space_8())
            .child(input(0, &tr!("Name")));
        let modes = [tr!("New branch"), tr!("Existing branch")];
        body.push_child(segments(tr!("Branch"), &modes, i, |f, i| {
            f.existing = i == 1
        }));
        if !self.existing {
            body.push_child(input(1, &tr!("Branch name")));
        }
        let label = [tr!("Base branch"), tr!("Branch")];
        let button = Button::new(ButtonKind::Secondary, &self.branch[i])
            .icon(muxy_ui_next::Icon::ChevronDown);
        let chooser =
            button
                .build(k)
                .key("choose-branch")
                .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                    let f = form(d, win);
                    let choices = f.branches.iter().filter(|b| !f.existing || !b.checked_out);
                    let rows = choices.map(|b| PickerRow::new(&b.name, &b.name)).collect();
                    f.choose(rows, tx);
                });
        body.push_child(Field::new(&label[i]).build(k, chooser));
        let modes = [tr!("Default"), tr!("Template"), tr!("Folder")];
        body.push_child(segments(tr!("Location"), &modes, self.mode, |f, i| {
            f.mode = i
        }));
        if self.mode > 0 {
            let label = if self.mode == 1 {
                tr!("Template")
            } else {
                tr!("Folder")
            };
            body.push_child(input(self.mode + 1, &label));
        }
        body.push_child(match self.path(s) {
            Ok((_, path)) => Text::Caption.truncated(k, s.picker_path(id, &path)),
            Err(e) => Text::Caption.truncated(k, e).color(k.c.danger.fg),
        });
        let note = if self.commands.is_empty() {
            self.error.clone()
        } else {
            hooks(&self.commands)
        };
        body.push_child(
            rune::text(note)
                .wrap()
                .w_full()
                .font(Text::Caption.style(k))
                .color(k.c.text_muted),
        );
        if !self.commands.is_empty() {
            let run = tr!("Run these commands after creating the worktree");
            body.push_child(
                checkbox(k, &*run, self.setup, State::Rest)
                    .gap(m.space_8())
                    .key("git-setup")
                    .child(Text::Body.truncated(k, run))
                    .on_press(move |d: &mut Desktop| form(d, win).setup ^= true),
            );
        }
        body
    }

    fn choose(&mut self, rows: Vec<PickerRow>, tx: &mut Tx) {
        self.picker = PickerState::new(PickerFilter::Substring, rows);
        self.picking = true;
        tx.focus("git-picker-query", false);
    }
}

fn validate(d: &mut Desktop, win: Win, _tx: &mut Tx) {
    let f = form(d, win);
    if f.inputs[1].text == f.suggested {
        f.inputs[1] = TextEdit::new(f.inputs[0].text.clone());
    }
    f.suggested.clone_from(&f.inputs[0].text);
    let valid = d.model.windows[&win].git.valid(&d.model);
    if let Some(q) = d.model.windows.entry(win).or_default().route.request_mut() {
        q.buttons[0].enabled = valid;
    }
}

impl WindowUi {
    pub(crate) fn git_dialog(&self, s: &S, win: Win, k: &Kit, stack: &mut OverlayStack<Desktop>) {
        let f = &self.git;
        if f.picking {
            let pick = move |d: &mut Desktop, accept: bool, tx: &mut Tx| {
                let f = form(d, win);
                f.picking = false;
                if let Some((epoch, id, branches)) = f.list.take() {
                    if accept
                        && branches
                        && let Some(r) = f.picker.active().filter(|r| !r.current)
                    {
                        let action = A::SwitchBranch(r.id.clone());
                        dispatch(d, run(epoch, id, action), tx);
                    }
                    return;
                }
                if accept && let Some(r) = f.picker.active() {
                    f.branch[usize::from(f.existing)].clone_from(&r.id);
                }
                tx.focus(if f.existing { "git-0" } else { "git-1" }, false);
                validate(d, win, tx);
            };
            let name = if f.picker.multiple {
                tr!("Search changes…")
            } else {
                tr!("Search branches…")
            };
            let mut picker = Picker {
                key: "git-picker",
                name: &name,
                ..Default::default()
            };
            if let Some((epoch, id, branches)) = f.list {
                f.configure(k, epoch, id, branches, &mut picker);
            }
            let body = picker.build(
                k,
                &f.picker,
                move |d| &mut form(d, win).picker,
                move |d, e, tx| {
                    if matches!(e, PickerEvent::Confirm | PickerEvent::Clicked) {
                        pick(d, true, tx);
                    }
                },
            );
            stack.picker_dialog("git-picker-dialog", &name, body, move |d, tx| {
                pick(d, false, tx)
            });
        } else {
            let body = f.worktree.map(|id| f.body(s, win, k, id));
            stack.dialog(
                "placeholder",
                &self.route,
                move |d| &mut d.model.windows.entry(win).or_default().route,
                body,
            );
        }
    }
}

impl S {
    pub(super) fn new_tree(&mut self, win: Win, id: ProjectId, out: &mut Effects) {
        let Some((epoch, _)) = self.project_target(id) else {
            return;
        };
        if !self.trees_visible(id)
            || !self.tracks_worktrees(id)
            || self.pending_git.contains_key(&id)
        {
            return;
        }
        let tag = muxy_desktop_core::boot::attach_tag();
        let projects = &self.settings.worktrees.projects;
        let loc = projects.get(&id).cloned().unwrap_or_default();
        let ui = self.windows.entry(win).or_default();
        let mut dialog = Dialog::form(tr!("New Worktree"), tr!("Create"), tr!("Cancel"));
        dialog.buttons[0].enabled = false;
        let opened = ui.route.open(dialog, move |d, a, tx| {
            let msg = change(move |s, out| {
                let f = std::mem::take(&mut s.windows.entry(win).or_default().git);
                let name = f.inputs[0].text.trim().to_owned();
                if !matches!(a, DialogAnswer::Chosen { .. })
                    || !f.valid(s)
                    || !s.trees_visible(id)
                    || !s.tracks_worktrees(id)
                    || s.project_target(id).is_none_or(|t| t.0 != epoch)
                {
                    return;
                }
                if let Ok((loc, path)) = f.path(s) {
                    let action = Tree::Create {
                        project: ProjectId::new(),
                        branch: f.branch().into(),
                        directory: path.into(),
                        base: (!f.existing).then(|| f.branch[0].clone()),
                    };
                    let choice = tree(action, Some(name), f.setup.then_some(f.commands));
                    s.git(id, choice, Next::Created(loc), out);
                }
            });
            dispatch(d, msg, tx);
        });
        if opened.is_err() {
            return;
        }
        let f = &mut ui.git;
        f.worktree = Some(id);
        f.tag = tag;
        f.branch[0] = "HEAD".into();
        f.error = tr!("Loading setup commands…").into_owned();
        f.mode = if !loc.path_template.is_empty() {
            1
        } else if !loc.parent_path.is_empty() {
            2
        } else {
            0
        };
        f.inputs[2] = TextEdit::new(loc.path_template);
        f.inputs[3] = TextEdit::new(loc.parent_path);
        out.push(Effect::FocusField("git-0".into()));
        let load = move |client: Result<muxy_client::Client, String>| {
            let branches = client
                .as_ref()
                .ok()
                .and_then(|c| c.git_branches(id).ok())
                .unwrap_or_default();
            let result =
                client.and_then(|c| c.git_worktree_hooks(id, false).map_err(|e| e.to_string()));
            Some(change(move |s, _| {
                let Some(ui) = s.windows.get_mut(&win).filter(|u| u.git.tag == tag) else {
                    return;
                };
                let f = &mut ui.git;
                if let Some(b) = branches
                    .iter()
                    .min_by_key(|b| (!b.default, !b.current))
                    .filter(|b| b.current || b.default)
                {
                    f.branch[0].clone_from(&b.name);
                }
                if let Some(b) = branches.iter().find(|b| !b.checked_out) {
                    f.branch[1].clone_from(&b.name);
                }
                f.branches = branches;
                f.error = result.as_ref().err().cloned().unwrap_or_default();
                f.commands = result.unwrap_or_default();
            }))
        };
        out.push(Effect::Files(epoch, Box::new(load)));
    }
}

impl Msg {
    pub(crate) fn git_route(key: &'static str, name: String) -> Self {
        change(move |s, out| {
            let Some(id) = s.state.current_project_id() else {
                return s.placeholder(name, out);
            };
            match key {
                "git-branch-status" => s.git(id, A::Branches, Next::List, out),
                "git-changes-status" => s.git(id, A::Changes, Next::List, out),
                _ => s.placeholder(name, out),
            }
        })
    }
}

impl S {
    fn git_list(&mut self, epoch: Epoch, id: ProjectId, list: R, out: &mut Effects) {
        let ui = self.windows.entry(Win::Main).or_default();
        if ui.route.is_open() {
            return;
        }
        let f = &mut ui.git;
        let branches = matches!(list, R::Branches(_));
        let rows = match list {
            R::Branches(list) => list
                .into_iter()
                .map(|b| {
                    let mut r = PickerRow::new(&b.name, &b.name);
                    r.current = b.current;
                    r.detail = b.checked_out.then(|| tr!("Checked out").into_owned());
                    r
                })
                .collect(),
            R::Changes(files) => {
                f.files = files;
                f.files
                    .iter()
                    .enumerate()
                    .map(|(i, file)| {
                        let mut r =
                            PickerRow::new(i.to_string(), String::from_utf8_lossy(&file.path.0));
                        let state = match (file.staged(), file.unstaged()) {
                            _ if file.conflicted() => tr!("Conflict"),
                            (true, true) => tr!("Staged and unstaged"),
                            (true, _) => tr!("Staged"),
                            (_, true) => tr!("Unstaged"),
                            _ => tr!("Untracked"),
                        };
                        r.detail = Some(state.into_owned());
                        r.shortcut = file
                            .added
                            .zip(file.removed)
                            .map(|(a, d)| format!("+{a} −{d}"));
                        r
                    })
                    .collect()
            }
            _ => return,
        };
        f.list = Some((epoch, id, branches));
        f.picking = true;
        f.picker = PickerState::new(PickerFilter::Substring, rows);
        f.picker.multiple = !branches;
        out.push(Effect::FocusField("git-picker-query".into()));
    }
}

fn run(epoch: Epoch, id: ProjectId, action: A) -> Msg {
    change(move |s, out| {
        if s.project_target(id).is_none_or(|t| t.0 != epoch)
            || s.state.current_project_id() != Some(id)
        {
            return;
        }
        let title = tr!("Confirm Git Operation");
        let question = match &action {
            A::DeleteBranch(b) => tr!(
                "Permanently delete branch “%@”? Unmerged commits may become unreachable.",
                b
            ),
            A::Discard(files) => tr!(
                "Discard changes to “%@”? Untracked files will be permanently deleted; staged changes are preserved.",
                String::from_utf8_lossy(&files[0].0)
            ),
            A::Branches | A::Changes => return s.git(id, action, Next::List, out),
            _ => return s.git(id, action, Next::Refresh, out),
        };
        let q = Dialog::confirm(title, question, tr!("Confirm"), tr!("Cancel")).danger();
        let request = Confirmation(epoch, q, id, action, Next::Refresh);
        s.ask(Win::Main, Prompt::Git(Box::new(request)));
    })
}

impl Form {
    fn configure(&self, k: &Kit, epoch: Epoch, id: ProjectId, branches: bool, picker: &mut Picker) {
        let button = move |k: &Kit, label: std::borrow::Cow<'_, str>, op: A| {
            let b = Button::new(ButtonKind::Ghost, label).size(muxy_ui_next::Size::Compact);
            b.build(k).on_press(move |d: &mut Desktop, tx: &mut Tx| {
                *form(d, Win::Main) = Form::default();
                dispatch(d, run(epoch, id, op.clone()), tx);
            })
        };
        let refresh = if branches { A::Branches } else { A::Changes };
        let mut footer = rune::row().child(button(k, tr!("Refresh"), refresh));
        if branches {
            let new = Button::new(ButtonKind::Ghost, tr!("New Branch…")).build(k);
            footer.push_child(new.on_press(move |d: &mut Desktop, tx: &mut Tx| {
                *form(d, Win::Main) = Form::default();
                let mut q = Dialog::form(tr!("New Branch"), tr!("Create"), tr!("Cancel"));
                q.input = Some((String::new(), tr!("Branch name").into()));
                let ui = d.model.windows.entry(Win::Main).or_default();
                let _ = ui.route.open(q, move |d, a, tx| {
                    if let DialogAnswer::Chosen {
                        input: Some(name), ..
                    } = a
                    {
                        dispatch(d, run(epoch, id, A::CreateBranch(name.trim().into())), tx);
                    }
                });
                tx.focus("placeholder-input", false);
            }));
            picker.trailing = Some(Box::new(move |k, r| {
                (!r.current && r.detail.is_none())
                    .then(|| button(k, tr!("Delete"), A::DeleteBranch(r.id.clone())))
            }));
        } else {
            let selected = self.picker.selected();
            let all = selected.is_empty();
            let mut stage = vec![];
            let mut unstage = vec![];
            for (i, f) in self.files.iter().enumerate() {
                if all || selected.contains(&i.to_string()) {
                    if f.untracked() || f.unstaged() {
                        stage.push(f.path.clone());
                    }
                    if f.staged() {
                        unstage.push(f.path.clone());
                    }
                }
            }
            if !stage.is_empty() {
                let label = if all {
                    tr!("Stage All")
                } else {
                    tr!("Stage Selected")
                };
                footer.push_child(button(k, label, A::Stage(stage)));
            }
            if !unstage.is_empty() {
                let label = if all {
                    tr!("Unstage All")
                } else {
                    tr!("Unstage Selected")
                };
                footer.push_child(button(k, label, A::Unstage(unstage)));
            }
            let files = self.files.clone();
            picker.trailing = Some(Box::new(move |k, r| {
                let f = files.get(r.id.parse::<usize>().ok()?)?;
                let mut actions = rune::row();
                let paths = || vec![f.path.clone()];
                if f.staged() {
                    actions.push_child(button(k, tr!("Unstage"), A::Unstage(paths())));
                }
                if f.untracked() || f.unstaged() {
                    actions.push_child(button(k, tr!("Stage"), A::Stage(paths())));
                    if !f.conflicted() {
                        actions.push_child(button(k, tr!("Discard"), A::Discard(paths())));
                    }
                }
                Some(actions)
            }));
        }
        picker.footer = Some(footer);
    }
}
