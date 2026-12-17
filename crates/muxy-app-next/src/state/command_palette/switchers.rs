use muxy_protocol::{GitAction, SessionId};
use muxy_ui_next::{Button, ButtonKind, ContentState, PickerLayout};
use rune::row;

use super::{
    Action, CommandPalette, Desktop, Effects, Icon, Id, Kit, Msg, Page, Picker, PickerRow,
    ProjectCmd, ProjectId, ProjectStatus, S, Win, dispatch, tr,
};
use crate::state::messages::{Opening, SessionCmd};

impl CommandPalette {
    pub(in crate::state) fn sessions(&self) -> Option<ProjectId> {
        match self.page {
            Some(Page::Sessions(id)) => Some(id),
            _ => None,
        }
    }

    pub(super) fn configure(&self, picker: &mut Picker<'_>, s: &S, win: Win, k: &Kit) {
        if self.page == Some(Page::SettingsAgent) && s.installed_ai.is_empty() {
            picker.empty = Some(tr!(
                "No agent found. Install Claude Code, Codex, or another supported agent."
            ));
            picker.footer = Some(
                row().w_full().justify_end().child(
                    Button::new(ButtonKind::Secondary, tr!("Check Again"))
                        .build(k)
                        .on_press(move |d: &mut Desktop, tx: &mut rune::Tx| {
                            dispatch(
                                d,
                                super::super::messages::change(move |s, out| {
                                    s.agent_page(win, out);
                                }),
                                tx,
                            );
                        }),
                ),
            );
        }
        if let Some(Page::Worktrees(parent)) = self.page {
            let missing: Vec<_> = s
                .children_of(parent)
                .filter(|p| p.status() != ProjectStatus::Available)
                .map(|p| p.id)
                .collect();
            picker.trailing = Some(Box::new(move |k, r| {
                let id = r.id.parse().ok()?;
                if id == parent {
                    return None;
                }
                let layout = PickerLayout::default();
                let action = |label: &str, cmd: Id| {
                    layout
                        .action(k, label, cmd == Id::RemoveProject)
                        .disabled(cmd == Id::RenameProject && missing.contains(&id))
                        .key(format!("{}-{id}", cmd.name()))
                        .on_press(move |d: &mut Desktop, tx: &mut rune::Tx| {
                            dispatch(d, Msg::Worktree(win, id, cmd), tx);
                        })
                };
                Some(
                    layout
                        .actions(k)
                        .child(action(&tr!("Rename…"), Id::RenameProject))
                        .child(action(&tr!("Remove…"), Id::RemoveProject)),
                )
            }));
            picker.footer = Some(
                row().w_full().justify_end().child(
                    Button::new(ButtonKind::Secondary, tr!("New Worktree…"))
                        .build(k)
                        .gap(k.ext::<muxy_ui_next::theme::Metrics>().space_6())
                        .child(Icon::Plus.build(k, muxy_ui_next::Size::Compact, k.c.text_muted))
                        .on_press(move |d: &mut Desktop, tx: &mut rune::Tx| {
                            dispatch(d, Msg::Worktree(win, parent, Id::NewWorktree), tx);
                        }),
                ),
            );
        }
    }
}

impl S {
    pub(in crate::state) fn refresh_switchers(&mut self) {
        let pages = self
            .windows
            .iter()
            .filter_map(|(&win, ui)| match ui.palette.page? {
                page @ (Page::Sessions(_) | Page::Worktrees(_)) => Some((win, page)),
                _ => None,
            })
            .collect::<Vec<_>>();
        for (win, page) in pages {
            let status = match page {
                Page::Worktrees(parent) => {
                    if self.current_parent() != Some(parent)
                        || !self.trees_visible(parent)
                        || self
                            .state
                            .project(parent)
                            .is_none_or(|p| p.status() != ProjectStatus::Available)
                    {
                        self.windows.entry(win).or_default().palette = CommandPalette::default();
                        continue;
                    }
                    None
                }
                Page::Sessions(id) => self.listing_status(id),
                _ => continue,
            };
            let rows = page.rows(self, win);
            let picker = &mut self.windows.entry(win).or_default().palette.picker;
            picker.set_rows(rows);
            picker.status = status.map(|(kind, label)| (kind, label, String::new()));
        }
    }

    fn listing_status(&self, project: ProjectId) -> Option<(ContentState, String)> {
        let server = self
            .state
            .project_server(project)
            .and_then(|id| self.servers.get(&id));
        let Some(server) = server.filter(|s| s.ready()) else {
            return Some((
                ContentState::Error,
                tr!("Reconnect to see existing terminals").into_owned(),
            ));
        };
        let listing = self.existing_sessions.get(&project);
        if let Some(error) = listing.and_then(|l| l.error.clone()) {
            return Some((ContentState::Error, error));
        }
        if listing
            .and_then(|l| l.revision)
            .is_none_or(|r| r < server.sessions_revision)
        {
            return Some((
                ContentState::Loading,
                tr!("Loading terminals…").into_owned(),
            ));
        }
        None
    }

