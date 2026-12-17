use super::*;
use crate::state::sidebar::Action;
use crate::test_support::Headless;
use muxy_app_core::settings::{Appearance, HostFilter, ProjectOrder, SidebarCollapsedStyle};
use muxy_core::shortcuts::ShortcutId;

#[test]
fn hiding_servers_preserves_tabs_and_reveals_explicit_destinations() {
    let remote = ServerId::new();
    let (catalog, id) = remote_catalog();
    let mut state = empty();
    state.apply_catalog(remote, &catalog).expect("catalog");
    let tab = state.open_terminal_tab(id).expect("remote tab");
    let local = state.add_project(LOCAL, directory()).expect("local");
    state.open_terminal_tab(local).expect("local tab");
    let active = state.window().active_pane;
    let mut h = Harness::new(remote_boot(state, vec![entry(remote)]));
    h.project(ProjectCmd::Select(id));
    h.send(Msg::Sidebar(Action::Server(remote)));
    assert_eq!(h.state().window().active_pane, active);
    assert_eq!(h.saved().project(id).expect("remote").tabs[0].id, tab);
    assert!(!h.sent(remote).any(|w| matches!(w, Work::Stop)));
    let saved = Appearance::load(&h.profile.path().join("settings.toml")).expect("filter");
    assert_eq!(saved.sidebar_hosts, HostFilter::Chosen);
    assert!(!saved.server_expanded(remote));
    h.send(Msg::Sidebar(Action::Server(LOCAL)));
    assert!(h.state().current_project().is_none());
    h.tab(TabCmd::Select(tab));
    assert_eq!(h.current().id, id);
    assert!(h.desktop.model.server_shown(remote));
    h.tab(TabCmd::Home(LOCAL, None));
    assert!(h.current().server_id.is_local());
    assert!(h.desktop.model.server_shown(LOCAL));
}

#[test]
fn choosing_offline_servers_starts_from_the_visible_set_and_connects() {
    let remote = ServerId::new();
    let mut server = entry(remote);
    server.ssh_command = Some("custom".into());
    let mut fake = remote_boot(empty(), vec![server]);
    fake.boot.settings.appearance.sidebar_remote_servers = false;
    let mut h = Harness::new(fake);
    assert_eq!(
        h.desktop.model.settings.appearance.sidebar_hosts,
        HostFilter::Chosen
    );
    h.send(Msg::Sidebar(Action::Filter(HostFilter::Online)));
    assert!(!h.desktop.model.server_shown(remote));
    assert!(h.desktop.model.server_shown(LOCAL));
    h.send(Msg::Sidebar(Action::Server(remote)));
    assert!(h.desktop.model.server_shown(LOCAL));
    assert!(h.desktop.model.server_shown(remote));
    #[cfg(unix)]
    assert!(h.sent(remote).any(|w| matches!(w, Work::Connect)));
    h.send(Msg::Sidebar(Action::Filter(HostFilter::All)));
    h.send(Msg::Sidebar(Action::Server(LOCAL)));
    h.tab(TabCmd::New);
    assert!(
        matches!(h.desktop.model.pending_remote, Some(super::super::RemoteIntent::HomeTab(id)) if id == remote)
    );
}

#[test]
fn filtered_reorder_preserves_manual_order_and_stable_legacy_dates() {
    let mut state = empty();
    let [a, b, c] = ["z", "repo10", "repo2"].map(|name| {
        let id = state.add_project(LOCAL, directory()).expect("project");
        state.rename_project(id, name).expect("name");
        id
    });
    let space = state.create_workspace("studio").expect("workspace");
    let mut json = serde_json::to_value(state).expect("encode");
    for i in [0, 2] {
        json["projects"][i]
            .as_object_mut()
            .expect("project")
            .remove("created_at");
    }
    let mut h = Harness::new(stub_boot(serde_json::from_value(json).expect("legacy")));
    for id in [a, c] {
        h.send(Msg::Sidebar(Action::Member(space, id)));
    }
    h.send(Msg::Sidebar(Action::Workspace(Some(space))));
    h.project(ProjectCmd::Move(c, a));
    assert_eq!(h.desktop.model.navigation_projects(), [c, a]);
    h.send(Msg::Sidebar(Action::Workspace(None)));
    for (sort, order) in [
        (ProjectOrder::Name, [c, b, a]),
        (ProjectOrder::DateAdded, [c, a, b]),
        (ProjectOrder::Manual, [c, a, b]),
    ] {
        h.send(Msg::Sidebar(Action::Sort(sort)));
        assert_eq!(h.desktop.model.navigation_projects(), order);
    }
}

