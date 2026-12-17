use super::input::{self, shortcut, tap};
use super::*;
use crate::test_support::Headless;
use muxy_app_core::{Layout, settings::CustomCommand};
use muxy_core::shortcuts::ShortcutId as Id;
use rune::{Env, Key, KeyEvent, Mods};

fn window(state: AppState) -> Headless {
    let mut h = Harness::new(stub_boot(state)).into_headless((900.0, 600.0), Env::default());
    h.rt.window_focus(true);
    h.frame(Duration::ZERO);
    h
}

fn enter(h: &mut Headless, query: &str) {
    h.rt.paste(query);
    h.frame(Duration::ZERO);
    tap(h, Key::Enter, Mods::NONE);
}

pub(super) fn run(h: &mut Headless, query: &str) {
    tap(h, Key::Command('p'), shortcut(Id::ToggleCommandPalette));
    assert!(h.rt.active_key_context().has_tag("Picker"));
    enter(h, query);
}

#[test]
fn palette_ranks_and_targets_the_active_split_and_blocks_disabled_commands() {
    let mut h = input::focused();
    let first = active(&h.rt.state.model.state);
    run(&mut h, "right SPLIT");
    let second = active(&h.rt.state.model.state);
    assert_ne!(first, second);
    let ratio = |h: &Headless| {
        match h.rt.state.model.main_tab().expect("tab").layout {
            Layout::Split { ratio, .. } => Some(ratio),
            Layout::Leaf(_) => None,
        }
        .expect("expected a split")
    };
    let initial = ratio(&h);
    run(&mut h, "divider left");
    assert!(ratio(&h) < initial);
    run(&mut h, "resize pane right");
    assert!((ratio(&h) - initial).abs() < 1e-4);
    for (query, expected) in [("focus next pane", first), ("focus previous pane", second)] {
        run(&mut h, query);
        assert_eq!(active(&h.rt.state.model.state), expected);
    }
    run(&mut h, "zoom");
    assert_eq!(
        h.rt.state.model.main_tab().expect("tab").zoomed,
        Some(second)
    );
    run(&mut h, "resize pane left");
    assert!(h.rt.active_key_context().has_tag("Picker"));
    assert!((ratio(&h) - initial).abs() < 1e-4);
    tap(&mut h, Key::Escape, Mods::NONE);
    assert!(h.rt.active_key_context().has_tag("TerminalPane"));
    assert!(
        !h.requests.borrow()[&LOCAL]
            .try_iter()
            .any(|(_, work)| match work {
                Work::TerminalInput(_, muxy_protocol::TerminalInput::Focus(_)) => false,
                Work::Input(..) | Work::TerminalInput(..) => true,
                _ => false,
            })
    );
    run(&mut h, "move pane to new tab");
    let state = &h.rt.state.model.state;
    assert_ne!(state.pane_tab(first), state.pane_tab(second));
    assert_eq!(active(state), second);
}

#[test]
fn project_shortcut_toggles_and_nested_escape_preserves_the_search() {
    let (mut state, a, b, _, _) = two_projects();
    let directory = state
        .project(a)
        .expect("first")
        .directory
        .to_string_lossy()
        .into_owned();
    state.rename_project(a, "another").expect("rename");
    let space = state.create_workspace("studio").expect("workspace");
    let mut h = window(state);
    for open in [true, false] {
        tap(&mut h, Key::Command('p'), shortcut(Id::SwitchProject));
        assert_eq!(h.rt.active_key_context().has_tag("Picker"), open);
    }
    run(&mut h, "switch project");
    tap(&mut h, Key::Escape, Mods::NONE);
    assert!(h.rt.active_key_context().has_tag("Picker"));
    assert_eq!(h.rt.state.model.state.current_project_id(), Some(b));
    tap(&mut h, Key::Enter, Mods::NONE);
    enter(&mut h, &directory);
    assert_eq!(h.rt.state.model.state.current_project_id(), Some(a));
    run(&mut h, "switch workspace");
    enter(&mut h, "studio");
    assert_eq!(
        h.rt.state.model.state.active_workspace().map(|w| w.id),
        Some(space)
    );
    run(&mut h, "switch workspace");
    enter(&mut h, "all projects");
    assert!(h.rt.state.model.state.active_workspace().is_none());
    tap(
        &mut h,
        Key::Command('p'),
        shortcut(Id::ToggleCommandPalette),
    );
    tap(&mut h, Key::Command('p'), shortcut(Id::SwitchProject));
    let name =
        h.rt.state
            .model
            .state
            .project(b)
            .expect("second")
            .name
            .clone();
    enter(&mut h, &name);
    assert_eq!(h.rt.state.model.state.current_project_id(), Some(b));
}

