use super::*;
use crate::model::preferences::Change;
use muxy_app_core::settings::{CustomCommand, RunIn};
use muxy_core::capability::{Capability, Feature};
use muxy_core::shortcuts::ShortcutId;
use muxy_protocol::ChannelId;
use muxy_ui::runtime;

const TERMINAL: [ShortcutId; 10] = [
    ShortcutId::Find,
    ShortcutId::FindNext,
    ShortcutId::FindPrevious,
    ShortcutId::PreviousPrompt,
    ShortcutId::NextPrompt,
    ShortcutId::SelectCommandOutput,
    ShortcutId::ScrollToBottom,
    ShortcutId::IncreaseFontSize,
    ShortcutId::DecreaseFontSize,
    ShortcutId::DetachTerminal,
];
const PANE_FOCUS: [ShortcutId; 4] = [
    ShortcutId::FocusPaneLeft,
    ShortcutId::FocusPaneRight,
    ShortcutId::FocusPaneUp,
    ShortcutId::FocusPaneDown,
];
const APP: [ShortcutId; 6] = [
    ShortcutId::ExistingTerminals,
    ShortcutId::ToggleFullScreen,
    ShortcutId::Minimize,
    ShortcutId::Zoom,
    ShortcutId::Quit,
    ShortcutId::EndAllSessionsAndQuit,
];

fn listed(
    model: &mut AppModel,
    ids: &[ShortcutId],
    cx: &mut Context<AppModel>,
) -> Vec<Option<bool>> {
    let registry = model.command_registry(true, cx);
    ids.iter()
        .map(|id| {
            registry
                .command(id.name())
                .map(muxy_ui::command_palette::Command::is_disabled)
        })
        .collect()
}

#[muxy_ui::test]
fn the_palette_lists_the_commands_only_a_menu_bar_offered(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        assert_eq!(listed(model, &APP, cx), [Some(false); 6]);
        assert_eq!(listed(model, &TERMINAL, cx), [Some(true); 10]);
        assert_eq!(listed(model, &PANE_FOCUS, cx), [Some(true); 4]);

        model.new_tab(cx);
        assert_eq!(listed(model, &TERMINAL, cx), [Some(false); 10]);
        assert_eq!(listed(model, &PANE_FOCUS, cx), [Some(true); 4]);

        model.split_pane(Direction::Right, cx);
        assert_eq!(listed(model, &PANE_FOCUS, cx), [Some(false); 4]);
    });
}

#[muxy_ui::test]
fn the_palette_leaves_out_commands_this_build_cannot_run(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let install = ShortcutId::InstallCommandLineTool.name();
    view.update(cx, |model, cx| {
        for feature in [Feature::Updates, Feature::CommandLineTool] {
            model.capabilities.set(feature, Capability::Supported);
        }
        let registry = model.command_registry(true, cx);
        assert!(registry.command("check_for_updates").is_some());
        assert!(registry.command(install).is_some());

        for feature in [Feature::Updates, Feature::CommandLineTool] {
            model.capabilities.set(feature, Capability::Unsupported);
        }
        let registry = model.command_registry(true, cx);
        assert!(registry.command("check_for_updates").is_none());
        assert!(registry.command(install).is_none());
    });
}

#[muxy_ui::test]
fn palette_queries_still_run_the_commands_they_found_first(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.new_tab(cx);
        model.split_pane(Direction::Right, cx);
    });
    cx.simulate_keystrokes(ShortcutId::ToggleCommandPalette.definition().keys[0]);
    cx.simulate_input("zoom");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |model, _| {
        let tab = model.active_tab().and_then(|tab| model.tab(tab));
        assert!(tab.expect("tab").zoomed.is_some());
    });
}

#[muxy_ui::test]
fn the_empty_palette_offers_the_last_run_command_first(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.new_tab(cx);
        model.split_pane(Direction::Right, cx);
    });
    let zoomed = |model: &AppModel| {
        let tab = model.active_tab().and_then(|tab| model.tab(tab));
        tab.expect("tab").zoomed.is_some()
    };
    let palette = ShortcutId::ToggleCommandPalette.definition().keys[0];
    cx.simulate_keystrokes(palette);
    cx.simulate_input("zoom");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |model, _| assert!(zoomed(model)));
    cx.simulate_keystrokes(palette);
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |model, _| assert!(!zoomed(model)));
}

