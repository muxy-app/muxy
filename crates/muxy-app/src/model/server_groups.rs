use crate::navigation::Location;
use muxy_app_core::settings::HostFilter;
use muxy_app_core::{ProjectId, ProjectStatus, ServerId};
use muxy_ui::runtime::Context;

use super::{AppModel, ServerStatus};

impl AppModel {
    pub(crate) fn known_servers(&self) -> Vec<ServerId> {
        std::iter::once(ServerId::local())
            .chain(self.listed_servers())
            .collect()
    }

    pub(crate) fn host_filter_offered(&self) -> bool {
        self.known_servers().len() > 1
    }

    pub(crate) fn shown_servers(&self) -> Vec<ServerId> {
        self.known_servers()
            .into_iter()
            .filter(|server| self.server_shown(*server))
            .collect()
    }

    pub(crate) fn sidebar_server_headings(&self) -> bool {
        self.shown_servers().iter().any(|server| !server.is_local())
    }

    pub(crate) fn server_shown(&self, server: ServerId) -> bool {
        if !self.host_filter_offered() {
            return server.is_local();
        }
        match self.appearance.sidebar_hosts {
            HostFilter::All => true,
            HostFilter::Online => self.status_of(server) != ServerStatus::Disconnected,
            HostFilter::Chosen => self.appearance.server_expanded(server),
        }
    }

    pub(crate) fn set_host_filter(&mut self, filter: HostFilter, cx: &mut Context<Self>) {
        self.appearance.sidebar_hosts = filter;
        self.save_appearance(cx);
        self.sync_shown_selection(cx);
    }

    pub(crate) fn toggle_host(&mut self, server: ServerId, cx: &mut Context<Self>) {
        let shown = !self.server_shown(server);
        self.choose_host(server, shown, cx);
        if shown {
            self.connect_on_demand(server, cx);
        }
        self.sync_shown_selection(cx);
    }

    pub(super) fn sync_shown_selection(&mut self, cx: &mut Context<Self>) {
        let previous = self.state.current_project_id();
        self.settle_selection(cx);
        if previous != self.state.current_project_id() {
            self.record_location();
            self.sync_visible(cx);
            self.focus_owner.request_active_pane();
        }
        cx.notify();
    }

    pub(crate) fn reveal_server(&mut self, server: ServerId, cx: &mut Context<Self>) {
        if self.server_shown(server) {
            return;
        }
        if self.appearance.sidebar_hosts == HostFilter::Online {
            self.connect_on_demand(server, cx);
            if self.server_shown(server) {
                return;
            }
        }
        self.choose_host(server, true, cx);
    }

    pub(super) fn reveal_restored_server(&mut self, cx: &mut Context<Self>) {
        let Some(server) = self
            .state
            .current_project()
            .map(|project| project.server_id)
        else {
            return;
        };
        if !self
            .appearance
            .sidebar_servers_expanded
            .contains_key(&server)
        {
            self.reveal_server(server, cx);
        }
    }

    pub(super) fn migrate_sidebar_servers(&mut self, cx: &mut Context<Self>) {
        if self.appearance.sidebar_remote_servers {
            return;
        }
        if self.appearance.sidebar_hosts == HostFilter::All {
            self.appearance.sidebar_hosts = HostFilter::Chosen;
            self.appearance
                .sidebar_servers_expanded
                .retain(|server, _| server.is_local());
            self.appearance
                .sidebar_servers_expanded
                .insert(ServerId::local(), true);
        }
        self.appearance.sidebar_remote_servers = true;
        self.save_appearance(cx);
    }

    pub(super) fn settle_selection(&mut self, cx: &mut Context<Self>) {
        let settled = self.settled_project.take();
        let current = self
            .state
            .current_project()
            .filter(|project| self.project_shown(project))
            .map(|project| (project.id, project.server_id));
        if let Some((id, server)) = current {
            if !self.server_shown(server) && self.navigated(settled, id) {
                self.reveal_server(server, cx);
            }
            if self.server_shown(server) {
                self.settled_project = Some(id);
                return;
            }
        }
        self.pick_shown_project();
        self.settled_project = self.state.current_project_id();
    }

    fn navigated(&self, settled: Option<ProjectId>, current: ProjectId) -> bool {
        settled.is_some_and(|settled| {
            settled != current
                && self.state.project(settled).is_some_and(|project| {
                    self.project_shown(project) && self.server_shown(project.server_id)
                })
        })
    }

    fn pick_shown_project(&mut self) {
        let keep_workspace = self
            .state
            .current_project()
            .is_some_and(|project| self.project_shown(project));
        let selectable = |project: &muxy_app_core::Project| {
            self.project_shown(project)
                && !self.hidden_worktree(project)
                && project.status() == ProjectStatus::Available
                && self.server_shown(project.server_id)
        };
        let previous = self.navigation.recent().find(|location| {
            self.state.project(location.project).is_some_and(|project| {
                selectable(project) && (!keep_workspace || self.state.is_listed(project))
            })
        });
        let target = previous.or_else(|| {
            self.state
                .projects()
                .iter()
                .filter(|project| selectable(project))
                .min_by_key(|project| keep_workspace && !self.state.is_listed(project))
                .map(|project| Location {
                    project: project.id,
                    tab: None,
                })
        });
        let Some(target) = target else {
            self.state.clear_project_selection();
            return;
        };
        let _ = self.state.select_project(target.project);
        if let Some(tab) = target.tab {
            let _ = self.state.select_tab(target.project, tab);
        }
        if !keep_workspace {
            self.state.reveal_current_project();
        }
    }

    fn choose_host(&mut self, server: ServerId, shown: bool, cx: &mut Context<Self>) {
        if self.appearance.sidebar_hosts != HostFilter::Chosen {
            self.appearance.sidebar_servers_expanded = self
                .known_servers()
                .into_iter()
                .map(|known| (known, self.server_shown(known)))
                .collect();
            self.appearance.sidebar_hosts = HostFilter::Chosen;
        }
        let known = self.known_servers();
        let hosts = &mut self.appearance.sidebar_servers_expanded;
        hosts.retain(|listed, _| known.contains(listed));
        hosts.insert(server, shown);
        self.save_appearance(cx);
        cx.notify();
    }
}
