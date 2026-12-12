use muxy_app_core::{TabCloseScope, TabId};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

#[test]
fn bulk_close_targets_follow_project_order_and_skip_pinned_tabs() -> Result {
    let (mut state, project) = crate::state_with_project()?;
    let first = state.open_terminal_tab(project)?;
    let second = state.open_terminal_tab(project)?;
    let third = state.open_terminal_tab(project)?;
    let fourth = state.open_terminal_tab(project)?;
    state.toggle_tab_pin(first)?;
    assert_eq!(
        state.projects()[0].closable_tabs(third, TabCloseScope::Other),
        [second, fourth]
    );
    assert_eq!(
        state.projects()[0].closable_tabs(third, TabCloseScope::Left),
        [second]
    );
    assert_eq!(
        state.projects()[0].closable_tabs(third, TabCloseScope::Right),
        [fourth]
    );
    assert!(
        state.projects()[0]
            .closable_tabs(first, TabCloseScope::Left)
            .is_empty()
    );
    assert!(
        state.projects()[0]
            .closable_tabs(TabId::new(), TabCloseScope::Other)
            .is_empty()
    );
    Ok(())
}