#[muxy_ui::test]
fn a_search_runs_its_first_match_rather_than_a_recent_one(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let palette = ShortcutId::ToggleCommandPalette.definition().keys[0];
    cx.simulate_keystrokes(palette);
    cx.simulate_input("toggle sidebar");
    cx.simulate_keystrokes("enter");
    let expanded = view.read_with(cx, |model, _| model.appearance.sidebar_expanded);
    cx.simulate_keystrokes(palette);
    cx.simulate_input("toggle");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |model, _| {
        assert_eq!(model.appearance.sidebar_expanded, expanded);
    });
}

#[muxy_ui::test]
fn a_choice_made_on_a_palette_page_makes_the_page_recent(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    cx.simulate_keystrokes(ShortcutId::ToggleCommandPalette.definition().keys[0]);
    cx.simulate_input("change theme");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |model, _| {
        assert_eq!(
            model.appearance.command_recent,
            [crate::views::theme_picker::PAGE_ID]
        );
    });
}

#[muxy_ui::test]
fn only_a_search_shows_commands_that_cannot_run(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let zoom = ShortcutId::ToggleZoomPane.name();
    view.update(cx, |model, cx| {
        let registry = model.command_registry(true, cx);
        let ids = |query: &str| -> Vec<_> {
            registry
                .items(query)
                .into_iter()
                .filter_map(muxy_ui::picker::PickerItem::row_data)
                .map(|row| row.id)
                .collect()
        };
        assert!(!ids("").iter().any(|id| id == zoom));
        assert!(ids("zoom").iter().any(|id| id == zoom));
    });
}

fn menu_actions(
    items: &[runtime::MenuItem],
    actions: &mut Vec<(String, Box<dyn runtime::Action>)>,
) {
    for item in items {
        match item {
            runtime::MenuItem::Submenu(menu) => menu_actions(&menu.items, actions),
            runtime::MenuItem::Action {
                name,
                action,
                os_action: None,
                ..
            } => actions.push((name.to_string(), action.boxed_clone())),
            _ => {}
        }
    }
}

#[muxy_ui::test]
fn every_menu_item_has_a_label_and_a_handler_in_the_workspace(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, AppModel::new_tab);
    cx.run_until_parked();
    cx.update(|window, cx| {
        let mut actions = Vec::new();
        for menu in crate::menus() {
            menu_actions(&menu.items, &mut actions);
        }
        assert!(!actions.is_empty());
        for (name, action) in actions {
            assert!(!name.is_empty(), "{action:?} has an empty label");
            assert!(!name.contains("::"), "{name} has no row in the table");
            assert!(window.is_action_available(&*action, cx), "{name}");
        }
    });
}

#[muxy_ui::test]
fn menu_labels_fit_beside_shortcuts_at_fractional_scales(cx: &mut TestAppContext) {
    use crate::views::menu::{Command, Item};

    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1200.0), px(600.0)));
    for scale in [1.0, 1.25, 1.5] {
        for (label, label_id, shortcut_id) in [
            (
                "Existing Terminals…",
                "menu-label-Existing Terminals…",
                "menu-shortcut-Existing Terminals…",
            ),
            (
                "Existing Terminals… Existing Terminals…",
                "menu-label-Existing Terminals… Existing Terminals…",
                "menu-shortcut-Existing Terminals… Existing Terminals…",
            ),
        ] {
            let expected = cx.update(|window, cx| {
                view.update(cx, |model, cx| {
                    model.metrics = Metrics::new(scale);
                    let command = Command::ExistingSessions(project_id(&model.state));
                    let shortcut = command.shortcut(model, cx).expect("shortcut");
                    let measure = |text: &str, font_size| {
                        let width = muxy_ui::testing::text_width(
                            window,
                            text,
                            font_size,
                            ".SystemUIFont",
                            runtime::FontWeight::NORMAL,
                        );
                        assert!(width > px(0.0), "no measured width for {text:?} at {scale}");
                        width.ceil()
                    };
                    let expected = (
                        measure(label, model.metrics.font_emphasis()),
                        measure(&shortcut, model.metrics.font_body()),
                    );
                    model.open_menu(
                        vec![Item::action(label, command)],
                        runtime::point(px(40.0), px(40.0)),
                        window,
                        cx,
                    );
                    expected
                })
            });
            cx.run_until_parked();
            let text = cx.debug_bounds(label_id).expect("label");
            let shortcut = cx.debug_bounds(shortcut_id).expect("shortcut");
            assert!(
                text.size.width >= expected.0,
                "{label} at {scale}: {text:?}, needs {:?}",
                expected.0
            );
            assert!(shortcut.size.width >= expected.1);
            assert!(text.right() < shortcut.left());
        }
    }
}

