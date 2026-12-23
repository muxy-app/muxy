use std::collections::HashMap;
use std::time::Duration;

use super::overlays::Overlay;
use crate::l10n::tr;
use crate::{boot::Work, model::AppModel};
use muxy_app_core::{ProjectId, ServerId};
use muxy_protocol::{ProjectSession, ProjectSessions, SessionId};
use muxy_ui::icon::Icon;
use muxy_ui::picker::{
    Picker, PickerConfig, PickerEvent, PickerItem, PickerLeading, PickerRow, PickerStatus,
};
use muxy_ui::runtime::{self, Context};

pub(crate) const LISTING_RETRIES: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(10),
    Duration::from_secs(30),
];

#[derive(Default)]
pub(crate) struct ExistingSessions {
    projects: HashMap<ProjectId, Listing>,
}

#[derive(Default)]
struct Listing {
    entries: Vec<ProjectSession>,
    revision: Option<u64>,
    pending: bool,
    error: Option<String>,
    failures: usize,
}

pub(crate) struct SessionPicker {
    _events: runtime::Subscription,
    pub(crate) project: ProjectId,
    pub(crate) picker: runtime::Entity<Picker>,
}

impl AppModel {
    pub(crate) fn open_session_picker(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        let (picker, events) = self.picker(
            PickerConfig::new("project-terminals", tr!("Filter terminals or owners…")),
            |model, event, cx| match event {
                PickerEvent::Confirmed(selection) => {
                    model.choose_existing_session(selection.id.as_ref(), cx);
                }
                PickerEvent::QueryChanged { .. } => model.update_session_picker(cx),
                _ => {}
            },
            cx,
        );
        self.open_overlay(
            Overlay::Sessions(SessionPicker {
                _events: events,
                project,
                picker,
            }),
            cx,
        );
        self.refresh_session_picker(cx);
        cx.notify();
    }

    pub(crate) fn existing_terminal_count(&self) -> usize {
        self.state
            .current_project_id()
            .map_or(0, |id| self.available_sessions(id).len())
    }

    fn available_sessions(&self, project: ProjectId) -> Vec<&ProjectSession> {
        let references = self
            .state
            .project_server(project)
            .map_or_default(|server| self.state.session_references(server));
        self.existing_sessions
            .projects
            .get(&project)
            .into_iter()
            .filter(|listing| listing.error.is_none())
            .flat_map(|listing| &listing.entries)
            .filter(|session| !references.contains(&session.info.id) && !session.attached)
            .collect()
    }

    pub(crate) fn refresh_existing_sessions(&mut self, cx: &mut Context<Self>) {
        if let Some(project) = self.state.current_project_id() {
            self.request_sessions(project, cx);
        }
        if let Some(Overlay::Sessions(picker)) = &self.overlay {
            self.request_sessions(picker.project, cx);
        }
        for project in self.adoptable_projects() {
            self.request_sessions(project, cx);
            self.adopt_listed(project, cx);
        }
        let hidden: Vec<_> = self
            .state
            .projects()
            .iter()
            .filter(|project| project.hidden)
            .map(|project| project.id)
            .collect();
        for project in hidden {
            self.request_sessions(project, cx);
        }
        self.update_session_picker(cx);
    }

    pub(crate) fn running_terminals(&self, project: ProjectId) -> usize {
        self.existing_sessions
            .projects
            .get(&project)
            .map_or(0, |listing| listing.entries.len())
    }

    fn adopt_listed(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        let Some(current) = self.sessions_revision(project) else {
            return;
        };
        let Some(listing) = self.existing_sessions.projects.get(&project) else {
            return;
        };
        if listing.pending
            || listing.error.is_some()
            || listing.revision.is_none_or(|revision| revision < current)
        {
            return;
        }
        let sessions = listing.entries.clone();
        self.adopt_sessions(project, &sessions, cx);
    }

    pub(crate) fn forget_server_sessions(&mut self, server: ServerId, cx: &mut Context<Self>) {
        let state = &self.state;
        self.existing_sessions
            .projects
            .retain(|project, _| state.project_server(*project) != Some(server));
        self.update_session_picker(cx);
    }

    pub(crate) fn refresh_session_picker(&mut self, cx: &mut Context<Self>) {
        if let Some(Overlay::Sessions(picker)) = &self.overlay {
            self.existing_sessions
                .projects
                .entry(picker.project)
                .or_default()
                .revision = None;
        }
        self.refresh_existing_sessions(cx);
    }

