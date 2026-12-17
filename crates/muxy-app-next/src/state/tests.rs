#![allow(clippy::expect_used, reason = "Test fixtures and assertions")]

macro_rules! sent {
    ($h:ident, $($pattern:tt)+) => {
        $h.sent(LOCAL).any(|w| matches!(w, $($pattern)+))
    };
}

mod agents;
mod alerts;
mod backdrop;
mod capabilities;
mod chrome;
mod command_palette;
mod commands;
mod composer;
mod detach;
mod find;
mod git;
mod history;
mod images;
mod input;
mod isolation;
mod layouts;
mod links;
mod moves;
mod onboarding;
mod pickers;
mod preferences;
mod projects;
mod quick_terminal;
#[cfg(unix)]
mod remote_parity;
mod selection;
mod servers;
mod session_links;
mod session_ownership;
mod session_show;
mod sidebar;
mod splits;
mod tabs;
mod timers;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod updates;
#[cfg(target_os = "macos")]
mod webviews;
mod window;

use crate::test_support::Headless;
use muxy_core::shortcuts::ShortcutId as Id;
use rune::{Env, Key, KeyEvent, Mods};
use std::time::Duration;

use muxy_app_core::settings::ServerEntry;
use muxy_app_core::{AppState, Direction::Right, PaneId, ProjectId, ServerId};
use muxy_client::{Attachment, ClientError, ClientEvent};
use muxy_desktop_core::boot::{CloseCheckId, Update, Work};
use muxy_desktop_core::test_support::directory;
use muxy_protocol::{
    CatalogPage, ChannelId, Cursor, CursorShape, ErrorCode,
    ExitReason::{self, Exited, ServerStopped},
    ForegroundProcess, Graphics, ProjectDescriptor, ProjectPatch, ProjectSession, ProjectSessions,
    Row, SavedScreen, ServerIdentity, ServerPath, SessionId, SessionInfo, Size,
};

use super::messages::{Answer, Msg, ProjectCmd, ServerCmd, SessionCmd, WindowCmd};
use super::window::{DialogId, Win};
use super::{Screen, tabs::TabCmd};
use crate::test_support::{Harness, remote_boot, stub_boot};
use SessionCmd::Close;
use muxy_app_core::restore::{RestorePlan, plan};

impl Harness {
    fn focused_window(self) -> Headless {
        let mut h = self.into_headless((900.0, 600.0), Env::default());
        h.rt.window_focus(true);
        h.frames(3);
        h
    }
}

impl Headless {
    fn model(&self) -> &super::S {
        &self.rt.state.model
    }
    fn model_mut(&mut self) -> &mut super::S {
        &mut self.rt.state.model
    }
    fn layout(&self) -> &AppState {
        &self.model().state
    }
    #[track_caller]
    fn visible_tab(&self) -> &muxy_app_core::Tab {
        self.model().main_tab().expect("visible tab")
    }
    #[track_caller]
    fn current(&self) -> &muxy_app_core::Project {
        self.layout().current_project().expect("current project")
    }
    fn main_ui(&self) -> &super::window::WindowUi {
        &self.model().windows[&Win::Main]
    }
    fn secondary_click(&mut self, x: f32, y: f32) {
        self.rt.secondary_down(x, y);
        self.rt.secondary_up(x, y);
    }
    fn settings_path(&self) -> std::path::PathBuf {
        self.rt
            .state
            .runner
            .state_path
            .with_file_name("settings.toml")
    }
    fn context(&self, name: &str) -> bool {
        self.rt.active_key_context().has_tag(name)
    }
    #[track_caller]
    fn point(&self, key: &str) -> (f32, f32) {
        self.rt.find(key).expect(key)
    }
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(Duration::ZERO);
        }
    }
    fn post_local(&self, update: Update) {
        self.post(Msg::ingress(LOCAL, 1, update));
    }
    fn send_local(&mut self, update: Update) {
        self.send(Msg::ingress(LOCAL, 1, update));
    }
    fn send(&mut self, msg: Msg) {
        self.post(msg);
        self.frame(Duration::ZERO);
    }
    fn paste(&mut self, text: &str) {
        self.rt.paste(text);
        self.frame(Duration::ZERO);
    }
    fn press(&mut self, event: KeyEvent) {
        self.key(event);
        self.frame(Duration::ZERO);
    }
    #[track_caller]
    fn click_now(&mut self, key: &str) {
        self.click(key);
        self.frame(Duration::ZERO);
    }
    #[track_caller]
    fn click_and_settle(&mut self, key: &str) {
        self.click(key);
        self.frame(Duration::from_millis(350));
    }
}