#[test]
fn about_menu_is_first_and_only_shown_on_macos() {
    let menus = crate::menus();
    let items = &menus[0].items;
    let mut actions = Vec::new();
    menu_actions(items, &mut actions);
    let about = actions
        .iter()
        .position(|(_, action)| action.partial_eq(&crate::views::workspace::OpenAbout));
    assert_eq!(about, cfg!(target_os = "macos").then_some(0));
    if let Some(index) = about {
        assert_eq!(actions[index].0, format!("About {}", crate::app_name()));
        assert!(matches!(items[1], runtime::MenuItem::Separator));
    }
}

#[muxy_ui::test]
fn about_menu_opens_or_reuses_settings_and_clears_search(cx: &mut TestAppContext) {
    for already_open in [false, true] {
        let mut state = state_with_project();
        state
            .open_terminal_tab(project_id(&state))
            .expect("terminal");
        let (boot, _requests) = stub_boot(state);
        let (model, cx) = if already_open {
            preferences::settings_tab(boot, cx)
        } else {
            launch(boot, cx)
        };
        let windows = cx.update(|_, cx| cx.windows().len());
        let original = model.read_with(cx, |model, _| {
            model.settings_tab.as_ref().map(|tab| tab.view.clone())
        });
        if already_open {
            click(cx, "settings-search");
            cx.simulate_input("no-matching-preference");
            click(cx, "tab-cell-0");
        }
        cx.dispatch_action(crate::views::workspace::OpenAbout);
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| cx.windows().len()), windows);
        for selector in [
            "settings-about-name",
            "settings-about-version",
            "settings-about-channel",
        ] {
            assert!(cx.debug_bounds(selector).is_some(), "{selector}");
        }
        let settings = model.update(cx, |model, cx| {
            assert_eq!(first_project(&model.state).tabs.len(), 2);
            assert_eq!(
                model.active_tab(),
                model.state.settings_tab().map(|(_, tab)| tab)
            );
            assert!(
                model
                    .command_registry(true, cx)
                    .command("open_about")
                    .is_none()
            );
            model.settings_tab.as_ref().expect("settings").view.clone()
        });
        if let Some(original) = original {
            assert_eq!(settings, original);
        }
        cx.dispatch_action(crate::views::workspace::OpenAbout);
        cx.run_until_parked();
        model.read_with(cx, |model, _| {
            assert_eq!(first_project(&model.state).tabs.len(), 2);
            assert_eq!(
                model.settings_tab.as_ref().expect("settings").view,
                settings
            );
        });
        assert_eq!(cx.update(|_, cx| cx.windows().len()), windows);
    }
}

#[muxy_ui::test]
fn about_menu_preserves_settings_when_opening_is_blocked(cx: &mut TestAppContext) {
    for blocked_by in ["dialog", "quitting", "save"] {
        let mut state = state_with_project();
        state
            .open_terminal_tab(project_id(&state))
            .expect("terminal");
        let (boot, _requests) = stub_boot(state);
        let (model, cx) = preferences::settings_tab(boot, cx);
        click(cx, "settings-search");
        cx.simulate_input("width");
        click(cx, "tab-cell-0");
        let directory = tempfile::tempdir().expect("directory");
        model.update_in(cx, |model, window, cx| {
            let state = model.state.clone();
            let path = model.path.clone();
            match blocked_by {
                "dialog" => model.confirm("Question", "Wait".into(), "Continue", cx, |_, _| {}),
                "quitting" => model.quitting = Quitting::Update,
                "save" => model.path = directory.path().to_path_buf(),
                _ => unreachable!(),
            }
            model.show_about_settings(window, cx);
            assert_eq!(model.state, state);
            model.path = path;
            model.quitting = Quitting::Idle;
        });
        cx.run_until_parked();
        if blocked_by == "dialog" {
            cx.simulate_prompt_answer("Cancel");
            cx.run_until_parked();
        }
        cx.dispatch_action(crate::views::workspace::OpenSettings);
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("settings-about-version").is_none(),
            "{blocked_by}"
        );
    }
}

