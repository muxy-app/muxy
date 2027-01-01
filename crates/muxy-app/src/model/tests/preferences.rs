#![allow(clippy::float_cmp)]

use super::*;
use crate::model::banners::ToastSource;
use crate::model::preferences::Change;
use muxy_core::shortcuts::ShortcutId;
use muxy_ui::runtime;

fn settings_view(model: &AppModel) -> Entity<crate::views::settings::SettingsView> {
    model
        .settings_tab
        .as_ref()
        .expect("settings tab")
        .view
        .clone()
}

pub(super) fn settings_tab(
    boot: Boot,
    cx: &mut TestAppContext,
) -> (Entity<AppModel>, &mut VisualTestContext) {
    let config = boot.state_path.with_file_name("terminal.toml");
    if !config.exists() {
        muxy_app_core::settings::TerminalSettings::load_native(&config)
            .expect("isolated terminal configuration");
    }
    let (model, main) = launch(boot, cx);
    main.update(|window, cx| model.update(cx, |model, cx| model.open_settings(window, cx)));
    main.run_until_parked();
    (model, main)
}

fn select_terminal(model: &Entity<AppModel>, cx: &mut VisualTestContext) {
    model.update(cx, |model, cx| {
        let tab = model
            .state
            .current_project()
            .expect("project")
            .tabs
            .iter()
            .find(|tab| {
                tab.panes
                    .iter()
                    .any(|pane| matches!(pane.content, PaneContent::Terminal { .. }))
            })
            .expect("terminal tab")
            .id;
        model.select_tab(tab, cx);
    });
    cx.run_until_parked();
}

#[muxy_ui::test]
fn settings_reuses_its_tab_without_opening_windows_or_stealing_focus(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    state
        .open_terminal_tab(project_id(&state))
        .expect("terminal");
    let (boot, _) = stub_boot(state);
    let (model, cx) = settings_tab(boot, cx);
    cx.simulate_resize(size(px(1920.0), px(1080.0)));
    let original = model.read_with(cx, |model, _| {
        assert_eq!(first_project(&model.state).tabs.len(), 2);
        (model.active_tab().unwrap(), settings_view(model))
    });
    assert_eq!(cx.update(|_, cx| cx.windows().len()), 1);
    click(cx, "settings-field-width");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a 1 2 3 4"
    } else {
        "ctrl-a 1 2 3 4"
    });
    click(cx, "tab-cell-0");
    model.read_with(cx, |model, cx| {
        assert_ne!(model.active_tab(), Some(original.0));
        assert_eq!(model.settings.window.default_size[0], 1234.0);
        assert_eq!(settings_view(model), original.1);
        assert_eq!(model.grids.len(), 1);
        assert!(
            model
                .state
                .is_settings_pane(first_project(&model.state).tabs[1].panes[0].id)
        );
        assert!(
            model
                .settings_tab
                .as_ref()
                .unwrap()
                .root
                .read(cx)
                .overlay
                .is_none()
        );
    });
    cx.update(|window, cx| assert!(!original.1.read(cx).focus.contains_focused(window, cx)));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-,"
    } else {
        "ctrl-,"
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-view").is_some());
    click(cx, "settings-button");
    model.read_with(cx, |model, _| {
        assert_eq!(model.active_tab(), Some(original.0));
        assert_eq!(first_project(&model.state).tabs.len(), 2);
        assert_eq!(settings_view(model), original.1);
    });
    assert_eq!(cx.update(|_, cx| cx.windows().len()), 1);
    cx.dispatch_action(crate::views::workspace::CloseTab);
    cx.run_until_parked();
    model.read_with(cx, |model, _| {
        assert!(model.settings_tab.is_none());
        assert_eq!(first_project(&model.state).tabs.len(), 1);
        assert_eq!(model.grids.len(), 1);
    });
}

#[cfg(not(windows))]
#[muxy_ui::test]
fn quick_terminal_settings_and_pickers_use_the_workspace_tab(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    state
        .open_terminal_tab(project_id(&state))
        .expect("terminal");
    let (boot, _) = stub_boot(state);
    let (model, cx) = settings_tab(boot, cx);
    model.update(cx, AppModel::open_quick_terminal_settings);
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-quick-record").is_some());
    click(cx, "settings-search");
    cx.simulate_input("font family");
    click(cx, "settings-picker-font-family");
    assert!(cx.debug_bounds("settings-dropdown").is_some());
    model.read_with(cx, |model, cx| {
        assert!(
            model
                .settings_tab
                .as_ref()
                .unwrap()
                .root
                .read(cx)
                .overlay
                .is_some()
        );
    });
    select_terminal(&model, cx);
    model.read_with(cx, |model, cx| {
        assert!(
            model
                .settings_tab
                .as_ref()
                .unwrap()
                .root
                .read(cx)
                .overlay
                .is_none()
        );
    });
    cx.update(|window, cx| model.update(cx, |model, cx| model.show_browser_settings(window, cx)));
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| cx.windows().len()), 1);
    model.read_with(cx, |model, _| {
        assert_eq!(first_project(&model.state).tabs.len(), 2);
        assert_eq!(
            model.active_tab(),
            model.state.settings_tab().map(|(_, tab)| tab)
        );
    });
}

#[muxy_ui::test]
fn restored_settings_tab_renders_and_accepts_shortcuts(cx: &mut TestAppContext) {
    let (_, cx) = restored_settings_tab(cx);
    assert!(cx.debug_bounds("settings-view").is_some());
    click(cx, "settings-field-width");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-f"
    } else {
        "ctrl-shift-f"
    });
    cx.simulate_input("font family");
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-picker-font-family").is_some());
}

fn restored_settings_tab(cx: &mut TestAppContext) -> (Entity<AppModel>, &mut VisualTestContext) {
    let mut state = state_with_project();
    let tab = state
        .show_settings_tab(Some(project_id(&state)), "Settings")
        .expect("settings");
    let state = serde_json::from_value(serde_json::to_value(state).unwrap()).unwrap();
    let (boot, _) = stub_boot(state);
    let (model, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1920.0), px(1080.0)));
    cx.run_until_parked();
    model.read_with(cx, |model, _| assert_eq!(model.active_tab(), Some(tab)));
    (model, cx)
}

fn settings_holds_focus(model: &Entity<AppModel>, cx: &mut VisualTestContext) -> bool {
    let view = model.read_with(cx, |model, _| settings_view(model));
    cx.update(|window, cx| view.read(cx).focus.contains_focused(window, cx))
}

#[muxy_ui::test]
fn tab_stays_inside_settings_in_both_directions(cx: &mut TestAppContext) {
    let (model, cx) = restored_settings_tab(cx);
    assert!(cx.debug_bounds("settings-view").is_some());
    let mut stops = Vec::new();
    for key in ["tab", "shift-tab"] {
        for press in 0..40 {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            assert!(
                settings_holds_focus(&model, cx),
                "{key} {press} left Settings"
            );
            stops.push(cx.update(|window, cx| window.focused(cx)));
        }
    }
    assert!(
        stops.iter().any(|stop| *stop != stops[0]),
        "Tab should move between controls"
    );
}

#[muxy_ui::test]
fn settings_takes_the_keyboard_back_when_the_focused_control_goes_away(cx: &mut TestAppContext) {
    let (model, cx) = restored_settings_tab(cx);
    click(cx, "settings-field-width");
    let view = model.read_with(cx, |model, _| settings_view(model));
    view.update(cx, crate::views::settings::SettingsView::show_browser);
    cx.run_until_parked();
    assert!(settings_holds_focus(&model, cx));
}