fn entry(id: ServerId) -> ServerEntry {
    ServerEntry {
        id,
        ..ServerEntry::new("box".into(), "dev@box".into())
    }
}

const LOCAL: ServerId = ServerId::local();

fn rejected(code: ErrorCode) -> ClientError {
    ClientError::Server(muxy_protocol::ErrorReply {
        code,
        message: "rejected".into(),
    })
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

fn home() -> (Harness, ProjectId) {
    let mut state = empty();
    let project = state.ensure_home_project(LOCAL).expect("home");
    acknowledge(&mut state);
    (Harness::new(stub_boot(state)), project)
}

fn listing(project: ProjectId, revision: u64, sessions: Vec<ProjectSession>) -> Update {
    let page = ProjectSessions {
        revision,
        sessions,
        next: None,
    };
    Update::ProjectSessions {
        project,
        result: Ok(page),
    }
}

fn bind(state: &mut AppState, pane: PaneId, id: u64) {
    let sid = Some(session(id));
    state.set_pane_session(pane, sid).expect("session");
}

fn two_projects() -> (AppState, ProjectId, ProjectId, PaneId, PaneId) {
    let mut state = empty();
    let mut add = || {
        let project = state.add_project(LOCAL, directory()).expect("project");
        state.open_terminal_tab(project).expect("tab");
        (project, active(&state))
    };
    let (a, pa) = add();
    let (b, pb) = add();
    (state, a, b, pa, pb)
}

fn acknowledge(state: &mut AppState) {
    while let Some(intent) = state.project_intents(LOCAL).first() {
        state
            .complete_project_intent(LOCAL, intent.operation, true)
            .expect("ack");
    }
}

impl Harness {
    fn sent(&mut self, id: ServerId) -> impl Iterator<Item = Work> + use<> {
        self.take_work(id).into_iter().map(|(_, work)| work)
    }
    fn project(&mut self, cmd: ProjectCmd) {
        self.send(Msg::Project(Win::Main, cmd));
    }
    fn current(&self) -> &muxy_app_core::Project {
        self.state().current_project().expect("current project")
    }
    fn prompt(&self) -> DialogId {
        let prompts = &self.desktop.model.windows[&Win::Main].prompts;
        prompts.front().expect("prompt").0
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
        self.local(Update::Connected(sessions));
        let mut catalog = page(1, self.state().catalog_revision(LOCAL) + 1);
        catalog.projects = self
            .state()
            .projects()
            .iter()
            .filter(|p| p.server_id.is_local())
            .map(muxy_app_core::Project::descriptor)
            .collect();
        self.local(Update::Catalog(Ok(catalog)));
    }
    fn listings(&mut self) -> usize {
        self.sent(LOCAL)
            .filter(|w| matches!(w, Work::ProjectSessions { .. }))
            .count()
    }
}

const SIZE: Size = Size { cols: 80, rows: 24 };

fn viewport(pane: PaneId) -> SessionCmd {
    let cell = muxy_protocol::CellSize::default();
    let (w, h) = (f32::from(cell.width), f32::from(cell.height));
    SessionCmd::Viewport(
        pane,
        crate::terminal::Frame::fitting(
            SIZE,
            [w, h],
            1.0,
            &muxy_app_core::settings::TerminalOptions::default(),
        ),
        true,
    )
}

fn run(text: &str) -> muxy_protocol::Run {
    muxy_protocol::Run {
        text: text.into(),
        width: u16::try_from(text.len()).expect("width"),
        style: muxy_protocol::Style::default(),
    }
}

fn row_frame(seq: u64, index: u16, text: &str) -> muxy_protocol::ScreenFrame {
    muxy_protocol::ScreenFrame {
        size: SIZE,
        graphics: None,
        seq,
        reset: false,
        cursor: screen().cursor,
        modes: muxy_protocol::Modes::default(),
        rows: vec![Row {
            index,
            runs: vec![run(text)],
        }],
    }
}

fn screen() -> SavedScreen {
    SavedScreen {
        graphics: Graphics::default(),
        size: SIZE,
        rows: (0..SIZE.rows)
            .map(|index| Row {
                index,
                runs: vec![],
            })
            .collect(),
        cursor: Cursor {
            shape: CursorShape::default(),
            row: 0,
            col: 0,
            visible: true,
        },
        reason: None,
    }
}

impl Harness {
    fn tab(&mut self, cmd: TabCmd) {
        self.send(Msg::Tab(Win::Main, cmd));
    }
    fn session(&mut self, cmd: SessionCmd) {
        self.send(Msg::Session(Win::Main, cmd));
    }

    fn attached(&mut self, id: ServerId, pane: PaneId, session: SessionId, created: bool) {
        self.emit(id, attached(pane, session, 1, created));
    }
}

fn attached(pane: PaneId, session: SessionId, channel: u32, created: bool) -> Update {
    let mut grid = muxy_client::RunGrid::from_saved(screen());
    grid.cursor = screen().cursor;
    let attachment = Attachment {
        terminal: muxy_client::AttachedTerminal::new(ChannelId(channel), grid),
        server_input: false,
        title: "◐".into(),
        directory: ServerPath::from("/tmp"),
        process: Some(program()),
    };
    Update::Attached {
        pane,
        session,
        attachment,
        created,
    }
}

fn discarded(h: &mut Harness, id: SessionId) -> bool {
    let op = h.saved().close_operation(LOCAL, id);
    sent!(h, Work::Discard(s, operation) if s == id && Some(operation) == op)
}

fn active(s: &AppState) -> PaneId {
    s.window().active_pane.expect("active")
}
fn terminal() -> (AppState, PaneId) {
    let mut s = empty();
    s.open_home_tab(LOCAL).expect("tab");
    acknowledge(&mut s);
    let pane = active(&s);
    bind(&mut s, pane, 42);
    (s, pane)
}

fn ready(s: AppState, live: &[u64]) -> Harness {
    let mut h = Harness::new(stub_boot(s));
    h.identify(live.iter().map(|&id| info(h.current().id, id)).collect());
    h
}

fn new_tab() -> (Harness, PaneId) {
    let (mut h, _) = home();
    h.identify(vec![]);
    h.tab(TabCmd::New);
    let pane = h.active();
    h.session(SessionCmd::Attach(pane, SIZE));
    (h, pane)
}

impl Harness {
    fn runtime(&self, id: PaneId) -> &super::PaneRuntime {
        &self.desktop.model.pane_runtime[&id]
    }
    fn active(&self) -> PaneId {
        active(self.state())
    }
    fn local(&mut self, update: Update) {
        self.emit(LOCAL, update);
    }
    fn ended(&mut self, id: u64, reason: ExitReason) {
        let session = session(id);
        self.event(LOCAL, ClientEvent::SessionEnded { session, reason });
    }
    fn reason(&mut self, pane: PaneId, result: Result<Option<ExitReason>, ClientError>) {
        let session = session(42);
        self.local(Update::EndReason {
            pane,
            session,
            result,
        });
    }
    fn discarded(&mut self, result: Result<(), ClientError>) {
        let session = session(42);
        self.local(Update::Discarded { session, result });
    }
    fn reconnect(&mut self) {
        self.event(LOCAL, ClientEvent::Disconnected);
        self.send(Msg::Server(ServerCmd::Connect(LOCAL)));
    }
    fn pending_cleanup(&self) {
        assert_eq!(self.saved().pending_discards(LOCAL), [session(42)]);
    }
    fn failed(&mut self, pane: PaneId, created: bool, id: Option<SessionId>, code: ErrorCode) {
        let error = rejected(code);
        self.local(Update::AttachFailed {
            pane,
            session: id,
            created,
            error,
        });
    }
    fn close_check(&mut self) -> (CloseCheckId, SessionId) {
        let mut checks = self.sent(LOCAL).filter_map(|w| match w {
            Work::CheckClose { check, session, .. } => Some((check, session)),
            _ => None,
        });
        let only = checks.next().expect("check");
        assert!(checks.next().is_none());
        only
    }
    fn check_running(&mut self) {
        let (check, session) = self.close_check();
        let result = Ok(Some(program()));
        self.local(Update::CloseChecked {
            check,
            session,
            result,
        });
        let request = self.desktop.model.close_request.as_ref().expect("close");
        assert!(request.dialog == Some(self.prompt()));
    }
}

fn program() -> ForegroundProcess {
    ForegroundProcess {
        name: "sleep".into(),
        is_shell: false,
    }
}

#[test]
fn exit_before_first_attachment_closes_and_persists_the_tab() {
    let (mut h, pane) = new_tab();
    h.failed(pane, true, Some(session(42)), ErrorCode::UnknownSession);
    h.local(Update::Saved {
        pane,
        result: Ok(screen()),
    });
    h.attached(LOCAL, pane, session(42), false);
    assert!(h.current().tabs.is_empty() && !h.desktop.model.pane_runtime.contains_key(&pane));
    assert_eq!(plan(&h.saved(), LOCAL, &[]), RestorePlan::default());
    assert!(!sent!(h, Work::ReadSaved { .. } | Work::Discard(..)));
}

#[test]
fn disconnected_close_removes_the_tab_and_retries_cleanup_after_reload() {
    let (s, pane) = terminal();
    let mut h = Harness::new(stub_boot(s));
    h.event(LOCAL, ClientEvent::Disconnected);
    h.session(Close(pane));
    h.pending_cleanup();
    assert!(!sent!(h, Work::Discard(..)));
    let mut h = ready(h.saved(), &[42]);
    assert_eq!(h.current().tabs, []);
    assert!(discarded(&mut h, session(42)));
    h.discarded(Ok(()));
    assert_eq!(h.saved().pending_discards(LOCAL), []);
}

fn closed() -> Harness {
    let (mut s, pane) = terminal();
    s.open_home_tab(LOCAL).expect("second");
    let mut h = ready(s, &[42]);
    let other = h.active();
    h.desktop.model.settings.window.confirm_running_process = false;
    h.tab(TabCmd::Close(h.state().pane_tab(pane).expect("first")));
    assert_eq!(h.active(), other);
    assert_eq!(h.current().tabs.len(), 1);
    h.pending_cleanup();
    assert!(discarded(&mut h, session(42)));
    h
}

#[test]
fn connected_close_removes_tab_immediately_and_survives_a_lost_reply() {
    let mut h = closed();
    let op = h.saved().close_operation(LOCAL, session(42));
    h.discarded(Err(ClientError::Disconnected));
    assert!(h.desktop.model.problems.error.is_none());
    h.pending_cleanup();
    h.send(Msg::Server(ServerCmd::Connect(LOCAL)));
    h.identify(vec![]);
    assert_eq!(h.saved().close_operation(LOCAL, session(42)), op);
    assert!(discarded(&mut h, session(42)));
    h.discarded(Ok(()));
    assert_eq!(h.saved().pending_discards(LOCAL), []);
}

#[test]
fn dismissed_cleanup_failure_stays_dismissed_across_retries_and_clears_on_success() {
    let mut h = closed();
    h.discarded(Err(ClientError::Timeout));
    assert!(h.desktop.model.problems.error.is_some());
    h.send(Msg::DismissProblem);
    h.discarded(Err(ClientError::Protocol("stale".into())));
    assert!(h.desktop.model.problems.error.is_none());
    h.pending_cleanup();
    h.discarded(Ok(()));
    assert_eq!(h.saved().pending_discards(LOCAL), []);
    let catalog = &h.desktop.model.servers[&LOCAL].catalog;
    assert!(catalog.cleanup_failure.is_none());
}

#[test]
fn reconnecting_lets_a_pending_cleanup_failure_be_reported_again() {
    let mut h = closed();
    for _ in 0..2 {
        h.discarded(Err(ClientError::Timeout));
        assert!(h.desktop.model.problems.error.is_some());
        h.send(Msg::DismissProblem);
        h.reconnect();
        h.identify(vec![]);
    }
}

#[test]
fn session_status_changes_preserve_the_final_rows_in_the_viewport() {
    let (state, p) = terminal();
    let mut h = ready(state, &[42]);
    let mut saved = screen();
    saved.rows[23].runs.push(run("final"));
    saved.reason = Some(Exited(0));
    h.desktop.model.pane_runtime.entry(p).or_default().retained = true;
    h.session(viewport(p));
    h.project(ProjectCmd::Refresh);
    assert!(sent!(h, Work::ReadSaved { pane, .. } if pane == p));
    h.local(Update::Saved {
        pane: p,
        result: Ok(saved),
    });
    let check = |h: &Harness| {
        let r = h.runtime(p);
        assert_eq!(r.viewport.map(|f| f.size), Some(SIZE));
        assert!(
            matches!(&r.screen, Some(Screen::Snapshot(g)) if g.size == SIZE && g.row_text(23) == "final")
        );
    };
    check(&h);
    h.event(LOCAL, ClientEvent::Disconnected);
    check(&h);
    h.send(Msg::Server(ServerCmd::Connect(LOCAL)));
    check(&h);
}

#[test]
fn metadata_titles_and_close_confirmation_follow_the_attached_process() {
    let (mut h, pane) = new_tab();
    h.attached(LOCAL, pane, session(42), true);
    assert_eq!(h.state().pane(pane).expect("pane").title, "sleep");
    let event = muxy_protocol::MetadataEvent::Title("◐ hello 🚀".into());
    let channel = ChannelId(1);
    h.event(LOCAL, ClientEvent::Metadata { channel, event });
    assert_eq!(h.state().pane(pane).expect("pane").title, "hello");
    assert_eq!(h.current().tabs[0].title(Some(pane)), "hello");
    h.session(Close(pane));
    h.check_running();
    h.session(Close(pane));
    h.answer(Answer::Cancel);
    assert_eq!(h.saved().pending_discards(LOCAL), []);
    assert!(!sent!(h, Work::CheckClose { .. } | Work::Discard(..)));
    h.session(Close(pane));
    h.check_running();
    h.answer(Answer::Confirm);
    assert_eq!(h.current().tabs, []);
    let discards = h.sent(LOCAL).filter(|w| matches!(w, Work::Discard(..)));
    assert_eq!(discards.count(), 1);
}

#[test]
fn repeated_bells_extend_only_the_ringing_panes_deadline() {
    let (mut h, left, right) = attached_split();
    let ring = |h: &mut Harness, channel| {
        let channel = ChannelId(channel);
        let event = muxy_protocol::MetadataEvent::Bell;
        h.event(LOCAL, ClientEvent::Metadata { channel, event });
    };
    ring(&mut h, 1);
    ring(&mut h, 2);
    h.advance(Duration::from_secs(1));
    ring(&mut h, 2);
    h.advance(Duration::from_millis(250));
    assert!(!h.desktop.model.bells.contains(&left));
    assert!(h.desktop.model.bells.contains(&right));
    h.advance(Duration::from_secs(1));
    assert!(h.desktop.model.bells.is_empty());
}

#[test]
fn closing_before_reattachment_checks_metadata_after_switch_and_reconnect() {
    let (mut s, p) = terminal();
    let tab = s.pane_tab(p).expect("tab");
    s.open_home_tab(LOCAL).expect("second");
    let mut h = ready(s, &[42]);
    h.tab(TabCmd::Select(tab));
    for _ in 0..2 {
        h.tab(TabCmd::Close(tab));
        h.tab(TabCmd::Close(tab));
        h.check_running();
        h.answer(Answer::Cancel);
        assert_eq!(h.current().tabs.len(), 2);
        assert_eq!(h.saved().pending_discards(LOCAL), []);
        h.session(SessionCmd::Attach(p, SIZE));
        h.attached(LOCAL, p, session(42), false);
        h.reconnect();
        h.identify(vec![info(h.current().id, 42)]);
    }
}

fn remembered() -> (Harness, PaneId, std::path::PathBuf) {
    let (mut s, p) = terminal();
    let path = directory();
    assert!(s.remember_directory(p, &path.as_path().into()));
    (ready(s, &[]), p, path)
}

#[test]
fn restore_renews_dead_tabs_in_their_folder_and_rejects_stale_connections() {
    let (mut h, p, path) = remembered();
    assert!(sent!(h, Work::ReadEndReason { pane, session: id } if pane == p && id == session(42)));
    h.reason(p, Ok(Some(ServerStopped)));
    let renewed = h.active();
    assert_ne!(renewed, p);
    assert_eq!(h.saved().window().active_pane, Some(renewed));
    h.reconnect();
    h.reply(LOCAL, 1, Update::ConnectFailed("stale".into(), None));
    assert!(!h.desktop.model.servers[&LOCAL].disconnected());
    h.identify(vec![]);
    let starts = h.sent(LOCAL).filter_map(|w| match w {
        Work::Attach {
            pane,
            session,
            directory,
            ..
        } => Some((pane, session, directory)),
        _ => None,
    });
    let expected = (renewed, None, path);
    assert!(starts.eq([expected.clone(), expected]));
}

fn split() -> (AppState, PaneId, PaneId) {
    let (mut s, p) = terminal();
    let right = s.split_pane(p, Right).expect("split");
    bind(&mut s, right, 43);
    (s, p, right)
}

fn attached_split() -> (Harness, PaneId, PaneId) {
    let (s, left, right) = split();
    let mut h = ready(s, &[42, 43]);
    for (pane, channel, id) in [(left, 1, 42), (right, 2, 43)] {
        h.session(viewport(pane));
        h.local(attached(pane, session(id), channel, false));
    }
    h.take_work(LOCAL);
    (h, left, right)
}

#[test]
fn a_server_stop_keeps_panes_until_they_start_again_and_an_exit_still_closes() {
    let (s, p, _) = split();
    let mut h = ready(s, &[42, 43]);
    h.ended(43, Exited(0));
    h.ended(42, ServerStopped);
    assert_eq!(h.current().tabs[0].layout.leaves(), [p]);
    h.reconnect();
    h.identify(vec![]);
    assert_eq!(h.saved().pane_session(p), Some((LOCAL, session(42))));
    h.reason(p, Ok(Some(ServerStopped)));
    assert_ne!(h.active(), p);
    assert_eq!(h.current().tabs[0].layout.leaves(), [h.active()]);
}

#[test]
fn an_unreadable_end_reason_renews_and_a_missing_folder_falls_back_once() {
    let (mut h, p, _) = remembered();
    h.reason(p, Err(ClientError::Timeout));
    let renewed = h.active();
    assert!(h.state().starts_outside_project(renewed));
    h.failed(renewed, false, None, ErrorCode::BadPath);
    let fallback = h.active();
    assert_ne!(fallback, renewed);
    assert!(!h.saved().starts_outside_project(fallback));
    h.failed(fallback, false, None, ErrorCode::BadPath);
    assert_eq!(h.active(), fallback);
    assert!(h.desktop.model.problems.error.is_some());
}

#[test]
fn restore_closes_only_the_pane_with_invalid_session_membership() {
    let (mut s, a, _, valid, invalid) = two_projects();
    for p in [valid, invalid] {
        bind(&mut s, p, 42);
    }
    acknowledge(&mut s);
    let mut h = Harness::new(stub_boot(s));
    h.identify(vec![info(a, 42)]);
    assert_eq!(h.saved().pane_session(valid), Some((LOCAL, session(42))));
    assert!(h.saved().pane(invalid).is_none());
    assert_eq!(h.saved().pending_discards(LOCAL), []);
}

#[test]
fn session_exit_closes_duplicate_and_hidden_panes_preserving_live_splits() {
    let (mut s, _, live) = split();
    let tab = s.pane_tab(live).expect("tab");
    let home = s.current_project_id().expect("home");
    let hidden = s.add_project(LOCAL, directory()).expect("project");
    for id in [home, hidden] {
        s.open_terminal_tab(id).expect("duplicate");
        let p = active(&s);
        bind(&mut s, p, 42);
    }
    s.select_tab(home, tab).expect("select");
    let mut h = Harness::new(stub_boot(s));
    h.local(Update::CloseSessionPanes(session(42)));
    assert_eq!(h.active(), live);
    assert_eq!(h.current().tabs[0].layout.leaves(), [live]);
    assert_eq!(h.saved().session_references(LOCAL), [session(43)]);
    assert_eq!(h.saved().project(hidden).expect("hidden").tabs, []);
    h.ended(42, Exited(0));
    h.ended(43, ExitReason::Ended);
    assert_eq!(h.saved().window().active_pane, None);
}

#[test]
fn ended_sessions_close_their_panes_and_keep_their_saved_output() {
    let (mut s, p) = terminal();
    s.open_home_tab(LOCAL).expect("second");
    let other = active(&s);
    bind(&mut s, other, 43);
    let mut h = ready(s, &[43]);
    h.reason(p, Ok(Some(Exited(0))));
    assert_eq!(h.saved().session_references(LOCAL), [session(43)]);
    h.ended(43, ExitReason::Ended);
    assert_eq!(h.current().tabs, []);
    assert_eq!(h.saved().pending_discards(LOCAL), []);
    assert!(!sent!(h, Work::Discard(..)));
}

#[test]
fn reconnect_surviving_session_and_failed_end_all_preserve_tabs() {
    let (s, p) = terminal();
    let mut h = Harness::new(stub_boot(s));
    h.local(Update::ConnectFailed("offline".into(), None));
    h.send(Msg::Server(ServerCmd::Connect(LOCAL)));
    h.identify(vec![info(h.current().id, 42)]);
    h.session(viewport(p));
    h.attached(LOCAL, p, session(42), false);
    let stale = ClientEvent::SessionEnded {
        session: session(42),
        reason: ExitReason::Ended,
    };
    h.reply(LOCAL, 1, Update::Event(stale));
    assert!(h.runtime(p).live().is_some());
    h.session(SessionCmd::EndAll);
    let error = ClientError::Protocol("termination failed".into());
    h.local(Update::EndedAll(Err(error)));
    assert_eq!(h.desktop.model.quitting, super::Quitting::Idle);
    assert_eq!(h.saved().pane_session(p), Some((LOCAL, session(42))));
    let error = h.desktop.model.problems.error.as_ref().expect("failure");
    assert!(error.contains("termination failed"));
    assert!(!sent!(h, Work::Attach { session: None, .. }));
}

#[test]
fn close_during_creation_removes_tab_before_discard_acknowledgement() {
    let (mut h, p) = new_tab();
    h.session(Close(p));
    assert_eq!(h.current().tabs, []);
    assert!(sent!(h, Work::CancelCreation(_)));
    h.attached(LOCAL, p, session(42), true);
    assert!(discarded(&mut h, session(42)));
    h.discarded(Ok(()));
    assert!(h.saved().pane(p).is_none());
    assert_eq!(h.saved().pending_discards(LOCAL), []);
}

#[test]
fn failed_binding_save_keeps_the_session_for_reattachment() {
    for command in [None, Some("pwd")] {
        let (mut h, project) = home();
        h.identify(vec![]);
        h.tab(TabCmd::Open(super::tabs::OpenTerminal {
            project,
            command: command.map(str::to_owned),
            title: None,
            directory: None,
        }));
        let pane = h.active();
        h.session(viewport(pane));
        assert!(sent!(h, Work::Attach { session: None, .. }));
        h.fail_next_save();
        h.attached(LOCAL, pane, session(42), true);
        assert!(h.desktop.model.problems.error.is_some());
        assert_eq!(h.state().pane_session(pane), Some((LOCAL, session(42))));
        assert!(h.runtime(pane).live().is_some());
        assert_eq!(h.saved().startup_command(pane), command);
        assert_eq!(h.saved().pane_session(pane).is_some(), command.is_some());
        let work = h.take_work(LOCAL);
        assert!(
            work.iter()
                .any(|(_, w)| matches!(w, Work::References(ids) if *ids == [session(42)]))
        );
        assert!(
            !work
                .iter()
                .any(|(_, w)| matches!(w, Work::Input(..) | Work::Detach(_) | Work::Discard(..)))
        );
        h.reconnect();
        h.identify(vec![info(project, 42)]);
        assert!(sent!(h, Work::Attach { session: Some(id), .. } if id == session(42)));
        h.attached(LOCAL, pane, session(42), false);
        assert_eq!(h.saved().pane_session(pane), Some((LOCAL, session(42))));
        assert_eq!(h.saved().startup_command(pane), None);
        assert_eq!(
            sent!(h, Work::Input(_, bytes) if bytes == b"pwd\r"),
            command.is_some()
        );
    }
}

#[test]
fn late_creations_after_disconnect_are_bound_or_discarded_on_reconnect() {
    for closed in [false, true] {
        for success in [true, false] {
            let (mut h, pane) = new_tab();
            if closed {
                h.session(Close(pane));
                h.event(LOCAL, ClientEvent::Disconnected);
            } else {
                h.local(Update::ReferencesSynced(Err(ClientError::Disconnected)));
            }
            h.take_work(LOCAL);
            if success {
                h.attached(LOCAL, pane, session(42), true);
            } else {
                h.failed(pane, true, Some(session(42)), ErrorCode::BadPath);
            }
            if closed {
                h.pending_cleanup();
            } else {
                assert_eq!(h.saved().pane_session(pane), Some((LOCAL, session(42))));
            }
            assert_eq!(h.take_work(LOCAL).len(), 0);
            h.send(Msg::Server(ServerCmd::Connect(LOCAL)));
            h.reply(LOCAL, 1, attached(pane, session(99), 5, true));
            h.identify(vec![info(h.current().id, 42)]);
            if closed {
                assert!(discarded(&mut h, session(42)));
                h.pending_cleanup();
            } else {
                h.session(viewport(pane));
                assert!(sent!(h, Work::Attach { session: Some(id), .. } if id == session(42)));
                assert_eq!(h.saved().pending_discards(LOCAL), []);
            }
        }
    }
}

#[test]
fn answering_a_close_prompt_during_a_failed_quit_allows_another_close() {
    for answer in [Answer::Confirm, Answer::Cancel] {
        let (state, pane) = terminal();
        let mut h = ready(state, &[42]);
        h.session(Close(pane));
        h.check_running();
        h.session(SessionCmd::Quit);
        h.answer(answer);
        h.fail_next_save();
        h.local(Update::Flushed);
        assert_eq!(h.state().pane_session(pane), Some((LOCAL, session(42))));
        h.session(Close(pane));
        h.check_running();
        h.answer(Answer::Confirm);
        assert!(discarded(&mut h, session(42)));
    }
}

#[test]
fn close_confirmation_waits_behind_an_open_project_prompt() {
    let (state, pane) = terminal();
    let mut h = ready(state, &[42]);
    h.session(Close(pane));
    let (check, session) = h.close_check();
    h.project(ProjectCmd::Remove(h.current().id));
    let first = h.prompt();
    h.local(Update::CloseChecked {
        check,
        session,
        result: Ok(Some(program())),
    });
    h.answer(Answer::Cancel);
    h.send(Msg::Answer(Win::Main, first, Answer::Confirm));
    assert!(h.state().pane(pane).is_some());
    h.answer(Answer::Confirm);
    assert!(h.saved().pane(pane).is_none());
    assert!(discarded(&mut h, session));
}

#[test]
fn confirmed_close_discards_sessions_bound_while_the_prompt_was_open() {
    let (state, left) = terminal();
    let mut h = ready(state, &[42]);
    h.tab(TabCmd::Split(left, Right));
    let right = h.active();
    h.tab(TabCmd::Close(h.current().tabs[0].id));
    h.check_running();
    h.attached(LOCAL, right, session(43), true);
    h.answer(Answer::Confirm);
    let saved = h.saved();
    assert_eq!(saved.session_references(LOCAL), []);
    assert_eq!(saved.pending_discards(LOCAL), [session(42), session(43)]);
    assert_eq!(
        h.sent(LOCAL)
            .filter(|w| matches!(w, Work::Discard(..)))
            .count(),
        2
    );
}

#[test]
fn confirmed_close_keeps_a_session_acquired_by_another_pane() {
    let (state, left) = terminal();
    let mut h = ready(state, &[42]);
    h.tab(TabCmd::Split(left, Right));
    let right = h.active();
    h.session(Close(left));
    h.check_running();
    h.attached(LOCAL, right, session(42), false);
    h.answer(Answer::Confirm);
    let saved = h.saved();
    assert!(saved.pane(left).is_none());
    assert_eq!(saved.pane_session(right), Some((LOCAL, session(42))));
    assert_eq!(saved.pending_discards(LOCAL), []);
    assert!(!sent!(h, Work::Discard(..)));
}