#[muxy_ui::test]
fn a_failed_save_leaves_the_state_as_it_was(cx: &mut TestAppContext) {
    use crate::model::tabs::OpenTerminal;
    use muxy_app_core::store;

    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let directory = tempfile::tempdir().expect("directory");
    view.update(cx, |model, cx| {
        let before = model.state.clone();
        let path = std::mem::replace(&mut model.path, directory.path().to_path_buf());

        model.split_pane(Direction::Right, cx);
        assert_eq!(model.state, before, "a converted edit rolls back");

        let opened = model.open_terminal(
            OpenTerminal {
                project: project_id(&before),
                title: Some("Title"),
                command: Some("echo hi"),
                directory: Some(std::path::Path::new("/chosen")),
            },
            cx,
        );
        assert_eq!(opened, Ok(None));
        assert_eq!(model.state, before);

        model.path = path;
        let (tab, pane) = model
            .open_terminal(
                OpenTerminal {
                    project: project_id(&before),
                    title: Some("Title"),
                    command: Some("echo hi"),
                    directory: Some(std::path::Path::new("/chosen")),
                },
                cx,
            )
            .expect("opened")
            .expect("saved");
        assert_eq!(model.active_pane(), Some(pane));
        assert_eq!(model.active_tab(), Some(tab));
        let mut saved = store::load(&model.path).expect("saved");
        assert_eq!(saved.startup_command(pane), Some("echo hi"));
        assert_eq!(
            saved
                .prepare_creation(pane, std::path::Path::new("/project"))
                .0,
            b"/chosen"
        );
    });
}

#[muxy_ui::test]
fn project_commands_are_unavailable_when_no_projects_exist(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        assert_eq!(model.state.projects(), []);
        assert_eq!(
            listed(
                model,
                &[
                    ShortcutId::ExistingTerminals,
                    ShortcutId::ToggleProjectFocus,
                ],
                cx
            ),
            [Some(true), Some(true)]
        );

        model.new_home_tab(ServerId::local(), cx);
        assert_eq!(
            listed(
                model,
                &[
                    ShortcutId::ExistingTerminals,
                    ShortcutId::ToggleProjectFocus,
                ],
                cx
            ),
            [Some(false), Some(false)]
        );
    });
}

const SHORTCUT: &str = "ctrl-alt-shift-k";

type Requests = std::sync::mpsc::Receiver<(u64, Work)>;

fn attached_split(
    cx: &mut TestAppContext,
) -> (
    Entity<AppModel>,
    &mut VisualTestContext,
    Requests,
    [PaneId; 2],
) {
    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let other = state.window().active_pane.expect("pane");
    let focused = state.split_pane(other, Direction::Right).expect("split");
    let panes = [other, focused];
    for (id, pane) in (1..).zip(panes) {
        state
            .set_pane_session(pane, SessionId::new(id))
            .expect("session");
    }
    let (boot, requests) = stub_boot(state);
    let (model, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1920.0), px(1400.0)));
    model.update(cx, |model, cx| attach_panes(model, &panes, cx));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (model, cx, requests, panes)
}

fn typed(requests: &Requests) -> Vec<(ChannelId, String)> {
    drain_work(requests)
        .into_iter()
        .filter_map(|work| match work {
            Work::Input(channel, bytes) => Some((channel, String::from_utf8(bytes).expect("text"))),
            _ => None,
        })
        .collect()
}

