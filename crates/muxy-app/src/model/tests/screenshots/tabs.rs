use muxy_app_core::ProjectKind;
use muxy_protocol::{ActivityEvent, ActivityKind, AgentActivity, AgentProvider, AgentState};

use super::*;
use muxy_ui::testing::native::NativeFixtures;

pub(super) const LONG: &str =
    "Find out why the split divider loses its cursor when the scroll bar shows up after a resize";

#[derive(Clone, Copy, PartialEq)]
pub(super) enum PaneKind {
    Term,
    Claude,
    Codex,
    OpenCode,
    Web,
    Ext,
    File,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mark {
    Need,
    Work,
    Percent(u8),
    Done,
}

#[derive(Clone, Copy)]
pub(super) struct Row {
    project: u128,
    title: &'static str,
    panes: &'static [PaneKind],
    mark: Option<Mark>,
    pinned: bool,
    color: Option<&'static str>,
}

const MUXY: u128 = 1;
const HIDE: u128 = 2;
const TABS: u128 = 3;
const ROAD: u128 = 4;
const WEB: u128 = 5;
const VITO: u128 = 6;
const BACK: u128 = 7;
const ORBIT: u128 = 8;
const DOTS: u128 = 9;
const HOME: u128 = 10;
const SVC: u128 = 11;
const BACKUPS: u128 = 12;

const LOCAL: [(u128, &str, &str, Option<u128>); 9] = [
    (MUXY, "Muxy", "#478bfa", None),
    (WEB, "Website", "#e3a32f", None),
    (VITO, "Vito", "#7c6cf5", None),
    (ORBIT, "Orbit Icons", "#2fae7a", None),
    (DOTS, "Dotfiles", "#d0567a", None),
    (HIDE, "hide-worktrees", "#478bfa", Some(MUXY)),
    (TABS, "tab-sidebar", "#478bfa", Some(MUXY)),
    (ROAD, "roadmap-fields", "#478bfa", Some(MUXY)),
    (BACK, "backup-retention", "#7c6cf5", Some(VITO)),
];

const fn row(project: u128, title: &'static str, panes: &'static [PaneKind]) -> Row {
    Row {
        project,
        title,
        panes,
        mark: None,
        pinned: false,
        color: None,
    }
}

impl Row {
    const fn mark(mut self, mark: Mark) -> Self {
        self.mark = Some(mark);
        self
    }

    const fn pin(mut self) -> Self {
        self.pinned = true;
        self
    }