#[test]
fn palette_uses_the_active_tab_and_project_and_respects_pins() {
    let (state, first) = terminal();
    let mut h = window(state);
    run(&mut h, "new tab");
    let second = active(&h.rt.state.model.state);
    assert_ne!(first, second);
    run(&mut h, "move tab left");
    let order = |h: &Headless| {
        h.rt.state
            .model
            .state
            .current_project()
            .expect("project")
            .tabs
            .iter()
            .map(|tab| tab.id)
            .collect::<Vec<_>>()
    };
    let state = &h.rt.state.model.state;
    let expected = [second, first].map(|p| state.pane_tab(p).expect("tab"));
    assert_eq!(order(&h), expected);
    run(&mut h, "toggle tab pin");
    run(&mut h, "move tab right");
    assert!(h.rt.active_key_context().has_tag("Picker"));
    tap(&mut h, Key::Escape, Mods::NONE);
    assert_eq!(order(&h), expected);
    run(&mut h, "rename tab");
    tap(&mut h, Key::Command('a'), Mods::CMD);
    enter(&mut h, "logs");
    assert_eq!(
        h.rt.state
            .model
            .main_tab()
            .expect("active")
            .custom_title
            .as_deref(),
        Some("logs")
    );
    run(&mut h, "reset tab title");
    assert!(
        h.rt.state
            .model
            .main_tab()
            .expect("active")
            .custom_title
            .is_none()
    );
    run(&mut h, "copy project path");
    let copied = h.rt.take_copy_request();
    let path = &h
        .rt
        .state
        .model
        .state
        .current_project()
        .expect("project")
        .directory;
    assert_eq!(copied.as_deref(), Some(path.to_string_lossy().as_ref()));
    let old = h.rt.state.model.settings.appearance.status_bar_visible;
    run(&mut h, "toggle status bar");
    assert_ne!(h.rt.state.model.settings.appearance.status_bar_visible, old);
    let buttons = h.rt.state.model.settings.appearance.top_bar_buttons_visible;
    run(&mut h, "toggle top bar buttons");
    assert_ne!(
        h.rt.state.model.settings.appearance.top_bar_buttons_visible,
        buttons
    );
    let path = h.rt.state.runner.state_path.with_file_name("settings.toml");
    let saved = muxy_app_core::settings::Settings::load(&path).expect("top bar choice");
    assert_ne!(saved.appearance.top_bar_buttons_visible, buttons);
}

#[test]
fn palette_tracks_rebindings_and_the_active_pane_kind() {
    use crate::state::command_palette::commands;
    use muxy_app_core::browser::BrowserPane;

    let (state, _) = terminal();
    let mut h = Harness::new(stub_boot(state));
    let s = &mut h.desktop.model;
    let chord = "ctrl-alt-y".parse().expect("chord");
    s.settings.keymap = s
        .settings
        .keymap
        .with_binding(Id::SwitchProject.name(), Some(chord))
        .expect("rebind");
    s.settings.browser.enabled = true;
    let mut rows = commands(s, Win::Main);
    let find = |rows: &mut Vec<muxy_ui_next::PickerRow>, id: Id| {
        let i = rows
            .iter()
            .position(|r| r.id == id.name())
            .expect("command");
        rows.swap_remove(i)
    };
    let switch = find(&mut rows, Id::SwitchProject);
    assert_eq!(
        switch.shortcut.as_deref(),
        s.settings
            .keymap
            .chord(Id::SwitchProject)
            .map(muxy_app_core::settings::KeyChord::as_str)
    );
    let browser = [
        Id::BrowserReload,
        Id::BrowserFocusAddress,
        Id::BrowserOpenExternally,
    ];
    let project = s.state.current_project_id().expect("project");
    s.state
        .open_browser(project, BrowserPane::new(None, None), true)
        .expect("browser");
    let mut web = commands(s, Win::Main);
    for id in [
        Id::ClearScreen,
        Id::SelectAll,
        Id::ScrollToTop,
        Id::ResetFontSize,
        Id::FloatPane,
    ] {
        assert!(!find(&mut rows, id).disabled);
        assert!(find(&mut web, id).disabled);
    }
    for id in browser {
        if cfg!(windows) {
            assert!(web.iter().all(|row| row.id != id.name()));
        } else {
            assert!(find(&mut rows, id).disabled);
            assert!(!find(&mut web, id).disabled);
        }
    }
}