fn terminal_tabs(model: &Entity<AppModel>, cx: &mut VisualTestContext) -> usize {
    model.read_with(cx, |model, _| {
        first_project(&model.state)
            .tabs
            .iter()
            .filter(|tab| !model.state.is_settings_pane(tab.panes[0].id))
            .count()
    })
}

fn show_commands(model: &Entity<AppModel>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        model.update(cx, |model, cx| {
            model.show_settings_category(crate::views::settings::Category::Commands, window, cx);
        });
    });
    cx.run_until_parked();
}

fn return_to_terminal(model: &Entity<AppModel>, panes: [PaneId; 2], cx: &mut VisualTestContext) {
    model.update(cx, |model, cx| {
        let tab = model.state.pane_tab(panes[1]).expect("tab");
        model.select_tab(tab, cx);
        attach_panes(model, &panes, cx);
    });
    cx.run_until_parked();
}

fn focused_channel() -> ChannelId {
    attachment_on(2).terminal.channel()
}

#[muxy_ui::test]
fn a_command_made_in_the_editor_types_into_the_focused_terminal(cx: &mut TestAppContext) {
    let (model, cx, requests, panes) = attached_split(cx);
    let tabs = terminal_tabs(&model, cx);
    show_commands(&model, cx);
    click(cx, "settings-add-command");
    cx.simulate_input("Voice");
    click(cx, "settings-field-command-text");
    cx.simulate_input("/voice call ");
    click(cx, "settings-segment-command-run-in-current-terminal");
    click(cx, "command-record-shortcut");
    cx.simulate_keystrokes(SHORTCUT);
    cx.run_until_parked();
    model.read_with(cx, |model, _| {
        assert!(model.settings.commands.is_empty(), "nothing is saved yet");
        assert_eq!(model.custom_bindings().count(), 0);
    });
    click(cx, "command-save");
    return_to_terminal(&model, panes, cx);
    drain_work(&requests);

    cx.simulate_keystrokes(SHORTCUT);
    cx.run_until_parked();
    assert_eq!(
        typed(&requests),
        [(focused_channel(), "/voice call\r".to_owned())]
    );
    assert_eq!(terminal_tabs(&model, cx), tabs);

    let edit: &'static str = model.read_with(cx, |model, _| {
        format!("settings-edit-{}", model.settings.commands[0].shortcut_id()).leak()
    });
    show_commands(&model, cx);
    click(cx, edit);
    click(cx, "settings-field-command-text");
    cx.simulate_input(" ");
    click(cx, "settings-toggle-command-press-enter");
    click(cx, "command-save");
    return_to_terminal(&model, panes, cx);
    drain_work(&requests);

    cx.simulate_keystrokes(SHORTCUT);
    cx.run_until_parked();
    assert_eq!(
        typed(&requests),
        [(focused_channel(), "/voice call ".to_owned())],
        "the text waits with its trailing space"
    );
    assert_eq!(terminal_tabs(&model, cx), tabs);
    let saved = model.read_with(cx, |model, _| {
        muxy_app_core::settings::Settings::load(&model.path.with_file_name("settings.toml"))
            .expect("saved")
    });
    model.read_with(cx, |model, _| {
        assert_eq!(saved.commands, model.settings.commands);
        assert_eq!(saved.keymap, model.settings.keymap);
    });
}

#[muxy_ui::test]
fn a_new_tab_command_opens_a_tab_and_leaves_the_focused_terminal_alone(cx: &mut TestAppContext) {
    let (model, cx, requests, [_, focused]) = attached_split(cx);
    let tabs = terminal_tabs(&model, cx);
    let command = CustomCommand::new("Tests".into(), "cargo test".into());
    model.update(cx, |model, cx| {
        model.change_preference(
            Change::Command(command, Some(SHORTCUT.parse().expect("chord"))),
            cx,
        );
    });
    drain_work(&requests);
    cx.simulate_keystrokes(SHORTCUT);
    cx.run_until_parked();
    assert_eq!(terminal_tabs(&model, cx), tabs + 1);
    assert_eq!(typed(&requests), []);
    model.update(cx, |model, _| {
        let pane = model.active_pane().expect("pane");
        assert_ne!(pane, focused);
        let saved = store::load(&model.path).expect("saved");
        assert_eq!(saved.startup_command(pane), Some("cargo test"));
    });
}

