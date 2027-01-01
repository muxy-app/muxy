mod tabs;
mod terminal;
mod web;

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;

use muxy_app_core::Direction;
use muxy_app_core::settings::InterfaceSize;
use muxy_protocol::{GitAction, GitReply, GitRequest, ServerPath};
use muxy_ui::runtime::{self, HeadlessAppContext, WindowHandle, point};

use super::*;
use crate::views::{git::Kind, settings::Category};

const PROJECT: ProjectId = ProjectId::from_u128(1);

fn canned_terminal(channel: u32) -> muxy_client::Attachment {
    let mut attachment = attachment_on(channel);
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
        attach(model, pane, canned_terminal(channel), cx);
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

fn hold_tab_shortcut(model: &mut AppModel, cx: &mut Context<AppModel>) {
    let held = Keystroke::parse_with_os("cmd-1", crate::OS)
        .expect("tab shortcut")
        .modifiers;
    model.shortcut_hints.held = held;
    model.update_shortcut_hints(held, cx);
}

fn show_tip(model: &mut AppModel, cx: &mut Context<AppModel>) {
    model.tips = crate::model::tips::Tips::starting_at(0);
    model.show_tip(cx);
}

fn blocked_agent(model: &mut AppModel, session: SessionId, cx: &mut Context<AppModel>) {
    model.servers.local.activity.loaded = true;
    model.receive_activity(
        ServerId::local(),
        Ok(muxy_protocol::ActivitySnapshot {
            agents: vec![muxy_protocol::AgentActivity {
                session,
                project: PROJECT,
                provider: muxy_protocol::AgentProvider::Claude,
                state: muxy_protocol::AgentState::Blocked,
                title: Some("Review tests".into()),
            }],
            ..Default::default()
        }),
        cx,
    );
}

fn running_progress(model: &mut AppModel, session: SessionId, cx: &mut Context<AppModel>) {
    use muxy_protocol::{ProgressState, SessionProgress, TerminalProgress};
    model.receive_progress(
        ServerId::local(),
        session,
        SessionProgress {
            progress: Some(TerminalProgress {
                state: ProgressState::Running,
                percent: Some(65),
            }),
            completed: 0,
        },
        cx,
    );
}

fn show_updates(model: &mut AppModel, window: &mut Window, cx: &mut Context<AppModel>) {
    model.updates.server = Some(muxy_protocol::ServerInfo::current());
    model.updates.ready = Some(crate::updater::PreparedUpdate::fixture());
    model.toggle_update_popover(window, cx);
}

fn pane_status(model: &mut AppModel, state: PaneState, cx: &mut Context<AppModel>) {
    let pane = model.active_pane().expect("active pane");
    model
        .terminal(&pane)
        .expect("terminal")
        .view
        .update(cx, |pane, cx| {
            pane.state = state;
            cx.notify();
        });
    cx.notify();
}

const EXITED: PaneState = PaneState::Exited {
    reason: Some(ExitReason::Exited(1)),
    unavailable: false,
};

struct Screens<'a> {
    cx: HeadlessAppContext,
    window: WindowHandle<AppModel>,
    visual: VisualTestContext,
    writers: VecDeque<std::thread::JoinHandle<()>>,
    folder: &'a Path,
    scheme: &'a str,
    scene: String,
}