fn show(mut fake: crate::test_support::FakeBoot, auto: bool, wide: bool) -> Headless {
    let a = &mut fake.boot.settings.appearance;
    a.sidebar_auto_hide = auto;
    a.sidebar_expanded = wide;
    let mut h = Harness::new(fake).into_headless((900.0, 600.0), rune::Env::default());
    h.rt.window_focus(true);
    wait(&mut h, 0);
    h
}

fn wait(h: &mut Headless, ms: u64) {
    h.frame(Duration::ZERO);
    h.frame(Duration::from_millis(ms));
    h.frame(Duration::ZERO);
}

fn open(h: &Headless) -> bool {
    h.rt.state.model.sidebar.peek.open()
}

#[test]
fn peek_cancels_short_visits_and_reverses_during_grace_or_exit() {
    for wide in [false, true] {
        let mut h = show(stub_boot(terminal().0), true, wide);
        h.rt.pointer_move(5.0, 100.0);
        wait(&mut h, 70);
        h.rt.pointer_move(600.0, 100.0);
        wait(&mut h, 120);
        assert!(!open(&h));
        h.rt.pointer_move(5.0, 100.0);
        wait(&mut h, 120);
        assert!(open(&h));
        for ms in [250, 320] {
            h.rt.pointer_leave();
            wait(&mut h, ms);
            assert_eq!(open(&h), ms < 300);
            h.rt.pointer_move(31.0, 100.0);
            wait(&mut h, 50);
            assert!(open(&h));
        }
        h.rt.window_focus(false);
        h.rt.pointer_move(5.0, 101.0);
        wait(&mut h, 320);
        assert!(!open(&h));
    }
}

#[test]
fn pinned_hidden_sidebar_ignores_outside_motion_and_dismisses_on_press_or_toggle() {
    let mut fake = stub_boot(terminal().0);
    fake.boot.settings.appearance.sidebar_collapsed_style = SidebarCollapsedStyle::Hidden;
    let mut h = show(fake, true, false);
    h.rt.pointer_move(5.0, 100.0);
    wait(&mut h, 150);
    assert!(!open(&h));
    h.rt.pointer_move(500.0, 120.0);
    for press in [true, false] {
        assert!(h.rt.dispatch_action(ShortcutId::ToggleSidebar.name()));
        wait(&mut h, 400);
        assert!(open(&h));
        assert!(h.rt.state.model.settings.appearance.sidebar_expanded);
        if press {
            h.rt.pointer_down(550.0, 120.0);
            h.rt.pointer_up(550.0, 120.0);
        } else {
            h.click("toggle-sidebar");
        }
        wait(&mut h, 40);
        assert!(!open(&h));
    }
}

#[test]
fn filter_holds_peek_and_supports_multiple_changes_without_dismissing() {
    let remote = ServerId::new();
    let mut fake = remote_boot(terminal().0, vec![entry(remote)]);
    fake.boot.settings.appearance.sidebar_header_visible = true;
    let mut h = show(fake, true, true);
    h.rt.pointer_move(5.0, 120.0);
    wait(&mut h, 140);
    wait(&mut h, 350);
    h.click("server-filter");
    wait(&mut h, 350);
    assert!(h.rt.state.model.sidebar.menu.is_open());
    h.rt.pointer_move(700.0, 100.0);
    wait(&mut h, 500);
    assert!(open(&h));
    for id in [remote, LOCAL] {
        h.click(&format!("host-{id}"));
        wait(&mut h, 50);
        assert!(!h.rt.state.model.server_shown(id));
    }
    assert!(h.rt.state.model.state.current_project().is_none());
    input::tap(&mut h, rune::Key::Escape, rune::Mods::NONE);
    assert!(!h.rt.state.model.sidebar.menu.is_open());
    h.rt.pointer_leave();
    wait(&mut h, 500);
    assert!(!open(&h));
}

