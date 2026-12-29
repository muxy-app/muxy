use super::*;
use crate::views::tab_sidebar::group_id;
use crate::views::terminal::pane::Screen;
use crate::views::workspace::{ShowProjectMenu, ShowTabMenu, ToggleCommandPalette};

fn menu_open(view: &Entity<AppModel>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |model, _| {
        matches!(model.overlay, Some(Overlay::Menu(_)))
    })
}

fn panes(view: &Entity<AppModel>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |model, _| {
        first_project(&model.state).tabs[0].panes.len()
    })
}

#[muxy_ui::test]
fn the_menu_key_opens_the_pane_menu_and_typing_and_end_run_its_items(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.run_until_parked();
    cx.simulate_keystrokes("menu");
    assert!(menu_open(&view, cx));
    cx.simulate_keystrokes("s p l i t space r enter");
    cx.run_until_parked();
    assert_eq!(panes(&view, cx), 2);

    cx.simulate_keystrokes("menu end space");
    cx.run_until_parked();
    assert!(!menu_open(&view, cx));
    assert_eq!(panes(&view, cx), 1);
}

#[muxy_ui::test]
fn commands_open_the_tab_and_project_menus_ready_for_the_keyboard(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let project = project_id(&state);
    for _ in 0..2 {
        state.open_terminal_tab(project).expect("tab");
    }
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    cx.run_until_parked();

    cx.dispatch_action(ToggleCommandPalette);
    cx.run_until_parked();
    cx.simulate_input("Show Tab Menu");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(menu_open(&view, cx));
    cx.simulate_keystrokes("c l o s e enter");
    cx.run_until_parked();
    view.read_with(cx, |model, _| {
        assert_eq!(first_project(&model.state).tabs.len(), 1);
    });

    cx.dispatch_action(ShowProjectMenu);
    cx.run_until_parked();
    assert!(view.read_with(cx, |model, _| model.menu_opened_from(&group_id(project))));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!menu_open(&view, cx));

    cx.dispatch_action(ShowTabMenu);
    cx.run_until_parked();
    assert!(menu_open(&view, cx));
}

#[muxy_ui::test]
fn the_keyboard_pane_menu_selects_the_same_command_output_as_the_shortcut(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let project = project_id(&state);
    state.open_terminal_tab(project).expect("tab");
    let pane = first_project(&state).tabs[0].panes[0].id;
    state
        .set_pane_session(pane, SessionId::new(71))
        .expect("session");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        attach(model, pane, attachment(), cx);
    });
    cx.run_until_parked();
    let terminal = view.read_with(cx, |model, _| {
        model.terminal(&pane).expect("terminal").view.clone()
    });
    terminal.update(cx, |pane, _| {
        let Some(Screen::Attached(_, terminal)) = &mut pane.grid else {
            panic!("attached");
        };
        terminal.grid.prompts = [0, 3].into();
        terminal.grid.cursor.row = 3;
        terminal.grid.rows[1] = terminal.grid.rows[0].clone();
        terminal.grid.history_fresh = true;
    });

    cx.simulate_keystrokes("menu s e l e c t space c enter");
    cx.run_until_parked();
    assert!(!menu_open(&view, cx));
    assert!(terminal.read_with(cx, |pane, _| pane.selection.is_some()));
}