#[muxy_ui::test]
fn a_current_terminal_command_does_nothing_without_a_live_terminal(cx: &mut TestAppContext) {
    let (model, cx, requests, _) = attached_split(cx);
    let command = CustomCommand {
        run_in: RunIn::CurrentTerminal,
        ..CustomCommand::new("Voice".into(), "/voice call".into())
    };
    let id = command.id.clone();
    model.update(cx, |model, cx| {
        model.change_preference(Change::Command(command.clone(), None), cx);
        assert!(model.can_run_custom_command(&command, model.active_pane(), cx));
    });
    let tabs = terminal_tabs(&model, cx);
    show_commands(&model, cx);
    drain_work(&requests);
    model.update(cx, |model, cx| {
        let target = model.active_pane();
        assert!(!model.can_run_custom_command(&command, target, cx));
        model.run_custom_command(&id, target, cx);
    });
    cx.run_until_parked();
    assert_eq!(typed(&requests), []);
    assert_eq!(terminal_tabs(&model, cx), tabs);
}

fn open_from_palette(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(ShortcutId::ToggleCommandPalette.definition().keys[0]);
    cx.simulate_input("create custom command");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    redraw(cx);
}

#[muxy_ui::test]
fn the_palette_creates_a_command_with_the_keyboard_alone(cx: &mut TestAppContext) {
    let (model, cx, requests, _) = attached_split(cx);
    let tabs = terminal_tabs(&model, cx);
    open_from_palette(cx);
    cx.simulate_input("Tests");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("cargo test");
    cx.simulate_keystrokes("tab enter");
    cx.simulate_keystrokes(SHORTCUT);
    cx.simulate_keystrokes("shift-tab enter");
    cx.run_until_parked();
    model.read_with(cx, |model, _| {
        assert!(model.overlay.is_none(), "saving closes the form");
        assert!(model.settings_tab.is_none(), "Settings stays closed");
        let [command] = &model.settings.commands[..] else {
            panic!("one command");
        };
        assert_eq!(
            (command.name.as_str(), command.command.as_str()),
            ("Tests", "cargo test")
        );
    });
    drain_work(&requests);

    cx.simulate_keystrokes(SHORTCUT);
    cx.run_until_parked();
    assert_eq!(terminal_tabs(&model, cx), tabs + 1);
    cx.simulate_keystrokes(ShortcutId::ToggleCommandPalette.definition().keys[0]);
    cx.simulate_input("Tests");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(terminal_tabs(&model, cx), tabs + 2);
}

#[muxy_ui::test]
fn cancelling_the_form_saves_nothing_and_escape_first_ends_a_recording(cx: &mut TestAppContext) {
    let (model, cx, _requests, _) = attached_split(cx);
    for cancel in ["escape", "button"] {
        open_from_palette(cx);
        cx.simulate_input("Tests");
        click(cx, "settings-field-command-text");
        cx.simulate_input("cargo test");
        click(cx, "command-record-shortcut");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("command-form").is_some());
        if cancel == "escape" {
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
        } else {
            click(cx, "command-cancel");
        }
        model.read_with(cx, |model, _| {
            assert!(model.overlay.is_none(), "{cancel}");
            assert!(model.settings.commands.is_empty(), "{cancel}");
        });
    }
}

#[muxy_ui::test]
fn leaving_the_recorder_ends_the_recording(cx: &mut TestAppContext) {
    let (model, cx, _requests, _) = attached_split(cx);
    open_from_palette(cx);
    cx.simulate_input("Tests");
    click(cx, "command-record-shortcut");
    click(cx, "settings-field-command-text");
    cx.simulate_input("cargo test");
    cx.simulate_keystrokes("tab");
    cx.simulate_keystrokes(SHORTCUT);
    click(cx, "command-save");
    model.read_with(cx, |model, _| {
        assert_eq!(model.settings.commands[0].command, "cargo test");
        assert_eq!(model.custom_bindings().count(), 0);
    });
}

