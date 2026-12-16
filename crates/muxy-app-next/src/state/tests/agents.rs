use super::*;
use input::{shortcut, tap};
use muxy_core::shortcuts::ShortcutId::*;
use muxy_protocol::{
    ActivitySnapshot, AgentActivity, AgentProvider::Codex, AgentState::*, AgentTab,
};
use rune::{Env, Key, Mods};

#[test]
fn agent_keys_follow_urgency_and_switch_the_correct_terminal() {
    let (mut h, left, _) = attached_split();
    let project = h.current().id;
    let agents = [(42, Blocked), (43, Idle)].map(|(id, state)| AgentActivity {
        session: session(id),
        project,
        provider: Codex,
        state,
        title: None,
    });
    let hidden = AgentTab {
        id: "work".into(),
        project,
        provider: Codex,
        title: "feature".into(),
        state: Working,
        shown_by: None,
        index: Some(2),
        hosts: vec![session(42)],
        switch: Some(vec![7]),
        resume: None,
    };
    h.local(Update::Activity(Ok(ActivitySnapshot {
        agents: agents.into(),
        tabs: vec![hidden],
        ..Default::default()
    })));
    let a = &mut h.desktop.model.settings.appearance;
    a.agents_panel_grouping = muxy_app_core::settings::AgentsPanelGrouping::Worktrees;
    assert_eq!(h.desktop.model.agent_rows()[0].counts, [1, 1, 0, 1]);
    h.desktop.model.settings.appearance.agents_panel_grouping =
        muxy_app_core::settings::AgentsPanelGrouping::Agents;
    let mut h = h.into_headless((900., 600.), Env::default());
    h.rt.window_focus(true);
    h.frame(Duration::ZERO);
    let toggle = |h: &mut _| tap(h, Key::Command('a'), shortcut(ToggleAgentsPanel));
    toggle(&mut h);
    assert!(h.rt.state.model.agents.popup);
    tap(&mut h, Key::Escape, Mods::NONE);
    assert!(
        !h.rt.state.model.agents.popup && h.rt.state.model.settings.appearance.agents_panel_visible
    );
    toggle(&mut h);
    tap(&mut h, Key::Up, Mods::NONE);
    tap(&mut h, Key::Enter, Mods::NONE);
    assert_eq!(active(&h.rt.state.model.state), left);
    assert!(
        h.requests.borrow()[&LOCAL]
            .try_iter()
            .any(|(_, w)| matches!(w,Work::Input(ChannelId(1),bytes) if bytes==[7]))
    );
    assert!(h.rt.active_key_context().has_tag("TerminalPane"));
    toggle(&mut h);
    toggle(&mut h);
    assert!(!h.rt.state.model.settings.appearance.agents_panel_visible);
}

#[test]
fn session_batches_preserve_keyboard_choice_and_never_publish_after_close() -> std::io::Result<()> {
    use muxy_app_core::agent_sessions::{Catalog, Roots, Session};
    let mut h = input::focused();
    let home = tempfile::tempdir()?;
    let logs = home.path().join(".claude/projects/demo");
    std::fs::create_dir_all(&logs)?;
    let directory = &h.rt.state.model.state.current_project().unwrap().directory;
    for id in 0..12 {
        let json = serde_json::json!({"type":"user","sessionId":format!("s-{id}"),"cwd":directory,"message":{"content":"review notes"}});
        let mut file = std::fs::File::create(logs.join(format!("{id}.jsonl")))?;
        std::io::Write::write_all(&mut file, format!("{json}\n").as_bytes())?;
        file.set_len(1 << 20)?;
    }
    h.rt.state.model.agents.saved.roots = Some(Roots::from_home(home.path()));
    tap(&mut h, Key::Command('s'), shortcut(ToggleAgentSessions));
    assert_eq!(h.rt.state.model.agents.saved.listing.sessions.len(), 12);
    tap(&mut h, Key::Tab, Mods::NONE);
    assert!(h.rt.state.model.agents.saved.menu.is_open());
    tap(&mut h, Key::Enter, Mods::NONE);
    assert!(h.rt.state.model.agents.saved.picker.active().is_none());
    tap(&mut h, Key::Enter, Mods::NONE);
    assert!(h.rt.state.model.agents.saved.picker.active().is_some());
    tap(&mut h, Key::Escape, Mods::NONE);
    h.rt.ime(rune::Ime::Commit("review".into()));
    tap(&mut h, Key::Escape, Mods::NONE);
    assert_eq!(h.rt.state.model.agents.saved.picker.query(), "");
    tap(&mut h, Key::Escape, Mods::NONE);
    assert!(h.rt.active_key_context().has_tag("TerminalPane"));
    h.click("agent-session-query");
    h.rt.ime(rune::Ime::Commit("review".into()));
    tap(&mut h, Key::Down, Mods::NONE);
    let history = &h.rt.state.model.agents.saved;
    assert_eq!(history.picker.query(), "review");
    let scope = history.scope.clone().unwrap();
    let mut listing = history.listing.clone();
    let command = listing.sessions[1].resume_command();
    listing.sessions.reverse();
    let result = || {
        let scan = (scope.clone(), Catalog::default(), listing.clone());
        Msg::History(Box::new(scan))
    };
    h.post(result());
    tap(&mut h, Key::Enter, Mods::NONE);
    let state = &h.rt.state.model.state;
    assert_eq!(state.startup_command(active(state)), command.as_deref());
    h.click("sessions-close");
    h.post(result());
    h.frame(Duration::ZERO);
    let history = &h.rt.state.model.agents.saved;
    assert_eq!(history.listing.sessions, [] as [Session; 0]);
    Ok(())
}

#[test]
fn the_dock_replaces_live_agents_but_preserves_a_detached_panel() {
    let mut h = input::focused();
    tap(&mut h, Key::Command('a'), shortcut(ToggleAgentsPanel));
    h.click("agents-panel-move");
    h.click("toggle-agent-sessions");
    let a = &h.rt.state.model.settings.appearance;
    assert!(!a.agents_panel_visible && a.agent_sessions_visible);
    h.click("bottom");
    h.click("pop-out");
    tap(&mut h, Key::Command('a'), shortcut(ToggleAgentsPanel));
    let a = &h.rt.state.model.settings.appearance;
    assert!(a.agents_panel_visible && a.agent_sessions_detached && a.agent_sessions_visible);
    h.click("redock");
    let a = &h.rt.state.model.settings.appearance;
    assert!(!a.agents_panel_visible && !a.agent_sessions_detached && a.agent_sessions_visible);
    h.click("float");
    h.rt.pointer_down(300., 110.);
    h.rt.pointer_up(300., 110.);
    h.frame(Duration::ZERO);
    assert!(!h.rt.state.model.settings.appearance.agent_sessions_visible);
}
