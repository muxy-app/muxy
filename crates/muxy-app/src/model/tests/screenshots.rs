use std::path::Path;
use std::sync::Arc;

use gpui::{HeadlessAppContext, WindowHandle, point};
use muxy_app_core::Direction;
use muxy_protocol::{GitAction, GitReply, GitRequest, ServerPath};

use super::*;
use crate::views::{git::Kind, settings::Category};

const PROJECT: ProjectId = ProjectId::from_u128(1);

fn canned_terminal(channel: u32) -> muxy_client::Attachment {
    let mut attachment = attachment_on(channel);
    attachment.directory = ServerPath(b"/tmp".to_vec());
    let grid = &mut attachment.terminal.grid;
    for (row, text) in [
        "$ cargo test -p muxy-ui",
        "    Finished test profile",
        "     Running unit tests",
        "",
        "test result: ok. All tests passed.",
        "",
        "$ ",
    ]
    .into_iter()
    .enumerate()
    {
        grid.rows[row] = vec![muxy_protocol::Run {
            text: text.into(),
            width: text.len().try_into().expect("short ASCII row"),
            style: muxy_protocol::Style::default(),
        }];
    }
    grid.cursor.row = 6;
    grid.cursor.col = 2;
    attachment
}

fn workspace_state() -> (AppState, TabId, [PaneId; 4]) {
    let mut state = AppState::bootstrap().expect("state");
    let mut page = servers::page(
        1,
        &[(PROJECT, "Muxy"), (ProjectId::from_u128(2), "Website")],
    );
    page.projects[0].directory = ServerPath(b"/tmp".to_vec());
    page.projects[1].directory = ServerPath(b"/usr/share".to_vec());
    page.projects[0].color = "#478bfa".into();
    page.projects[1].color = "#e3a32f".into();
    state
        .apply_catalog(ServerId::local(), &page)
        .expect("catalog");
    state.select_project(PROJECT).expect("project");
    let tab = state.open_terminal_tab(PROJECT).expect("tab");
    state
        .set_tab_title(tab, Some("Tests".into()))
        .expect("title");
    let left = first_project(&state).tabs[0].panes[0].id;
    let right = state.split_pane(left, Direction::Right).expect("split");
    let panes = [
        left,
        right,
        state.split_pane(left, Direction::Down).expect("split"),
        state.split_pane(right, Direction::Down).expect("split"),
    ];
    for (channel, pane) in (1..).zip(panes) {
        state
            .set_pane_session(pane, SessionId::new(channel))
            .expect("session");
    }
    let logs = state.open_terminal_tab(PROJECT).expect("tab");
    state
        .set_tab_title(logs, Some("Logs".into()))
        .expect("title");
    state.select_tab(PROJECT, tab).expect("select tests");
    (state, tab, panes)
}

fn connect(model: &mut AppModel, panes: [PaneId; 4], cx: &mut Context<AppModel>) {
    let sessions = (1..=4)
        .map(|id| SessionInfo {
            project: PROJECT,
            id: SessionId::new(id).expect("session"),
            directory: ServerPath(b"/tmp".to_vec()),
        })
        .collect();
    model.receive(local(1, Update::Connected(sessions)), cx);
    acknowledge_catalog(model, cx);
    for (channel, pane) in (1..).zip(panes) {
        model.receive(
            local(
                1,
                Update::Attached {
                    pane,
                    session: SessionId::new(channel.into()).expect("session"),
                    attachment: canned_terminal(channel),
                    created: false,
                },
            ),
            cx,
        );
    }
    model.ai.installed = crate::ai::PROVIDERS.to_vec();
    model.receive_git(
        &GitRequest {
            project: PROJECT,
            action: GitAction::Summary,
        },
        Ok(GitReply::Summary(Some(muxy_protocol::GitSummary {
            branch: Some("main".into()),
            changed: 1,
            unstaged: 1,
            ..Default::default()
        }))),
        cx,
    );
}

struct Screens<'a> {
    cx: HeadlessAppContext,
    window: WindowHandle<AppModel>,
    folder: &'a Path,
    scheme: &'a str,
}