#[test]
fn custom_commands_match_the_script_and_launch_once() {
    let (state, first) = terminal();
    let mut h = window(state);
    let custom = CustomCommand::new("Build".into(), "echo cargo-release".into());
    h.rt.state.model.settings.commands.push(custom.clone());
    run(&mut h, "release custom");
    let state = &h.rt.state.model.state;
    assert_ne!(active(state), first);
    assert_eq!(state.current_project().expect("project").tabs.len(), 2);
    assert_eq!(
        state.startup_command(active(state)),
        Some(custom.command.as_str())
    );
}

#[test]
fn floating_and_detached_palettes_keep_their_own_target() {
    let mut h = input::focused();
    let pane = active(&h.rt.state.model.state);
    run(&mut h, "float pane");
    assert_eq!(h.rt.state.model.active(Win::Main), Some(pane));
    assert!(
        h.rt.state
            .model
            .command_tab(Win::Main)
            .expect("float")
            .floating()
    );
    run(&mut h, "dock floating");
    assert_eq!(active(&h.rt.state.model.state), pane);
    run(&mut h, "move tab to new window");
    let id = h.rt.state.model.state.pane_window(pane).expect("detached");
    h.rt.with_window(&id.to_string(), |w| {
        w.window_focus(true);
        w.frame(0.0);
        w.frame(0.0);
        assert!(w.active_key_context().has_tag("WorkspaceTabs"));
        let event = KeyEvent {
            key: Key::Command('p'),
            mods: shortcut(Id::ToggleCommandPalette),
        };
        w.key(event.clone());
        w.frame(0.0);
        w.key_up(event);
        w.frame(0.0);
        assert!(w.active_key_context().has_tag("Picker"));
        w.paste("move tab to main window");
        w.frame(0.0);
        assert!(
            w.state
                .model
                .command_tab(Win::Tab(id))
                .expect("window tab")
                .detached()
        );
        assert!(w.active_key_context().has_tag("Picker"));
        w.key(Key::Enter.into());
        w.frame(0.0);
    })
    .expect("shared window");
    h.frame(Duration::ZERO);
    assert_eq!(h.rt.state.model.active(Win::Main), Some(pane));
    assert!(h.rt.state.model.state.pane_window(pane).is_none());
}

#[cfg(unix)]
#[test]
#[ignore = "Needs a private MUXY_DIR with server.sock, zsh and a test-shell marker"]
fn live_palette_copies_only_output_and_ends_every_session()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    type App = rune::Runtime<crate::desktop::Desktop>;
    fn wait(rt: &mut App, condition: impl Fn(&mut App) -> bool) -> Result<(), &'static str> {
        for _ in 0..500 {
            rt.frame(0.01);
            if condition(rt) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Err("timed out")
    }
    fn press(rt: &mut App, event: KeyEvent) {
        rt.key(event.clone());
        rt.frame(0.0);
        rt.key_up(event);
        rt.frame(0.0);
    }
    fn submit(rt: &mut App, text: &str) {
        rt.paste(text);
        rt.frame(0.0);
        press(rt, Key::Enter.into());
    }
    let chord = |id, key| KeyEvent {
        key: Key::Command(key),
        mods: shortcut(id),
    };
    let (mut rt, first) = input::live_shell()?;
    wait(&mut rt, |rt| rt.state.model.live_grid(first).is_some())?;
    press(&mut rt, chord(Id::NewTab, 't'));
    let pane = active(&rt.state.model.state);
    assert_ne!(pane, first);
    let contains = |rt: &App, text: &str| {
        rt.state
            .model
            .live_grid(pane)
            .is_some_and(|grid| (0..grid.rows.len()).any(|i| grid.row_text(i).trim() == text))
    };
    wait(&mut rt, |rt| rt.state.model.live_grid(pane).is_some())?;
    submit(&mut rt, "echo first-$((1+1))");
    wait(&mut rt, |rt| contains(rt, "first-2")).expect("first command");
    submit(&mut rt, "seq 101 160");
    wait(&mut rt, |rt| contains(rt, "160")).expect("sequence");
    press(&mut rt, chord(Id::ToggleCommandPalette, 'p'));
    submit(&mut rt, "select command output");
    wait(&mut rt, |rt| {
        rt.state.model.pane_runtime[&pane].selected_text().is_some()
    })
    .expect("output selection");
    press(&mut rt, chord(Id::Copy, 'c'));
    let text = rt.take_copy_request().ok_or("clipboard")?;
    let expected = (101..=160)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(&*text, expected);
    press(&mut rt, chord(Id::SplitRight, 'd'));
    wait(&mut rt, |rt| {
        rt.state.model.state.session_references(LOCAL).len() == 3
    })
    .expect("split session");
    press(&mut rt, chord(Id::ToggleCommandPalette, 'p'));
    submit(&mut rt, "end all sessions");
    wait(&mut rt, |rt| {
        rt.take_shell_request() == Some(rune::Shell::Quit)
    })
    .expect("quit requested");
    assert_eq!(rt.state.model.state.session_references(LOCAL), []);
    Ok(())
}

