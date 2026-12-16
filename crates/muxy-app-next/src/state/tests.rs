#![allow(clippy::expect_used, reason = "Test fixtures and assertions")]

mod remote_parity;
mod servers;
mod session_ownership;
mod timers;

use std::time::Duration;

use muxy_app_core::settings::ServerEntry;
use muxy_app_core::{AppState, ProjectId, ServerId};
use muxy_client::{ClientError, ClientEvent};
use muxy_desktop_core::boot::{Update, Work};
use muxy_protocol::{CatalogPage, ServerIdentity, ServerPath, SessionId, SessionInfo};

use super::messages::{Msg, ServerCmd};
use crate::test_support::{Harness, remote_boot, stub_boot};

fn entry(id: ServerId) -> ServerEntry {
    ServerEntry {
        id,
        name: "box".into(),
        ssh: "dev@box".into(),
        ssh_command: None,
        identity_file: None,
        password_login: false,
        group: None,
        paired: None,
    }
}

fn local() -> ServerId {
    ServerId::local()
}
fn session(id: u64) -> SessionId {
    SessionId::new(id).expect("session")
}
fn empty() -> AppState {
    AppState::bootstrap().expect("state")
}

fn page(identity: u128, revision: u64) -> CatalogPage {
    CatalogPage {
        server: ServerIdentity::from_u128(identity),
        home_directory: ServerPath::from(muxy_core::paths::home_dir().expect("home").as_path()),
        revision,
        projects: vec![],
        next: None,
    }
}

fn info(project: ProjectId, id: u64) -> SessionInfo {
    SessionInfo {
        project,
        id: session(id),
        directory: ServerPath::from("/tmp"),
    }
}

impl Harness {
    fn state(&self) -> &AppState {
        &self.desktop.model.state
    }
    fn saved(&self) -> AppState {
        self.reload().expect("saved state")
    }
    fn emit(&mut self, id: ServerId, update: Update) {
        self.reply(id, self.desktop.model.servers[&id].generation, update);
    }
    fn event(&mut self, id: ServerId, event: ClientEvent) {
        self.emit(id, Update::Event(event));
    }
    fn identify(&mut self, sessions: Vec<SessionInfo>) {
        self.emit(local(), Update::Connected(sessions));
        let mut catalog = page(1, self.state().catalog_revision(local()) + 1);
        catalog.projects = self
            .state()
            .projects()
            .iter()
            .filter(|p| p.server_id.is_local())
            .map(muxy_app_core::Project::descriptor)
            .collect();
        self.emit(local(), Update::Catalog(Ok(catalog)));
    }
    fn listings(&mut self) -> usize {
        self.take_work(local())
            .iter()
            .filter(|(_, w)| matches!(w, Work::ProjectSessions { .. }))
            .count()
    }
}
