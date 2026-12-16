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