#[test]
fn accessible_project_actions_open_the_target_without_selecting_it() {
    use rune::rune_a11y::Action as Accessible;
    let (state, first, ..) = two_projects();
    let selected = state.current_project_id();
    let name = state.project(first).expect("project").name.clone();
    let mut h = show(stub_boot(state), false, true);
    let actions = muxy_core::tr!("Actions for %@", &name);
    assert!(
        h.rt.accessibility_action_by_role("button", &actions, Accessible::Click, None)
            .expect("actions")
    );
    wait(&mut h, 350);
    assert!(h.rt.state.model.sidebar.menu.is_open());
    assert_eq!(h.rt.state.model.state.current_project_id(), selected);
    let count =
        h.rt.state
            .model
            .state
            .project(first)
            .expect("target")
            .tabs
            .len();
    assert!(h.rt.accessibility_action("new-terminal", Accessible::Click, None));
    wait(&mut h, 100);
    assert_eq!(h.rt.state.model.state.current_project_id(), Some(first));
    assert_eq!(
        h.rt.state
            .model
            .state
            .project(first)
            .expect("target")
            .tabs
            .len(),
        count + 1
    );
}

#[test]
fn drag_moves_a_project_without_selecting_it_and_context_targets_its_own_row() {
    let (state, first, second, _, _) = two_projects();
    let selected = state.current_project_id();
    let mut h = show(stub_boot(state), false, true);
    let key = |id| format!("project-{id}-false");
    assert!(h.rt.find("workspace-filter").is_none());
    assert!(h.rt.find("server-filter").is_none());
    let (x, y) = h.rt.find(&key(first)).expect("source");
    let (_, to) = h.rt.find(&key(second)).expect("target");
    h.rt.pointer_move(x, y);
    h.rt.pointer_down(x, y);
    h.rt.pointer_move(x, to);
    wait(&mut h, 16);
    assert_eq!(h.rt.state.model.sidebar.drop_target, Some(second));
    h.rt.pointer_up(x, to);
    wait(&mut h, 300);
    assert_eq!(h.rt.state.model.navigation_projects(), [second, first]);
    assert_eq!(h.rt.state.model.state.current_project_id(), selected);
    assert!(h.rt.find("workspace-filter").is_none());
    assert!(h.rt.find("server-filter").is_none());
    let (x, y) = h.rt.find(&key(first)).expect("moved");
    h.rt.secondary_down(x, y);
    h.rt.secondary_up(x, y);
    wait(&mut h, 350);
    assert!(h.rt.state.model.sidebar.menu.is_open());
    h.click("new-terminal");
    wait(&mut h, 100);
    assert_eq!(h.rt.state.model.state.current_project_id(), Some(first));
}