#[muxy_ui::test]
fn an_invalid_command_keeps_the_form_open_until_it_is_fixed(cx: &mut TestAppContext) {
    let (model, cx, _requests, _) = attached_split(cx);
    show_commands(&model, cx);
    click(cx, "settings-add-command");
    click(cx, "command-save");
    redraw(cx);
    assert!(cx.debug_bounds("command-form-error").is_some());
    model.read_with(cx, |model, cx| {
        assert!(model.settings.commands.is_empty(), "nothing is saved");
        let settings = model.settings_tab.as_ref().expect("settings");
        assert!(
            settings.view.read(cx).errors.is_empty(),
            "only the form shows the error"
        );
    });
    cx.simulate_input("Tests");
    redraw(cx);
    assert!(cx.debug_bounds("command-form-error").is_none());
    cx.simulate_keystrokes("enter");
    redraw(cx);
    assert!(cx.debug_bounds("command-form-error").is_some());
    cx.simulate_input("cargo test");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    model.read_with(cx, |model, _| {
        assert!(model.overlay.is_none());
        let [command] = &model.settings.commands[..] else {
            panic!("one command");
        };
        assert_eq!(
            (command.name.as_str(), command.command.as_str()),
            ("Tests", "cargo test")
        );
    });
}

#[muxy_ui::test]
fn a_refused_shortcut_is_put_right_from_its_own_field(cx: &mut TestAppContext) {
    let (model, cx, _requests, _) = attached_split(cx);
    open_from_palette(cx);
    cx.simulate_input("Tests");
    click(cx, "settings-field-command-text");
    cx.simulate_input("cargo test");
    click(cx, "command-record-shortcut");
    cx.simulate_keystrokes("f5");
    click(cx, "command-save");
    redraw(cx);
    cx.simulate_keystrokes("enter");
    cx.simulate_keystrokes(SHORTCUT);
    click(cx, "command-save");
    model.read_with(cx, |model, _| {
        assert!(model.overlay.is_none());
        assert_eq!(model.custom_bindings().count(), 1);
    });
}

#[muxy_ui::test]
fn a_taken_shortcut_keeps_the_saved_command_and_the_editor_open(cx: &mut TestAppContext) {
    let (model, cx, _requests, _) = attached_split(cx);
    let taken = CustomCommand::new("Build".into(), "cargo build".into());
    let edited = CustomCommand::new("Voice".into(), "/voice call".into());
    let edit: &'static str = format!("settings-edit-{}", edited.shortcut_id()).leak();
    model.update(cx, |model, cx| {
        model.change_preference(
            Change::Command(taken, Some(SHORTCUT.parse().expect("chord"))),
            cx,
        );
        model.change_preference(Change::Command(edited, None), cx);
    });
    let before = model.read_with(cx, |model, _| model.settings.clone());
    show_commands(&model, cx);
    click(cx, edit);
    cx.simulate_input("!");
    click(cx, "command-record-shortcut");
    cx.simulate_keystrokes(SHORTCUT);
    click(cx, "command-save");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(cx.debug_bounds("command-save").is_some());
    model.read_with(cx, |model, _| {
        assert_eq!(model.settings, before);
        let saved =
            muxy_app_core::settings::Settings::load(&model.path.with_file_name("settings.toml"))
                .expect("saved");
        assert_eq!(saved.commands, before.commands);
        assert_eq!(saved.keymap, before.keymap);
    });

    click(cx, "command-unassign-shortcut");
    click(cx, "command-save");
    model.read_with(cx, |model, _| {
        assert_eq!(model.settings.commands[1].name, "Voice!");
        assert_eq!(model.settings.keymap, before.keymap);
    });

    click(cx, edit);
    click(cx, "command-record-shortcut");
    cx.simulate_keystrokes(SHORTCUT);
    click(cx, "command-save");
    cx.simulate_prompt_answer("Replace");
    cx.run_until_parked();
    assert!(cx.debug_bounds("command-save").is_none());
    model.read_with(cx, |model, _| {
        let binding = |index: usize| {
            let id = model.settings.commands[index].shortcut_id();
            model.settings.keymap.binding(&id).map(ToString::to_string)
        };
        assert_eq!(binding(0), None);
        assert_eq!(binding(1), Some(SHORTCUT.into()));
    });
}