#[muxy_ui::test]
fn backup_cancels_the_chosen_import_before_the_waiting_one(cx: &mut TestAppContext) {
    let (boot, _) = stub_boot(state_with_project());
    let pending = boot.state_path.with_file_name("pending-import.muxy");
    std::fs::write(&pending, "waiting").expect("pending import");
    let (model, cx) = settings_tab(boot, cx);
    cx.simulate_resize(size(px(1920.0), px(1080.0)));
    let view = model.read_with(cx, |model, _| settings_view(model));
    view.update(cx, |view, cx| {
        view.show_page(crate::views::settings::Category::Backup, cx);
    });
    redraw(cx);
    assert!(cx.debug_bounds("backup-confirm").is_none());

    let chosen = pending.with_file_name("settings.json");
    std::fs::write(&chosen, r#"{"muxy.quickTerminal.width":900}"#).expect("chosen file");
    let profile = pending.parent().expect("profile");
    let import = crate::backup::prepare(profile, &chosen).expect("chosen import");
    view.update(cx, |view, cx| view.review_import(import, cx));
    redraw(cx);
    assert!(cx.debug_bounds("backup-confirm").is_some());
    click(cx, "backup-cancel");
    redraw(cx);
    assert!(cx.debug_bounds("backup-confirm").is_none());
    assert!(pending.exists(), "the waiting import is kept");

    click(cx, "backup-cancel");
    redraw(cx);
    assert!(!pending.exists());
    assert!(cx.debug_bounds("backup-cancel").is_none());
    assert!(cx.debug_bounds("backup-confirm").is_none());
}

fn press_top_bar_reaches_window_move(cx: &mut VisualTestContext) -> bool {
    let unhandled = Rc::new(std::cell::Cell::new(false));
    let flag = unhandled.clone();
    cx.update(|_, cx| {
        cx.on_action(move |_: &crate::views::titlebar::BeginWindowMove, _| flag.set(true));
    });
    let strip = cx.debug_bounds("tab-strip").expect("tab strip");
    let position = runtime::point(
        strip.origin.x + strip.size.width - px(700.0),
        strip.origin.y + px(16.0),
    );
    cx.simulate_event(runtime::MouseDownEvent {
        position,
        button: runtime::MouseButton::Left,
        click_count: 1,
        ..Default::default()
    });
    cx.run_until_parked();
    cx.simulate_event(runtime::MouseUpEvent {
        position,
        button: runtime::MouseButton::Left,
        click_count: 1,
        ..Default::default()
    });
    cx.run_until_parked();
    !unhandled.get()
}

#[muxy_ui::test]
fn the_top_bar_moves_the_window_while_settings_is_selected(cx: &mut TestAppContext) {
    let (model, cx) = restored_settings_tab(cx);
    assert!(press_top_bar_reaches_window_move(cx));
    assert!(settings_holds_focus(&model, cx));

    click(cx, "settings-field-width");
    assert!(press_top_bar_reaches_window_move(cx));
    assert!(settings_holds_focus(&model, cx));
}

#[muxy_ui::test]
fn clicking_from_one_settings_field_to_another_keeps_the_keyboard(cx: &mut TestAppContext) {
    let (_, cx) = restored_settings_tab(cx);
    click(cx, "settings-field-width");
    let width = cx.update(|window, cx| window.focused(cx)).expect("width");
    click(cx, "settings-field-height");
    let height = cx.update(|window, cx| window.focused(cx)).expect("height");
    assert_ne!(width, height);
}

#[muxy_ui::test]
fn settings_fields_save_on_blur_tab_close_and_quit(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, settings) = settings_tab(boot, cx);
    settings.simulate_resize(size(px(1920.0), px(1080.0)));
    click(settings, "settings-field-width");
    settings.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a 1 2 0 0"
    } else {
        "ctrl-a 1 2 0 0"
    });
    click(settings, "settings-field-height");
    view.read_with(settings, |model, _| {
        assert_eq!(model.settings.window.default_size[0], 1200.0);
    });
    settings.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a 8 0 0"
    } else {
        "ctrl-a 8 0 0"
    });
    settings.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-w"
    } else {
        "ctrl-shift-w"
    });
    view.read_with(settings, |model, _| {
        assert!(model.settings_tab.is_none());
        assert_eq!(model.settings.window.default_size[1], 800.0);
    });
    settings.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-,"
    } else {
        "ctrl-,"
    });
    click(settings, "settings-field-width");
    settings.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a 1 3 0 0"
    } else {
        "ctrl-a 1 3 0 0"
    });
    view.update(settings, AppModel::quit);
    view.read_with(settings, |model, _| {
        assert_eq!(model.settings.window.default_size[0], 1300.0);
    });
}

#[muxy_ui::test]
fn copy_on_select_from_search_overrides_the_inherited_value_and_saves(cx: &mut TestAppContext) {
    let (mut boot, _requests) = stub_boot(state_with_project());
    boot.settings.clipboard.copy_on_select = true;
    boot.terminal.options.copy_on_select = None;
    let path = boot.state_path.with_file_name("terminal.toml");
    let (model, cx) = settings_tab(boot, cx);
    click(cx, "settings-search");
    cx.simulate_input("copy-on-select clipboard");
    for expected in [false, true] {
        click(cx, "settings-toggle-copy-on-select");
        model.read_with(cx, |model, _| {
            assert!(model.settings.clipboard.copy_on_select);
            assert_eq!(model.terminal.options.copy_on_select, Some(expected));
        });
        assert!(
            muxy_app_core::settings::TerminalSettings::load_native(&path)
                .is_ok_and(|saved| saved.options.copy_on_select == Some(expected))
        );
    }
}

#[muxy_ui::test]
fn terminal_preferences_apply_to_live_panes_preserve_zoom_and_reject_invalid_edits(
    cx: &mut TestAppContext,
) {
    use muxy_app_core::settings::{CellHeight, TerminalSettings};

    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let (boot, _) = stub_boot(state);
    let path = boot.state_path.with_file_name("terminal.toml");
    let (model, cx) = settings_tab(boot, cx);
    select_terminal(&model, cx);
    model.update(cx, |model, cx| {
        assert_eq!(model.grids.len(), 1);
        let pane = model.grids.values().next().expect("pane").view.clone();
        pane.update(cx, |pane, _| pane.terminal.font_size = 20.0);
        model.change_preference(Change::Field("background-opacity", "65".into()), cx);
        model.change_preference(Change::Field("adjust-cursor-thickness", "2".into()), cx);
        model.change_preference(Change::Terminal("cursor-style", "bar".into()), cx);
        model.change_preference(Change::Terminal("copy-on-select", "true".into()), cx);
        model.change_preference(Change::Field("selection-word-chars", "/_".into()), cx);
        assert_eq!(pane.read(cx).terminal.font_size, 20.0);
        assert_eq!(
            pane.read(cx).terminal.options.background_opacity,
            Some(0.65)
        );
        assert_eq!(
            pane.read(cx).terminal.options.cursor_thickness,
            CellHeight::Pixels(2)
        );
        assert_eq!(pane.read(cx).terminal.options.copy_on_select, Some(true));
        assert_eq!(pane.read(cx).terminal.options.selection_word_chars, "/_");
        assert_eq!(
            model.palette.cursor_style,
            Some(muxy_protocol::CursorShape::Bar)
        );
        let saved = TerminalSettings::load_native(&path).expect("saved preferences");
        assert_eq!(saved, model.terminal);
        model.change_preference(Change::Field("background-opacity", "invalid".into()), cx);
        assert!(
            settings_view(model)
                .read(cx)
                .errors
                .contains_key("background-opacity")
        );
        assert_eq!(
            TerminalSettings::load_native(&path).expect("unchanged preferences"),
            saved
        );
        assert_eq!(pane.read(cx).terminal.options, saved.options);
        model.reload_configuration(cx);
        assert_eq!(pane.read(cx).terminal.font_size, 20.0);
        assert_eq!(model.terminal, saved);
    });
}

#[muxy_ui::test]
fn invalid_queued_server_fields_do_not_stall_later_changes_or_allow_early_connect(
    cx: &mut TestAppContext,
) {
    let state = AppState::bootstrap().expect("state");
    let (boot, requests) = stub_boot(state);
    let (view, cx) = settings_tab(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        let settings = muxy_protocol::ServerSettingsDoc { default_shell: None, history_budget_bytes: 1024 * 1024, shell_integration: true, resume_programs: Some(true), resume_allowlist: Some(vec!["claude".into()]) };
        model.server_preferences.document = Some(settings.clone());
        model.server_preferences.busy = true;
        model.change_preference(Change::Field("history-budget", "invalid".into()), cx);
        model.change_preference(Change::ShellIntegration(false), cx);
        model.receive_server_settings(Ok(settings), cx);
        assert!(model.server_preferences.busy);
        assert!(model.server_preferences.pending.is_empty());
        assert!(settings_view(model).read(cx).errors.contains_key("history-budget"));
        assert!(requests.try_iter().any(|(_, work)| matches!(work, Work::WriteServerSettings(settings) if !settings.shell_integration)));
        model.server_preferences.control_busy = true;
        model.disconnect(ServerId::local(), cx);
        model.connect(cx);
        assert_eq!(model.servers.local.generation, 1);
        assert!(requests.try_iter().all(|(_, work)| !matches!(work, Work::Connect)));
    });
}

