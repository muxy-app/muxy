use super::{
    Effect, Effects, Epoch, Msg, ProjectId, Reply, S, Win, messages::ProjectCmd, projects::Prompt,
};
use muxy_app_core::settings::WorktreeLocation;
use muxy_core::tr;
use muxy_protocol::{
    GitAction as A, GitReply as R, GitRequest, OperationId, WorktreeAction as Tree, WorktreeHook,
    WorktreeIntent, WorktreeOptions, WorktreeRemoval,
};
use muxy_ui_next::Dialog;

pub(super) use super::messages::change;
pub(super) struct Pending(pub Epoch, pub A, Option<ProjectId>, Next);
pub(super) enum Next {
    Refresh,
    Created(WorktreeLocation),
    Inspect(Win, bool),
    Remove(Win, WorktreeRemoval),
    Base(String),
    List,
}
pub(super) struct Confirmation(pub Epoch, pub Dialog, ProjectId, A, Next, Option<Box<PR>>);
fn tree(action: Tree, name: Option<String>, hooks: Option<Vec<WorktreeHook>>) -> A {
    let options = Some(WorktreeOptions { name, hooks });
    let operation = OperationId::new();
    A::Worktree(WorktreeIntent {
        action,
        options,
        operation,
    })
}

fn hooks(list: &[WorktreeHook]) -> String {
    let source = [tr!("Per-machine"), tr!("Project")];
    let format_hook = |h: &WorktreeHook| {
        let named = h.name.as_ref();
        let name = named.map_or_else(String::new, |v| format!("{v} · "));
        format!("[{}] {name}{}", source[usize::from(h.project)], h.command)
    };
    list.iter().map(format_hook).collect::<Vec<_>>().join("\n")
}

impl S {
    pub(crate) fn can_run_ai(&self, key: &str) -> bool {
        let configured = self.settings.ai.providers.get(ai_action(key).key());
        self.state
            .current_project_id()
            .is_some_and(|id| !self.pending_git.contains_key(&id))
            && ai::selected(&self.installed_ai, configured.map(String::as_str)).is_some()
    }
    pub(crate) fn git_progress(&self) -> Option<&String> {
        self.running_ai.get(&self.state.current_project_id()?)
    }
    pub(super) fn removing(&self, id: ProjectId) -> bool {
        let op = self.pending_git.get(&id).map(|p| &p.1);
        matches!(
            op,
            Some(A::InspectRemoval | A::WorktreeHooks { .. } | A::Worktree(_))
        )
    }
    pub(super) fn creating(&self, id: ProjectId) -> Option<&str> {
        let A::Worktree(intent) = &self.pending_git.get(&id)?.1 else {
            return None;
        };
        intent.options.as_ref()?.name.as_deref()
    }
    pub(super) fn approve_git(&mut self, q: Confirmation, checked: bool, out: &mut Effects) {
        let Confirmation(epoch, _, id, mut action, next, head) = q;
        if self.project_target(id).is_none_or(|t| t.0 != epoch) {
            return;
        }
        if let A::Worktree(intent) = &mut action {
            if !checked {
                intent.options = None;
            }
            self.leave_child(id, out);
        } else if self.state.current_project_id() != Some(id)
            || head.is_some_and(|p| self.status.pr.as_ref() != Some(&Ok(Some(p))))
        {
            return;
        }
        self.git(id, action, next, out);
    }
    pub(super) fn git(&mut self, project: ProjectId, action: A, next: Next, out: &mut Effects) {
        let Some(epoch) = self.repository(project) else {
            return;
        };
        if self.pending_git.contains_key(&project) || self.running_ai.contains_key(&project) {
            return;
        }
        let from = self.state.current_project_id();
        let pending = Pending(epoch, action.clone(), from, next);
        self.pending_git.insert(project, pending);
        out.push(epoch.git(project, action));
    }