#[test]
fn discovery_refreshes_on_activation_and_discards_late_and_overridden_icons() {
    let root = directory();
    let mut state = empty();
    let id = state.add_project(LOCAL, root.clone()).expect("project");
    let mut h = Harness::new(stub_boot(state));
    let path = root.join("favicon.svg");
    std::fs::write(&path, r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><circle cx="16" cy="16" r="14"/></svg>"#).expect("image");
    h.project(ProjectCmd::Select(id));
    assert!(h.desktop.model.project_image(id).is_none());
    h.send(Msg::Window(Win::Main, WindowCmd::Activate(true)));
    assert!(h.desktop.model.project_image(id).is_some());
    let mut effects = vec![];
    h.desktop.model.icons.revision += 1;
    h.desktop.model.sync_icons(&mut effects);
    let Some(super::super::Effect::Background(job)) = effects.pop() else {
        panic!("no refresh")
    };
    let late = job();
    std::fs::write(path, "invalid").expect("replace");
    h.project(ProjectCmd::Refresh);
    h.send(late);
    assert!(h.desktop.model.project_image(id).is_none());
    h.project(ProjectCmd::Edit(id, ProjectPatch::Icon(Some("🌱".into()))));
    h.desktop.model.icons.revision += 1;
    h.desktop.model.sync_icons(&mut effects);
    assert!(effects.is_empty());
    let logo = include_bytes!("../../../../muxy-protocol/tests/fixtures/project-logo.png");
    h.project(ProjectCmd::Edit(
        id,
        ProjectPatch::Logo(Some(logo.as_slice().into())),
    ));
    assert!(h.desktop.model.project_image(id).is_some());
}

#[cfg(unix)]
#[test]
fn remote_icon_client_failure_backs_off_until_retry_or_reconnect() {
    let (mut h, id, _) = remote_project();
    let requested = |h: &mut Harness| h.sent(id).any(|w| matches!(w, Work::ExtensionClient(_)));
    assert!(requested(&mut h));
    let fail = |h: &mut Harness| {
        let epoch = h.desktop.model.servers[&id].epoch(id);
        h.desktop.model.icons = super::super::project_icons::Icons::default();
        let mut effects = vec![];
        h.desktop.model.sync_icons(&mut effects);
        let Some(super::super::Effect::Files(_, job)) = effects.pop() else {
            panic!("missing client request")
        };
        h.send(job(Err(String::new())).expect("reply"));
        epoch
    };
    fail(&mut h);
    h.project(ProjectCmd::Refresh);
    h.advance(Duration::from_secs(29));
    assert!(!requested(&mut h));
    h.advance(Duration::from_secs(1));
    assert!(requested(&mut h));
    let epoch = fail(&mut h);
    h.desktop.model.server(epoch).expect("server").generation += 1;
    h.project(ProjectCmd::Refresh);
    assert!(requested(&mut h));
}

#[test]
fn worktree_switching_restores_tabs_and_hidden_children_survive() {
    let remote = ServerId::new();
    let (mut catalog, parent) = remote_catalog();
    let mut child = ProjectDescriptor::new(ServerPath::from("/home/dev/review"), []);
    child.parent_id = Some(parent);
    child.kind = Some(muxy_protocol::ProjectKind::Worktree);
    let branch = child.id;
    catalog.projects.push(child);
    let mut state = empty();
    state.apply_catalog(remote, &catalog).expect("catalog");
    let primary = state.open_terminal_tab(parent).expect("primary");
    let review = state.open_terminal_tab(branch).expect("review");
    let local = state.add_project(LOCAL, directory()).expect("local");
    state.open_terminal_tab(local).expect("local");
    let mut fake = remote_boot(state, vec![entry(remote)]);
    fake.boot.settings.appearance.sidebar_header_visible = true;
    let mut h = show(fake, false, true);
    let key = |id| format!("project-{id}-true");
    let heading = format!("server-{LOCAL}");
    assert!(h.rt.find(&heading).is_some());
    h.post(Msg::Sidebar(Action::Focus(Some(local))));
    wait(&mut h, 300);
    assert!(h.rt.find(&heading).is_none());
    assert!(h.rt.find(&format!("project-{parent}-false")).is_none());
    h.post(Msg::Sidebar(Action::Focus(None)));
    wait(&mut h, 300);
    h.click("workspace-filter");
    wait(&mut h, 100);
    assert!(h.rt.state.model.sidebar.menu.is_open());
    input::tap(&mut h, rune::Key::Escape, rune::Mods::NONE);
    wait(&mut h, 300);
    h.click(&format!("project-{parent}-false"));
    wait(&mut h, 300);
    h.click(&key(branch));
    wait(&mut h, 100);
    let tab = |h: &Headless| h.rt.state.model.main_tab().map(|t| t.id);
    assert_eq!(tab(&h), Some(review));
    for action in [
        ShortcutId::PreviousProject,
        ShortcutId::NextProject,
        ShortcutId::PROJECTS[0],
        ShortcutId::PROJECTS[1],
    ] {
        assert!(h.rt.dispatch_action(action.name()));
        wait(&mut h, 100);
        if matches!(action, ShortcutId::PreviousProject) || action == ShortcutId::PROJECTS[0] {
            assert_eq!(h.rt.state.model.state.current_project_id(), Some(local));
        } else {
            assert_eq!(tab(&h), Some(review));
        }
    }
    h.post(Msg::Sidebar(Action::Worktrees(parent)));
    wait(&mut h, 300);
    assert_eq!(tab(&h), Some(primary));
    assert!(h.rt.find(&key(branch)).is_none());
    h.post(Msg::Sidebar(Action::Worktrees(parent)));
    h.post(Msg::Sidebar(Action::Expand(parent)));
    wait(&mut h, 300);
    assert!(h.rt.find(&key(branch)).is_some());
    for id in [branch, parent] {
        h.rt.state
            .model
            .state
            .set_remote_project_status(id, muxy_app_core::ProjectStatus::Missing)
            .expect("missing");
        h.post(Msg::Sidebar(Action::Sort(ProjectOrder::Name)));
        wait(&mut h, 100);
        let tree = h.rt.accessibility_tree();
        let row = format!("project-{id}-{}", id == branch);
        let description = tree
            .nodes
            .iter()
            .find(|(_, n)| n.author_id() == Some(&row))
            .and_then(|(_, n)| n.description())
            .expect("state");
        assert!(description.contains("box") && description.contains("missing"));
    }
    h.post(Msg::Sidebar(Action::Server(remote)));
    wait(&mut h, 300);
    assert!(h.rt.find(&heading).is_none());
    assert_eq!(h.rt.state.model.state.current_project_id(), Some(local));
}

#[test]
fn peek_stays_up_during_a_drag_and_closes_after_release() {
    let (state, first, ..) = two_projects();
    let mut h = show(stub_boot(state), true, true);
    h.rt.pointer_move(5.0, 100.0);
    wait(&mut h, 120);
    wait(&mut h, 350);
    let (x, y) =
        h.rt.find(&format!("project-{first}-false"))
            .expect("project");
    h.rt.pointer_move(x, y);
    h.rt.pointer_down(x, y);
    h.rt.pointer_move(550.0, 200.0);
    wait(&mut h, 900);
    assert!(open(&h));
    h.rt.pointer_up(550.0, 200.0);
    wait(&mut h, 500);
    assert!(!open(&h));
}

#[test]
fn collapsed_project_reports_failed_background_work() {
    use muxy_protocol::{ProgressState, SessionProgress, TerminalProgress};
    let (mut h, ..) = attached_split();
    let key = format!("project-{}-false", h.current().id);
    h.event(
        LOCAL,
        ClientEvent::Progress {
            session: session(42),
            progress: SessionProgress {
                completed: 0,
                progress: Some(TerminalProgress {
                    state: ProgressState::Error,
                    percent: None,
                }),
            },
        },
    );
    let mut h = h.into_headless((900.0, 600.0), rune::Env::default());
    wait(&mut h, 100);
    let tree = h.rt.accessibility_tree();
    let description = tree
        .nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some(&key))
        .and_then(|(_, n)| n.description())
        .expect("accessible progress");
    assert!(description.contains("error"));
}

