use muxy_app_core::Direction;
use muxy_protocol::{ActivitySnapshot, AgentActivity, AgentProvider, AgentState};
use muxy_ui::tabs::{Behind, PaneIcon};

use super::*;
use crate::views::tab_icon::{Place, behind, front};

fn agent(session: SessionId, project: ProjectId, state: AgentState) -> AgentActivity {
    AgentActivity {
        session,
        project,
        provider: AgentProvider::Claude,
        state,
        title: None,
    }
}

#[muxy_ui::test]
fn the_active_pane_is_in_front_and_three_panes_show_a_number(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let project = state.current_project_id().expect("project");
    state.open_terminal_tab(project).expect("tab");
    let first = first_project(&state).tabs[0].panes[0].id;
    let shell = state.split_pane(first, Direction::Right).expect("split");
    let session = SessionId::new(1).expect("session");
    state
        .set_pane_session(first, Some(session))
        .expect("session");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.receive_activity(
            ServerId::local(),
            Ok(ActivitySnapshot {
                agents: vec![agent(session, project, AgentState::Idle)],
                ..Default::default()
            }),
            cx,
        );
        let color = model.theme.fg;
        let layers = |model: &AppModel, cx: &runtime::App| {
            let tab = &first_project(&model.state).tabs[0];
            let (front, _) = front(tab, Place::Sidebar, color, model, cx);
            (front, behind(tab, color, model, cx))
        };
        assert!(matches!(
            layers(model, cx),
            (PaneIcon::Tinted(..), Some(Behind::Pane(PaneIcon::Logo(_))))
        ));
        model.focus_pane(first, cx);
        assert!(matches!(
            layers(model, cx),
            (PaneIcon::Logo(_), Some(Behind::Pane(PaneIcon::Tinted(..))))
        ));
        model.focus_pane(shell, cx);
        model.split_pane(Direction::Down, cx);
        assert!(matches!(
            layers(model, cx),
            (PaneIcon::Tinted(..), Some(Behind::Count(3, _)))
        ));
    });
}