    pub(super) fn git_reply(
        &mut self,
        epoch: Epoch,
        request: GitRequest,
        result: Reply<R>,
        out: &mut Effects,
    ) {
        let id = request.project;
        let matches = |p: &Pending| p.1 == request.action && p.0 == epoch;
        if !self.pending_git.get(&id).is_some_and(matches) {
            return self.status.git(epoch, request, result, out);
        }
        let Some(Pending(_, action, from, next)) = self.pending_git.remove(&id) else {
            return;
        };
        let here = self.state.current_project_id() == from;
        match (next, result) {
            (Next::List, Ok(list)) if here => self.git_list(epoch, id, list, out),
            (Next::Inspect(win, merged), Ok(R::Removal(expected))) if here || merged => {
                let read = A::WorktreeHooks { teardown: true };
                self.git(id, read, Next::Remove(win, expected), out);
            }
            (Next::Remove(win, expected), result) => {
                let Some(child) = self.state.project(id) else {
                    return;
                };
                let name = &child.name;
                let warning = if expected.dirty {
                    tr!(
                        "Remove worktree “%@” and discard uncommitted changes?",
                        name
                    )
                } else {
                    tr!("Remove worktree “%@”?", name)
                };
                let detail =
                    tr!("Local processes will stop and its files will be permanently deleted.");
                let mut message = format!("{warning} {detail}");
                let mut dialog = confirm("");
                let commands = match result {
                    Ok(R::WorktreeHooks(list)) if !list.is_empty() => {
                        message.push_str("\n\n");
                        message.push_str(&hooks(&list));
                        dialog.checkbox =
                            Some(tr!("Run the teardown commands shown above").into_owned());
                        Some(list)
                    }
                    Err(e) => {
                        let error = e.to_string();
                        message.push_str(&tr!(
                            "\n\nTeardown hooks unavailable. Remove without hooks? %@",
                            error
                        ));
                        None
                    }
                    _ => None,
                };
                dialog.message = message;
                let action = tree(Tree::Remove { expected }, None, commands);
                let question = Confirmation(epoch, dialog, id, action, Next::Refresh, None);
                self.ask(win, Prompt::Git(Box::new(question)));
            }
            (Next::Created(location), Ok(reply)) => {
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
                    self.select_child = Some((epoch, child, from));
                }
                self.select_created(epoch, out);
            }
            (Next::Inspect(win, true), Ok(R::Done)) => {
                self.git(id, A::InspectRemoval, Next::Inspect(win, true), out);
            }
            (Next::Base(base), Ok(R::Done)) if here => {
                self.git(id, A::SwitchToBase(base), Next::Refresh, out);
            }
            (_, Err(e)) => self.fail(e.to_string(), out),
            _ => {}
        }
        if matches!(action, A::Worktree(_)) {
            self.refresh_catalog(epoch, out);
        }
        self.status.refresh(epoch, id, out);
        out.push(Effect::RedrawShared);
    }

    pub(super) fn leave_child(&self, id: ProjectId, out: &mut Effects) {
        let current = self.state.current_project().filter(|p| p.id == id);
        if let Some(parent) = current.and_then(|p| p.parent_id) {
            out.push(Msg::Project(Main, ProjectCmd::Select(parent)).dispatch());
        }
    }

    pub(super) fn select_created(&mut self, epoch: Epoch, out: &mut Effects) {
        if let Some((_, id, from)) = self
            .select_child
            .take_if(|(e, id, _)| *e == epoch && self.state.project(*id).is_some())
            && self.state.current_project_id() == from
        {
            out.push(Msg::Project(Main, ProjectCmd::Select(id)).dispatch());
        }
    }
}

use super::WindowUi;
use crate::desktop::{Desktop, dispatch};
use muxy_protocol::{GitBranch, GitPullRequest as PR};
use muxy_ui_next::{
    Button, ButtonKind, DialogAnswer, Field, Kit, OverlayStack, Picker, PickerEvent, PickerFilter,
    PickerLayout, PickerRow, PickerState, Placement, Popover, State, Text, TextInput, checkbox,
    segmented, theme::Metrics,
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
    loading: bool,
    error: String,
    provider: Option<(Action, String)>,
    installed: Vec<Provider>,
    provider_menu: muxy_ui_next::MenuState,
    choices: CommitChoices,
    staged: u32,
    picker: PickerState,
    list: Option<(Epoch, ProjectId, bool)>,
    files: Vec<muxy_protocol::GitFile>,
    pub picking: bool,
}