#[muxy_ui::test]
fn terminal_slider_previews_without_writing_and_saves_when_settings_close(cx: &mut TestAppContext) {
    use muxy_app_core::settings::TerminalSettings;
    let (boot, _) = stub_boot(AppState::bootstrap().expect("state"));
    let path = boot.state_path.with_file_name("terminal.toml");
    let (model, settings) = settings_tab(boot, cx);
    let original = TerminalSettings::load_native(&path).expect("original");
    click(settings, "settings-category-Terminal");
    let position = settings
        .debug_bounds("terminal-slider-font-size")
        .expect("font slider")
        .center();
    settings.simulate_event(runtime::MouseDownEvent {
        position,
        button: runtime::MouseButton::Left,
        click_count: 1,
        ..Default::default()
    });
    settings.run_until_parked();
    let preview = model.read_with(settings, |model, _| model.terminal.clone());
    assert_ne!(preview.font_size, original.font_size);
    assert_eq!(
        TerminalSettings::load_native(&path).expect("unwritten preview"),
        original
    );
    settings.dispatch_action(crate::views::settings::CloseSettings);
    settings.run_until_parked();
    model.read_with(cx, |model, _| {
        assert!(model.terminal_preview.is_none());
        assert_eq!(
            TerminalSettings::load_native(&path).expect("saved slider"),
            preview
        );
    });
}

#[muxy_ui::test]
fn terminal_preview_preserves_concurrent_edits_and_rolls_back_failed_saves(
    cx: &mut TestAppContext,
) {
    use muxy_app_core::settings::TerminalSettings;
    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let (boot, _) = stub_boot(state);
    let path = boot.state_path.with_file_name("terminal.toml");
    let (model, cx) = settings_tab(boot, cx);
    select_terminal(&model, cx);
    model.update(cx, |model, cx| {
        let pane = model.grids.values().next().expect("pane").view.clone();
        pane.update(cx, |pane, _| pane.terminal.font_size = 20.0);
        model.preview_terminal_preference("background-transparency", "30", cx);
        model.preview_terminal_preference("background-transparency", "40", cx);
        TerminalSettings::edit_native(&path, |external| {
            external.set_preference("padding-right", "31")
        })
        .expect("external edit");
        model.change_preference(Change::Terminal("background-transparency", "40".into()), cx);
        assert_eq!(model.terminal.options.padding_x[1], 31.0);
        assert_eq!(model.terminal.options.background_opacity, Some(0.6));
        assert_eq!(pane.read(cx).terminal.font_size, 20.0);
        let saved = model.terminal.clone();
        model.preview_terminal_preference("font-size", "32", cx);
        model.preview_terminal_preference("font-size", &saved.font_size.to_string(), cx);
        model.change_preference(
            Change::Terminal("font-size", saved.font_size.to_string()),
            cx,
        );
        assert_eq!(pane.read(cx).terminal.font_size, 20.0);
        model.preview_terminal_preference("font-size", "32", cx);
        model.reload_configuration(cx);
        assert_eq!(pane.read(cx).terminal.font_size, 32.0);
        std::fs::write(&path, "invalid native config").expect("corrupt file");
        model.change_preference(Change::Terminal("font-size", "32".into()), cx);
        assert_eq!(model.terminal, saved);
        assert_eq!(pane.read(cx).terminal.font_size, 20.0);
        assert!(model.terminal_preview.is_none());
        assert_eq!(
            std::fs::read_to_string(&path).expect("preserved file"),
            "invalid native config"
        );
        assert!(
            settings_view(model)
                .read(cx)
                .errors
                .contains_key("font-size")
        );
    });
}

#[muxy_ui::test]
fn terminal_reset_asks_first_then_restores_every_default_on_the_page(cx: &mut TestAppContext) {
    use muxy_app_core::settings::{NewPaneDirectory, TerminalSettings};
    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let (boot, _) = stub_boot(state);
    let path = boot.state_path.with_file_name("terminal.toml");
    let app_settings = boot.state_path.with_file_name("settings.toml");
    let (model, settings) = settings_tab(boot, cx);
    model.update(settings, |model, cx| {
        model.change_preference(Change::Terminal("scroll-discrete", "4.5".into()), cx);
        model.change_preference(Change::Terminal("cursor-style", "bar".into()), cx);
        model.change_preference(Change::Field("background", "not a color".into()), cx);
        model.change_preference(Change::Directory(NewPaneDirectory::Current), cx);
        assert!(
            settings_view(model)
                .read(cx)
                .errors
                .contains_key("background")
        );
    });
    click(settings, "settings-search");
    settings.simulate_input("reset terminal settings");
    click(settings, "settings-button-terminal-reset");
    assert!(settings.has_pending_prompt());
    settings.simulate_prompt_answer("Cancel");
    settings.run_until_parked();
    model.read_with(settings, |model, _| {
        assert_eq!(model.terminal.options.scroll_discrete, 4.5);
    });
    click(settings, "settings-button-terminal-reset");
    settings.simulate_prompt_answer("Reset");
    settings.run_until_parked();
    model.read_with(settings, |model, cx| {
        assert_eq!(model.terminal, TerminalSettings::default());
        assert_eq!(
            TerminalSettings::load_native(&path).expect("saved defaults"),
            model.terminal
        );
        assert_eq!(
            model.settings.panes.new_pane_directory,
            NewPaneDirectory::Project
        );
        assert!(model.palette.cursor_style.is_none());
        assert!(settings_view(model).read(cx).errors.is_empty());
    });
    assert_eq!(
        muxy_app_core::settings::Settings::load(&app_settings)
            .expect("saved app settings")
            .panes
            .new_pane_directory,
        NewPaneDirectory::Project
    );
    click(settings, "settings-button-terminal-reset");
    assert!(!settings.has_pending_prompt());
    select_terminal(&model, settings);
    model.read_with(settings, |model, cx| {
        let pane = model.grids.values().next().expect("pane").view.read(cx);
        assert_eq!(pane.terminal, model.terminal);
    });
}

#[cfg(not(windows))]
#[muxy_ui::test]
fn each_quick_terminal_reset_leaves_the_other_slider_alone(cx: &mut TestAppContext) {
    use muxy_core::quick_terminal::limits::{DEFAULT_BLUR, DEFAULT_TRANSPARENCY};
    let (boot, _) = stub_boot(state_with_project());
    let (model, cx) = settings_tab(boot, cx);
    cx.simulate_resize(size(px(1920.0), px(3000.0)));
    model.update(cx, |model, cx| {
        model.change_preference(Change::QuickNumber("quick-transparency", 40), cx);
        model.change_preference(Change::QuickNumber("quick-blur", 30), cx);
    });
    let view = model.read_with(cx, |model, _| settings_view(model));
    view.update(cx, |view, cx| {
        view.show_page(crate::views::settings::Category::QuickTerminal, cx);
    });
    click(cx, "settings-button-quick-blur-reset");
    model.read_with(cx, |model, _| {
        assert_eq!(model.settings.quick_terminal.blur, DEFAULT_BLUR);
        assert_eq!(model.settings.quick_terminal.transparency, 40);
    });
    model.update(cx, |model, cx| {
        model.change_preference(Change::QuickNumber("quick-blur", 30), cx);
    });
    click(cx, "settings-button-quick-transparency-reset");
    model.read_with(cx, |model, _| {
        assert_eq!(model.settings.quick_terminal.blur, 30);
        assert_eq!(
            model.settings.quick_terminal.transparency,
            DEFAULT_TRANSPARENCY
        );
    });
}

#[cfg(not(windows))]
#[muxy_ui::test]
fn a_browser_profile_without_a_name_is_refused_at_its_field(cx: &mut TestAppContext) {
    let (boot, _) = stub_boot(state_with_project());
    let (model, cx) = settings_tab(boot, cx);
    cx.simulate_resize(size(px(1920.0), px(3000.0)));
    let view = model.read_with(cx, |model, _| settings_view(model));
    view.update(cx, crate::views::settings::SettingsView::show_browser);
    click(cx, "settings-add-browser-profile");
    model.update(cx, |model, cx| {
        assert_eq!(model.settings_browser_profiles().len(), 1);
        assert!(
            settings_view(model)
                .read(cx)
                .errors
                .contains_key("browser-profile-name")
        );
    });
    cx.simulate_input("Work");
    cx.simulate_keystrokes("enter");
    model.update(cx, |model, cx| {
        let profiles = model.settings_browser_profiles();
        assert!(profiles.iter().any(|profile| profile.name == "Work"));
        assert_eq!(profiles.len(), 2);
        assert!(settings_view(model).read(cx).errors.is_empty());
    });
}