#[test]
fn hints_follow_rebindings_release_and_focus_loss() {
    use rune::{Mods, PhysicalInput::Modifiers};
    let tab = ShortcutId::TABS[0];
    let project = ShortcutId::PROJECTS[0];
    let mut fake = stub_boot(terminal().0);
    let keys = &mut fake.boot.settings.keymap;
    *keys = keys
        .with_binding(tab.name(), Some("ctrl-alt-y".parse().expect("chord")))
        .expect("rebind");
    let mut h = show(fake, false, true);
    let held = crate::commands::keymap::menu_shortcut("ctrl-alt-y")
        .expect("binding")
        .modifiers();
    h.rt.physical_input(Modifiers(held));
    wait(&mut h, 400);
    assert_eq!(h.rt.state.model.hint(tab), None);
    wait(&mut h, 120);
    assert_eq!(h.rt.state.model.hint(tab).as_deref(), Some("Y"));
    h.rt.physical_input(Modifiers(input::shortcut(project)));
    wait(&mut h, 0);
    assert!(h.rt.state.model.hint(project).is_some());
    assert_eq!(h.rt.state.model.hint(tab), None);
    h.rt.physical_input(Modifiers(Mods::NONE));
    wait(&mut h, 0);
    assert_eq!(h.rt.state.model.hint(project), None);
    h.rt.physical_input(Modifiers(held));
    wait(&mut h, 100);
    h.rt.window_focus(false);
    wait(&mut h, 600);
    assert_eq!(h.rt.state.model.hint(tab), None);
}

#[test]
fn hover_help_tracks_the_current_binding_and_renamed_collapsed_project() {
    let (state, id, _, _, pane) = two_projects();
    let mut fake = stub_boot(state);
    fake.boot.settings.appearance.pane_headers = true;
    let keys = &mut fake.boot.settings.keymap;
    *keys = keys
        .with_binding(
            ShortcutId::FloatPane.name(),
            Some("ctrl-alt-f9".parse().expect("key")),
        )
        .expect("binding");
    let mut h = show(fake, false, true);
    let hover = |h: &mut Headless, key: &str| {
        h.rt.pointer_leave();
        wait(h, 100);
        let (x, y) = h.rt.find(key).expect("control");
        h.rt.pointer_move(x, y);
        wait(h, 800);
        h.rt.help_tooltip()
            .map(|(text, _)| text.to_ascii_lowercase())
    };
    assert!(hover(&mut h, &format!("header-float-{pane}")).is_some_and(|s| s.contains("f9")));
    let key = format!("project-{id}-false");
    assert!(hover(&mut h, &key).is_none());
    chrome::command(&mut h, ShortcutId::ToggleSidebar);
    h.post(Msg::Project(
        Win::Main,
        ProjectCmd::Edit(id, ProjectPatch::Name("orchard".into())),
    ));
    wait(&mut h, 400);
    assert_eq!(hover(&mut h, &key).as_deref(), Some("orchard"));
}