    const fn color(mut self, color: &'static str) -> Self {
        self.color = Some(color);
        self
    }
}

use Mark::{Done, Need, Percent, Work};
use PaneKind::{Claude, Codex, Ext, File, OpenCode, Term, Web};

pub(super) const FEW: &[Row] = &[
    row(MUXY, "Plan the tab sidebar", &[Claude]).mark(Need),
    row(HIDE, "cargo xtest", &[Term]).mark(Percent(62)),
    row(SVC, "docker compose logs -f api", &[Term]),
];

pub(super) const CASE: &[Row] = &[
    row(MUXY, "Plan the tab sidebar", &[Claude]).mark(Need),
    row(MUXY, "zsh", &[Term]),
    row(HIDE, "Answer the review on 1618", &[Codex]).mark(Work),
    row(TABS, LONG, &[Claude, Term]).mark(Done),
    row(WEB, "npm run dev", &[Term]),
    row(SVC, "docker compose logs -f api", &[Term]),
];

pub(super) const SPLIT: &[Row] = &[
    row(MUXY, "Plan the tab sidebar", &[Claude, Term]).mark(Need),
    row(MUXY, "server and logs", &[Term, Term]),
    row(MUXY, "zsh", &[Term]),
    row(MUXY, "Issues · muxy-app/muxy", &[Web, Codex]),
    row(MUXY, "Two reviews", &[Claude, Claude]).color("#30a46c"),
    row(WEB, "Rewrite the pricing page", &[Claude, Term, Web]).mark(Work),
    row(WEB, "queue worker", &[Term, Term, Term]),
    row(WEB, "lazygit", &[Term]),
    row(VITO, "Release", &[Codex, Web, Term, Claude])
        .color("#3e63dd")
        .mark(Done),
    row(VITO, "four logs", &[Term, Term, Term, Term]),
    row(VITO, "Git Graph and shell", &[Ext, Term]),
    row(VITO, "zsh and Git Graph", &[Term, Ext]).pin(),
];

pub(super) const EDGE: &[Row] = &[
    row(MUXY, "No status", &[Term]),
    row(MUXY, "Status", &[Term]).mark(Done),
    row(MUXY, "Split", &[Term, Term]),
    row(MUXY, "Split, status", &[Term, Term]).mark(Work),
    row(MUXY, "Pinned", &[Term]).pin(),
    row(MUXY, "Pinned, status", &[Term]).pin().mark(Done),
    row(MUXY, "Pinned, split", &[Term, Term]).pin(),
    row(MUXY, "Pinned, split, status", &[Term, Claude])
        .pin()
        .mark(Need),
    row(MUXY, "Color", &[Term]).color("#3e63dd"),
    row(MUXY, "Color, status", &[Term])
        .color("#30a46c")
        .mark(Percent(62)),
    row(MUXY, "Color, pinned", &[Term]).color("#ffc53d").pin(),
    row(MUXY, "Color, split, status", &[Term, Term])
        .color("#f76b15")
        .mark(Done),
    row(MUXY, LONG, &[Term]),
    row(MUXY, LONG, &[Term, Term]).pin().mark(Work),
    row(HIDE, "zsh", &[Term]),
    row(TABS, "Folded", &[Claude]).mark(Need),
    row(WEB, "Folded", &[Term]),
    row(VITO, "zsh", &[Term]),
    row(BACK, "Folded, long name", &[Term]).mark(Work),
    row(SVC, "Folded", &[Term]).mark(Done),
];

pub(super) const COLORS: &[Row] = &[
    row(MUXY, "No color", &[Claude]).mark(Need),
    row(MUXY, "No color, done", &[Term]).mark(Done),
    row(MUXY, "Red", &[Claude]).color("#e5484d").mark(Need),
    row(MUXY, "Orange", &[Term]).color("#f76b15").mark(Work),
    row(MUXY, "Amber", &[Claude]).color("#f5a623").mark(Need),
    row(MUXY, "Yellow", &[Claude]).color("#ebcb00").mark(Need),
    row(MUXY, "Lime", &[Term]).color("#9bcd1e").mark(Done),
    row(MUXY, "Green", &[Term])
        .color("#30a46c")
        .mark(Percent(62)),
    row(MUXY, "Teal", &[Claude]).color("#12a594").mark(Done),
    row(MUXY, "Cyan", &[Claude]).color("#05a2c2").mark(Need),
    row(MUXY, "Blue", &[Term]).color("#3e63dd").mark(Done),
    row(MUXY, "Indigo", &[Claude]).color("#5b5bd6").mark(Work),
    row(MUXY, "Violet", &[Term]).color("#8e4ec6").mark(Done),
    row(MUXY, "Pink", &[Term]).color("#d6409f").mark(Done),
    row(WEB, "npm run dev", &[Term]),
];

pub(super) const PAGES: &[Row] = &[
    row(MUXY, "Plan the tab sidebar", &[Claude]).mark(Need),
    row(MUXY, "Git Graph", &[Ext]),
    row(MUXY, "sidebar.rs", &[File]),
    row(MUXY, "Issues · muxy-app/muxy", &[Web]),
    row(WEB, "npm run dev", &[Term]),
];

pub(super) const MANY: &[Row] = &[
    row(MUXY, "Release notes 2.8", &[Term]).pin(),
    row(MUXY, "Plan the tab sidebar", &[Claude]).mark(Need),
    row(MUXY, LONG, &[Claude, Term]).mark(Work),
    row(MUXY, "cargo xtest", &[Term]).mark(Percent(62)),
    row(MUXY, "server and logs", &[Term, Term]),
    row(MUXY, "lazygit", &[Term]).color("#30a46c"),
    row(MUXY, "Issues · muxy-app/muxy", &[Web]),
    row(MUXY, "zsh", &[Term]),
    row(HIDE, "Answer the review on 1618", &[Codex]).mark(Work),
    row(HIDE, "cargo test -p muxy-server", &[Term]),
    row(HIDE, "Try hiding in the app", &[Term, Claude]).mark(Done),
    row(TABS, "Collect ideas for the sidebar", &[Claude]).mark(Work),
    row(TABS, "nvim sidebar.rs", &[Term]),
    row(TABS, "zsh", &[Term]),
    row(WEB, "npm run dev", &[Term]).pin(),
    row(WEB, "Rewrite the pricing page", &[Claude]).mark(Done),
    row(WEB, "localhost:3000", &[Web]),
    row(WEB, "Check links", &[OpenCode]).mark(Done),
    row(WEB, "zsh", &[Term]),
    row(VITO, "php artisan serve", &[Term]),
    row(VITO, "Laravel queue worker", &[Term]),
    row(VITO, "API docs comment", &[Claude]).mark(Need),
    row(VITO, "mysql", &[Term]).color("#e5484d"),
    row(VITO, "Git Graph", &[Ext]),
    row(VITO, "zsh", &[Term]),
    row(BACK, "File lock during restore", &[Claude]).mark(Work),
    row(BACK, "pest --parallel", &[Term]),
    row(BACK, "git log", &[Term]),
    row(ORBIT, "Draw the split icons", &[Codex]),
    row(ORBIT, "vite preview", &[Term]),
    row(ORBIT, "zsh", &[Term]),
    row(DOTS, "config.fish", &[File]),
    row(DOTS, "brew upgrade", &[Term]).mark(Done),
    row(SVC, "docker compose logs -f api", &[Term]).pin(),
    row(SVC, "htop", &[Term]),
    row(SVC, "Upgrade Postgres to 18", &[Claude]).mark(Work),
    row(SVC, "psql services", &[Term]).color("#e5484d"),
    row(SVC, "journalctl -u caddy -f", &[Term]),
    row(BACKUPS, "restic check", &[Term]).mark(Percent(38)),
    row(BACKUPS, "ssh", &[Term]),
];

pub(super) struct Fixture {
    pub tabs: Vec<TabId>,
    sessions: Vec<(ServerId, ProjectId, SessionId, PaneKind, Option<Mark>)>,
}

fn server_page(identity: u128, remote: bool, worktree: &str) -> muxy_protocol::CatalogPage {
    let mut page = servers::page(identity, &[]);
    page.home_directory = ServerPath(b"/usr".to_vec());
    let listed: Vec<_> = if remote {
        vec![
            (SVC, "Services", "#808080", None),
            (BACKUPS, "Backups", "#3aa0b5", None),
        ]
    } else {
        LOCAL.into()
    };
    for (id, name, color, parent) in listed {
        page.projects.push(muxy_protocol::ProjectDescriptor {
            color: color.into(),
            parent_id: parent.map(ProjectId::from_u128),
            kind: parent.map(|_| ProjectKind::Worktree),
            ..servers::descriptor(
                ProjectId::from_u128(id),
                if parent.is_some() {
                    worktree
                } else {
                    "/usr/share"
                },
                name,
            )
        });
    }
    if !remote {
        page.projects.push(muxy_protocol::ProjectDescriptor {
            home: true,
            ..servers::descriptor(ProjectId::from_u128(HOME), "/usr", "Home")
        });
    }
    page
}

fn webview(state: &mut AppState, project: ProjectId, title: &str) -> (TabId, PaneId) {
    state
        .open_webview(
            project,
            muxy_app_core::webview::WebviewDescriptor {
                owner: "git".into(),
                kind: title.into(),
                data: serde_json::Value::Null,
            },
            title,
            false,
        )
        .expect("page")
}

fn build(rows: &[Row], remote: ServerId, worktree: &str) -> (AppState, Fixture) {
    let mut state = AppState::bootstrap().expect("state");
    for (server, page) in [
        (ServerId::local(), server_page(1, false, worktree)),
        (remote, server_page(2, true, worktree)),
    ] {
        state.apply_catalog(server, &page).expect("catalog");
    }
    let mut fixture = Fixture {
        tabs: Vec::new(),
        sessions: Vec::new(),
    };
    let mut next = 1;
    for row in rows {
        let project = ProjectId::from_u128(row.project);
        let paged = |kind: &PaneKind| matches!(kind, Ext | File);
        let mut order: Vec<usize> = (0..row.panes.len()).collect();
        order.sort_by_key(|index| !paged(&row.panes[*index]));
        let mut opened: Option<(TabId, PaneId)> = None;
        let mut front = None;
        for index in order {
            let kind = row.panes[index];
            let pane = match (opened, kind) {
                (None, Ext | File) => {
                    let (tab, pane) = webview(&mut state, project, row.title);
                    opened = Some((tab, pane));
                    pane
                }
                (None, Web) => {
                    let (tab, pane) = state
                        .open_browser(
                            project,
                            muxy_app_core::browser::BrowserPane::default(),
                            true,
                        )
                        .expect("browser");
                    opened = Some((tab, pane));
                    pane
                }
                (None, _) => {
                    let tab = state.open_terminal_tab(project).expect("tab");
                    let pane = state
                        .projects()
                        .iter()
                        .flat_map(|project| &project.tabs)
                        .find(|open| open.id == tab)
                        .expect("tab")
                        .panes[0]
                        .id;
                    opened = Some((tab, pane));
                    pane
                }
                (Some((_, first)), Web) => state
                    .split_browser(first, muxy_app_core::browser::BrowserPane::default(), true)
                    .expect("browser"),
                (Some((_, first)), _) => state.split_pane(first, Direction::Right).expect("split"),
            };
            if index == 0 {
                front = Some(pane);
            }
            if !matches!(kind, Ext | File | Web) {
                let session = SessionId::new(next).expect("session");
                next += 1;
                state
                    .set_pane_session(pane, Some(session))
                    .expect("session");
                fixture.sessions.push((
                    state.project_server(project).expect("server"),
                    project,
                    session,
                    kind,
                    row.mark.filter(|_| index == 0),
                ));
            }
        }
        let (tab, _) = opened.expect("a pane");
        state.focus_pane(front.expect("front pane")).expect("focus");
        state
            .set_tab_title(tab, Some(row.title.into()))
            .expect("title");
        state
            .set_tab_color(tab, row.color.map(|color| color.parse().expect("color")))
            .expect("color");
        if row.pinned {
            state.toggle_tab_pin(tab).expect("pin");
        }
        fixture.tabs.push(tab);
    }
    state
        .select_project(ProjectId::from_u128(MUXY))
        .expect("project");
    let tab = fixture.tabs[0];
    state
        .select_tab(ProjectId::from_u128(MUXY), tab)
        .expect("tab");
    (state, fixture)
}

fn provider(kind: PaneKind) -> Option<AgentProvider> {
    match kind {
        Claude => Some(AgentProvider::Claude),
        Codex => Some(AgentProvider::Codex),
        OpenCode => Some(AgentProvider::OpenCode),
        _ => None,
    }
}

fn report(model: &mut AppModel, fixture: &Fixture, cx: &mut Context<AppModel>) {
    use muxy_protocol::{ProgressState, SessionProgress, TerminalProgress};
    let mut servers: Vec<ServerId> = fixture.sessions.iter().map(|session| session.0).collect();
    servers.dedup();
    for server in servers {
        let own = || {
            fixture
                .sessions
                .iter()
                .filter(move |session| session.0 == server)
        };
        let agents = own()
            .filter_map(|(_, project, session, kind, mark)| {
                Some(AgentActivity {
                    session: *session,
                    project: *project,
                    provider: provider(*kind)?,
                    state: match mark {
                        Some(Need) => AgentState::Blocked,
                        Some(Work | Percent(_)) => AgentState::Working,
                        Some(Done) | None => AgentState::Idle,
                    },
                    title: None,
                })
            })
            .collect();
        let events = own()
            .filter(|session| session.4 == Some(Done))
            .map(|(_, project, session, kind, _)| ActivityEvent {
                id: session.get(),
                session: *session,
                project: *project,
                provider: provider(*kind).unwrap_or(AgentProvider::Claude),
                timestamp: 1,
                kind: ActivityKind::Completed,
                read: false,
            })
            .collect();
        if let Some(runtime) = model.servers.get_mut(server) {
            runtime.activity.loaded = true;
        }
        model.receive_activity(
            server,
            Ok(muxy_protocol::ActivitySnapshot {
                agents,
                events,
                ..Default::default()
            }),
            cx,
        );
        for (_, _, session, kind, mark) in own() {
            let percent = match mark {
                Some(Percent(percent)) => Some(*percent),
                Some(Work) if provider(*kind).is_none() => None,
                _ => continue,
            };
            model.receive_progress(
                server,
                *session,
                SessionProgress {
                    progress: Some(TerminalProgress {
                        state: if percent.is_some() {
                            ProgressState::Running
                        } else {
                            ProgressState::Indeterminate
                        },
                        percent,
                    }),
                    completed: 0,
                },
                cx,
            );
        }
    }
}

pub(super) fn with_screens(
    folder: &Path,
    scheme: &str,
    rows: &[Row],
    run: impl FnOnce(&mut Screens<'_>, &Fixture),
) {
    let mut cx = runtime::headless_app(Arc::new(crate::assets::BUNDLED));
    let remote = ServerId::new();
    let worktree = folder.join("worktree");
    std::fs::create_dir_all(&worktree).expect("worktree");
    std::fs::write(worktree.join(".git"), "gitdir: /usr/share").expect("marker");
    let worktree = worktree.to_string_lossy().into_owned();
    let (state, fixture) = build(rows, remote, &worktree);
    let (mut boot, _requests, _remotes) =
        remote_boot(state, vec![servers::entry(remote, "Build server")]);
    boot.settings.appearance.agents_panel_visible = false;
    boot.settings.appearance.sidebar_expanded = true;
    boot.settings.appearance.sidebar_remote_servers = true;
    boot.settings.appearance.tips_visible = false;
    boot.terminal.font_families = vec!["Menlo".into()];
    boot.terminal.options.cursor_blink = Some(false);
    let window = cx
        .open_window(size(px(1180.), px(760.)), |window, cx| {
            cx.set_global(NativeFixtures);
            cx.new(|cx| test_model(boot, window, cx))
        })
        .expect("workspace");
    let mut test = TestAppContext::single();
    test.app = Rc::clone(&cx.app);
    test.background_executor = cx.background_executor.clone();
    let visual = VisualTestContext::from_window(window.into(), &test);
    let mut screens = Screens {
        visual,
        writers: VecDeque::new(),
        cx,
        window,
        folder,
        scheme,
        scene: String::new(),
    };
    screens.update(|model, _, cx| {
        model.dark = scheme == "dark";
        model.refresh_theme(cx);
        for (server, page) in [
            (ServerId::local(), server_page(1, false, &worktree)),
            (remote, server_page(2, true, &worktree)),
        ] {
            if !server.is_local() {
                model.connect_on_demand(server, cx);
            }
            let sessions = fixture
                .sessions
                .iter()
                .filter(|session| session.0 == server)
                .map(|session| SessionInfo {
                    project: session.1,
                    id: session.2,
                    directory: ServerPath(b"/usr/share".to_vec()),
                })
                .collect();
            let generation = model.generation(server);
            model.receive((server, generation, Update::Connected(sessions)), cx);
            model.receive((server, generation, Update::Catalog(Ok(page))), cx);
        }
        report(model, &fixture, cx);
    });
    run(&mut screens, &fixture);
    for writer in screens.writers {
        writer.join().expect("PNG writer");
    }
}

fn prepare(model: &mut AppModel, name: &str, fixture: &Fixture, cx: &mut Context<AppModel>) {
    model.appearance.sidebar_view = muxy_app_core::settings::SidebarView::Tabs;
    let folded: &[u128] = match name {
        "list-edge" => &[TABS, WEB, BACK, SVC],
        "list-many" => &[ORBIT, BACK],
        _ => &[],
    };
    model
        .appearance
        .sidebar_folded
        .extend(folded.iter().map(|id| ProjectId::from_u128(*id)));
    match name {
        "list-many" => {
            model.hovered_row = Some(crate::views::sidebar::filter::ListRow::Tab(fixture.tabs[2]));
        }
        "list-trees" => {
            model.hovered_row = Some(crate::views::sidebar::filter::ListRow::Project(
                ProjectId::from_u128(TABS),
            ));
        }
        "list-none" => {
            for tab in &fixture.tabs {
                let project = model.tab_project(*tab).expect("project").id;
                model.state.close_tab(project, *tab).expect("close");
            }
        }
        "list-off" => {
            let remote = model.known_servers()[1];
            model.disconnect_remote_servers(&[remote], cx);
        }
        "bar-shown" => model.appearance.tab_view_top_bar = true,
        "bar-hidden" => {
            model.appearance.tab_view_top_bar = true;
            model.appearance.sidebar_expanded = false;
        }
        name if name.starts_with("top-") => {
            model.appearance.sidebar_expanded = name == "top-shown";
            let tab = model.active_tab().expect("tab");
            match name {
                "top-narrow" => {
                    model.state.set_ratio(tab, &[], 0.12).expect("ratio");
                }
                "top-zoom" => model.toggle_zoom_pane(cx),
                "top-close" => {
                    model.state.set_ratio(tab, &[], 0.82).expect("ratio");
                    let last = model.tab(tab).expect("tab").panes[1].id;
                    model.focus_pane(last, cx);
                }
                "top-buttons-off" => model.appearance.top_bar_buttons_visible = false,
                "top-pages" => {
                    let tabs = model.navigation_tabs(cx);
                    model.select_tab(tabs[1], cx);
                }
                "top-empty" => {
                    let project = model.state.current_project_id().expect("project");
                    let tabs: Vec<_> = model
                        .state
                        .current_project()
                        .expect("project")
                        .tabs
                        .iter()
                        .map(|tab| tab.id)
                        .collect();
                    for tab in tabs {
                        model.state.close_tab(project, tab).expect("close");
                    }
                }
                _ => {}
            }
        }
        "list-hidden" => {
            use crate::model::tests::hidden_worktrees::{apply_hidden, list_terminals};
            let hidden = [HIDE, BACK].map(ProjectId::from_u128);
            apply_hidden(model, &hidden, cx);
            list_terminals(model, hidden[1], 5, &[900], cx);
        }
        "list-cmd" => model.shortcut_hints.show(Modifiers::command()),
        "list-ctrl" => model.shortcut_hints.show(Modifiers::control()),
        _ => {}
    }
    cx.notify();
}

#[test]
#[ignore = "Renders with Core Text and Metal on macOS"]
#[allow(clippy::too_many_lines, reason = "One table of scenes")]
fn render_tabs() {
    let folder = PathBuf::from(std::env::var_os("MUXY_SHOTS").expect("set MUXY_SHOTS"));
    std::fs::create_dir_all(&folder).expect("screenshot directory");
    let only = std::env::var("MUXY_SCENE").ok();
    let wanted = |name: &str| {
        only.as_ref()
            .is_none_or(|only| name.contains(only.as_str()))
    };
    for scheme in ["dark", "light"] {
        for (name, text) in [
            ("filter-rest", None),
            ("filter-open", Some("")),
            ("filter-hit", Some("hid mux")),
            ("filter-none", Some("nowhere at all")),
        ] {
            if wanted(name) {
                with_screens(&folder, scheme, MANY, |screens, _| {
                    if let Some(text) = text {
                        screens.update(AppModel::open_sidebar_filter);
                        screens.update(|model, _, cx| model.type_sidebar_filter(text, cx));
                        screens.draw();
                        screens.cx.advance_clock(Duration::from_millis(400));
                        screens.update(|_, _, cx| cx.notify());
                    }
                    screens.capture(name);
                    if name == "filter-rest" {
                        screens.update(|model, _, cx| {
                            model.appearance.sidebar_expanded_width = Some(160.0);
                            cx.notify();
                        });
                        screens.capture("filter-slim");
                        screens.update(|model, _, cx| {
                            model.appearance.sidebar_expanded = false;
                            cx.notify();
                        });
                        screens.capture("filter-icons");
                        screens.update(|model, _, cx| {
                            model.appearance.sidebar_expanded = true;
                            model.appearance.sidebar_expanded_width = None;
                            cx.notify();
                        });
                        screens.update(AppModel::open_host_filter);
                        screens.capture("filter-menu");
                    }
                });
            }
        }
        for (name, rows) in [
            ("list-many", MANY),
            ("list-split", SPLIT),
            ("list-edge", EDGE),
            ("list-colors", COLORS),
            ("list-pages", PAGES),
            ("list-trees", CASE),
            ("list-none", FEW),
            ("list-off", CASE),
            ("list-hit", MANY),
            ("list-hidden", CASE),
            ("list-drag-row", CASE),
            ("list-drag-label", CASE),
            ("list-cmd", MANY),
            ("list-ctrl", MANY),
            ("list-plus", CASE),
            ("bar-shown", CASE),
            ("bar-hidden", CASE),
            ("top-shown", SPLIT),
            ("top-split", SPLIT),
            ("top-narrow", SPLIT),
            ("top-zoom", SPLIT),
            ("top-pages", PAGES),
            ("top-empty", CASE),
            ("top-menu", CASE),
            ("top-buttons-off", CASE),
            ("top-news", CASE),
            ("top-close", SPLIT),
        ] {
            if wanted(name) {
                with_screens(&folder, scheme, rows, |screens, fixture| {
                    screens.update(|model, _, cx| prepare(model, name, fixture, cx));
                    if name == "list-hit" {
                        screens.update(AppModel::open_sidebar_filter);
                        screens.update(|model, _, cx| model.type_sidebar_filter("mux", cx));
                        screens.draw();
                        screens.cx.advance_clock(Duration::from_millis(400));
                        screens.update(|_, _, cx| cx.notify());
                    }
                    if name == "list-plus" {
                        screens.update(AppModel::toggle_new_tab_list);
                    }
                    if ["top-menu", "top-buttons-off", "top-news"].contains(&name) {
                        use crate::model::tests::top_bar_menu::{add_extensions, set_icon};
                        screens.draw();
                        screens.update(|model, _, cx| {
                            add_extensions(model);
                            if name == "top-news" {
                                set_icon(model, Some("xmark.shield"));
                            }
                            cx.notify();
                        });
                        screens.draw();
                        if name != "top-news" {
                            screens.update(AppModel::open_top_bar_menu);
                        }
                    }
                    if name.starts_with("list-drag") {
                        screens.draw();
                        let onto = if name == "list-drag-row" {
                            format!("tab-row-{}", fixture.tabs[4])
                        } else {
                            format!("tab-group-project-{}", ProjectId::from_u128(HIDE))
                        };
                        screens.drag_in_list(fixture.tabs[1], &onto, name);
                        return;
                    }
                    screens.capture(name);
                });
            }
        }
        if wanted("head-settings") {
            with_screens(&folder, scheme, SPLIT, |screens, fixture| {
                screens.update(|model, _, cx| prepare(model, "top-shown", fixture, cx));
                screens.update(AppModel::open_settings);
                screens.capture("head-settings");
                for (name, sidebar, bar) in [
                    ("head-settings-hidden", false, false),
                    ("head-settings-bar", true, true),
                ] {
                    screens.update(|model, _, cx| {
                        model.appearance.sidebar_expanded = sidebar;
                        model.appearance.tab_view_top_bar = bar;
                        cx.notify();
                    });
                    screens.capture(name);
                }
                screens.update(|model, _, cx| {
                    model.appearance.tab_view_top_bar = false;
                    model.split_pane(Direction::Right, cx);
                });
                screens.capture("head-settings-split");
            });
        }
        if wanted("head-hover") {
            with_screens(&folder, scheme, SPLIT, |screens, fixture| {
                screens.update(|model, _, cx| prepare(model, "top-split", fixture, cx));
                screens.draw();
                screens.update(|model, _, cx| {
                    let tab = model.active_tab().expect("tab");
                    let panes = &model.tab(tab).expect("tab").panes;
                    for (pane, title) in
                        [(panes[0].id, "Plan the tab sidebar"), (panes[1].id, "zsh")]
                    {
                        let terminal = model.terminal(&pane).expect("terminal").view.clone();
                        for event in [
                            muxy_protocol::MetadataEvent::ForegroundProcess {
                                name: "sample".into(),
                                is_shell: false,
                            },
                            muxy_protocol::MetadataEvent::Title(title.into()),
                            muxy_protocol::MetadataEvent::Directory(
                                "/srv/work/muxy-r12240047/e2e/alpha".into(),
                            ),
                        ] {
                            terminal.update(cx, |terminal, cx| terminal.metadata(event, cx));
                        }
                    }
                });
                for (step, sidebar, pane, dark) in [
                    ("hidden", false, 0, scheme == "dark"),
                    ("shown", true, 0, scheme == "dark"),
                    ("again", false, 0, scheme == "dark"),
                    ("theme", false, 0, scheme != "dark"),
                    ("other", false, 1, scheme != "dark"),
                ] {
                    screens.update(|model, _, cx| {
                        model.appearance.sidebar_expanded = sidebar;
                        if model.dark != dark {
                            model.dark = dark;
                            model.refresh_theme(cx);
                        }
                        let tab = model.active_tab().expect("tab");
                        let pane = model.tab(tab).expect("tab").panes[pane].id;
                        model.focus_pane(pane, cx);
                        cx.notify();
                    });
                    for (pointer, x) in [("away", 900.), ("over", 400.)] {
                        screens.draw();
                        screens.visual.simulate_mouse_move(
                            point(px(x), px(400.)),
                            None,
                            Modifiers::none(),
                        );
                        screens.capture(&format!("head-hover-{step}-{pointer}"));
                    }
                }
            });
        }
        for (name, rows) in [
            ("strip-split", SPLIT),
            ("strip-edge", EDGE),
            ("strip-few", FEW),
        ] {
            if wanted(name) {
                with_screens(&folder, scheme, rows, |screens, _| {
                    screens.capture(name);
                    if name == "strip-split" {
                        for project in [WEB, VITO] {
                            screens.update(|model, _, cx| {
                                model.select_project(ProjectId::from_u128(project), cx);
                            });
                            screens.capture(&format!("{name}-{project}"));
                        }
                    }
                });
            }
        }
    }
}