#[muxy_ui::test]
fn terminal_key_bindings_apply_atomically_and_never_take_a_command_shortcut(
    cx: &mut TestAppContext,
) {
    use muxy_app_core::settings::{CustomCommand, TerminalAction, TerminalEdit, TerminalSettings};
    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let (boot, _) = stub_boot(state);
    let path = boot.state_path.with_file_name("terminal.toml");
    let (model, cx) = settings_tab(boot, cx);
    select_terminal(&model, cx);
    model.update(cx, |model, cx| {
        let pane = model.grids.values().next().expect("pane").view.clone();
        let command = CustomCommand::new("Build".into(), "cargo build".into());
        let id = command.shortcut_id();
        model.change_preference(Change::Command(command, None), cx);
        model.change_preference(
            Change::Binding(id, Some("ctrl-alt-c".parse().expect("chord"))),
            cx,
        );
        let chord = |value: &str| value.parse().expect("chord");
        let edit = |previous: Option<&str>, binding: Option<(&str, &str)>| {
            Change::TerminalEdit(TerminalEdit::Binding {
                previous: previous.map(chord),
                binding: binding.map(|(key, action)| (chord(key), action.to_owned())),
            })
        };
        model.change_preference(edit(None, Some(("ctrl-alt-x", "text:\\e[A"))), cx);
        let saved = TerminalSettings::load_native(&path).expect("saved");
        assert_eq!(saved, model.terminal);
        assert_eq!(
            pane.read(cx)
                .terminal
                .keybindings
                .action(&chord("ctrl-alt-x")),
            Some(&TerminalAction::Text(b"\x1b[A".to_vec()))
        );

        model.change_preference(
            edit(
                Some("ctrl-alt-x"),
                Some(("ctrl-alt-c", "copy_to_clipboard")),
            ),
            cx,
        );
        assert!(
            settings_view(model)
                .read(cx)
                .errors
                .contains_key("terminal-keybindings")
        );
        assert_eq!(model.terminal, saved);
        assert_eq!(TerminalSettings::load_native(&path).expect("kept"), saved);

        model.change_preference(
            edit(
                Some("ctrl-alt-x"),
                Some(("ctrl-alt-y", "paste_from_clipboard")),
            ),
            cx,
        );
        let bindings = &model.terminal.keybindings;
        assert_eq!(bindings.action(&chord("ctrl-alt-x")), None);
        assert_eq!(
            bindings.action(&chord("ctrl-alt-y")),
            Some(&TerminalAction::Paste)
        );
        model.change_preference(edit(Some("ctrl-alt-y"), None), cx);
        assert!(model.terminal.keybindings.bindings.is_empty());
        assert_eq!(
            TerminalSettings::load_native(&path).expect("saved"),
            model.terminal
        );
    });
}

#[muxy_ui::test]
fn hand_edits_to_terminal_settings_load_when_settings_regains_focus(cx: &mut TestAppContext) {
    use muxy_app_core::settings::TerminalSettings;
    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let (boot, _) = stub_boot(state);
    let path = boot.state_path.with_file_name("terminal.toml");
    let (model, settings) = settings_tab(boot, cx);
    let tab = model.read_with(settings, |model, _| model.state.settings_tab().unwrap().1);
    let focus_main = |settings: &mut VisualTestContext| {
        select_terminal(&model, settings);
    };
    let focus_settings = |settings: &mut VisualTestContext| {
        model.update(settings, |model, cx| model.select_tab(tab, cx));
        settings.run_until_parked();
    };

    focus_main(settings);
    let edited = TerminalSettings::edit_native(&path, |edited| {
        edited.set_preference("font-size", "19")?;
        edited.set_preference("background", "#102030")
    })
    .expect("hand edit");
    focus_settings(settings);
    model.read_with(settings, |model, _| {
        assert_eq!(model.terminal, edited);
        assert_eq!(model.palette.background, 0x10_2030);
    });

    focus_main(settings);
    model.read_with(settings, |model, cx| {
        let pane = model.grids.values().next().expect("pane").view.read(cx);
        assert_eq!(pane.terminal.font_size, 19.0);
    });
    std::fs::write(&path, "font_size = ").expect("broken hand edit");
    focus_settings(settings);
    model.read_with(settings, |model, cx| {
        assert_eq!(model.terminal, edited);
        assert!(
            settings_view(model)
                .read(cx)
                .errors
                .contains_key("configuration")
        );
    });
}

#[muxy_ui::test]
fn application_errors_leave_settings_when_dismissed(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (model, settings) = settings_tab(boot, cx);
    let shown = |settings: &mut VisualTestContext| {
        settings.run_until_parked();
        model.read_with(settings, |model, cx| {
            settings_view(model)
                .read(cx)
                .errors
                .get("application")
                .cloned()
        })
    };

    model.update(settings, |model, cx| {
        model.fail("couldn't commit".into(), cx);
    });
    assert_eq!(shown(settings).as_deref(), Some("couldn't commit"));
    click(settings, "settings-dismiss-application-error");
    assert_eq!(shown(settings), None);
    model.update(settings, |model, cx| {
        assert_eq!(model.visible_error(), None);
        model.set_configuration_error(Some("broken terminal.toml".into()));
        cx.notify();
    });
    assert_eq!(shown(settings), None);

    model.update(settings, |model, cx| {
        model.fail_detail("couldn't commit".into(), "nothing staged", cx);
    });
    assert_eq!(shown(settings).as_deref(), Some("couldn't commit"));
    model.update(settings, AppModel::dismiss_problem);
    assert_eq!(shown(settings), None);
    model.read_with(settings, |model, _| {
        assert_eq!(
            model
                .problems()
                .next()
                .map(|problem| (problem.source, problem.title)),
            Some((ToastSource::Configuration, "broken terminal.toml"))
        );
    });
}

#[muxy_ui::test]
fn configuration_errors_in_settings_can_be_dismissed(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (model, settings) = settings_tab(boot, cx);
    let view = model.read_with(settings, |model, _| settings_view(model));
    view.update(settings, |view, cx| {
        view.set_error("configuration", Some("Could not open terminal.toml"), cx);
    });
    click(settings, "settings-dismiss-configuration-error");
    view.read_with(settings, |view, _| {
        assert!(!view.errors.contains_key("configuration"));
    });
}

#[muxy_ui::test]
fn a_zoomed_pane_stays_zoomed_through_hiding_and_a_settings_reload(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let home = project_id(&state);
    let first = state.open_terminal_tab(home).expect("tab");
    let pane = first_project(&state).tabs[0].panes[0].id;
    let second = state.open_terminal_tab(home).expect("tab");
    state.select_tab(home, first).expect("select");
    let (boot, _) = stub_boot(state);
    let (model, cx) = launch(boot, cx);
    model.update(cx, |model, cx| {
        let view = model.terminal(&pane).expect("pane").view.clone();
        view.update(cx, |pane, _| pane.terminal.font_size = 20.0);

        model.select_tab(second, cx);
        assert!(model.terminal(&pane).is_none());
        assert_eq!(model.pane_zoom(pane), Some(20.0));
        model.reload_configuration(cx);

        model.select_tab(first, cx);
        let view = model.terminal(&pane).expect("pane").view.clone();
        assert_eq!(view.read(cx).terminal.font_size, 20.0);
        model.reload_configuration(cx);
        assert_eq!(view.read(cx).terminal.font_size, 20.0);
        assert_eq!(view.read(cx).zoomed_font_size(), Some(20.0));
    });
}

#[muxy_ui::test]
fn dismissing_a_picker_returns_the_keyboard_to_its_trigger(cx: &mut TestAppContext) {
    let (model, cx) = restored_settings_tab(cx);
    click(cx, "settings-search");
    cx.simulate_input("cursor-style");
    let trigger = |cx: &mut VisualTestContext| {
        muxy_ui::testing::accessibility_tree(cx)
            .into_iter()
            .find(|node| node["role"] == "ComboBox")
            .expect("search result")
    };
    for _ in 0..40 {
        cx.simulate_keystrokes("tab");
        if trigger(cx)["focused"] == true {
            break;
        }
    }
    assert_eq!(trigger(cx)["focused"], true);
    cx.simulate_keystrokes("enter");
    assert_eq!(trigger(cx)["expanded"], true);
    cx.simulate_keystrokes("escape");
    assert_eq!(trigger(cx)["expanded"], false);
    assert_eq!(trigger(cx)["focused"], true);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    model.read_with(cx, |model, _| assert!(model.settings_picker_open()));
}