impl Screens<'_> {
    fn update(&mut self, action: impl FnOnce(&mut AppModel, &mut Window, &mut Context<AppModel>)) {
        self.window.update(&mut self.cx, action).expect("workspace");
    }

    fn draw(&mut self) {
        self.cx.run_until_parked();
        self.cx
            .update_window(self.window.into(), |_, window, cx| {
                window.draw(cx).clear(cx)
            })
            .expect("draw");
    }

    fn capture(&mut self, name: &str) {
        self.draw();
        self.cx.advance_clock(Duration::from_millis(500));
        self.draw();
        self.cx
            .capture_screenshot(self.window.into())
            .expect("Metal frame")
            .save(self.folder.join(format!("{name}-{}.png", self.scheme)))
            .expect("save PNG");
    }

    fn overlay(
        &mut self,
        name: &str,
        action: impl FnOnce(&mut AppModel, &mut Window, &mut Context<AppModel>),
    ) {
        self.update(action);
        self.capture(name);
        self.update(|model, _, cx| {
            assert!(model.overlay.is_some(), "missing {name}");
            model.dismiss_overlay(cx);
        });
    }

    fn overlays(&mut self, tab: TabId) {
        self.overlay("command-palette", AppModel::toggle_command_palette);
        self.overlay("theme-picker", AppModel::open_theme_picker);
        self.overlay("tab-menu", |model, window, cx| {
            model.open_tab_menu(tab, point(px(318.), px(26.)), window, cx);
        });
        self.overlay("worktree-picker", AppModel::toggle_worktree_switcher);
        self.overlay("session-picker", |model, _, cx| {
            model.open_session_picker(PROJECT, cx);
            model.receive_session_page(
                PROJECT,
                Ok(muxy_protocol::ProjectSessions {
                    revision: 1,
                    next: None,
                    sessions: vec![muxy_protocol::ProjectSession {
                        info: SessionInfo {
                            project: PROJECT,
                            id: SessionId::new(8).expect("session"),
                            directory: ServerPath(b"/tmp".to_vec()),
                        },
                        status: muxy_protocol::SessionStatus::Live,
                        owner: None,
                        attached: false,
                        name: Some("Build".into()),
                    }],
                }),
                cx,
            );
        });
        self.overlay("extension-agent-picker", |model, _, cx| {
            model.open_extension_agent(crate::extensions::authoring::AgentTask::Create, cx);
        });
        self.overlay("proxy", AppModel::open_proxy_popover);
        self.overlay("remote-server", |model, _, cx| {
            model.open_server_form(None, cx)
        });
        self.overlay("pair", |model, _, cx| model.open_pair_form(None, cx));
        self.overlay("git", |model, _, cx| model.open_git_form(PROJECT, true, cx));
        self.overlay("git-branches", |model, window, cx| {
            model.open_git_picker(PROJECT, Kind::Branches, window, cx);
            let branches = ["main", "sidebar"].map(|name| muxy_protocol::GitBranch {
                name: name.into(),
                current: name == "main",
                checked_out: name == "main",
                default: name == "main",
            });
            model.receive_git(
                &GitRequest {
                    project: PROJECT,
                    action: GitAction::Branches,
                },
                Ok(GitReply::Branches(branches.into())),
                cx,
            );
        });
        self.overlay("git-changes", |model, window, cx| {
            model.open_git_picker(PROJECT, Kind::Changes, window, cx);
            model.receive_git(
                &GitRequest {
                    project: PROJECT,
                    action: GitAction::Changes,
                },
                Ok(GitReply::Changes(vec![muxy_protocol::GitFile {
                    path: ServerPath(b"src/main.rs".to_vec()),
                    original_path: None,
                    index: b' ',
                    worktree: b'M',
                    added: Some(12),
                    removed: Some(3),
                }])),
                cx,
            );
        });
    }
}

#[test]
#[ignore = "Renders with Core Text and Metal on macOS"]
fn render_screens() {
    let folder = PathBuf::from(std::env::var_os("MUXY_SHOTS").expect("set MUXY_SHOTS"));
    std::fs::create_dir_all(&folder).expect("screenshot directory");
    for scheme in ["dark", "light"] {
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_platform_apple::AppleTextSystem::new()),
            Arc::new(muxy_ui::assets::Assets),
            gpui_platform::current_headless_renderer,
        );
        let (state, tab, panes) = workspace_state();
        let remote = ServerId::new();
        let (mut boot, _requests, _remotes) =
            remote_boot(state, vec![servers::entry(remote, "Build server")]);
        boot.settings.appearance.sidebar_expanded = true;
        boot.settings.appearance.sidebar_remote_servers = true;
        boot.settings.appearance.tips_visible = false;
        boot.terminal.font_families = vec!["Menlo".into()];
        boot.terminal.options.cursor_blink = Some(false);
        cx.update(|cx| crate::views::workspace::bind_keys(&boot.settings.keymap, cx));
        let window = cx
            .open_window(size(px(1180.), px(760.)), |window, cx| {
                cx.new(|cx| AppModel::new(boot, window, cx))
            })
            .expect("workspace");
        let mut screens = Screens {
            cx,
            window,
            folder: &folder,
            scheme,
        };
        screens.update(|model, _, cx| {
            model.dark = scheme == "dark";
            model.refresh_theme(cx);
            connect(model, panes, cx);
            servers::connect_remote(
                model,
                remote,
                vec![],
                &[(ProjectId::from_u128(3), "Services")],
                cx,
            );
        });
        screens.capture("workspace");
        screens.overlays(tab);
        screens.update(AppModel::toggle_agents_panel);
        screens.capture("agents");
        screens.update(AppModel::toggle_agents_panel);
        for category in Category::ALL {
            screens.update(|model, window, cx| model.show_settings_category(category, window, cx));
            screens.capture(&format!("settings-{category:?}").to_lowercase());
        }
        screens.update(|model, _, cx| {
            model.show_toast(
                "Settings saved".into(),
                Some("Your changes have been applied.".into()),
                cx,
            )
        });
        screens.capture("toast");
        screens.update(|model, _, cx| model.open_onboarding(cx));
        screens.capture("onboarding");
    }
}