    fn request_sessions(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        let Some(current) = self.sessions_revision(project) else {
            return;
        };
        let listing = self.existing_sessions.projects.entry(project).or_default();
        if listing.pending || listing.revision.is_some_and(|revision| revision >= current) {
            return;
        }
        if self.send_session_request(project, Work::ProjectSessions { project }, cx) {
            let listing = self.existing_sessions.projects.entry(project).or_default();
            listing.pending = true;
            listing.error = None;
            listing.failures = 0;
        }
    }

    fn retry_listing_after(project: ProjectId, delay: Duration, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |model, cx| model.retry_listing(project, cx));
        })
        .detach();
    }

    fn retry_listing(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        let failed = self
            .existing_sessions
            .projects
            .get(&project)
            .is_some_and(|listing| listing.error.is_some() && !listing.pending);
        if failed
            && self.sessions_revision(project).is_some()
            && self.send_session_request(project, Work::ProjectSessions { project }, cx)
            && let Some(listing) = self.existing_sessions.projects.get_mut(&project)
        {
            listing.pending = true;
        }
    }

    pub(crate) fn receive_session_page(
        &mut self,
        project: ProjectId,
        result: Result<ProjectSessions, muxy_client::ClientError>,
        cx: &mut Context<Self>,
    ) {
        let current = self.sessions_revision(project).unwrap_or_default();
        let listing = self.existing_sessions.projects.entry(project).or_default();
        listing.pending = false;
        match result {
            Ok(page) => {
                listing.revision = Some(page.revision);
                listing.error = None;
                listing.failures = 0;
                self.adopt_sessions(project, &page.sessions, cx);
                if let Some(listing) = self.existing_sessions.projects.get_mut(&project) {
                    listing.entries = page.sessions;
                }
            }
            Err(error) => {
                listing.revision = Some(current);
                listing.error = Some(error.to_string());
                let delay = LISTING_RETRIES.get(listing.failures).copied();
                listing.failures += 1;
                if let Some(delay) = delay {
                    Self::retry_listing_after(project, delay, cx);
                }
            }
        }
        self.refresh_existing_sessions(cx);
        cx.notify();
    }

    pub(crate) fn update_session_picker(&self, cx: &mut Context<Self>) {
        let Some(Overlay::Sessions(picker)) = &self.overlay else {
            return;
        };
        let query = picker.picker.read(cx).query().to_lowercase();
        let available = self.available_sessions(picker.project);
        let items: Vec<_> = available
            .into_iter()
            .filter_map(|session| {
                let owner = session.owner.map_or_else(
                    || tr!("No owner").to_string(),
                    |owner| tr!("Owner: %@", owner.to_string()).to_string(),
                );
                let directory = String::from_utf8_lossy(&session.info.directory.0);
                let title = tr!("Terminal %lld", session.info.id.get()).to_string();
                if !format!("{title} {directory} {owner}")
                    .to_lowercase()
                    .contains(&query)
                {
                    return None;
                }
                let mut row = PickerRow::new(session.info.id.get().to_string(), title);
                row.detail = Some(directory.into_owned().into());
                row.leading = Some(PickerLeading::Icon(Icon::Terminal));
                row.trailing = Some(owner.into());
                Some(PickerItem::Row(row))
            })
            .collect();
        let listing = self.existing_sessions.projects.get(&picker.project);
        let status = if self.sessions_revision(picker.project).is_none() {
            PickerStatus::Error(tr!("Reconnect to see existing terminals"))
        } else if let Some(error) = listing.and_then(|listing| listing.error.as_ref()) {
            PickerStatus::Error(error.clone().into())
        } else if listing.is_none_or(|listing| listing.revision.is_none() && listing.pending) {
            PickerStatus::Loading(tr!("Loading terminals…"))
        } else if items.is_empty() {
            PickerStatus::Empty(if query.is_empty() {
                tr!("No other terminals in this project")
            } else {
                tr!("No matching terminals")
            })
        } else {
            PickerStatus::Ready
        };
        picker.picker.update(cx, |picker, cx| {
            picker.set_items(items, cx);
            picker.set_status(status, cx);
        });
    }

    fn choose_existing_session(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(Overlay::Sessions(picker)) = &self.overlay else {
            return;
        };
        let project = picker.project;
        let Some(session) = id
            .parse()
            .ok()
            .and_then(SessionId::new)
            .and_then(|id| {
                self.available_sessions(project)
                    .into_iter()
                    .find(|entry| entry.info.id == id)
            })
            .cloned()
        else {
            return;
        };
        self.open_existing_session(project, &session, cx);
    }
}