#[muxy_ui::test]
fn settings_dropdown_dismissal_clears_the_open_picker(cx: &mut TestAppContext) {
    use crate::views::settings::Category;

    let (model, cx) = restored_settings_tab(cx);
    let open =
        |cx: &mut VisualTestContext| model.read_with(cx, |model, _| model.settings_picker_open());
    for (category, section, trigger) in [
        (Category::Appearance, "Themes", "settings-picker-dark-theme"),
        (Category::Terminal, "Font", "settings-picker-font-family"),
        (Category::Terminal, "Cursor", "settings-picker-cursor-style"),
    ] {
        cx.update(|window, cx| {
            settings_view(model.read(cx)).update(cx, |view, cx| {
                view.select_category(category, Some(section), window, cx);
            });
        });
        cx.run_until_parked();
        for target in [None, Some(trigger), Some("settings-search")] {
            click(cx, "settings-search");
            click(cx, trigger);
            assert!(open(cx), "{trigger} failed to open");
            if category == Category::Appearance {
                cx.simulate_keystrokes("down enter");
                cx.run_until_parked();
                assert!(open(cx));
            }
            if let Some(target) = target {
                let position = cx.debug_bounds(target).expect("outside the list").center();
                cx.simulate_mouse_down(position, runtime::MouseButton::Left, Modifiers::none());
                cx.run_until_parked();
                assert!(!open(cx), "{trigger} remained open on press");
                cx.simulate_mouse_up(position, runtime::MouseButton::Left, Modifiers::none());
                cx.run_until_parked();
            } else {
                cx.simulate_keystrokes("escape");
                cx.run_until_parked();
            }
            assert!(!open(cx), "{trigger} remained open after {target:?}");
            assert!(cx.debug_bounds("settings-dropdown").is_none());
            cx.simulate_keystrokes("enter");
            cx.run_until_parked();
            assert!(open(cx), "{trigger} lost focus after {target:?}");
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
            assert!(!open(cx));
        }
    }
}

#[muxy_ui::test]
fn typing_in_a_terminal_picker_selects_the_match_by_id_and_title(cx: &mut TestAppContext) {
    let (model, cx) = restored_settings_tab(cx);
    click(cx, "settings-search");
    cx.simulate_input("cursor-style");
    click(cx, "settings-picker-cursor-style");
    cx.simulate_input("BLOCK out");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    model.read_with(cx, |model, _| {
        assert_eq!(
            model.terminal.options.cursor_style,
            Some(muxy_protocol::CursorShape::Hollow)
        );
    });
}

fn click_settings_picker_outside_split<'a>(
    direction: Direction,
    ratio: f32,
    setting: &str,
    picker: &'static str,
    row: &'static str,
    height: f32,
    cx: &'a mut TestAppContext,
) -> (Entity<AppModel>, &'a mut VisualTestContext) {
    let mut state = state_with_project();
    let tab = state
        .show_settings_tab(Some(project_id(&state)), "Settings")
        .expect("settings");
    let pane = state.window().active_pane.unwrap();
    state.split_pane(pane, direction).expect("split");
    state.set_ratio(tab, &[], ratio).expect("ratio");
    state.focus_pane(pane).expect("settings focus");
    let (boot, _) = stub_boot(state);
    let (model, cx) = settings_tab(boot, cx);
    cx.simulate_resize(size(px(1000.0), px(height)));
    click(cx, "settings-search");
    cx.simulate_input(setting);
    click(cx, picker);
    model.read_with(cx, |model, _| {
        let coverage = model.coverage();
        assert!(coverage.hides_terminal_scroll());
        assert!(coverage.hides_webviews());
        assert!(coverage.hides_spinners());
    });
    let pane = cx.debug_bounds("settings-view").expect("settings bounds");
    let row = cx.debug_bounds(row).expect("picker row");
    let point = runtime::point(row.right() - px(8.0), row.center().y);
    assert!(!pane.contains(&point), "picker extends beyond its split");
    cx.simulate_click(point, Modifiers::default());
    cx.run_until_parked();
    (model, cx)
}

#[muxy_ui::test]
fn settings_picker_is_clickable_outside_a_narrow_split(cx: &mut TestAppContext) {
    let (model, cx) = click_settings_picker_outside_split(
        Direction::Right,
        0.15,
        "light-theme",
        "settings-picker-light-theme",
        "picker-row-Muxy",
        2000.0,
        cx,
    );
    model.read_with(cx, |model, _| {
        assert_eq!(model.appearance.light_theme, "Muxy");
    });
}

#[muxy_ui::test]
fn settings_picker_is_clickable_outside_a_short_split(cx: &mut TestAppContext) {
    let (model, cx) = click_settings_picker_outside_split(
        Direction::Down,
        0.3,
        "cursor-style",
        "settings-picker-cursor-style",
        "picker-row-block_hollow",
        800.0,
        cx,
    );
    model.read_with(cx, |model, cx| {
        assert_eq!(
            model.terminal.options.cursor_style,
            Some(muxy_protocol::CursorShape::Hollow)
        );
        assert!(
            model
                .settings_tab
                .as_ref()
                .unwrap()
                .root
                .read(cx)
                .overlay
                .is_none()
        );
        assert!(!model.settings_picker_open());
    });
}

#[muxy_ui::test]
fn the_interface_size_resizes_the_app_live_and_is_saved(cx: &mut TestAppContext) {
    use muxy_app_core::settings::InterfaceSize;
    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let (boot, _) = stub_boot(state);
    let path = boot.state_path.with_file_name("settings.toml");
    let (model, cx) = settings_tab(boot, cx);
    assert_eq!(
        cx.debug_bounds("tab-strip").expect("strip").size.height,
        px(32.0)
    );
    let view = model.read_with(cx, |model, _| settings_view(model));
    assert_eq!(
        view.read_with(cx, |view, _| view.scale()),
        (1.0_f32.to_bits(), 1.15_f32.to_bits())
    );

    click(cx, "settings-category-Appearance");
    click(cx, "settings-segment-interface-size-huge");

    model.read_with(cx, |model, _| {
        assert_eq!(model.appearance.interface_size, InterfaceSize::Huge);
        assert_eq!(model.metrics, Metrics::new(1.40));
    });
    assert_eq!(
        view.read_with(cx, |view, _| view.scale()),
        (1.40_f32.to_bits(), (1.40_f32 * 1.15).to_bits())
    );
    assert_eq!(
        cx.debug_bounds("tab-strip").expect("strip").size.height,
        px((32.0_f32 * 1.40).round())
    );
    let saved = std::fs::read_to_string(&path).expect("saved settings");
    assert!(saved.contains("interface_size = \"huge\""), "{saved}");

    click(cx, "settings-segment-interface-size-regular");
    model.read_with(cx, |model, _| {
        assert_eq!(model.metrics, Metrics::new(1.0));
    });
    assert_eq!(
        cx.debug_bounds("tab-strip").expect("strip").size.height,
        px(32.0)
    );
}

#[muxy_ui::test]
fn the_interface_size_applies_at_launch(cx: &mut TestAppContext) {
    use muxy_app_core::settings::InterfaceSize;
    let state = AppState::bootstrap().expect("state");
    let (mut boot, _) = stub_boot(state);
    boot.settings.appearance.interface_size = InterfaceSize::Large;
    let (model, cx) = settings_tab(boot, cx);
    model.read_with(cx, |model, _| {
        assert_eq!(model.metrics, Metrics::new(1.12));
    });
    cx.update(|window, _| assert_eq!(window.rem_size(), px(16.0 * 1.12)));
}

