use super::*;
use crate::state::activity::Badge;
use muxy_protocol::{
    ActivityEvent, ActivityKind, ActivitySnapshot, AgentActivity, AgentProvider, AgentState,
    ProgressState, SessionProgress, TerminalProgress,
};

#[test]
fn waiting_overrides_progress_and_only_focused_events_are_acknowledged() {
    let (mut h, _, right) = attached_split();
    let project = h.current().id;
    let badge = |h: &Harness| h.desktop.model.badge(&h.current().tabs[0].panes);
    h.desktop.model.terminal.options.output_scroll_animation = false;
    h.local(Update::Activity(Ok(ActivitySnapshot::default())));
    h.event(LOCAL, ClientEvent::ActivityChanged { revision: 2 });
    assert!(sent!(h, Work::ReadActivity));
    h.event(
        LOCAL,
        ClientEvent::Progress {
            session: session(42),
            progress: SessionProgress {
                completed: 0,
                progress: Some(TerminalProgress {
                    state: ProgressState::Error,
                    percent: Some(31),
                }),
            },
        },
    );
    assert_eq!(badge(&h), Badge::Error(31));
    let agent = |id, state| AgentActivity {
        session: session(id),
        project,
        provider: AgentProvider::Codex,
        state,
        title: None,
    };
    let mut snapshot = ActivitySnapshot {
        revision: 2,
        agents: vec![
            agent(42, AgentState::Working),
            agent(43, AgentState::Blocked),
        ],
        ..ActivitySnapshot::default()
    };
    h.local(Update::Activity(Ok(snapshot.clone())));
    assert_eq!(badge(&h), Badge::Waiting);
    h.event(
        LOCAL,
        ClientEvent::Progress {
            session: session(42),
            progress: SessionProgress::default(),
        },
    );
    snapshot.agents.pop();
    h.local(Update::Activity(Ok(snapshot.clone())));
    assert_eq!(badge(&h), Badge::Running(None));
    h.send(Msg::Window(Win::Main, WindowCmd::Activate(true)));
    snapshot.agents[0].state = AgentState::Idle;
    snapshot.events.push(ActivityEvent {
        id: 8,
        session: session(42),
        project,
        provider: AgentProvider::Codex,
        kind: ActivityKind::Completed,
        timestamp: 0,
        read: false,
    });
    h.local(Update::Activity(Ok(snapshot)));
    assert_eq!(badge(&h), Badge::Done);
    assert_eq!(h.active(), right);
    assert!(!sent!(h, Work::AcknowledgeActivity(_)));
    h.tab(TabCmd::Focus(h.current().tabs[0].panes[0].id));
    assert!(sent!(h, Work::AcknowledgeActivity(ids) if ids == [8]));
    h.local(Update::ActivityAcknowledged {
        ids: vec![8],
        result: Ok(()),
    });
    assert_eq!(badge(&h), Badge::None);
}

#[test]
fn reset_after_reconnect_clears_only_names_the_server_accepted() {
    let (mut s, _, _) = split();
    let project = s.current_project_id().expect("home");
    let tab = s.current_project().expect("home").tabs[0].id;
    s.open_terminal_tab(project).expect("other");
    let other = active(&s);
    bind(&mut s, other, 44);
    let mut h = ready(s, &[42, 43, 44]);
    let names = |h: &mut Harness| {
        h.sent(LOCAL)
            .filter_map(|w| match w {
                Work::SessionName {
                    session,
                    name,
                    replacing,
                } => Some((session, name, replacing)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let reconnect = |h: &mut Harness| {
        h.reconnect();
        h.identify((42..=44).map(|id| info(project, id)).collect());
    };
    assert!(names(&mut h).is_empty());
    let name = Some("API server".to_owned());
    h.tab(TabCmd::Title(tab, name.clone()));
    let asked = names(&mut h);
    assert_eq!(asked, [42, 43].map(|id| (session(id), name.clone(), None)));
    assert!(h.saved().given_session_names(LOCAL).is_empty());
    h.local(Update::SessionNamed {
        session: session(42),
        name: name.clone(),
        result: Ok(()),
    });
    h.tab(TabCmd::Title(tab, name.clone()));
    assert!(names(&mut h).is_empty());
    reconnect(&mut h);
    assert_eq!(names(&mut h), asked);
    h.event(LOCAL, ClientEvent::Disconnected);
    h.tab(TabCmd::Title(tab, None));
    assert!(names(&mut h).is_empty());
    assert_eq!(
        h.saved().given_session_names(LOCAL).get(&session(42)),
        name.as_ref()
    );
    let clear = [(session(42), None, name)];
    for result in [Err(ClientError::Disconnected), Ok(())] {
        reconnect(&mut h);
        assert_eq!(names(&mut h), clear);
        h.local(Update::SessionNamed {
            session: session(42),
            name: None,
            result,
        });
        h.tab(TabCmd::Title(tab, None));
        assert!(names(&mut h).is_empty());
    }
    assert!(h.saved().given_session_names(LOCAL).is_empty());
}
