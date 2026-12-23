use muxy_app_core::{Project, ProjectId, ServerId, Tab, TabId};
use muxy_ui::runtime::{App, Context};

use super::AppModel;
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

impl AppModel {
    pub(crate) fn tab_list(&self, cx: &App) -> Vec<TabListRow<'_>> {
        let filtering = self.sidebar_filter.active();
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
                        .filter(|tab| self.tab_matches(place, tab, cx))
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
                    let folded = !filtering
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

    pub(crate) fn tab_matches(&self, project: &Project, tab: &Tab, cx: &App) -> bool {
        !self.sidebar_filter.active()
            || self.sidebar_filter.matches(&format!(
                "{} {}",
                self.webview_title(tab, cx),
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