#[muxy_ui::test]
fn the_size_row_stays_on_screen_when_the_interface_grows(cx: &mut TestAppContext) {
    let state = AppState::bootstrap().expect("state");
    let (boot, _) = stub_boot(state);
    let (model, cx) = settings_tab(boot, cx);
    click(cx, "settings-category-Appearance");
    let selector = "settings-segment-interface-size-huge";
    let status_bar = px(40.0);
    let fitted = cx.debug_bounds(selector).expect("size row").bottom() + status_bar;
    cx.simulate_resize(size(px(1200.0), fitted));
    cx.run_until_parked();

    click(cx, selector);
    cx.run_until_parked();

    let row = cx.debug_bounds(selector).expect("size row");
    let visible = fitted - model.read_with(cx, |model, _| model.metrics.status_bar_height());
    assert!(
        row.bottom() <= visible,
        "the Size row ends at {:?}, below the visible {visible:?}",
        row.bottom(),
    );

    cx.simulate_event(runtime::ScrollEvent {
        position: row.center(),
        delta: runtime::ScrollDelta::Pixels(runtime::point(px(0.0), px(200.0))),
        ..Default::default()
    });
    cx.run_until_parked();
    let scrolled = cx.debug_bounds(selector).expect("size row");
    assert!(
        scrolled.top() > row.top(),
        "scrolling away brought the Size row back to {:?}",
        scrolled.top(),
    );
}

fn sidebar_extension_boot() -> (tempfile::TempDir, Boot) {
    let root = tempfile::tempdir().expect("directory");
    let directory = root.path().join("extensions/workspace-nav");
    std::fs::create_dir_all(&directory).expect("extension");
    std::fs::write(directory.join("index.html"), "<!doctype html>").expect("page");
    std::fs::write(
        directory.join("package.json"),
        serde_json::json!({
            "name": "workspace-nav",
            "version": "0.1.0",
            "muxy": { "sidebar": { "id": "main", "title": "Workspace", "entry": "index.html" } }
        })
        .to_string(),
    )
    .expect("manifest");
    muxy_app_core::extensions::Registry::load(root.path())
        .set_enabled("workspace-nav", true)
        .expect("enabled");
    let (mut boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    boot.state_path = root.path().join("state.json");
    (root, boot)
}

#[muxy_ui::test]
fn the_active_sidebar_row_shows_before_any_extension_provides_one(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("directory");
    let (mut boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    boot.state_path = root.path().join("state.json");
    let (model, cx) = settings_tab(boot, cx);
    cx.simulate_resize(size(px(1920.0), px(1600.0)));
    click(cx, "settings-category-Appearance");
    assert!(model.read_with(cx, |model, _| model.extension_sidebars().is_empty()));
    assert!(cx.debug_bounds("settings-row-extension-sidebar").is_some());
    click(cx, "settings-picker-extension-sidebar");
    assert!(cx.debug_bounds("settings-dropdown").is_some());
}

#[muxy_ui::test]
fn agents_panel_options_show_only_where_they_apply(cx: &mut TestAppContext) {
    use muxy_app_core::settings::{AgentsPanelDensity, AgentsPanelGrouping};
    let root = tempfile::tempdir().expect("directory");
    let (mut boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    boot.state_path = root.path().join("state.json");
    boot.settings.appearance.agents_panel_density = AgentsPanelDensity::Compact;
    boot.settings.appearance.agents_panel_grouping = AgentsPanelGrouping::Worktrees;
    let (_model, cx) = settings_tab(boot, cx);
    click(cx, "settings-category-Appearance");
    assert!(
        cx.debug_bounds("settings-row-agents-panel-idle-time")
            .is_some()
    );
    assert!(
        cx.debug_bounds("settings-row-agents-panel-project-colors")
            .is_none(),
        "a compact row's icon is its only mark"
    );
    assert!(
        cx.debug_bounds("settings-row-agents-panel-grouped")
            .is_none(),
        "worktree rows are already one per project"
    );
}

#[muxy_ui::test]
fn project_colors_are_offered_only_beside_agent_icons(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().expect("directory");
    let (mut boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    boot.state_path = root.path().join("state.json");
    boot.settings.appearance.agents_panel_icon = muxy_app_core::settings::AgentsPanelIcon::Project;
    let (_model, cx) = settings_tab(boot, cx);
    click(cx, "settings-category-Appearance");
    assert!(
        cx.debug_bounds("settings-row-agents-panel-grouped")
            .is_some()
    );
    assert!(
        cx.debug_bounds("settings-row-agents-panel-project-colors")
            .is_none(),
        "a project icon already wears its project's color"
    );
}

#[muxy_ui::test]
fn an_extension_sidebar_is_listed_chosen_and_falls_back_when_disabled(cx: &mut TestAppContext) {
    let (_root, boot) = sidebar_extension_boot();
    let (model, cx) = settings_tab(boot, cx);
    wait_for_extensions(&model, cx);
    model.read_with(cx, |model, _| {
        assert_eq!(
            model.extension_sidebars(),
            [("workspace-nav".to_owned(), "Workspace".to_owned())]
        );
        assert!(!model.extension_sidebar_active());
    });
    cx.simulate_resize(size(px(1920.0), px(1600.0)));
    click(cx, "settings-category-Appearance");
    click(cx, "settings-picker-extension-sidebar");
    click(cx, "picker-row-workspace-nav");
    model.update(cx, |model, _| {
        assert_eq!(model.appearance.extension_sidebar, "workspace-nav");
        assert!(model.extension_sidebar_active());
        model
            .extensions
            .registry
            .set_enabled("workspace-nav", false)
            .expect("disabled");
        assert!(!model.extension_sidebar_active());
        assert_eq!(model.appearance.extension_sidebar, "workspace-nav");
    });
}

#[muxy_ui::test]
fn reloading_applies_settings_changed_on_disk_and_keeps_them_when_invalid(cx: &mut TestAppContext) {
    use muxy_app_core::settings::keys::Profile;
    use muxy_app_core::settings::{NewPaneDirectory, Settings};
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = settings_tab(boot, cx);
    view.update(cx, |model, cx| {
        let profile = Profile::new(model.path.parent().expect("profile"));
        profile
            .set("panes.new_pane_directory", "current")
            .expect("set");
        profile
            .set("clipboard.copy_on_select", "true")
            .expect("set");
        profile.set("terminal.font_size", "21").expect("set");
        model.reload_settings(cx).expect("reload");
        assert_eq!(
            model.settings.panes.new_pane_directory,
            NewPaneDirectory::Current
        );
        assert!(model.settings.clipboard.copy_on_select);
        assert_eq!(model.terminal.font_size, 21.0);

        let applied: Settings = model.settings.clone();
        std::fs::write(
            profile.settings_path(),
            "[panes\nnew_pane_directory = \"project\"\n",
        )
        .expect("write");
        assert!(model.reload_settings(cx).is_err());
        assert_eq!(model.settings, applied);
    });
}

#[muxy_ui::test]
fn sliders_keep_their_place_while_dragging_and_save_once_on_release(cx: &mut TestAppContext) {
    let (boot, _) = stub_boot(AppState::bootstrap().expect("state"));
    let path = boot.state_path.with_file_name("settings.toml");
    let (model, settings) = settings_tab(boot, cx);
    click(settings, "settings-category-Composer");
    let selector = "settings-slider-row-composer-line-height";
    let row = settings.debug_bounds(selector).expect("line height slider");
    let saved = || std::fs::read_to_string(&path).unwrap_or_default();
    let before = saved();
    let at = |x: f32| runtime::point(row.origin.x + px(x), row.center().y);
    settings.simulate_event(runtime::MouseDownEvent {
        position: at(2.0),
        button: runtime::MouseButton::Left,
        click_count: 1,
        ..Default::default()
    });
    settings.run_until_parked();
    for x in [60.0, 120.0, 180.0] {
        settings.simulate_event(runtime::MouseMoveEvent {
            position: at(x),
            pressed_button: Some(runtime::MouseButton::Left),
            ..Default::default()
        });
        settings.run_until_parked();
        assert_eq!(
            settings.debug_bounds(selector),
            Some(row),
            "the slider moved"
        );
        assert_eq!(saved(), before, "saved while dragging");
    }
    settings.simulate_event(runtime::MouseUpEvent {
        position: at(180.0),
        button: runtime::MouseButton::Left,
        click_count: 1,
        ..Default::default()
    });
    settings.run_until_parked();
    let height = model.read_with(settings, |model, _| model.settings.composer.line_height);
    assert!(height > 1.5, "{height}");
    let reloaded = muxy_app_core::settings::Settings::load(&path).expect("saved");
    assert_eq!(reloaded.composer.line_height, height);
}

#[muxy_ui::test]
fn reloading_keeps_a_cli_change_and_an_unsaved_field_of_the_same_section(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, settings) = settings_tab(boot, cx);
    settings.simulate_resize(size(px(1920.0), px(1080.0)));
    click(settings, "settings-field-width");
    settings.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a 1 4 0 0"
    } else {
        "ctrl-a 1 4 0 0"
    });
    view.update(settings, |model, cx| {
        assert_eq!(model.settings.window.default_size[0], 1200.0);
        let profile =
            muxy_app_core::settings::keys::Profile::new(model.path.parent().expect("profile"));
        profile.set("window.close_behavior", "detach").expect("set");
        model.reload_settings(cx).expect("reload");
        assert_eq!(model.settings.window.default_size[0], 1400.0);
        assert_eq!(
            model.settings.window.close_behavior,
            muxy_app_core::settings::CloseBehavior::Detach
        );
        let saved =
            muxy_app_core::settings::Settings::load(&profile.settings_path()).expect("load");
        assert_eq!(saved.window, model.settings.window);
    });
}

#[muxy_ui::test]
fn prompt_settings_persist_and_clear_in_settings_toml(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let path = boot.state_path.with_file_name("settings.toml");
    let (model, settings) = settings_tab(boot, cx);
    model.update(settings, |model, cx| {
        model.set_prompt_provider("xal", cx);
        model
            .try_change_preference(
                Change::Field(crate::prompt::PROMPT_MODEL, "  gpt-5.4  ".into()),
                cx,
            )
            .expect("model saved");
        model
            .try_change_preference(
                Change::Field(crate::prompt::PROMPT_INSTRUCTIONS, "  Be concise  ".into()),
                cx,
            )
            .expect("instructions saved");
        let saved = muxy_app_core::settings::Settings::load(&path).expect("load");
        assert_eq!(
            saved
                .ai
                .providers
                .get(crate::prompt::PROMPT_PROVIDER)
                .map(String::as_str),
            Some("xal")
        );
        assert_eq!(
            saved
                .ai
                .prompts
                .get(crate::prompt::PROMPT_MODEL)
                .map(String::as_str),
            Some("gpt-5.4")
        );
        assert_eq!(
            saved
                .ai
                .prompts
                .get(crate::prompt::PROMPT_INSTRUCTIONS)
                .map(String::as_str),
            Some("Be concise")
        );

        model.set_prompt_provider("", cx);
        model
            .try_change_preference(Change::Field(crate::prompt::PROMPT_MODEL, "   ".into()), cx)
            .expect("model cleared");
        model
            .try_change_preference(
                Change::Field(
                    crate::prompt::PROMPT_INSTRUCTIONS,
                    crate::prompt::DEFAULT_INSTRUCTIONS.into(),
                ),
                cx,
            )
            .expect("instructions restored");
        let saved = muxy_app_core::settings::Settings::load(&path).expect("load");
        assert!(
            !saved
                .ai
                .providers
                .contains_key(crate::prompt::PROMPT_PROVIDER)
        );
        assert!(!saved.ai.prompts.contains_key(crate::prompt::PROMPT_MODEL));
        assert!(
            !saved
                .ai
                .prompts
                .contains_key(crate::prompt::PROMPT_INSTRUCTIONS)
        );
    });
    settings.simulate_resize(size(px(1400.0), px(1800.0)));
    click(settings, "settings-category-AI");
    model.update(settings, |model, cx| {
        model
            .try_change_preference(
                Change::Field(crate::prompt::PROMPT_INSTRUCTIONS, "Custom rubric".into()),
                cx,
            )
            .expect("custom saved");
    });
    settings.run_until_parked();
    click(settings, "prompt-instructions-restore");
    settings.run_until_parked();
    let saved = muxy_app_core::settings::Settings::load(&path).expect("load");
    assert!(
        !saved
            .ai
            .prompts
            .contains_key(crate::prompt::PROMPT_INSTRUCTIONS)
    );
}

#[muxy_ui::test]
fn prompt_provider_picker_filters_and_enhance_flushes_dirty_model(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let path = boot.state_path.with_file_name("settings.toml");
    let (model, settings) = settings_tab(boot, cx);
    settings.simulate_resize(size(px(1400.0), px(1200.0)));
    model.update(settings, |model, cx| {
        model.ai.installed = vec![crate::ai::provider("xal").expect("xal")];
        model.set_prompt_provider("xal", cx);
    });

    click(settings, "settings-category-AI");
    click(settings, "settings-picker-prompt-provider");
    settings.simulate_input("codex");
    settings.run_until_parked();
    model.read_with(settings, |model, cx| {
        let Some(crate::views::settings::tab::SettingsOverlay::FieldPicker { picker, .. }) = &model
            .settings_tab
            .as_ref()
            .expect("tab")
            .root
            .read(cx)
            .overlay
        else {
            panic!("provider picker is not open");
        };
        let ids: Vec<_> = picker
            .read(cx)
            .items()
            .iter()
            .filter_map(|item| match item {
                muxy_ui::picker::PickerItem::Row(row) => Some(row.id.as_ref()),
                muxy_ui::picker::PickerItem::Section(_) => None,
            })
            .collect();
        assert_eq!(ids, vec!["codex"]);
    });
    settings.simulate_keystrokes("escape");
    settings.run_until_parked();

    click(settings, "settings-field-prompt-model");
    settings.simulate_input("big");
    settings.run_until_parked();
    model.update_in(settings, |model, window, cx| {
        assert!(
            !model
                .settings
                .ai
                .prompts
                .contains_key(crate::prompt::PROMPT_MODEL)
        );
        model
            .set_composer_text("fix the login bug".into(), window, cx)
            .expect("draft");
        model.enhance_prompt(cx);
        assert!(model.composer.enhancing.is_none());
        let composer = model.composer.view.as_ref().expect("composer").read(cx);
        assert!(
            composer
                .error
                .as_deref()
                .is_some_and(|error| error.contains("no confirmed model flag"))
        );
        let saved = muxy_app_core::settings::Settings::load(&path).expect("load");
        assert_eq!(
            saved
                .ai
                .prompts
                .get(crate::prompt::PROMPT_MODEL)
                .map(String::as_str),
            Some("big")
        );
    });
}

#[muxy_ui::test]
fn opening_settings_creates_home_when_no_local_projects_exist_and_reuses_existing_local_project(
    cx: &mut TestAppContext,
) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (model, cx) = settings_tab(boot, cx);
    model.read_with(cx, |model, _| {
        let home = home_project(&model.state);
        assert_eq!(home.name, "Home");
        assert_eq!(model.state.projects().len(), 1);
        assert_eq!(
            model.state.settings_tab().map(|(owner, _)| owner),
            Some(home.id)
        );
    });

    let mut state = AppState::bootstrap().expect("state");
    let existing = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
    let (boot, _requests) = stub_boot(state);
    let (model, cx) = settings_tab(boot, cx);
    model.read_with(cx, |model, _| {
        assert_eq!(model.state.projects().len(), 1);
        assert_eq!(
            model.state.settings_tab().map(|(owner, _)| owner),
            Some(existing)
        );
    });
}

