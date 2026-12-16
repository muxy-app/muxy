use muxy_app_core::settings::{CustomCommand, TerminalSettings};
use muxy_core::shortcuts::ShortcutId as Id;
use rune::{Env, Key, KeyEvent, Mods};

use super::*;
use crate::{commands::keymap::menu_shortcut, test_support::Headless};

fn press(h: &mut Headless, key: Key, mods: Mods) {
    h.key(KeyEvent { key, mods });
    h.frame(Duration::ZERO);
}

fn shortcut(h: &mut Headless, id: Id, key: char) {
    let mods = menu_shortcut(id.definition().keys[0])
        .expect("menu chord")
        .modifiers();
    press(h, Key::Command(key), mods);
}

#[test]
fn shortcuts_open_split_and_switch_once_in_the_app_root() {
    let (state, first) = terminal();
    let mut h = Harness::new(stub_boot(state)).into_headless((900.0, 600.0), Env::default());
    h.frame(Duration::ZERO);
    shortcut(&mut h, Id::NewTab, 't');
    assert_eq!(
        h.rt.state
            .model
            .state
            .current_project()
            .expect("project")
            .tabs
            .len(),
        2
    );
    let next = active(&h.rt.state.model.state);
    assert_ne!(first, next);
    shortcut(&mut h, Id::SplitRight, 'd');
    assert_eq!(h.rt.state.model.main_tab().expect("split").panes.len(), 2);
    assert_ne!(active(&h.rt.state.model.state), next);
    press(&mut h, Key::Tab, Mods::CTRL);
    assert_eq!(active(&h.rt.state.model.state), first);
}

#[test]
fn terminal_override_replaces_line_feed_but_cannot_steal_previous_project() {
    assert_eq!(terminal_writes(""), [b"\n"]);
    assert_eq!(terminal_writes("keybindings = ['clear']"), [b"\r"]);
    assert_eq!(
        terminal_writes("keybindings = ['shift+enter=unbind']"),
        [b"\r"]
    );
    assert_eq!(
        terminal_writes(
            r"keybindings = ['shift+enter=text:replacement', 'ctrl+left_bracket=text:\e']"
        ),
        [b"replacement"]
    );
}

fn terminal_writes(toml: &str) -> Vec<Vec<u8>> {
    let (mut state, first, second, _, pane) = two_projects();
    acknowledge(&mut state);
    bind(&mut state, pane, 42);
    let mut fake = stub_boot(state);
    let path = fake.profile.path().join("terminal.toml");
    std::fs::write(&path, toml).expect("fixture");
    fake.boot.terminal = TerminalSettings::load_native(&path).expect("terminal bindings");
    let mut h = Harness::new(fake);
    h.identify(vec![info(second, 42)]);
    h.session(viewport(pane));
    h.attached(LOCAL, pane, session(42), false);
    h.take_work(LOCAL);
    let mut h = h.into_headless((900.0, 600.0), Env::default());
    h.frame(Duration::ZERO);
    h.rt.window_focus(true);
    h.frame(Duration::ZERO);
    assert!(h.rt.active_key_context().has_tag("TerminalPane"));
    press(&mut h, Key::Enter, Mods::SHIFT);
    press(&mut h, Key::Command('['), Mods::CTRL);
    assert_eq!(h.rt.state.model.state.current_project_id(), Some(first));
    h.requests.borrow()[&LOCAL]
        .try_iter()
        .filter_map(|(_, work)| match work {
            Work::Input(_, bytes) => Some(bytes),
            Work::TerminalInput(..) => Some(Vec::new()),
            _ => None,
        })
        .collect()
}

#[test]
fn failed_command_saves_keep_the_original_layout_and_startup_command() {
    let (state, _) = terminal();
    let mut h = Harness::new(stub_boot(state.clone()));
    let chosen = directory();
    let open = || {
        TabCmd::Open(super::super::tabs::OpenTerminal {
            project: state.current_project_id().expect("project"),
            title: Some("Build".into()),
            directory: Some(chosen.clone()),
            command: Some("echo hi".into()),
        })
    };
    h.fail_next_save();
    h.tab(TabCmd::Split(h.active(), Right));
    assert_eq!(h.state(), &state);
    h.fail_next_save();
    h.tab(open());
    assert_eq!(h.state(), &state);
    h.tab(open());
    let mut saved = h.saved();
    let pane = h.active();
    assert_eq!(active(&saved), pane);
    assert_eq!(saved.startup_command(pane), Some("echo hi"));
    assert_eq!(
        saved.prepare_creation(pane, &directory()),
        ServerPath::from(chosen)
    );
}

#[test]
fn configured_command_shortcut_opens_a_tab_with_its_startup_command() {
    let (state, first) = terminal();
    let mut fake = stub_boot(state);
    let custom = CustomCommand::new("Build".into(), "echo hi".into());
    let settings = &mut fake.boot.settings;
    settings.keymap = settings
        .keymap
        .with_binding(
            &custom.shortcut_id(),
            Some("ctrl-alt-y".parse().expect("chord")),
        )
        .expect("binding");
    settings.commands.push(custom.clone());
    let mut h = Harness::new(fake).into_headless((900.0, 600.0), Env::default());
    h.frame(Duration::ZERO);
    press(&mut h, Key::Command('y'), Mods::CTRL | Mods::ALT);
    let state = &h.rt.state.model.state;
    assert_ne!(active(state), first);
    assert_eq!(
        state.startup_command(active(state)),
        Some(custom.command.as_str())
    );
}