fn form(d: &mut Desktop, win: Win) -> &mut Form {
    &mut d.model.windows.entry(win).or_default().git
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
        let field = |i: usize| self.inputs[i].text.trim().to_owned();
        let mut l = WorktreeLocation::default();
        match self.mode {
            1 => l.path_template = field(2),
            2 => l.parent_path = field(3),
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
        let gap = k.ext::<Metrics>().space_8();
        let mut fields = Vec::new();
        let mut input = |i: usize, label: &str| {
            fields.push(i);
            let key = format!("git-{i}");
            let edit = TextInput::new(key, &self.inputs[i], move |d: &mut Desktop| {
                &mut form(d, win).inputs[i]
            });
            edit.on_change(move |d, tx| validate(d, win, tx))
                .in_field(k, Field::new(label))
        };
        let segments =
            |name, labels: &[std::borrow::Cow<'_, str>], index, update: fn(&mut Form, usize)| {
                let choose = move |d: &mut Desktop, i, tx: &mut Tx| {
                    update(form(d, win), i);
                    validate(d, win, tx);
                };
                segmented(k, name, labels, Some(index), State::Rest, choose)
            };
        let i = usize::from(self.existing);
        let name = input(0, &tr!("Name"));
        let mut body = col().w_full().gap(gap).child(name);
        let modes = [tr!("Create new branch"), tr!("Use existing branch")];
        body.push_child(segments(tr!("Branch"), &modes, i, |f, i| {
            f.existing = i == 1;
        }));
        if !self.existing {
            body.push_child(input(1, &tr!("Branch name")));
        }
        let label = [tr!("Base branch"), tr!("Branch")];
        let button = Button::new(ButtonKind::Secondary, &self.branch[i])
            .icon(muxy_ui_next::Icon::ChevronDown);
        let trigger = button
            .build(k)
            .key("choose-branch")
            .label(label[i].as_ref())
            .a11y_value(&self.branch[i]);
        let chooser = trigger.on_press(move |d: &mut Desktop, tx: &mut Tx| {
            let f = form(d, win);
            let choices = f.branches.iter().filter(|b| !f.existing || !b.checked_out);
            let rows = choices.map(|b| PickerRow::new(&b.name, &b.name)).collect();
            f.choose(rows, tx);
        });
        body.push_child(Field::new(&label[i]).build(k, chooser).role("presentation"));
        let modes = [tr!("Default"), tr!("Template"), tr!("Folder")];
        body.push_child(segments(tr!("Location"), &modes, self.mode, |f, i| {
            f.mode = i;
        }));
        if self.mode > 0 {
            body.push_child(input(self.mode + 1, &modes[self.mode]));
        }
        if self.mode == 2 && s.state.project_server(id) == Some(super::ServerId::local()) {
            let tag = self.tag;
            let browse = Button::new(ButtonKind::Secondary, tr!("Choose Folder…")).build(k);
            body.push_child(browse.on_press(move |_: &mut Desktop, tx: &mut Tx| {
                let reply = move |d: &mut Desktop, result: rune::FileDialogResult, tx: &mut Tx| {
                    if let Ok(Some(path)) = result
                        && form(d, win).tag == tag
                    {
                        form(d, win).inputs[3] = TextEdit::new(path.display().to_string());
                        validate(d, win, tx);
                    }
                };
                tx.open_folder(rune::FileDialogOptions::new(), reply);
            }));
        }
        body.push_child(match self.path(s) {
            Ok((_, path)) => Text::Caption.truncated(k, s.picker_path(id, &path)),
            Err(e) => Text::Caption
                .truncated(k, e)
                .color(k.c.danger.fg)
                .role("alert"),
        });
        let note = if self.loading {
            tr!("Loading setup commands…").into_owned()
        } else if self.commands.is_empty() {
            self.error.clone()
        } else {
            hooks(&self.commands)
        };
        let caption = rune::text(note)
            .wrap()
            .w_full()
            .font(Text::Caption.style(k));
        let caption = caption.color(k.c.text_muted);
        body.push_child(if self.loading {
            caption.role("status")
        } else if !self.error.is_empty() {
            caption.role("alert")
        } else {
            caption
        });
        if !self.commands.is_empty() {
            let run = tr!("Run these commands after creating the worktree");
            body.push_child(
                check(k, &run, self.setup, false)
                    .key("git-setup")
                    .on_press(move |d: &mut Desktop| form(d, win).setup ^= true),
            );
        }
        body.on_key_preview(move |d: &mut Desktop, event, tx| {
            if event.key != rune::Key::Tab {
                return false;
            }
            let inputs = &form(d, win).inputs;
            let len = fields.len();
            let index = fields.iter().position(|&i| inputs[i].focused);
            let next = if event.mods.shift {
                index.unwrap_or(0) + len - 1
            } else {
                index.map_or(0, |i| i + 1)
            };
            tx.focus(format!("git-{}", fields[next % len]), true);
            true
        })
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

impl Form {
    fn provider_menu(
        &self,
        s: &S,
        win: Win,
        stack: &mut OverlayStack<Desktop>,
        action: Action,
        project: String,
    ) {
        let title = muxy_core::l10n::translate(action.settings_title());
        let configured = s
            .settings
            .ai
            .providers
            .get(action.key())
            .map_or("", String::as_str);
        let commit = action == Action::Commit;
        let key = if commit {
            "ai-commit-status"
        } else {
            "ai-create-pr-status"
        };
        let items = provider_rows(&self.installed, configured, commit);
        stack.choice_menu(key, &title, items, move |d, key, tx| {
            *form(d, win) = Form::default();
            if let Some(key) = key {
                provider_choice(
                    d,
                    tx,
                    action,
                    project.clone(),
                    if key == "auto" { "" } else { key },
                );
            }
        });
    }
}

impl WindowUi {
    pub(crate) fn git_dialog(&self, s: &S, win: Win, k: &Kit, stack: &mut OverlayStack<Desktop>) {
        let f = &self.git;
        if let Some(crop) = &self.logo {
            stack.compact_dialog(
                "logo",
                &self.route,
                move |d| &mut d.model.windows.entry(win).or_default().route,
                |width, height| crop.body(k, win, width, height),
            );
        } else if let Some((action, project)) = &f.provider {
            f.provider_menu(s, win, stack, *action, project.clone());
        } else if f.picking {
            let pick = move |d: &mut Desktop, accept: bool, tx: &mut Tx| {
                let f = form(d, win);
                f.picking = false;
                let selected = f.picker.active().filter(|_| accept);
                if let Some((epoch, id, branches)) = f.list.take() {
                    if let Some(r) = selected.filter(|r| branches && !r.current) {
                        let switch = A::SwitchBranch(r.id.clone());
                        dispatch(d, run(epoch, id, switch), tx);
                    }
                } else {
                    if let Some(r) = selected {
                        f.branch[usize::from(f.existing)].clone_from(&r.id);
                    }
                    tx.focus(if f.existing { "git-0" } else { "git-1" }, false);
                    validate(d, win, tx);
                }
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
            let notify = move |d: &mut Desktop, event, tx: &mut Tx| {
                if matches!(event, PickerEvent::Confirm | PickerEvent::Clicked) {
                    pick(d, true, tx);
                }
            };
            let anchor = f
                .list
                .filter(|_| s.settings.appearance.status_bar_visible)
                .map(|(_, _, branches)| branches);
            let layout = PickerLayout {
                row_height: None,
                panel_height: None,
                popover: anchor.is_some(),
                checkmarks: anchor == Some(true),
                compact: false,
            };
            let body = picker.build_with(
                layout,
                None,
                k,
                &f.picker,
                move |d| &mut form(d, win).picker,
                notify,
            );
            let dismiss = move |d: &mut Desktop, tx: &mut Tx| pick(d, false, tx);
            if let Some(branches) = anchor {
                let m = k.ext::<Metrics>();
                let (key, width) = if branches {
                    ("git-branch-status", m.dialog_width())
                } else {
                    ("git-changes-status", m.changes_width())
                };
                let popup = Popover {
                    width: Some(width),
                    ..Popover::picker(k, &name, Placement::TopStart, body)
                };
                stack.anchored_popover(key, popup, dismiss);
            } else {
                stack.picker_dialog("git-picker-dialog", &name, body, dismiss);
            }
        } else {
            stack.dialog_with_popups(
                "placeholder",
                &self.route,
                move |d| &mut d.model.windows.entry(win).or_default().route,
                |inner| {
                    f.worktree
                        .map(|id| f.body(s, win, k, id))
                        .or_else(|| f.commit_body(k, inner))
                },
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
        f.loading = true;
        f.mode = match (loc.path_template.is_empty(), loc.parent_path.is_empty()) {
            (false, _) => 1,
            (_, false) => 2,
            _ => 0,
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
                let default = branches.iter().find(|b| b.default);
                if let Some(b) = default.or_else(|| branches.iter().find(|b| b.current)) {
                    f.branch[0].clone_from(&b.name);
                }
                if let Some(b) = branches.iter().find(|b| !b.checked_out) {
                    f.branch[1].clone_from(&b.name);
                }
                f.branches = branches;
                f.loading = false;
                f.error = result.as_ref().err().cloned().unwrap_or_default();
                f.commands = result.unwrap_or_default();
            }))
        };
        out.push(Effect::Files(epoch, Box::new(load)));
    }
}

fn ai_action(key: &str) -> Action {
    if key.starts_with("ai-commit") {
        Action::Commit
    } else {
        Action::CreatePullRequest
    }
}

impl Msg {
    pub(crate) fn git_route(key: &'static str, name: String) -> Self {
        change(move |s, out| {
            let Some(id) = s.state.current_project_id() else {
                return s.placeholder(name, out);
            };
            match key {
                "git-pr-status" => s.pr(id),
                "git-branch-status" => s.git(id, A::Branches, Next::List, out),
                "git-changes-status" => s.git(id, A::Changes, Next::List, out),
                _ if key.starts_with("ai-") => {
                    s.installed_ai = Provider::installed();
                    let select = key.ends_with("provider");
                    s.ai(id, ai_action(key), select, s.installed_ai.clone(), out);
                }
                _ => s.placeholder(name, out),
            }
        })
    }
}

impl S {
    fn git_list(&mut self, epoch: Epoch, id: ProjectId, list: R, out: &mut Effects) {
        let ui = self.windows.entry(Main).or_default();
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
                    r.trailing = b.checked_out.then(|| tr!("Checked out").into_owned());
                    r
                })
                .collect(),
            R::Changes(files) => {
                f.files = files;
                let mut files: Vec<_> = f
                    .files
                    .iter()
                    .enumerate()
                    .map(|(i, file)| {
                        let mut r =
                            PickerRow::new(i.to_string(), String::from_utf8_lossy(&file.path.0));
                        let state = match (file.staged(), file.unstaged()) {
                            _ if file.conflicted() => tr!("Conflict"),
                            _ if file.untracked() => tr!("Untracked"),
                            (true, true) => tr!("Staged and unstaged"),
                            (true, _) => tr!("Staged"),
                            (_, true) => tr!("Unstaged"),
                            _ => tr!("Untracked"),
                        };
                        r.keywords = state.into_owned();
                        r.trailing = file
                            .added
                            .zip(file.removed)
                            .map(|(a, d)| format!("+{a} −{d}"));
                        r
                    })
                    .collect();
                files.sort_by(|a, b| a.keywords.cmp(&b.keywords));
                let mut rows = Vec::new();
                let mut group = String::new();
                for file in files {
                    if file.keywords != group {
                        group.clone_from(&file.keywords);
                        let mut title = PickerRow::new(format!("group-{group}"), &group);
                        title.heading = true;
                        rows.push(title);
                    }
                    rows.push(file);
                }
                rows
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

fn confirm(message: &str) -> Dialog {
    let title = tr!("Confirm Git Operation");
    Dialog::confirm(title, message, tr!("Confirm"), tr!("Cancel")).danger()
}
fn run(epoch: Epoch, id: ProjectId, action: A) -> Msg {
    change(move |s, out| {
        if s.project_target(id).is_none_or(|t| t.0 != epoch)
            || s.state.current_project_id() != Some(id)
        {
            return;
        }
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
        let q = confirm(&question);
        let request = Confirmation(epoch, q, id, action, Next::Refresh, None);
        s.ask(Main, Prompt::Git(Box::new(request)));
    })
}

impl Form {
    fn configure(&self, k: &Kit, epoch: Epoch, id: ProjectId, branches: bool, picker: &mut Picker) {
        let act = move |op: A| {
            move |d: &mut Desktop, tx: &mut Tx| {
                *form(d, Main) = Form::default();
                dispatch(d, run(epoch, id, op.clone()), tx);
            }
        };
        let button = move |k: &Kit, label: std::borrow::Cow<'_, str>, op: A| {
            let empty = matches!(&op,A::Stage(p)|A::Unstage(p) if p.is_empty());
            Button::new(ButtonKind::Secondary, label)
                .build(k)
                .disabled(empty)
                .on_press(act(op))
        };
        let layout = PickerLayout {
            popover: true,
            ..Default::default()
        };
        let action = move |k: &Kit, name: &str, op: A| {
            layout
                .action(k, name, matches!(op, A::Discard(_) | A::DeleteBranch(_)))
                .on_press(act(op))
        };
        let refresh = if branches { A::Branches } else { A::Changes };
        let mut footer =
            rune::row()
                .gap(k.ext::<Metrics>().space_6())
                .child(button(k, tr!("Refresh"), refresh));
        if branches {
            let new = Button::new(ButtonKind::Secondary, tr!("New Branch…")).build(k);
            footer.push_child(new.on_press(move |d: &mut Desktop, tx: &mut Tx| {
                *form(d, Main) = Form::default();
                let mut q = Dialog::form(tr!("New Branch"), tr!("Create"), tr!("Cancel"));
                q.input = Some((String::new(), tr!("Branch name").into()));
                prompt(d, tx, q, move |d, name, tx| {
                    let action = A::CreateBranch(name.trim().into());
                    dispatch(d, run(epoch, id, action), tx);
                });
            }));
            picker.trailing = Some(Box::new(move |k, r| {
                (!r.current && r.trailing.is_none()).then(|| {
                    layout.actions(k).child(action(
                        k,
                        &tr!("Delete"),
                        A::DeleteBranch(r.id.clone()),
                    ))
                })
            }));
        } else {
            let selected = self.picker.selected();
            let all = selected.is_empty();
            let paths = |stage| {
                let mut paths = Vec::new();
                for (i, f) in self.files.iter().enumerate() {
                    let allowed = if stage {
                        f.untracked() || f.unstaged()
                    } else {
                        f.staged()
                    };
                    if allowed && (all || selected.contains(&i.to_string())) {
                        paths.push(f.path.clone());
                    }
                }
                paths
            };
            let labels = if all {
                [tr!("Stage All"), tr!("Unstage All")]
            } else {
                [tr!("Stage Selected"), tr!("Unstage Selected")]
            };
            let [stage, unstage] = labels;
            footer.push_child(button(k, stage, A::Stage(paths(true))));
            footer.push_child(button(k, unstage, A::Unstage(paths(false))));
            let files = self.files.clone();
            picker.trailing = Some(Box::new(move |k, r| {
                let f = files.get(r.id.parse::<usize>().ok()?)?;
                let mut actions = layout.actions(k);
                let paths = || vec![f.path.clone()];
                if f.staged() {
                    actions.push_child(action(k, &tr!("Unstage"), A::Unstage(paths())));
                }
                if f.untracked() || f.unstaged() {
                    actions.push_child(action(k, &tr!("Stage"), A::Stage(paths())));
                    if !f.conflicted() {
                        actions.push_child(action(k, &tr!("Discard"), A::Discard(paths())));
                    }
                }
                Some(actions)
            }));
        }
        picker.footer = Some(footer);
    }
}

use Win::Main;
use muxy_app_core::settings::{CommitChoices, Settings};
use muxy_desktop_core::{
    ai::{self, Provider},
    repository_actions::{self as repo, Action},
};

fn check(k: &Kit, label: &str, value: bool, disabled: bool) -> El {
    let state = if disabled {
        State::Disabled
    } else {
        State::Rest
    };
    checkbox(k, label, value, state)
        .gap(k.ext::<Metrics>().space_8())
        .child(Text::Body.truncated(k, label))
}
impl Form {
    fn commit_body(&self, k: &Kit, stack: &mut OverlayStack<Desktop>) -> Option<El> {
        use muxy_ui_next::{Icon, Menu, MenuEntry, MenuItem, MenuMark, Size};
        let selected = self.installed.get(self.mode)?;
        let m = k.ext::<Metrics>();
        let title = tr!("AI Provider");
        let entries = self
            .installed
            .iter()
            .map(|p| {
                let mut item = MenuItem::new(p.id, p.name);
                item.mark = Some(MenuMark::Check(p.id == selected.id));
                MenuEntry::Item(item)
            })
            .collect();
        let trigger = Button::new(ButtonKind::Secondary, selected.name)
            .build(k)
            .role("button")
            .label(&*title)
            .gap(m.space_14())
            .child(Icon::ChevronsUpDown.build(k, Size::Compact, k.c.text_base));
        let menu = stack.menu(
            Menu {
                key: "commit-provider",
                name: &title,
                context: false,
                entries,
            },
            trigger,
            &self.provider_menu,
            |d| &mut form(d, Main).provider_menu,
            |d, id, _| {
                let f = form(d, Main);
                if let Some(i) = f.installed.iter().position(|p| p.id == id) {
                    f.mode = i;
                }
            },
        );
        let providers = rune::row()
            .center_y()
            .gap(m.space_8())
            .child(
                Text::Caption
                    .truncated(k, title)
                    .font(Metrics::semibold(k.caption()))
                    .color(k.c.text_muted),
            )
            .child(menu);
        let enabled = self.effective().include_unstaged;
        let include = check(
            k,
            &tr!("Include unstaged changes"),
            enabled,
            self.staged == 0,
        );
        let push = check(k, &tr!("Push after committing"), self.choices.push, false);
        let mut body = col().gap(m.space_6()).child(providers);
        body.push_child(
            include.on_press(|d: &mut Desktop| form(d, Main).choices.include_unstaged ^= true),
        );
        body.push_child(push.on_press(|d: &mut Desktop| form(d, Main).choices.push ^= true));
        Some(body)
    }
    pub(super) fn effective(&self) -> CommitChoices {
        let mut choices = self.choices;
        choices.include_unstaged |= self.staged == 0;
        choices
    }
}
#[derive(Clone, Copy)]
enum Preference<'a> {
    Entry(&'a str, &'a str, &'a str),
    Choices(CommitChoices),
}
fn save_ai(d: &mut Desktop, tx: &mut Tx, change: Preference<'_>) {
    let path = d.runner.state_path.with_file_name("settings.toml");
    let result = match change {
        Preference::Entry(table, key, v) => {
            let value = (!v.trim().is_empty()).then_some(v);
            Settings::save_ai_entry(&path, table, key, value)
        }
        Preference::Choices(c) => Settings::save_commit_choices(&path, c),
    };
    match result {
        Ok(ai) => d.model.settings.ai = ai,
        Err(e) => {
            let error = super::EditError::Change(e.to_string());
            dispatch(d, Msg::EditFailed(error), tx);
        }
    }
}
fn provider_choice(d: &mut Desktop, tx: &mut Tx, action: Action, project: String, key: &str) {
    use Preference::Entry;
    if key != "prompt" {
        return save_ai(d, tx, Entry("providers", action.key(), key));
    }
    let entries = &d.model.settings.ai.project_pr_prompts;
    let existing = entries.get(&project).cloned().unwrap_or_default();
    let mut q = Dialog::form(tr!("Project PR Prompt"), tr!("Save"), tr!("Cancel"));
    let hint = tr!("Leave empty to use the default prompt");
    q.input = Some((existing, hint.into()));
    prompt(d, tx, q, move |d, v, tx| {
        save_ai(d, tx, Entry("project_pr_prompts", &project, &v));
    });
}
fn prompt(
    d: &mut Desktop,
    tx: &mut Tx,
    q: Dialog,
    answer: impl FnOnce(&mut Desktop, String, &mut Tx) + 'static,
) {
    let ui = d.model.windows.entry(Main).or_default();
    let _ = ui.route.open(q, move |d, a, tx| {
        if let DialogAnswer::Chosen { input: Some(v), .. } = a {
            answer(d, v, tx);
        }
    });
    tx.focus("placeholder-input", false);
}
impl S {
    fn pr(&mut self, id: ProjectId) {
        use muxy_protocol::{
            GitMergeMethod::{Merge, Rebase, Squash},
            GitPullRequestAction as Pr,
        };
        let (Some((epoch, p)), Some(Ok(Some(pr)))) =
            (self.project_target(id), self.status.pr.clone())
        else {
            return;
        };
        let number = pr.number;
        let head = pr.head_oid.clone();
        let base = pr.base_branch.clone();
        let title = format!("#{number} {}", pr.title);
        let info = format!(
            "{} → {base} · {} · {}",
            pr.head_branch, pr.state, pr.merge_state
        );
        let mut q = Dialog::confirm(&title, info, tr!("Review Diff"), tr!("Cancel"));
        let open = pr.state == "OPEN";
        let update = open && pr.merge_state == "BEHIND" && !pr.cross_repository;
        let blocked = matches!(
            pr.merge_state.as_str(),
            "DIRTY" | "BEHIND" | "BLOCKED" | "DRAFT"
        );
        let merge = open && !pr.draft && !blocked && pr.mergeable != Some(false);
        if merge && p.parent_id.is_some() {
            q.checkbox = Some(tr!("Remove worktree after merge").into());
        }
        let labels = [
            tr!("Open on GitHub"),
            tr!("Close PR"),
            tr!("Update Branch"),
            tr!("Squash"),
            tr!("Merge"),
            tr!("Rebase"),
        ];
        let github = pr.url.starts_with("https://github.com/");
        let available = [github, open, update, merge, merge, merge];
        for (label, enabled) in labels.iter().zip(available) {
            let mut button = muxy_ui_next::DialogButton::new(ButtonKind::Secondary, label.as_ref());
            button.enabled = enabled;
            q.buttons.push(button);
        }
        let ui = self.windows.entry(Main).or_default();
        let _ = ui.route.open(q, move |d, a, tx| {
            let DialogAnswer::Chosen { index, checked, .. } = a else {
                return;
            };
            let mut next = Next::Refresh;
            let op = match index {
                0 => return dispatch(d, Msg::Route(tr!("Review Diff").into()), tx),
                2 => {
                    let _ = tx.open_url(&pr.url);
                    return;
                }
                3 => Pr::Close { number },
                4 => Pr::UpdateBranch {
                    number,
                    expected_head: head.clone(),
                },
                5..=7 => {
                    next = if checked {
                        Next::Inspect(Main, true)
                    } else {
                        Next::Base(base)
                    };
                    let method = [Squash, Merge, Rebase][index - 5];
                    Pr::Merge {
                        number,
                        method,
                        delete_branch: false,
                        expected_head: Some(head.clone()),
                    }
                }
                _ => return,
            };
            let label = &labels[index - 2];
            let message = format!("{label} · {title}\n{head}");
            let action = A::PullRequest(op);
            let ask = Confirmation(epoch, confirm(&message), id, action, next, Some(pr));
            let msg = change(move |s, _| {
                s.ask(Main, Prompt::Git(Box::new(ask)));
            });
            dispatch(d, msg, tx);
        });
    }
    pub(super) fn ai(
        &mut self,
        id: ProjectId,
        action: Action,
        select: bool,
        installed: Vec<Provider>,
        out: &mut Effects,
    ) {
        let Some((epoch, p)) = self.project_target(id) else {
            return;
        };
        let project = p.parent_id.unwrap_or(id).to_string();
        let directory = p.directory.clone();
        let ai = &self.settings.ai;
        let configured = ai.providers.get(action.key()).map(String::as_str);
        let commit = action == Action::Commit;
        let ui = self.windows.entry(Main).or_default();
        let busy = self.running_ai.contains_key(&id) || self.pending_git.contains_key(&id);
        if busy || ui.route.is_open() {
            return;
        }
        let f = &mut ui.git;
        if select {
            f.provider = Some((action, project));
            f.installed = installed;
            f.picking = true;
            return out.push(Effect::RedrawShared);
        }
        let Some(provider) = ai::selected(&installed, configured) else {
            return self.fail(
                tr!("Install a supported AI provider CLI or choose one in Settings → AI."),
                out,
            );
        };
        let Some(summary) = self.status.summary.clone() else {
            return;
        };
        let Some(branch) = summary.branch.clone() else {
            return;
        };
        let head = summary.head.clone();
        let prompt = ai
            .project_pr_prompts
            .get(&project)
            .filter(|_| !commit)
            .or_else(|| ai.prompts.get(action.key()))
            .filter(|v| !v.trim().is_empty())
            .map_or(action.default_prompt(), String::as_str)
            .to_owned();
        let label = muxy_core::l10n::translate(action.title());
        let (title, message) = if commit {
            let chosen = installed.iter().position(|p| *p == provider);
            f.mode = chosen.unwrap_or_default();
            f.installed = installed;
            f.staged = summary.staged;
            f.choices = ai.commit;
            let info = tr!("Muxy will ask the AI provider for a commit message, then commit.");
            (tr!("Commit to \"%@\"?", &branch), info)
        } else {
            let info = tr!(
                "Muxy will stage all changes, ask %@ for a branch name, title, and summary, then create the branch, commit, push, and open the pull request on GitHub.",
                provider.name
            );
            (tr!("Create a pull request from \"%@\"?", &branch), info)
        };
        let mut q = Dialog::confirm(title, message, label.clone(), tr!("Cancel"));
        q.input = Some((String::new(), tr!("Additional instructions").into()));
        let _ = ui.route.open(q, move |d, a, tx| {
            let f = std::mem::take(form(d, Main));
            let DialogAnswer::Chosen { input, .. } = a else {
                return;
            };
            let extra = input.unwrap_or_default();
            let choice = f.installed.get(f.mode).copied().unwrap_or(provider);
            if choice != provider {
                provider_choice(d, tx, action, project, choice.id);
            }
            if commit && f.choices != d.model.settings.ai.commit {
                save_ai(d, tx, Preference::Choices(f.choices));
            }
            let choices = f.effective();
            let job = move |client: Result<muxy_client::Client, String>| {
                let result = client.and_then(|c| {
                    let plan = repo::prepare(&c, id, action, choices, &branch, head.as_deref())?;
                    draft(&c, &plan, choice, &directory, &prompt, &extra)
                });
                Some(change(move |s, out| s.ai_done(epoch, id, result, out)))
            };
            let msg = change(move |s, out| {
                let valid = |g: &muxy_protocol::GitSummary| {
                    g.branch == summary.branch
                        && g.head == summary.head
                        && g.changed > 0
                        && g.conflicted == 0
                };
                let here =
                    s.state.current_project_id() == Some(id) && s.repository(id) == Some(epoch);
                if !here || !s.status.summary.as_ref().is_some_and(valid) {
                    return s.fail(tr!("Repository changed. Try again."), out);
                }
                s.running_ai.insert(id, label.into_owned());
                out.push(Effect::Files(epoch, Box::new(job)));
            });
            dispatch(d, msg, tx);
        });
        ui.route.optional_prompt();
    }
}
fn draft(
    c: &muxy_client::Client,
    plan: &repo::Plan,
    provider: Provider,
    directory: &std::path::Path,
    prompt: &str,
    extra: &str,
) -> Result<repo::Outcome, String> {
    let extra: String = extra.chars().take(2000).collect();
    let instructions = format!("{prompt}\n\n{}", extra.trim());
    let input = repo::prompt(plan, instructions.trim());
    let text = provider.generate(&input, directory, &ai::Cancellation::default())?;
    let draft = repo::parse_draft(plan, &text)?;
    repo::apply(c, plan, &draft, |_| {}).map_err(|e| format!("{} {}", e.title, e.detail))
}
impl S {
    fn ai_done(
        &mut self,
        epoch: Epoch,
        id: ProjectId,
        result: Result<repo::Outcome, String>,
        out: &mut Effects,
    ) {
        self.running_ai.remove(&id);
        self.status.refresh(epoch, id, out);
        let notice = match result {
            Ok(repo::Outcome::Committed { hash, .. }) => tr!("Committed %@", hash).into_owned(),
            Ok(repo::Outcome::PullRequest(url)) => url,
            Err(e) => return self.fail(e, out),
        };
        self.problems.notice = Some((notice, None));
    }
}
fn provider_rows(
    installed: &[Provider],
    configured: &str,
    commit: bool,
) -> Vec<muxy_ui_next::MenuItem> {
    use muxy_ui_next::{Icon, MenuItem, MenuMark};
    let selected = if configured.is_empty() {
        installed.first().copied()
    } else {
        ai::provider(configured)
    };
    let title = selected.map_or_else(|| tr!("Auto"), |p| tr!("Auto · %@", p.name));
    let mut auto = MenuItem::new("auto", title);
    auto.icon = Some(Icon::Sparkles);
    auto.mark = Some(MenuMark::TrailingCheck(configured.is_empty()));
    let mut rows = vec![auto];
    for p in ai::PROVIDERS {
        let disabled = !installed.contains(p);
        let title = if disabled {
            tr!("%@ · Not installed", p.name)
        } else {
            p.name.into()
        };
        let mut row = MenuItem::new(p.id, title);
        row.disabled = disabled;
        row.mark = Some(MenuMark::TrailingCheck(p.id == configured));
        row.icon = Some(provider_icon(p.id));
        rows.push(row);
    }
    if !commit {
        let mut edit = MenuItem::new("prompt", tr!("Edit Project Prompt…"));
        edit.icon = Some(Icon::Pencil);
        rows.push(edit);
    }
    rows
}

pub(super) fn provider_icon(id: &str) -> muxy_ui_next::Icon {
    use muxy_ui_next::Icon;
    match id {
        "claude" => Icon::Claude,
        "codex" => Icon::Codex,
        "opencode" => Icon::OpenCode,
        "copilot" => Icon::Copilot,
        "cursor" => Icon::Cursor,
        "droid" => Icon::Factory,
        "grok" => Icon::Grok,
        "kiro" => Icon::Kiro,
        "pi" => Icon::Pi,
        "xal" => Icon::Xal,
        "antigravity" => Icon::Antigravity,
        "omp" => Icon::Omp,
        _ => Icon::Terminal,
    }
}