#[muxy_ui::test]
fn local_server_rows_stay_on_the_page_but_refuse_changes_while_the_server_is_away(
    cx: &mut TestAppContext,
) {
    let (boot, requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = settings_tab(boot, cx);
    let settings = muxy_protocol::ServerSettingsDoc {
        default_shell: None,
        history_budget_bytes: 1024 * 1024,
        shell_integration: true,
        resume_programs: Some(true),
        resume_allowlist: Some(vec!["claude".into()]),
    };
    cx.update(|window, cx| {
        view.update(cx, |model, cx| {
            model.servers.local.connection = ConnectionState::Ready;
            model.show_settings_category(crate::views::settings::Category::LocalServer, window, cx);
            model.receive_server_settings(Ok(settings.clone()), cx);
        });
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("settings-toggle-shell-integration")
            .is_some()
    );

    view.update(cx, |model, cx| model.disconnect(ServerId::local(), cx));
    cx.run_until_parked();
    requests.try_iter().for_each(drop);
    click(cx, "settings-toggle-shell-integration");
    click(cx, "settings-toggle-resume-programs");
    view.read_with(cx, |model, cx| {
        assert_eq!(model.server_preferences.document, Some(settings));
        let errors = &settings_view(model).read(cx).errors;
        assert!(!errors.contains_key("shell-integration"));
        assert!(!errors.contains_key("resume-programs"));
    });
    assert!(
        requests
            .try_iter()
            .all(|(_, work)| !matches!(work, Work::WriteServerSettings(_)))
    );
}

#[muxy_ui::test]
fn a_restart_pressed_while_server_settings_save_asks_once_the_save_ends(cx: &mut TestAppContext) {
    let (boot, requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    let settings = muxy_protocol::ServerSettingsDoc {
        default_shell: None,
        history_budget_bytes: 1024 * 1024,
        shell_integration: true,
        resume_programs: None,
        resume_allowlist: None,
    };
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.server_preferences.document = Some(settings.clone());
        model.server_preferences.busy = true;
        model.confirm_server_control(ServerId::local(), true, model.window, cx);
    });
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    view.update(cx, |model, cx| {
        model.receive_server_settings(Ok(settings), cx);
    });
    cx.run_until_parked();
    requests.try_iter().for_each(drop);
    cx.simulate_prompt_answer("Restart");
    cx.run_until_parked();
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::StopServer { restart: true }))
    );
}