#[muxy_ui::test]
fn the_form_closes_when_its_command_changes_elsewhere(cx: &mut TestAppContext) {
    let (model, cx, _requests, _) = attached_split(cx);
    let command = CustomCommand::new("Voice".into(), "/voice call".into());
    let other = CustomCommand::new("Build".into(), "cargo build".into());
    let id = command.shortcut_id();
    let chord = || Some(SHORTCUT.parse().expect("chord"));
    for change in [
        Change::Binding(id.clone(), Some("ctrl-alt-shift-j".parse().expect("chord"))),
        Change::Binding(id.clone(), None),
        Change::RemoveCommand(command.id.clone()),
    ] {
        model.update(cx, |model, cx| {
            model.change_preference(Change::Command(command.clone(), chord()), cx);
            model.open_command_form(Some(command.clone()), cx);
            model.change_preference(Change::Command(other.clone(), None), cx);
        });
        redraw(cx);
        assert!(
            cx.debug_bounds("command-form").is_some(),
            "another command's change leaves the form open"
        );
        model.update(cx, |model, cx| {
            model.change_preference(change, cx);
            assert!(model.overlay.is_none(), "the form can't undo the change");
        });
    }
}

#[muxy_ui::test]
fn the_palette_types_into_the_detached_terminal_it_was_opened_from(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    state.open_terminal_tab(home).expect("tab");
    let main = state.window().active_pane.expect("pane");
    let tab = state.open_terminal_tab(home).expect("tab");
    let detached = state.window().active_pane.expect("pane");
    for (id, pane) in (1..).zip([main, detached]) {
        state
            .set_pane_session(pane, SessionId::new(id))
            .expect("session");
    }
    let (boot, requests) = stub_boot(state);
    let (model, cx) = launch(boot, cx);
    let handle = model.update(cx, |model, cx| {
        attach_panes(model, &[main, detached], cx);
        let command = CustomCommand {
            run_in: RunIn::CurrentTerminal,
            ..CustomCommand::new("Voice".into(), "/voice call".into())
        };
        model.change_preference(Change::Command(command, None), cx);
        model.move_tab_to_window(tab, None, None, cx);
        model.state.pane_window(detached).expect("window")
    });
    cx.run_until_parked();
    let window = model.update(cx, |model, cx| {
        attach_panes(model, &[main, detached], cx);
        model.tab_windows.handle(handle).expect("handle")
    });
    drain_work(&requests);
    let mut detached_window = VisualTestContext::from_window(window.into(), &cx.cx);
    detached_window.simulate_keystrokes(ShortcutId::ToggleCommandPalette.definition().keys[0]);
    model.read_with(cx, |model, _| {
        assert_eq!(
            model.active_pane(),
            Some(main),
            "the palette moves to the main window"
        );
    });
    cx.simulate_input("Voice");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        typed(&requests),
        [(focused_channel(), "/voice call\r".to_owned())]
    );
    model.read_with(cx, |model, _| {
        assert_eq!(
            model.active_pane(),
            Some(detached),
            "and focus returns to it"
        );
    });
}

#[muxy_ui::test]
fn a_submitted_command_is_pasted_so_agents_do_not_read_enter_as_a_new_line(
    cx: &mut TestAppContext,
) {
    let (model, cx, requests, [_, focused]) = attached_split(cx);
    let mut command = CustomCommand {
        run_in: RunIn::CurrentTerminal,
        ..CustomCommand::new("Voice".into(), "/voice call".into())
    };
    model.update(cx, |model, cx| {
        let view = model.terminal(&focused).expect("terminal").view.clone();
        view.update(cx, |pane, _| {
            pane.grid.as_mut().expect("grid").modes.bracketed_paste = true;
        });
        model
            .type_custom_command(&command, Some(focused), cx)
            .expect("typed");
        command.press_enter = false;
        model
            .type_custom_command(&command, Some(focused), cx)
            .expect("typed");
    });
    cx.run_until_parked();
    assert_eq!(
        typed(&requests),
        [
            (
                focused_channel(),
                "\x1b[200~/voice call\x1b[201~\r".to_owned()
            ),
            (focused_channel(), "/voice call".to_owned()),
        ]
    );
}