    pub(crate) fn picker_path(&self, id: ProjectId, path: &std::path::Path) -> String {
        let home = self
            .state
            .project_server(id)
            .and_then(|s| self.state.server_home_directory(s));
        let short = home.map(|h| muxy_core::paths::shorten_home(path, &h));
        short.as_deref().unwrap_or(path).display().to_string()
    }
    pub(super) fn session_rows(&self, project: ProjectId) -> Vec<PickerRow> {
        self.available_sessions(project)
            .map(|s| {
                let id = s.info.id.get();
                let mut r = PickerRow::new(id.to_string(), tr!("Terminal %lld", id));
                r.icon = Some(Icon::Terminal);
                let path = s.info.directory.as_path();
                r.keywords = path.display().to_string();
                r.detail = Some(r.keywords.clone());
                r.trailing = Some(
                    s.owner
                        .map_or_else(|| tr!("No owner"), |o| tr!("Owner: %@", o.to_string()))
                        .into_owned(),
                );
                r
            })
            .collect()
    }

    pub(super) fn pick_session(&self, project: ProjectId, key: &str) -> Option<Msg> {
        let id = SessionId::new(key.parse().ok()?)?;
        (self.listing_status(project).is_none()
            && self.available_sessions(project).any(|s| s.info.id == id))
        .then_some(Msg::Session(
            Win::Main,
            SessionCmd::Open(project, id, Opening::Selected),
        ))
    }

    pub(super) fn worktree_rows(&self, parent: ProjectId) -> Vec<PickerRow> {
        let current = self.state.current_project_id();
        let a = &self.settings.appearance;
        let root = self.state.project(parent).into_iter();
        let mut projects: Vec<_> = root.chain(self.children_of(parent)).collect();
        if a.worktree_recent_order {
            projects.sort_by_key(|p| {
                let index = a.worktree_recent.iter().position(|&id| p.id == id);
                (Some(p.id) != current, index.unwrap_or(usize::MAX))
            });
        }
        projects
            .into_iter()
            .map(|p| {
                let mut r = PickerRow::new(p.id.to_string(), &p.name);
                r.current = Some(p.id) == current;
                if p.id == parent {
                    r.badge = tr!("PRIMARY").into_owned();
                }
                r.icon = Some(if p.id == parent {
                    Icon::Folder
                } else {
                    Icon::GitBranch
                });
                r.keywords = p.directory.display().to_string();
                if let Some(busy) = self.worktree_pending(p.id, parent) {
                    r.disabled = true;
                    r.trailing = Some(busy);
                    return r;
                }
                let display = self.picker_path(p.id, &p.directory);
                r.trailing = self
                    .project_badge(p.id, false)
                    .description()
                    .map(std::borrow::Cow::into_owned);
                r.detail = Some(if p.status() == ProjectStatus::Missing {
                    tr!("Folder missing").into_owned()
                } else {
                    display
                });
                r
            })
            .chain(self.creating(parent).map(|name| {
                let mut row = PickerRow::new("creating", name);
                row.disabled = true;
                row.icon = Some(Icon::GitBranch);
                row.trailing = Some(tr!("Creating worktree").into());
                row
            }))
            .collect()
    }

    pub(super) fn worktree_pending(&self, id: ProjectId, parent: ProjectId) -> Option<String> {
        use muxy_protocol::ProjectMutation::{Create, Delete, DeleteIfIdle, PruneWorktree};
        if id == parent {
            return None;
        } else if self.removing(id) {
            return Some(tr!("Removing worktree").into_owned());
        }
        self.state
            .project_intents(self.state.project_server(id)?)
            .iter()
            .find_map(|intent| match &intent.mutation {
                Create(p) if p.id == id => Some(tr!("Creating worktree").into_owned()),
                Delete(p) | PruneWorktree(p) | DeleteIfIdle(p) if *p == id => {
                    Some(tr!("Removing worktree").into_owned())
                }
                _ => None,
            })
    }

    pub(in crate::state) fn worktree_action(
        &mut self,
        win: Win,
        id: ProjectId,
        action: Id,
        out: &mut Effects,
    ) {
        let Some(p) = self.state.project(id) else {
            return;
        };
        let parent = match self.windows.get(&win).and_then(|ui| ui.palette.page) {
            Some(Page::Worktrees(parent)) => parent,
            None => p.parent_id.unwrap_or(id),
            _ => return,
        };
        if self.worktree_pending(id, parent).is_some() {
            return;
        }
        let message = match action {
            Id::NewWorktree if id == parent => {
                self.palette_event(win, None, out);
                self.new_tree(win, id, out);
                return;
            }
            _ if p.parent_id != Some(parent) => return,
            Id::RenameProject if p.status() == ProjectStatus::Available => {
                Msg::Sidebar(Action::Rename(id))
            }
            Id::RemoveProject if p.status() == ProjectStatus::Missing => {
                Msg::Project(win, ProjectCmd::Remove(id))
            }
            Id::RemoveProject => {
                let next = crate::state::git::Next::Inspect(win, false);
                self.git(id, GitAction::InspectRemoval, next, out);
                self.palette_event(win, None, out);
                return;
            }
            _ => return,
        };
        self.palette_event(win, None, out);
        out.push(message.dispatch());
    }
}