impl Screens<'_> {
    fn update(&mut self, action: impl FnOnce(&mut AppModel, &mut Window, &mut Context<AppModel>)) {
        self.window
            .update(&mut self.cx, action)
            .unwrap_or_else(|error| panic!("after scene {:?}: {error}", self.scene));
    }

    fn draw(&mut self) {
        self.draw_window(self.window.into());
    }

    fn draw_window(&mut self, handle: runtime::AnyWindowHandle) {
        self.cx.run_until_parked();
        self.cx
            .update_window(handle, |_, window, cx| {
                window.draw(cx).clear(cx);
            })
            .expect("draw");
    }

    fn capture(&mut self, name: &str) {
        self.capture_window(name, self.window.into());
    }

    fn capture_window(&mut self, name: &str, handle: runtime::AnyWindowHandle) {
        self.capture_after(name, handle, Duration::from_millis(500));
    }

    fn capture_after(&mut self, name: &str, handle: runtime::AnyWindowHandle, delay: Duration) {
        name.clone_into(&mut self.scene);
        self.draw_window(handle);
        self.cx.advance_clock(delay);
        self.draw_window(handle);
        let path = self.folder.join(format!("{name}-{}.png", self.scheme));
        let image = self.cx.capture_screenshot(handle).expect("Metal frame");
        let mut visual = VisualTestContext::from_window(handle, &self.visual.cx);
        let tree = muxy_ui::testing::accessibility_tree(&mut visual);
        std::fs::write(
            path.with_extension("json"),
            serde_json::to_vec_pretty(&tree).expect("accessibility JSON"),
        )
        .expect("save accessibility tree");
        if self.writers.len() == 4 {
            self.writers
                .pop_front()
                .expect("writer")
                .join()
                .expect("PNG writer");
        }
        self.writers.push_back(std::thread::spawn(move || {
            image.save(path).expect("save PNG");
        }));
    }

    fn overlay(
        &mut self,
        name: &str,
        action: impl FnOnce(&mut AppModel, &mut Window, &mut Context<AppModel>),
    ) {
        self.update(|model, window, cx| {
            action(model, window, cx);
            assert!(model.overlay.is_some(), "missing {name}");
        });
        self.capture(name);
        self.update(|model, _, cx| {
            model.dismiss_overlay(cx);
        });
    }

    fn workspace_details(&mut self, tab: TabId) {
        self.update(|model, _, cx| hold_tab_shortcut(model, cx));
        self.capture("shortcut-hints");
        self.update(|model, _, cx| {
            model.shortcut_hints.held = Modifiers::default();
            model.update_shortcut_hints(Modifiers::default(), cx);
            pane_status(model, EXITED, cx);
        });
        self.capture("exited");
        self.update(|model, _, cx| {
            pane_status(model, PaneState::Live, cx);
            show_tip(model, cx);
        });
        self.capture("tip");
        let viewport = self.visual.update(|window, _| window.viewport_size());
        self.visual.simulate_resize(size(px(360.), viewport.height));
        self.update(|model, _, cx| {
            model.appearance.interface_size = InterfaceSize::Huge;
            model.refresh_theme(cx);
        });
        self.capture("tip-narrow");
        self.visual.simulate_resize(viewport);
        self.update(|model, _, cx| {
            model.appearance.interface_size = model.settings.appearance.interface_size;
            model.refresh_theme(cx);
            model.hide_tip(cx);
        });
        self.cx.advance_clock(Duration::from_millis(500));
        self.updates();
        let dialog = self
            .window
            .update(&mut self.cx, |model, _, cx| model.confirm_close(tab, cx))
            .expect("confirmation");
        self.capture("confirm-parent");
        self.update(|model, _, cx| model.dismiss_dialog(dialog, cx));
        self.draw();
    }

    fn updates(&mut self) {
        let saved = self
            .window
            .update(&mut self.cx, |model, _, _| {
                std::mem::take(&mut model.updates)
            })
            .expect("updater");
        self.overlay("updates", show_updates);
        self.overlay("updates-idle", |model, window, cx| {
            model.updates.ready = None;
            model.toggle_update_popover(window, cx);
        });
        self.overlay("updates-failed", |model, window, cx| {
            model.server_update_control_started(true);
            model.update_connect_failed();
            model.toggle_update_popover(window, cx);
        });
        self.update(|model, _, _| model.updates = saved);
    }

    fn pickers(&mut self, requests: &std::sync::mpsc::Receiver<(u64, Work)>) {
        use crate::views::terminal::insert_path::{Entry, Source};
        use muxy_app_core::modal::{ModalItem, ModalOptions};
        use muxy_app_core::opener::{FileHandler, FileLocation, OpenRequest, Target};

        self.overlay("project-picker", AppModel::open_project_picker);
        self.overlay("new-tab-picker", AppModel::open_new_tab_picker);
        self.overlay("layout-picker", |model, _, cx| {
            model.open_layout_picker(PROJECT, cx);
            let request = requests
                .try_iter()
                .filter_map(|(_, work)| match work {
                    Work::ProjectLayouts {
                        project: PROJECT,
                        request,
                    } => Some(request),
                    _ => None,
                })
                .last()
                .expect("layout request");
            let entries =
                ["Development", "Testing"].map(|name| muxy_app_core::project_layouts::Descriptor {
                    name: name.into(),
                    path: ServerPath(format!(".muxy/layouts/{name}.yaml").into_bytes()),
                });
            model.receive_project_layouts(PROJECT, request, Ok(entries.into()), cx);
        });
        self.overlay("file-picker", |model, _, cx| {
            let context = model
                .opener_context(model.active_pane().expect("active pane"))
                .expect("opener context");
            let target = Target::File(FileLocation {
                path: context.project_directory.join("README.md"),
                line: None,
                column: None,
            });
            let handlers = ["Editor", "Preview"].map(|name| FileHandler {
                id: name.into(),
                title: name.into(),
                patterns: vec!["*.md".into()],
            });
            model.open_file_chooser(
                OpenRequest { target, context },
                "README.md".into(),
                handlers.into(),
                cx,
            );
        });
        self.overlay("extension-picker", |model, _, cx| {
            let view = cx.new(|cx| {
                let (mut view, _, _) = crate::views::native_modal::NativeModal::new(
                    ModalOptions {
                        search_toolbar: true,
                        ..Default::default()
                    },
                    model.theme.clone(),
                    model.metrics,
                    cx,
                );
                let token = view.token();
                let items = ["README.md", "Cargo.toml"].map(|name| ModalItem::new(name, name));
                view.feed(token, items.into(), cx);
                view.finish(token, cx);
                view
            });
            model.open_overlay(Overlay::Native(view), cx);
        });
        self.update(AppModel::insert_path);
        self.update(|model, _, cx| {
            let pane = model
                .terminal(&model.active_pane().expect("pane"))
                .expect("terminal");
            pane.view.update(cx, |pane, cx| {
                pane.browse_paths(
                    Source {
                        home: None,
                        recents: vec![],
                        list: Ok(Arc::new(|_| {
                            Ok(vec![
                                Entry {
                                    name: "src".into(),
                                    is_directory: true,
                                },
                                Entry {
                                    name: "README.md".into(),
                                    is_directory: false,
                                },
                            ])
                        })),
                    },
                    cx,
                );
            });
        });
        self.capture("insert-path");
        self.update(AppModel::insert_path);
    }

    fn projects(&mut self) {
        use crate::views::project_editor::Field;
        let position = point(px(148.), px(130.));
        self.overlay("project-menu", |model, window, cx| {
            let project = model.state.project(PROJECT).expect("project");
            model.open_menu(model.project_menu(project), position, window, cx);
        });
        for (name, field) in [("project-name", Field::Name), ("project-icon", Field::Icon)] {
            self.overlay(name, |model, window, cx| {
                model.open_project_editor(PROJECT, field, position, window, cx);
            });
        }
        self.update(|model, _, cx| {
            let path = model.path.with_file_name("logo.png");
            image::RgbaImage::from_fn(160, 120, |x, y| {
                image::Rgba(if x < y {
                    [255, 170, 64, 255]
                } else {
                    [34, 96, 180, 255]
                })
            })
            .save(&path)
            .expect("logo fixture");
            model.choose_project_logo_with(PROJECT, |_, _| async move { Ok(Some(path)) }, cx);
        });
        self.draw();
        self.update(|model, _, _| assert!(matches!(model.overlay, Some(Overlay::ProjectLogo(_)))));
        self.capture("project-logo");
        self.update(|model, _, cx| {
            model.dismiss_overlay(cx);
            model.appearance.open_in_app_button = true;
            model.appearance.top_bar_buttons_visible = true;
            model.project_apps.listed = Some(
                [("com.apple.finder", "Finder"), ("dev.zed.Zed", "Zed")]
                    .map(|(id, name)| crate::model::project_apps::Listed {
                        app: crate::opener::ProjectApp {
                            id: id.into(),
                            name: name.into(),
                            path: PathBuf::from(format!("/Applications/{name}.app")),
                        },
                        icon: None,
                    })
                    .into(),
            );
            cx.notify();
        });
        self.capture("project-apps");
        self.overlay("project-apps-menu", AppModel::open_project_apps_menu);
        self.overlay("server-status", AppModel::toggle_server_popover);
        self.overlay("server-menu", |model, window, cx| {
            model.open_server_menu(model.settings.servers[0].id, false, position, window, cx);
        });
        self.overlay("server-menu-over-list", |model, window, cx| {
            model.toggle_remote_popover(window, cx);
            model.open_server_menu(model.settings.servers[0].id, false, position, window, cx);
        });
        self.update(|model, _, cx| model.dismiss_overlay(cx));
    }

    fn sessions(&mut self) {
        self.update(AppModel::toggle_agent_sessions);
        self.capture("agent-sessions-empty");
        self.update(|model, _, cx| {
            model
                .agent_sessions
                .listing
                .sessions
                .push(muxy_app_core::agent_sessions::Session {
                    provider: muxy_protocol::AgentProvider::Codex,
                    id: "session-123".into(),
                    title: "Review terminal search".into(),
                    directory: model
                        .state
                        .project(PROJECT)
                        .expect("project")
                        .directory
                        .clone(),
                    path: model.path.with_file_name("session.jsonl"),
                    modified: std::time::SystemTime::now() - Duration::from_mins(65),
                });
            model.filter_agent_sessions(cx);
        });
        self.capture("agent-sessions");
        self.overlay("session-providers", AppModel::toggle_session_providers);
        self.update(AppModel::toggle_agent_sessions);
    }

    fn hidden_worktrees(&mut self) {
        use super::hidden_worktrees::list_terminals;
        let worktrees = [
            (4, "sidebar", false),
            (5, "login", true),
            (6, "search", true),
        ];
        self.update(|model, _, cx| {
            worktrees::announce(model, vec![muxy_protocol::Feature::HIDDEN_WORKTREES], cx);
            let mut page = servers::page(1, &[]);
            page.revision = 100;
            page.projects = model
                .state
                .projects()
                .iter()
                .filter(|project| project.server_id.is_local())
                .map(muxy_app_core::Project::descriptor)
                .collect();
            let folders = model.path.with_file_name("worktrees");
            for (id, name, hidden) in worktrees {
                let folder = folders.join(name);
                if name != "search" {
                    std::fs::create_dir_all(&folder).expect("worktree");
                    std::fs::write(folder.join(".git"), "gitdir: /tmp/unused").expect("marker");
                }
                page.projects.push(muxy_protocol::ProjectDescriptor {
                    id: ProjectId::from_u128(id),
                    name: name.into(),
                    directory: ServerPath::from(&folder),
                    parent_id: Some(PROJECT),
                    kind: Some(muxy_app_core::ProjectKind::Worktree),
                    hidden,
                    ..page.projects[1].clone()
                });
            }
            let generation = model.generation(ServerId::local());
            model.receive(local(generation, Update::Catalog(Ok(page))), cx);
            list_terminals(model, ProjectId::from_u128(5), 100, &[41, 42], cx);
            list_terminals(model, ProjectId::from_u128(6), 100, &[43], cx);
            model.select_project(PROJECT, cx);
            blocked_agent(model, SessionId::new(1).expect("session"), cx);
        });
        self.capture("hidden-terminals");
        self.update(|model, _, cx| {
            model.expanded_worktrees.insert(PROJECT);
            cx.notify();
        });
        self.capture("hidden-terminals-expanded");
        self.overlay("hidden-worktrees", |model, _, cx| {
            model.open_hidden_worktrees(PROJECT, cx);
        });
        self.update(AppModel::toggle_sidebar);
        self.capture("hidden-terminals-collapsed");
        self.update(AppModel::toggle_sidebar);
    }

    fn onboarding(&mut self) {
        use crate::model::onboarding::{Offer, OfferState, Step};
        self.update(|model, _, cx| {
            model.open_onboarding(cx);
            model.onboarding.offers = ["files", "git"]
                .map(|name| Offer {
                    name,
                    selected: true,
                    details: None,
                    state: OfferState::Ready,
                    wanted: false,
                    reported: false,
                    lookup: 0,
                })
                .into();
        });
        for step in Step::ALL {
            if step != Step::Welcome {
                self.update(|model, _, cx| model.show_onboarding_step(step, cx));
            }
            self.draw();
            self.cx.advance_clock(Duration::from_secs(4));
            if step == Step::Welcome {
                self.capture("onboarding");
                let viewport = self.visual.update(|window, _| window.viewport_size());
                self.visual.simulate_resize(size(px(520.), px(620.)));
                self.capture("onboarding-narrow");
                self.visual.simulate_resize(viewport);
            } else {
                self.capture(&format!("onboarding-{step:?}").to_lowercase());
            }
        }
    }

    fn git_actions(&mut self) {
        let saved = self
            .window
            .update(&mut self.cx, |model, _, _| {
                let repo = model.git.projects.entry(PROJECT).or_default();
                let saved = std::mem::take(repo);
                repo.summary.clone_from(&saved.summary);
                repo.loaded = true;
                saved
            })
            .expect("repository");
        let request = GitRequest {
            project: PROJECT,
            action: GitAction::PullRequest(muxy_protocol::GitPullRequestAction::Info),
        };
        self.update(|model, _, cx| {
            model.receive_git(&request, Ok(GitReply::PullRequest(None)), cx);
        });
        self.draw();
        click(&mut self.visual, "ai-create-pr-provider");
        self.capture("git-provider");
        click(&mut self.visual, "ai-project-prompt-edit");
        self.capture("git-prompt");
        self.update(|model, _, cx| {
            assert!(matches!(model.overlay, Some(Overlay::AiProvider(_))));
            model.dismiss_overlay(cx);
            let pr = muxy_protocol::GitPullRequest {
                number: 42,
                url: "https://example.com/pull/42".into(),
                title: "Keep terminal search open between tabs".into(),
                author: "dev".into(),
                head_branch: "search".into(),
                head_oid: "0123abcd".into(),
                base_branch: "main".into(),
                state: "OPEN".into(),
                draft: false,
                updated_at: None,
                mergeable: Some(true),
                merge_state: "CLEAN".into(),
                cross_repository: false,
                checks: muxy_protocol::GitChecks {
                    passing: 3,
                    failing: 0,
                    pending: 1,
                },
            };
            model.receive_git(&request, Ok(GitReply::PullRequest(Some(Box::new(pr)))), cx);
        });
        self.draw();
        click(&mut self.visual, "git-pr-status");
        self.capture("git-pull-request");
        self.update(|model, _, cx| {
            assert!(matches!(model.overlay, Some(Overlay::PullRequest(_))));
            model.dismiss_overlay(cx);
            model.git.projects.insert(PROJECT, saved);
            cx.notify();
        });
    }

    fn overlays(&mut self, tab: TabId) {
        self.overlay("command-palette", AppModel::toggle_command_palette);
        self.overlay("theme-picker", AppModel::open_theme_picker);
        self.overlay("tab-menu", |model, window, cx| {
            model.open_tab_menu(
                tab,
                crate::views::tab_menu::Order::Across,
                point(px(318.), px(26.)),
                window,
                cx,
            );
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
        self.overlay("servers-popup", AppModel::toggle_remote_popover);
        self.overlay("server-palette", |model, window, cx| {
            model.open_remote_servers(model.settings.servers[0].id, window, cx);
        });
        self.overlay("remote-server", |model, _, cx| {
            model.open_server_form(Some(model.settings.servers[0].id), cx);
        });
        self.overlay("server-password", |model, _, cx| {
            model.ask_password(model.settings.servers[0].id, cx);
        });
        self.overlay("pair", |model, _, cx| model.open_pair_form(None, cx));

        self.overlay("git-branches", |model, _, cx| {
            model.open_git_picker(PROJECT, Kind::Branches, cx);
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
        self.update(|model, _, cx| model.open_git_form(PROJECT, true, cx));
        self.capture("git");
        self.overlay("git-base-picker", |model, _, cx| {
            model.choose_worktree_branch(true, cx);
        });
        self.overlay("git-changes", |model, _, cx| {
            model.open_git_picker(PROJECT, Kind::Changes, cx);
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

enum Suite {
    Terminal(InterfaceSize, &'static str),
    General,
    Shell,
    Scaled(InterfaceSize, &'static str),
    Web,
}

#[test]
#[ignore = "Renders with Core Text and Metal on macOS"]
fn render_screens() {
    let folder = PathBuf::from(std::env::var_os("MUXY_SHOTS").expect("set MUXY_SHOTS"));
    std::fs::create_dir_all(&folder).expect("screenshot directory");
    for (scheme, suite) in ["dark", "light"].into_iter().flat_map(|scheme| {
        [
            Suite::Terminal(InterfaceSize::Regular, "regular"),
            Suite::Terminal(InterfaceSize::Large, "large"),
            Suite::Terminal(InterfaceSize::Huge, "huge"),
            Suite::Scaled(InterfaceSize::Large, "large"),
            Suite::Scaled(InterfaceSize::Huge, "huge"),
            Suite::General,
            Suite::Shell,
            Suite::Web,
        ]
        .map(|suite| (scheme, suite))
    }) {
        let mut cx = runtime::headless_app(Arc::new(crate::assets::BUNDLED));
        let (state, tab, panes) = workspace_state();
        let remote = ServerId::new();
        let mut server = servers::entry(remote, "Build server");
        server.identity_file = Some("/home/dev/.ssh/id_ed25519".into());
        let (mut boot, requests, _remotes) = remote_boot(state, vec![server]);
        if let Suite::Scaled(size, _) | Suite::Terminal(size, _) = suite {
            boot.settings.appearance.interface_size = size;
        }
        boot.settings.appearance.agents_panel_visible = false;
        boot.settings.appearance.sidebar_expanded = true;
        boot.settings.appearance.sidebar_remote_servers = true;
        boot.settings.appearance.tips_visible = false;
        boot.terminal.font_families = vec!["Menlo".into()];
        boot.terminal.options.cursor_blink = Some(false);
        let window = cx
            .open_window(size(px(1180.), px(760.)), |window, cx| {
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
            folder: &folder,
            scheme,
            scene: String::new(),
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
        match suite {
            Suite::Terminal(_, scale) => screens.terminal_scenes(panes, scale),
            Suite::Shell => screens.shell(tab, panes),
            Suite::Scaled(_, scale) => screens.scaled_shell(tab, scale),
            Suite::Web => screens.browser_and_webview(),
            Suite::General => {
                screens.capture("workspace");
                screens.workspace_details(tab);
                screens.overlays(tab);
                screens.pickers(&requests);
                screens.git_actions();
                screens.projects();
                screens.sessions();
                screens.hidden_worktrees();
                screens.update(|model, window, cx| {
                    blocked_agent(model, SessionId::new(1).expect("session"), cx);
                    model.toggle_agents_panel(window, cx);
                });
                screens.capture("agents");
                screens.update(AppModel::toggle_agents_panel);
                screens.banners();
                screens.settings();
                screens.onboarding();
            }
        }
        for writer in screens.writers {
            writer.join().expect("PNG writer");
        }
    }
}

impl Screens<'_> {
    fn banners(&mut self) {
        self.update(|model, _, cx| {
            model.show_toast(
                "Settings saved".into(),
                Some("Your changes have been applied.".into()),
                cx,
            );
        });
        self.capture("toast");
        self.update(|model, _, _| {
            model.notice = None;
            model.set_configuration_error(Some("Could not load terminal settings".into()));
        });
        self.capture("warning-toast");
        self.update(|model, _, cx| {
            model.set_configuration_error(None);
            model.fail_detail(
                "Could not push to origin".into(),
                "remote: Permission to muxy/website.git denied.\nfatal: unable to access the repository: The requested URL returned error: 403",
                cx,
            );
        });
        self.capture("error-toast");
        let dismiss = self
            .visual
            .debug_bounds("dismiss-workspace-toast")
            .expect("dismiss button");
        self.visual
            .simulate_mouse_move(dismiss.center(), None, Modifiers::default());
        self.cx.advance_clock(Duration::from_millis(300));
        self.capture("dismiss-tooltip");
        self.visual
            .simulate_mouse_move(point(px(0.), px(0.)), None, Modifiers::default());
        self.update(|model, _, cx| {
            model.fail_detail(
                "Couldn't commit".into(),
                &"! [rejected]        main -> main (fetch first)\nerror: failed to push some refs to 'github.com:muxy-app/website.git'\nhint: Updates were rejected because the remote contains work that you do not have locally.\n".repeat(4),
                cx,
            );
            model.keep_warning(
                "The server started with a fresh project list".into(),
                Some("Your previous projects are kept in /Users/demo/Library/Application Support/Muxy/catalog.json.unreadable-1".into()),
                cx,
            );
            model.show_refusal(
                "The draft changed while it was being rewritten, so it was left as you wrote it.".into(),
                cx,
            );
        });
        self.capture("stacked-toasts");
        self.update(|model, _, cx| {
            model.dismiss_problem(cx);
            model.dismiss_problem(cx);
            model.dismiss_problem(cx);
            model.show_toast_as(
                muxy_ui::toast::ToastKind::Info,
                "Connecting to build-box…".into(),
                None,
                cx,
            );
        });
        self.capture("info-toast");
        self.update(|model, _, cx| model.dismiss_notice(cx));
    }

    fn client_pairing(&mut self) {
        use muxy_protocol::{PairingInvite, PairingOffer};
        self.update(|model, _, cx| {
            let expires_at = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_secs()
                + 300;
            model.receive_pairing(
                Ok(PairingOffer {
                    invite: PairingInvite {
                        hosts: vec!["192.0.2.1".into()],
                        port: 7419,
                        fingerprint: [1; 32],
                        secret: [2; 16],
                    },
                    expires_at,
                }),
                cx,
            );
            assert!(model.client_access().pairing.is_some());
        });
        self.capture("clients-pairing");
    }

    fn settings(&mut self) {
        pump_until(&mut self.visual, |_| {
            self.window
                .update(&mut self.cx, |model, _, _| model.extensions_loaded())
                .expect("workspace")
        });
        self.update(|model, _, _| {
            let folder = model.path.with_file_name("reader");
            std::fs::create_dir_all(&folder).expect("extension directory");
            let manifest = serde_json::json!({
                "name": "reader", "version": "1.0.0", "muxy": {
                    "settings": [
                        {"key": "wrap", "title": "Wrap long lines", "type": "bool", "defaultValue": true},
                        {"key": "size", "title": "Text size", "type": "number", "defaultValue": 14}
                    ]
                }
            });
            std::fs::write(folder.join("package.json"), manifest.to_string()).expect("manifest");
            model.extensions
                .registry
                .load_unpacked(&folder)
                .expect("reader extension");
            model.extensions
                .registry
                .set_enabled("reader", true)
                .expect("enable reader");
            model.extension_log("reader", "Reader ready".into());
        });
        for category in Category::ALL {
            self.update(|model, window, cx| model.show_settings_category(category, window, cx));
            if category == Category::LocalServer {
                self.update(|model, _, cx| {
                    model.receive_server_settings(
                        Ok(muxy_protocol::ServerSettingsDoc {
                            default_shell: None,
                            history_budget_bytes: 1024 * 1024,
                            shell_integration: true,
                            resume_programs: Some(true),
                            resume_allowlist: Some(vec!["claude".into()]),
                        }),
                        cx,
                    );
                });
            }
            if category == Category::Clients {
                self.update(|model, _, cx| {
                    model.receive_remote_access(
                        Ok(muxy_protocol::RemoteAccessState {
                            revision: 1,
                            settings: muxy_protocol::RemoteAccessSettings {
                                enabled: true,
                                port: 7419,
                            },
                            status: muxy_protocol::ListenerStatus::Listening,
                            pairing_expires_at: None,
                            devices: vec![],
                            push_notifications: true,
                            push_kept_until: None,
                        }),
                        cx,
                    );
                });
            }
            self.capture(&format!("settings-{category:?}").to_lowercase());
            if category == Category::Clients {
                self.client_pairing();
            }
            if category == Category::Extensions {
                click(&mut self.visual, "extension-layout-grid");
                self.capture("extension-grid");
                click(&mut self.visual, "extension-layout-list");
                self.draw();
                click(&mut self.visual, "extension-row-reader");
                click(&mut self.visual, "extension-section-link-settings");
                self.capture("extension-settings");
            }
        }
        self.settings_pickers();
    }

    fn settings_pickers(&mut self) {
        for (category, section, selector) in [
            (Category::Terminal, "Font", "settings-picker-font-family"),
            (Category::Terminal, "Cursor", "settings-picker-cursor-style"),
            (
                Category::Appearance,
                "Language",
                "settings-picker-app-language",
            ),
            (Category::Appearance, "Themes", "settings-picker-dark-theme"),
            (
                Category::Appearance,
                "Interface",
                "settings-picker-extension-sidebar",
            ),
            (
                Category::QuickTerminal,
                "Appearance",
                "settings-picker-quick-dark-theme",
            ),
            (Category::Ai, "Commit", "settings-picker-ai-commit-provider"),
            (
                Category::Ai,
                "Prompt Enhancer",
                "settings-picker-prompt-provider",
            ),
            (Category::General, "Files", "settings-picker-file-opener"),
        ] {
            self.update(|model, window, cx| {
                let settings = model.settings_tab.as_ref().expect("settings");
                settings.view.update(cx, |view, cx| {
                    view.select_category(category, Some(section), window, cx);
                });
            });
            self.draw();
            if selector == "settings-picker-extension-sidebar" {
                click(&mut self.visual, "settings-search");
                self.visual.simulate_input("active sidebar");
                self.draw();
            }
            if category == Category::General {
                click(&mut self.visual, "settings-add-file-rule");
                self.draw();
            }
            click(&mut self.visual, selector);
            self.capture(selector);
            self.update(|model, window, cx| {
                assert!(model.settings_picker_open(), "missing {selector}");
                model
                    .settings_tab
                    .as_ref()
                    .expect("settings")
                    .root
                    .update(cx, |root, cx| root.dismiss_overlay(window, cx));
            });
        }
    }
}

impl Screens<'_> {
    fn scaled_shell(&mut self, tab: TabId, scale: &str) {
        let other = self
            .window
            .update(&mut self.cx, |model, _, cx| {
                let logs = first_project(&model.state)
                    .listed_tabs()
                    .nth(1)
                    .expect("logs");
                let (id, pane) = (logs.id, logs.panes[0].id);
                let session = SessionId::new(5).expect("session");
                model
                    .state
                    .set_pane_session(pane, Some(session))
                    .expect("logs session");
                blocked_agent(model, session, cx);
                running_progress(model, SessionId::new(1).expect("session"), cx);
                id
            })
            .expect("workspace");
        self.capture_scaled(
            "tab-activity",
            scale,
            &[
                "workspace-sidebar",
                "tabs-scroll",
                "titlebar-actions",
                format!("tab-progress-{tab}").leak(),
                format!("tab-completion-{other}").leak(),
            ],
        );
        self.update(|model, _, cx| {
            model.appearance.sidebar_expanded = false;
            model.appearance.sidebar_collapsed_style =
                muxy_app_core::settings::SidebarCollapsedStyle::Icons;
            cx.notify();
        });
        self.capture_scaled("sidebar-collapsed", scale, &["workspace-sidebar"]);
        self.update(|model, _, cx| {
            model.appearance.sidebar_expanded = true;
            model.appearance.sidebar_auto_hide = true;
            model.pin_sidebar_peek(cx);
        });
        self.capture_scaled("sidebar-island", scale, &["sidebar-island"]);
        self.update(|model, _, cx| {
            model.reset_sidebar_peek();
            model.appearance.sidebar_auto_hide = false;
            model
                .state
                .split_tab(other, tab, Direction::Right)
                .expect("groups");
            cx.notify();
        });
        self.capture_scaled(
            "group-titlebar",
            scale,
            &["project-title", "titlebar-actions"],
        );
    }

    fn capture_scaled(&mut self, scene: &str, scale: &str, selectors: &[&'static str]) {
        for density in [1_u8, 2] {
            self.visual.simulate_scale_factor_change(f32::from(density));
            self.draw();
            for selector in selectors {
                assert!(
                    self.visual
                        .debug_bounds(selector)
                        .is_some_and(|area| !area.is_empty()),
                    "{scene}-{scale}-{density}x missing {selector}"
                );
            }
            self.capture(&format!("{scene}-{scale}-{density}x"));
        }
    }

    fn drag_in_list(&mut self, tab: TabId, onto: &str, name: &str) {
        let rows = self
            .window
            .update(&mut self.cx, |model, _, _| {
                model.tab_drag.rows.borrow().clone()
            })
            .expect("rows");
        let from = rows
            .iter()
            .find(|(id, _)| *id == tab)
            .expect("row")
            .1
            .center();
        let to = self
            .visual
            .debug_bounds(onto.to_owned().leak())
            .expect("target");
        self.visual
            .simulate_mouse_down(from, runtime::MouseButton::Left, Modifiers::none());
        for at in [
            from + point(px(8.), px(0.)),
            to.origin + point(px(90.), px(5.)),
        ] {
            self.visual
                .simulate_mouse_move(at, runtime::MouseButton::Left, Modifiers::none());
        }
        std::thread::sleep(Duration::from_millis(170));
        self.capture(name);
        self.update(|model, _, cx| model.cancel_titlebar_drag(cx));
    }

    fn drag_ghost(&mut self) {
        let at = self
            .window
            .update(&mut self.cx, |model, _, _| {
                model.tab_drag.cells.borrow()[0].1.center()
            })
            .expect("tab cell");
        self.visual
            .simulate_mouse_down(at, runtime::MouseButton::Left, Modifiers::none());
        self.visual.simulate_mouse_move(
            at + point(px(12.), px(4.)),
            runtime::MouseButton::Left,
            Modifiers::none(),
        );
        self.update(|model, _, _| assert!(model.move_drag.lifted().is_some()));
        std::thread::sleep(Duration::from_millis(170));
        self.capture("drag-ghost");
        self.update(|model, _, cx| {
            model.cancel_titlebar_drag(cx);
        });
        let away = point(px(0.), px(0.));
        self.visual
            .simulate_mouse_move(away, runtime::MouseButton::Left, Modifiers::none());
        self.visual
            .simulate_mouse_up(away, runtime::MouseButton::Left, Modifiers::none());
    }

    fn shell(&mut self, tab: TabId, panes: [PaneId; 4]) {
        use muxy_app_core::settings::SidebarCollapsedStyle;
        self.update(|model, _, cx| {
            model.appearance.pane_headers = true;
            cx.notify();
        });
        self.capture("splits-headers");
        self.rail_and_zoom(panes[0]);
        self.drag_ghost();
        self.update(|model, _, cx| {
            model.appearance.sidebar_expanded = false;
            model.appearance.sidebar_collapsed_style = SidebarCollapsedStyle::Icons;
            cx.notify();
        });
        self.capture("sidebar-collapsed");
        self.update(|model, _, cx| {
            model.appearance.sidebar_expanded = true;
            model.appearance.sidebar_auto_hide = true;
            model.pin_sidebar_peek(cx);
            cx.notify();
        });
        self.capture("sidebar-island");
        self.update(|model, window, cx| {
            model.reset_sidebar_peek();
            model.appearance.sidebar_auto_hide = false;
            model.toggle_composer(window, cx);
        });
        self.capture("composer");
        self.update(AppModel::toggle_composer);
        self.composer_placements();
        self.quick_terminal();
        self.update(|model, _, cx| {
            model.float_pane(panes[3], muxy_app_core::FloatScope::Project, cx);
        });
        self.capture("floating-tab");
        self.update(|model, window, cx| {
            model.appearance.pane_headers = false;
            model.set_agents_panel_detached(true, window, cx);
        });
        self.capture("floating-panels");
        self.update(|model, window, cx| {
            model.hide_agents_panel(window, cx);
            model.appearance.pane_headers = true;
            model.move_pane_to_window(panes[2], None, None, cx);
        });
        self.draw();
        let detached = self
            .window
            .update(&mut self.cx, |model, _, _| model.window_for_pane(panes[2]))
            .expect("pane window");
        assert_ne!(detached.window_id(), self.window.window_id());
        self.capture_window("tab-window", detached);
        self.update(|model, _, cx| {
            model.enter_surface(crate::model::tab_windows::Surface::Main);
            for index in 1..=24 {
                let id = model.state.open_terminal_tab(PROJECT).expect("tab");
                model
                    .state
                    .set_tab_title(id, Some(format!("Test {index}")))
                    .expect("title");
            }
            model.state.select_tab(PROJECT, tab).expect("select tests");
            cx.notify();
        });
        self.capture("tab-overflow");
        self.update(|model, _, cx| {
            let second = model
                .state
                .current_project()
                .expect("project")
                .listed_tabs()
                .nth(1)
                .expect("second")
                .id;
            model
                .state
                .split_tab(second, tab, Direction::Right)
                .expect("groups");
            cx.notify();
        });
        self.capture("group-titlebar");
    }

    fn composer_placements(&mut self) {
        use muxy_app_core::settings::{ComposerPosition, ComposerPresentation};

        let original = self
            .window
            .update(&mut self.cx, |model, _, _| model.settings.composer.clone())
            .expect("composer settings");
        for (name, position, pinned) in [
            ("composer-bottom", ComposerPosition::Bottom, false),
            ("composer-pinned-bottom", ComposerPosition::Bottom, true),
            ("composer-pinned-right", ComposerPosition::Right, true),
        ] {
            self.update(|model, window, cx| {
                model.settings.composer.position = position;
                model.settings.composer.pinned = pinned;
                model.toggle_composer(window, cx);
            });
            self.capture(name);
            self.update(AppModel::toggle_composer);
        }
        self.update(|model, window, cx| {
            model.settings.composer.presentation = ComposerPresentation::Floating;
            model.toggle_composer(window, cx);
        });
        self.capture("composer-floating");
        self.update(AppModel::toggle_composer);
        self.update(|model, _, _| model.settings.composer = original);
    }

    fn rail_and_zoom(&mut self, pane: PaneId) {
        use muxy_app_core::extensions::Extension;
        use muxy_protocol::SessionProgress;
        let session = SessionId::new(1).expect("session");
        self.update(|model, _, cx| {
            let registry = &mut model.extensions.registry;
            registry.extensions.insert("tools".into(), Extension {
                name: "tools".into(),
                version: "1.0.0".into(),
                directory: crate::test_support::project_directory(),
                manifest: serde_json::from_value(serde_json::json!({
                    "commands": [{"id":"toggle", "title":"Toggle"}],
                    "railItems": [{"id":"notes", "icon":"note.text", "command":"toggle", "tooltip":"Notes"}],
                    "statusBarItems": [
                        {"id":"checks", "side":"left", "icon":"check", "text":"Ready", "command":"toggle"},
                        {"id":"alerts", "side":"right", "icon":"bell", "command":"toggle"}
                    ],
                    "topbarItems": [{"id":"star", "icon":"star", "command":"toggle", "tooltip":"Star"}]
                })).expect("manifest"),
            });
            registry.set_enabled("tools", true).expect("enable");
            model.appearance.status_bar_visible = true;
            model.appearance.rail_enabled = true;
            model.appearance.rail_expanded = true;
            assert!(model.rail_shown());
            running_progress(model, session, cx);
        });
        self.draw();
        assert!(
            self.visual
                .debug_bounds("extension-status-item")
                .is_some_and(|area| !area.is_empty())
        );
        self.capture("rail-progress");
        self.update(|model, _, cx| {
            model.appearance.rail_expanded = false;
            model.state.toggle_zoom(pane).expect("zoom");
            cx.notify();
        });
        self.capture("zoomed-header");
        self.update(|model, _, cx| {
            model.state.toggle_zoom(pane).expect("restore");
            model.extensions.registry.extensions.remove("tools");
            model.receive_progress(ServerId::local(), session, SessionProgress::default(), cx);
            cx.notify();
        });
        self.draw();
    }

    fn quick_terminal(&mut self) {
        use crate::views::quick_terminal::{QuickTerminalView, QuickTerminalViewModel};
        use muxy_ui::drop_down_panel::{
            AccessibilityPreferences, DropDownPanelConfiguration, effective_appearance,
        };
        let (owner, theme, metrics) = self
            .window
            .update(&mut self.cx, |model, _, cx| {
                (cx.weak_entity(), model.theme.clone(), model.metrics)
            })
            .expect("workspace");
        let configuration = DropDownPanelConfiguration {
            width: 800,
            height: 480,
            transparency: 0,
            blur: 0,
            origin: None,
            min_size: (0, 0),
        };
        let model = QuickTerminalViewModel {
            appearance: effective_appearance(configuration, AccessibilityPreferences::default()),
            configuration,
            lamp: theme.diff_add,
            theme,
            metrics,
            status: "Ready".into(),
            server: "Local Server".into(),
            shortcut: "⌃`".into(),
            pinned: true,
            detached: false,
        };
        let handle = self
            .cx
            .open_window(size(px(800.), px(480.)), |window, cx| {
                cx.new(|cx| QuickTerminalView::new(owner, model, window, cx))
            })
            .expect("quick terminal");
        self.capture_window("quick-terminal", handle.into());
        handle
            .update(&mut self.cx, |view, window, cx| {
                view.show_close_confirmation("sleep".into(), window, cx);
            })
            .expect("confirm close");
        self.capture_window("quick-confirm", handle.into());
    }
}
