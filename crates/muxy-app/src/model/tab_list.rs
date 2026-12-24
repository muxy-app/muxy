use muxy_app_core::{Project, ProjectId, ProjectStatus, ServerId, Tab, TabId};
use muxy_ui::runtime::{App, Context, SharedString};

use super::AppModel;
use crate::l10n::tr;
use crate::views::hidden_worktrees::HiddenTerminals;

pub(crate) struct TabGroupRow<'a> {
    pub(crate) project: &'a Project,
    pub(crate) parent: Option<&'a Project>,
    pub(crate) count: usize,
    pub(crate) folded: bool,
    pub(crate) hidden: Option<HiddenTerminals>,
    pub(crate) names_server: bool,
}

pub(crate) enum TabListRow<'a> {
    Server(ServerId),
    Group(TabGroupRow<'a>),
    Creating {
        parent: &'a Project,
        name: &'a str,
        index: usize,
    },
    Tab(&'a Tab),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct NumberedProject {
    pub(crate) root: ProjectId,
    pub(crate) label: ProjectId,
    pub(crate) target: ProjectId,
}

fn listed_tabs(rows: &[TabListRow<'_>]) -> Vec<TabId> {
    rows.iter()
        .filter_map(|row| match row {
            TabListRow::Tab(tab) => Some(tab.id),
            _ => None,
        })
        .collect()
}

impl AppModel {
    pub(crate) fn tab_list(&self, cx: &App) -> Vec<TabListRow<'_>> {
        self.tab_rows(|project, tab| self.tab_matches(project, tab, cx), true)
    }

    fn tab_rows(
        &self,
        matches: impl Fn(&Project, &Tab) -> bool,
        folds: bool,
    ) -> Vec<TabListRow<'_>> {
        let folds = folds && !self.sidebar_filter.active();
        let mut rows = Vec::new();
        for group in self.sidebar_groups() {
            let start = rows.len();
            for project in group.projects {
                let places = std::iter::once((project, None)).chain(
                    self.listed_worktrees(project.id)
                        .into_iter()
                        .map(|worktree| (worktree, Some(project))),
                );
                for (place, parent) in places {
                    let tabs: Vec<_> = place
                        .listed_tabs()
                        .filter(|tab| matches(place, tab))
                        .collect();
                    let hidden = if parent.is_none() {
                        self.hidden_terminals(place.id)
                    } else {
                        None
                    };
                    let stays = hidden.is_some() || self.worktree_removing(place.id);
                    if tabs.is_empty()
                        && !(stays && self.sidebar_filter.matches(&self.place_name(place)))
                    {
                        continue;
                    }
                    let folded = folds
                        && !tabs.is_empty()
                        && self.appearance.sidebar_folded.contains(&place.id);
                    rows.push(TabListRow::Group(TabGroupRow {
                        project: place,
                        parent,
                        count: tabs.len(),
                        folded,
                        hidden,
                        names_server: !group.heading && !place.server_id.is_local(),
                    }));
                    if !folded {
                        rows.extend(tabs.into_iter().map(TabListRow::Tab));
                    }
                }
                for (index, creation) in self.worktree_creations(project.id).enumerate() {
                    let name = format!("{} / {}", project.name, creation.name);
                    if self.sidebar_filter.matches(&name) {
                        rows.push(TabListRow::Creating {
                            parent: project,
                            name: &creation.name,
                            index,
                        });
                    }
                }
            }
            if group.heading && rows.len() > start {
                rows.insert(start, TabListRow::Server(group.server));
            }
        }
        rows
    }

    pub(crate) fn navigation_tabs(&self, cx: &App) -> Vec<TabId> {
        if self.tab_view() {
            listed_tabs(&self.tab_list(cx))
        } else {
            self.strip_tabs()
        }
    }

    pub(crate) fn can_cycle_tabs(&self, cx: &App) -> bool {
        if !self.tab_view() {
            return self.strip_tabs().len() >= 2;
        }
        self.neighboring_tab(true, cx)
            .is_some_and(|tab| Some(tab) != self.active_tab())
    }

    pub(super) fn neighboring_tab(&self, forward: bool, cx: &App) -> Option<TabId> {
        let mut visible = self.navigation_tabs(cx);
        let all = if self.tab_view() {
            visible.retain(|tab| {
                self.tab_project(*tab)
                    .is_some_and(|project| project.status() == ProjectStatus::Available)
            });
            listed_tabs(&self.tab_rows(|_, _| true, false))
        } else {
            visible.clone()
        };
        let current = all.iter().position(|tab| Some(*tab) == self.active_tab());
        let count = all.len();
        let start = current.unwrap_or(if forward { count.checked_sub(1)? } else { 0 });
        (1..=count)
            .map(|step| {
                if forward {
                    all[(start + step) % count]
                } else {
                    all[(start + count - step) % count]
                }
            })
            .find(|tab| visible.contains(tab))
    }

    pub(super) fn lists_tabs_of(&self, place: ProjectId, cx: &App) -> bool {
        self.tab_list(cx).iter().any(|row| {
            matches!(row, TabListRow::Group(group) if group.project.id == place && group.count > 0
                && group.project.status() == ProjectStatus::Available)
        })
    }

    pub(crate) fn open_listed_project(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        let mut listed = Vec::new();
        if self.tab_view() && self.sidebar_filter.active() {
            listed = self.navigation_tabs(cx);
            listed.retain(|tab| {
                self.tab_project(*tab)
                    .is_some_and(|place| place.id == project)
            });
        }
        self.select_project(project, cx);
        if let Some(first) = listed.first()
            && self.active_tab().is_none_or(|tab| !listed.contains(&tab))
        {
            self.select_tab(*first, cx);
        }
    }

    pub(crate) fn numbered_projects(&self, cx: &App) -> Vec<NumberedProject> {
        if self.tab_view() {
            self.projects_in(&self.tab_list(cx))
        } else {
            self.navigation_projects()
                .into_iter()
                .map(|project| NumberedProject {
                    root: project,
                    label: project,
                    target: project,
                })
                .collect()
        }
    }

    pub(crate) fn can_cycle_projects(&self, cx: &App) -> bool {
        if !self.tab_view() {
            return self.navigation_projects().len() >= 2;
        }
        let current = self.state.current_project().map(Project::root_id);
        self.numbered_projects(cx)
            .iter()
            .any(|project| Some(project.root) != current)
    }

    pub(crate) fn projects_in(&self, rows: &[TabListRow<'_>]) -> Vec<NumberedProject> {
        let mut projects: Vec<(NumberedProject, bool)> = Vec::new();
        for row in rows {
            let TabListRow::Group(group) = row else {
                continue;
            };
            let id = group.project.id;
            let root = group.project.root_id();
            let opens = group.count > 0 && group.project.status() == ProjectStatus::Available;
            if let Some((known, found)) =
                projects.last_mut().filter(|(known, _)| known.root == root)
            {
                if opens && !*found {
                    known.target = id;
                    *found = true;
                }
                continue;
            }
            let project = NumberedProject {
                root,
                label: id,
                target: id,
            };
            projects.push((project, opens));
        }
        projects
            .into_iter()
            .map(|(project, _)| project)
            .filter(|project| {
                self.state
                    .project(project.target)
                    .is_some_and(|target| target.status() == ProjectStatus::Available)
            })
            .collect()
    }

    pub(crate) fn tabs_run_down(&self) -> bool {
        self.tab_view()
            && self
                .state
                .current_project()
                .is_none_or(|project| project.groups().is_none())
    }

    pub(crate) fn listed_title(&self, tab: &Tab, cx: &App) -> SharedString {
        match self.webview_title(tab, cx) {
            "" => tr!("Terminal"),
            title => title.to_owned().into(),
        }
    }

    pub(crate) fn tab_matches(&self, project: &Project, tab: &Tab, cx: &App) -> bool {
        !self.sidebar_filter.active()
            || self.sidebar_filter.matches(&format!(
                "{} {}",
                self.listed_title(tab, cx),
                self.place_name(project)
            ))
    }

    pub(crate) fn set_group_folded(
        &mut self,
        project: ProjectId,
        folded: bool,
        cx: &mut Context<Self>,
    ) {
        let folded_projects = &mut self.appearance.sidebar_folded;
        let changed = if folded {
            folded_projects.insert(project)
        } else {
            folded_projects.remove(&project)
        };
        if changed {
            self.save_appearance(cx);
            cx.notify();
        }
    }

    pub(super) fn reveal_in_tab_list(
        &mut self,
        project: ProjectId,
        tab: Option<TabId>,
        cx: &mut Context<Self>,
    ) {
        if !self.tab_view() {
            return;
        }
        self.set_group_folded(project, false, cx);
        let row = self
            .tab_list(cx)
            .iter()
            .position(|row| matches!(row, TabListRow::Tab(listed) if Some(listed.id) == tab));
        if let Some(row) = row {
            self.sidebar_filter.scroll.scroll_to_item(row);
        }
    }
}
