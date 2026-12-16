#![allow(clippy::expect_used, reason = "Test fixtures and assertions")]

mod projects;
#[cfg(unix)]
mod remote_parity;
mod servers;
mod session_ownership;
mod timers;

use std::time::Duration;

use muxy_app_core::settings::ServerEntry;
use muxy_app_core::{AppState, PaneId, ProjectId, ServerId};
use muxy_client::{ClientError, ClientEvent};
use muxy_desktop_core::boot::{Update, Work};
use muxy_protocol::{CatalogPage, ServerIdentity, ServerPath, SessionId, SessionInfo};

use super::messages::{Answer, Msg, ProjectCmd, ServerCmd};
use super::window::{DialogId, Win};
use crate::test_support::{Harness, remote_boot, stub_boot};
use muxy_desktop_core::test_support::directory;
use muxy_protocol::{ProjectDescriptor, ProjectPatch};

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

fn remote_catalog() -> (CatalogPage, ProjectId) {
    let mut catalog = page(2, 1);
    let descriptor = ProjectDescriptor::new(ServerPath::from("/home/dev/api"), []);
    let id = descriptor.id;
    catalog.projects.push(descriptor);
    (catalog, id)
}

fn remote_project() -> (Harness, ServerId, ProjectId) {
    let id = ServerId::new();
    let mut h = Harness::new(remote_boot(empty(), vec![entry(id)]));
    h.identify(vec![]);
    let (catalog, project) = remote_catalog();
    h.emit(id, Update::Connected(vec![]));
    h.emit(id, Update::Catalog(Ok(catalog)));
    (h, id, project)
}

fn two_projects() -> (AppState, ProjectId, ProjectId, PaneId, PaneId) {
    let mut state = empty();
    let mut add = || {
        let project = state.add_project(local(), directory()).expect("project");
        state.open_terminal_tab(project).expect("tab");
        (project, state.window().active_pane.expect("pane"))
    };
    let (a, pa) = add();
    let (b, pb) = add();
    (state, a, b, pa, pb)
}

fn acknowledge(state: &mut AppState) {
    while let Some(intent) = state.project_intents(local()).first() {
        state
            .complete_project_intent(local(), intent.operation, true)
            .expect("ack");
    }
}

impl Harness {
    fn project(&mut self, cmd: ProjectCmd) {
        self.send(Msg::Project(Win::Main, cmd));
    }
    fn current(&self) -> &muxy_app_core::Project {
        self.state().current_project().expect("current project")
    }
    fn prompt(&self) -> DialogId {
        self.desktop.model.windows[&Win::Main]
            .prompt
            .as_ref()
            .expect("prompt")
            .0
    }
    fn answer(&mut self, answer: Answer) {
        self.send(Msg::Answer(Win::Main, self.prompt(), answer));
    }
    fn remove(&mut self, project: ProjectId) {
        self.project(ProjectCmd::Remove(project));
        self.answer(Answer::Confirm);
    }
    fn mutation(&mut self, id: ServerId, result: Result<u64, ClientError>) {
        let operation = self.state().project_intents(id)[0].operation;
        self.emit(id, Update::ProjectMutated { operation, result });
    }
    fn ack_all(&mut self, id: ServerId) {
        for _ in 0..self.state().project_intents(id).len() {
            self.mutation(id, Ok(2));
        }
        assert_eq!(self.state().project_intents(id), []);
    }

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