#[test]
fn side_buttons_and_palette_share_empty_project_float_and_agent_history() {
    use muxy_protocol::{ActivitySnapshot, AgentActivity, AgentProvider, AgentState};
    use rune::PointerButton::{Back, Forward};
    let (mut s, there, here, agent, pane) = two_projects();
    bind(&mut s, agent, 42);
    s.open_terminal_tab(there).expect("other tab");
    let empty = s.add_project(LOCAL, directory()).expect("empty");
    s.select_project(here).expect("select");
    acknowledge(&mut s);
    let mut h = Harness::new(stub_boot(s));
    h.identify(vec![info(there, 42)]);
    h.local(Update::Activity(Ok(ActivitySnapshot {
        agents: vec![AgentActivity {
            session: session(42),
            project: there,
            provider: AgentProvider::Codex,
            state: AgentState::Blocked,
            title: None,
        }],
        ..Default::default()
    })));
    let key = h.desktop.model.agent_rows()[0].key.clone();
    let mut h = h.into_headless((900., 600.), Env::default());
    h.rt.window_focus(true);
    h.frame(Duration::ZERO);
    let press = |h: &mut Headless, button| {
        h.rt.button_down(450., 300., button);
        h.rt.button_up(450., 300., button);
        h.frame(Duration::ZERO);
    };
    h.post(Msg::Agent(crate::state::agents::Action::Open(key)));
    h.frame(Duration::ZERO);
    assert_eq!(h.rt.state.model.active(Win::Main), Some(agent));
    press(&mut h, Back);
    assert_eq!(h.rt.state.model.active(Win::Main), Some(pane));
    run(&mut h, "navigate history forward");
    assert_eq!(h.rt.state.model.active(Win::Main), Some(agent));
    chrome::command(&mut h, Id::FloatPane);
    let float = h.rt.state.model.state.pane_window(agent).expect("float");
    h.post(Msg::Project(Win::Main, ProjectCmd::Select(empty)));
    h.frame(Duration::ZERO);
    assert_eq!(h.rt.state.model.active(Win::Main), None);
    press(&mut h, Back);
    assert_eq!(h.rt.state.model.surface(Win::Main), Win::Tab(float));
    tap(&mut h, Key::Text("x".into()), Mods::NONE);
    press(&mut h, Forward);
    assert_eq!(h.rt.state.model.state.current_project_id(), Some(empty));
    chrome::command(&mut h, Id::ToggleAgentsPanel);
    h.frame(Duration::from_millis(350));
    assert!(h.rt.state.model.agents.focused);
    tap(&mut h, Key::Escape, Mods::NONE);
    h.frame(Duration::from_millis(350));
    assert!(!h.rt.state.model.agents.focused);
    run(&mut h, "navigate history back");
    assert_eq!(h.rt.state.model.surface(Win::Main), Win::Tab(float));
}