fn binding_delete_title() -> &'static str {
    let chord = crate::views::command_palette::chord_label("ctrl-alt-x");
    format!("Delete the Binding for {chord}?").leak()
}

#[muxy_ui::test]
fn small_deletions_in_settings_ask_first_and_cancel_keeps_them(cx: &mut TestAppContext) {
    use muxy_app_core::opener::FileRule;
    use muxy_app_core::settings::{CustomCommand, TerminalEdit};
    let mut state = state_with_project();
    state.open_terminal_tab(project_id(&state)).expect("tab");
    let (boot, _) = stub_boot(state);
    let (model, cx) = settings_tab(boot, cx);
    let command = CustomCommand::new("Deploy".into(), "./deploy.sh --prod".into());
    let delete_command: &'static str = format!("settings-delete-{}", command.shortcut_id()).leak();
    model.update(cx, |model, cx| {
        model.change_preference(Change::Command(command, None), cx);
        model.change_preference(
            Change::FileRule {
                previous: None,
                rule: FileRule {
                    pattern: "*.log".into(),
                    opener: "ask".into(),
                },
            },
            cx,
        );
        model.change_preference(
            Change::TerminalEdit(TerminalEdit::CodepointMap {
                previous: None,
                map: Some(("U+E000-U+F8FF".into(), "Menlo".into())),
            }),
            cx,
        );
        model.change_preference(
            Change::TerminalEdit(TerminalEdit::Binding {
                previous: None,
                binding: Some(("ctrl-alt-x".parse().expect("chord"), "text:hi".into())),
            }),
            cx,
        );
    });
    let kept = |cx: &mut VisualTestContext| {
        model.read_with(cx, |model, _| {
            [
                model.settings.commands.len(),
                model.settings.openers.file_rules.len(),
                model.terminal.font.codepoints.len(),
                model.terminal.keybindings.bindings.len(),
            ]
        })
    };
    assert_eq!(kept(cx), [1, 1, 1, 1]);
    let cases = [
        (
            3,
            "Key bindings",
            "settings-keybind-delete-0",
            binding_delete_title(),
            "Delete Binding",
        ),
        (
            0,
            "Deploy",
            delete_command,
            "Delete “Deploy”?",
            "Delete Command",
        ),
        (
            1,
            "file-rules",
            "settings-file-rule-remove-0",
            "Remove the Rule for “*.log”?",
            "Remove Rule",
        ),
        (
            2,
            "font-codepoint-map",
            "settings-codepoint-delete-0",
            "Delete the Font Map for U+E000-U+F8FF?",
            "Delete Map",
        ),
    ];
    for (index, query, button, title, label) in cases {
        cx.update(|window, cx| {
            model.update(cx, |model, cx| {
                model.show_settings_category(crate::views::settings::Category::General, window, cx);
            });
        });
        click(cx, "settings-search");
        cx.simulate_input(query);
        click(cx, button);
        assert_eq!(
            cx.pending_prompt().map(|(title, _)| title),
            Some(title.to_owned())
        );
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert_eq!(kept(cx)[index], 1, "{title}");
        click(cx, button);
        cx.simulate_prompt_answer(label);
        cx.run_until_parked();
        assert_eq!(kept(cx)[index], 0, "{title}");
    }
}

#[muxy_ui::test]
fn a_taken_shortcut_moves_only_after_the_replacement_is_confirmed(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (model, cx) = settings_tab(boot, cx);
    let before = model.read_with(cx, |model, _| model.settings.keymap.clone());
    let taken = before
        .chord(ShortcutId::SplitRight)
        .expect("split right")
        .clone();
    let record = |cx: &mut VisualTestContext| {
        model.update(cx, |model, cx| {
            let change = Change::Binding(ShortcutId::NewTab.name().into(), Some(taken.clone()));
            model.change_preference(change, cx);
        });
        cx.run_until_parked();
    };

    record(cx);
    model.read_with(cx, |model, _| assert_eq!(model.settings.keymap, before));
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    model.read_with(cx, |model, _| assert_eq!(model.settings.keymap, before));

    record(cx);
    cx.simulate_prompt_answer("Replace");
    cx.run_until_parked();
    model.read_with(cx, |model, _| {
        let keymap = &model.settings.keymap;
        assert_eq!(keymap.chord(ShortcutId::NewTab), Some(&taken));
        assert_eq!(keymap.chord(ShortcutId::SplitRight), None);
        let saved =
            muxy_app_core::settings::Settings::load(&model.path.with_file_name("settings.toml"))
                .expect("saved");
        assert_eq!(&saved.keymap, keymap);
    });
}

#[muxy_ui::test]
fn an_extension_shortcut_is_taken_and_reset_only_after_asking(cx: &mut TestAppContext) {
    const COMMAND: &str = "extension.greeter.hello";
    let root = tempfile::tempdir().expect("directory");
    let directory = root.path().join("extensions/greeter");
    std::fs::create_dir_all(&directory).expect("extension");
    std::fs::write(
        directory.join("package.json"),
        serde_json::json!({
            "name": "greeter",
            "version": "0.1.0",
            "muxy": { "commands": [{
                "id": "hello",
                "title": "Say Hello",
                "defaultShortcut": "ctrl+alt+j",
                "action": { "kind": "event" }
            }] }
        })
        .to_string(),
    )
    .expect("manifest");
    muxy_app_core::extensions::Registry::load(root.path())
        .set_enabled("greeter", true)
        .expect("enabled");
    let (mut boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    boot.state_path = root.path().join("state.json");
    let (model, cx) = settings_tab(boot, cx);
    wait_for_extensions(&model, cx);
    let bound = |cx: &mut VisualTestContext| {
        model.read_with(cx, |model, _| {
            let extension = model
                .extension_shortcuts()
                .into_iter()
                .find(|shortcut| shortcut.id == COMMAND)
                .expect("extension shortcut");
            let split = model.settings.keymap.chord(ShortcutId::SplitRight).cloned();
            (extension.chord, extension.changed, split)
        })
    };
    let change = |change: Change, answer: &str, cx: &mut VisualTestContext| {
        model.update(cx, |model, cx| model.change_preference(change, cx));
        cx.run_until_parked();
        cx.simulate_prompt_answer(answer);
        cx.run_until_parked();
    };
    let (default, changed, split) = bound(cx);
    assert!(default.is_some() && !changed);
    let take = Change::Binding(ShortcutId::SplitRight.name().into(), default.clone());

    change(take.clone(), "Cancel", cx);
    assert_eq!(bound(cx), (default.clone(), false, split));
    change(take, "Replace", cx);
    assert_eq!(bound(cx), (None, true, default.clone()));
    let reset = Change::Binding(COMMAND.into(), None);
    change(reset.clone(), "Cancel", cx);
    assert_eq!(bound(cx), (None, true, default.clone()));
    change(reset, "Replace", cx);
    assert_eq!(bound(cx), (default, false, None));
}

#[muxy_ui::test]
fn the_smallest_window_reaches_a_settings_page_and_changes_it(cx: &mut TestAppContext) {
    let (boot, _) = stub_boot(AppState::bootstrap().expect("state"));
    let (model, cx) = settings_tab(boot, cx);
    cx.simulate_resize(size(px(640.0), px(400.0)));
    cx.run_until_parked();
    let before = model.read_with(cx, |model, _| model.settings.composer.clear_after_sending);
    click(cx, "settings-picker-category");
    cx.simulate_input("composer");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    click(cx, "settings-toggle-composer-clear-after");
    assert_ne!(
        model.read_with(cx, |model, _| model.settings.composer.clear_after_sending),
        before
    );
}
