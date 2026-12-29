#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod assets;
mod cli_install;
#[cfg(windows)]
#[allow(unsafe_code, reason = "Attaching to the console of the caller")]
mod console;
mod identity;
mod l10n;
#[cfg(test)]
mod localization_tests;
mod model;
mod navigation;
mod profiler;
mod prompt;
mod shortcuts;
mod theme;
#[cfg(test)]
mod ui_boundary_tests;
mod views {
    pub(crate) mod agent_sessions;
    pub(crate) mod agents_panel;
    pub(crate) mod banners;
    pub(crate) mod browser;
    pub(crate) mod cached;
    pub(crate) mod clients;
    pub(crate) mod command_form;
    pub(crate) mod command_palette;
    pub(crate) mod composer;
    pub(crate) mod confirm;
    pub(crate) mod disconnected;
    pub(crate) mod extension_agent;
    mod extension_items;
    pub(crate) mod file_opener;
    pub(crate) mod floating;
    pub(crate) mod floating_tab;
    pub(crate) mod font_picker;
    mod form;
    pub(crate) mod git;
    pub(crate) mod menu;
    pub(crate) mod move_drag;
    pub(crate) mod native_modal;
    pub(crate) mod onboarding;
    pub(crate) mod overlays;
    pub(crate) mod pair_form;
    pub(crate) mod project_apps;
    pub(crate) mod project_editor;
    pub(crate) mod project_layouts;
    pub(crate) mod project_menu;
    pub(crate) mod project_picker;
    pub(crate) mod proxy;
    pub(crate) mod quick_terminal;
    pub(crate) mod rail;
    pub(crate) mod remote_servers;
    pub(crate) mod server_menu;
    pub(crate) mod server_status;
    pub(crate) mod servers_page;
    pub(crate) mod session_picker;
    pub(crate) mod settings;
    pub(crate) mod shortcut_hints;
    pub(crate) mod sidebar;
    pub(crate) mod splits;
    pub(crate) mod status_bar;
    pub(crate) mod tab_activity;
    pub(crate) mod tab_icon;
    pub(crate) mod tab_menu;
    pub(crate) mod tab_sidebar;
    pub(crate) mod tab_strip;
    pub(crate) mod tab_window;
    pub(crate) mod theme_picker;
    pub(crate) mod tips;
    pub(crate) mod titlebar;
    pub(crate) mod top_bar_menu;
    pub(crate) mod truncation;
    pub(crate) mod updates;
    pub(crate) mod terminal {
        pub(crate) mod clipboard;
        pub(crate) mod colors;
        pub(crate) mod cursor;
        pub(crate) mod find;
        pub(crate) mod ime;
        pub(crate) mod input;
        pub(crate) mod insert_path;
        pub(crate) mod links;
        pub(crate) mod pane;
        pub(crate) mod scroll;
        pub(crate) mod selection;
        pub(crate) mod slide;
        pub(crate) mod swipe;
    }
    pub(crate) mod hidden_worktrees;
    pub(crate) mod new_tab_list;
    pub(crate) mod webview;
    pub(crate) mod workspace;
    pub(crate) mod worktree_picker;

    pub(crate) fn render_image(mut pixels: image::RgbaImage) -> muxy_ui::runtime::RenderImage {
        for pixel in pixels.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        muxy_ui::runtime::RenderImage::new([image::Frame::new(pixels)])
    }
}

use std::cell::Cell;
use std::io::{self, Write};
use std::process::ExitCode;
use std::rc::Rc;

use muxy_ui::runtime::{
    self, App, AppContext, Bounds, Menu, MenuItem, OsAction, SystemMenuType, TitlebarOptions,
    WindowBackgroundAppearance, WindowBounds, WindowOptions, point, px, size,
};

use l10n::tr;
use model::AppModel;
#[cfg(any(target_os = "linux", windows))]
use muxy_desktop_core::instance;
#[cfg(test)]
use muxy_desktop_core::test_support;
use muxy_desktop_core::{
    ai, askpass, backup, boot, diagnostics, extensions, opener, proxy, remote_install, server,
    updater,
};
use views::titlebar::initial_traffic_lights;
use views::workspace::{
    AddProject, CheckForUpdates, ClosePane, CloseTab, DecreaseFontSize, EndAllSessionsAndQuit,
    EnhancePrompt, EqualizeSplits, Find, FindNext, FindPrevious, FocusPaneDown, FocusPaneLeft,
    FocusPaneRight, FocusPaneUp, HideApp, HideOthers, IncreaseFontSize, InstallCommandLineTool,
    Minimize, NewBrowserTab, NewHomeTab, NewTab, NewTabInProject, NewWorktree, NextProject,
    NextPrompt, NextTab, OpenSettings, PreviousProject, PreviousPrompt, PreviousTab, Quit,
    SelectCommandOutput, SelectProject, SelectTab, ShowAll, SplitDown, SplitLeft, SplitRight,
    SplitUp, SwitchWorktree, ToggleAgentSessions, ToggleAgentsPanel, ToggleCommandPalette,
    ToggleComposer, ToggleFloatingTerminals, ToggleFullScreen, ToggleSidebar, ToggleThemePicker,
    ToggleZoomPane, Zoom, bind_keys,
};

const OS: runtime::OperatingSystem = if cfg!(target_os = "macos") {
    runtime::OperatingSystem::Mac
} else if cfg!(windows) {
    runtime::OperatingSystem::Windows
} else {
    runtime::OperatingSystem::Linux
};

fn main() -> ExitCode {
    identity::install();
    l10n::install();
    if std::env::args_os()
        .nth(1)
        .is_some_and(|argument| argument == "--build-info")
    {
        #[cfg(windows)]
        console::attach();
        return match serde_json::to_writer(
            io::stdout().lock(),
            &muxy_protocol::BuildInfo::current(),
        ) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|argument| argument == proxy::TUNNEL)
    {
        return proxy::run_tunnel(std::env::args_os().skip(2));
    }
    #[cfg(windows)]
    {
        muxy_ui::notifications::identify_process();
        let _ = muxy_ui::registry::register_url_scheme();
    }
    run()
}

fn run_askpass() -> Option<ExitCode> {
    let socket = std::env::var_os(askpass::SOCKET)?;
    let prompt = std::env::args_os()
        .nth(1)
        .map_or_default(|prompt| prompt.to_string_lossy().into_owned());
    Some(askpass::run(&socket, &prompt))
}

#[cfg(any(target_os = "linux", windows))]
fn claim_instance(
    opened: &async_channel::Sender<Vec<String>>,
) -> io::Result<Option<instance::Instance>> {
    let arguments = std::env::args_os().skip(1);
    #[cfg(windows)]
    let arguments =
        arguments.filter(|argument| argument != muxy_ui::notifications::ACTIVATION_ARGUMENT);
    instance::claim(arguments, opened)
}

fn startup_error(error: impl std::fmt::Display) -> ExitCode {
    let _ = writeln!(io::stderr(), "muxy-app: {error}");
    ExitCode::FAILURE
}

fn run() -> ExitCode {
    #[cfg(target_os = "macos")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|argument| argument == muxy_client::local::host::FLAG)
    {
        return muxy_client::local::host::run(std::env::args_os().skip(2));
    }
    if let Some(exit) = run_askpass() {
        return exit;
    }
    #[cfg(target_os = "linux")]
    let _installation_lease = match muxy_core::executable::current_path()
        .and_then(|executable| muxy_client::local::bundle::acquire_runtime(&executable))
    {
        Ok(lease) => lease,
        Err(error) => return startup_error(error),
    };
    let (opened, opened_urls) = async_channel::unbounded();
    #[cfg(any(target_os = "linux", windows))]
    let _instance = match claim_instance(&opened) {
        Ok(Some(instance)) => instance,
        Ok(None) => return ExitCode::SUCCESS,
        Err(error) => return startup_error(error),
    };
    muxy_ui::browser::polybrowser::init();
    let profile = profiler::init();
    let boot = {
        let _span = profiler::span(profiler::Metric::BootLoad);
        match boot::Boot::load() {
            Ok(boot) => boot,
            Err(error) => return startup_error(error),
        }
    };
    #[cfg(target_os = "macos")]
    muxy_ui::native_scroll::use_overlay_scrollers();
    let application = runtime::application().with_assets(assets::BUNDLED);
    application.on_open_urls(move |urls| {
        let _ = opened.try_send(urls);
    });
    let exit_code = Rc::new(Cell::new(ExitCode::SUCCESS));
    let startup_exit_code = exit_code.clone();
    application.run(move |cx: &mut App| {
        if let Some(profile) = profile {
            profiler::finish_on_quit(profile, cx);
        }
        bind_keys(&boot.settings.keymap, cx);
        cx.on_action(|_: &HideApp, cx| cx.hide());
        cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
        cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
        cx.set_menus(menus());
        let services = muxy_ui::services::requests();
        let bounds = restored_bounds(&boot, cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(640.0), px(400.0))),
            window_background: window_background(),
            #[cfg(target_os = "linux")]
            window_decorations: Some(runtime::WindowDecorations::Client),
            is_movable: !cfg!(target_os = "macos"),
            titlebar: Some(TitlebarOptions {
                title: Some(app_name().into()),
                appears_transparent: true,
                traffic_light_position: Some(initial_traffic_lights(&boot.settings.appearance)),
            }),
            ..window_options()
        };
        let open = cx.open_window(options, move |window, cx| {
            #[cfg(target_os = "linux")]
            window.set_window_title(app_name());
            let model = cx.new(|cx| AppModel::new(boot, window, cx));
            model.update(cx, |_, cx| AppModel::open_urls_from(opened_urls, cx));
            model.update(cx, |_, cx| AppModel::open_services_from(services, cx));
            model.update(cx, |model, cx| model.start_app_socket(window, cx));
            let configuration = model.downgrade();
            cx.on_action(move |_: &views::workspace::ReloadConfiguration, cx| {
                let _ = configuration.update(cx, AppModel::reload_configuration);
            });
            let weak = model.downgrade();
            window.on_window_should_close(cx, move |_, cx| {
                if weak.update(cx, AppModel::quit).is_err() {
                    cx.quit();
                }
                false
            });
            model
        });
        cx.spawn(async move |cx| {
            if let Err(error) = open.await {
                startup_exit_code.set(startup_error(format_args!(
                    "could not open window: {error}"
                )));
                cx.update(|cx| cx.quit());
            } else {
                cx.update(|cx| cx.activate(true));
            }
        })
        .detach();
    });
    exit_code.get()
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "Saved coordinates are checked against the GPUI pixel range"
)]
fn restored_bounds(boot: &boot::Boot, cx: &App) -> Bounds<runtime::Pixels> {
    if let Some(bounds) = boot.state.window().bounds
        && [bounds.x, bounds.y, bounds.width, bounds.height]
            .into_iter()
            .all(|value| value.abs() <= f64::from(f32::MAX))
    {
        return Bounds::new(
            point(px(bounds.x as f32), px(bounds.y as f32)),
            size(px(bounds.width as f32), px(bounds.height as f32)),
        );
    }
    let [width, height] = boot.settings.window.default_size;
    let mut default = size(px(width), px(height));
    if cfg!(windows)
        && let Some(display) = cx.primary_display()
    {
        let room = display.bounds().size;
        default.width = default.width.min(room.width * 0.9);
        default.height = default.height.min(room.height * 0.9);
    }
    Bounds::centered(None, default, cx)
}

fn window_background() -> WindowBackgroundAppearance {
    if cfg!(windows) {
        WindowBackgroundAppearance::Opaque
    } else {
        WindowBackgroundAppearance::Transparent
    }
}

fn app_name() -> &'static str {
    muxy_core::release::Channel::current().app_name()
}

fn window_options() -> WindowOptions {
    WindowOptions {
        #[cfg(target_os = "linux")]
        app_id: Some(
            muxy_core::release::Channel::current()
                .bundle_identifier()
                .into(),
        ),
        ..WindowOptions::default()
    }
}

#[allow(clippy::too_many_lines, reason = "One native menu registration list")]
fn menus() -> Vec<Menu> {
    use muxy_core::capability::Feature;
    use muxy_core::shortcuts::ShortcutId;
    use muxy_ui::text_input;
    use views::workspace::commands::{menu_item, title};
    let backends = model::capabilities::backends();
    let mut window_items = vec![
        menu_item(Minimize),
        menu_item(Zoom),
        MenuItem::separator(),
        menu_item(SplitRight),
        menu_item(SplitDown),
        menu_item(SplitLeft),
        menu_item(SplitUp),
        menu_item(FocusPaneLeft),
        menu_item(FocusPaneRight),
        menu_item(FocusPaneUp),
        menu_item(FocusPaneDown),
        menu_item(ToggleZoomPane),
        menu_item(EqualizeSplits),
        menu_item(views::workspace::FocusNextPane),
        menu_item(views::workspace::FocusPreviousPane),
        menu_item(views::workspace::ResizePaneLeft),
        menu_item(views::workspace::ResizePaneRight),
        menu_item(views::workspace::ResizePaneUp),
        menu_item(views::workspace::ResizePaneDown),
        menu_item(ClosePane),
        menu_item(CloseTab),
        MenuItem::separator(),
        menu_item(NextTab),
        menu_item(PreviousTab),
        menu_item(views::workspace::MoveTabLeft),
        menu_item(views::workspace::MoveTabRight),
        menu_item(views::workspace::RenameTab),
        MenuItem::separator(),
        menu_item(views::workspace::NavigateBack),
        menu_item(views::workspace::NavigateForward),
        MenuItem::separator(),
        menu_item(PreviousProject),
        menu_item(NextProject),
        menu_item(views::workspace::SwitchProject),
        MenuItem::separator(),
    ];
    window_items.extend(
        ShortcutId::TABS
            .into_iter()
            .enumerate()
            .map(|(index, id)| MenuItem::action(title(id), SelectTab { index })),
    );
    window_items.push(MenuItem::separator());
    window_items.extend(
        ShortcutId::PROJECTS
            .into_iter()
            .enumerate()
            .map(|(index, id)| MenuItem::action(title(id), SelectProject { index })),
    );
    let mut app_items = Vec::new();
    if cfg!(target_os = "macos") {
        app_items.extend([
            menu_item(views::workspace::OpenAbout),
            MenuItem::separator(),
        ]);
    }
    app_items.push(menu_item(OpenSettings));
    app_items.push(menu_item(views::workspace::OpenKeyboardShortcuts));
    if backends.has_backend(Feature::Updates) {
        app_items.push(menu_item(CheckForUpdates));
    }
    if backends.has_backend(Feature::CommandLineTool) {
        app_items.push(menu_item(InstallCommandLineTool));
    }
    app_items.extend([
        MenuItem::separator(),
        MenuItem::os_submenu(tr!("Services"), SystemMenuType::Services),
        MenuItem::separator(),
        menu_item(HideApp),
        menu_item(HideOthers),
        menu_item(ShowAll),
        MenuItem::separator(),
        menu_item(Quit),
        menu_item(EndAllSessionsAndQuit),
    ]);
    let view_items = vec![
        menu_item(ToggleCommandPalette),
        MenuItem::separator(),
        menu_item(ToggleComposer),
        menu_item(EnhancePrompt),
        MenuItem::separator(),
        menu_item(ToggleSidebar),
        menu_item(views::workspace::FilterSidebar),
        menu_item(ToggleAgentsPanel),
        menu_item(ToggleAgentSessions),
        menu_item(ToggleFloatingTerminals),
        menu_item(views::workspace::ToggleStatusBar),
        menu_item(views::workspace::ToggleTopBarButtons),
        menu_item(ToggleFullScreen),
        MenuItem::separator(),
        menu_item(ToggleThemePicker),
        MenuItem::separator(),
        menu_item(IncreaseFontSize),
        menu_item(DecreaseFontSize),
    ];
    vec![
        Menu {
            disabled: false,
            name: app_name().into(),
            items: app_items,
        },
        Menu {
            disabled: false,
            name: tr!("Edit"),
            items: vec![
                MenuItem::os_action(
                    title(ShortcutId::TextInputCut),
                    text_input::Cut,
                    OsAction::Cut,
                ),
                MenuItem::os_action(
                    title(ShortcutId::TextInputCopy),
                    text_input::Copy,
                    OsAction::Copy,
                ),
                MenuItem::os_action(
                    title(ShortcutId::TextInputPaste),
                    text_input::Paste,
                    OsAction::Paste,
                ),
                MenuItem::os_action(
                    title(ShortcutId::TextInputSelectAll),
                    text_input::SelectAll,
                    OsAction::SelectAll,
                ),
                MenuItem::separator(),
                menu_item(Find),
                menu_item(FindNext),
                menu_item(FindPrevious),
                MenuItem::separator(),
                menu_item(PreviousPrompt),
                menu_item(NextPrompt),
                menu_item(SelectCommandOutput),
            ],
        },
        Menu {
            disabled: false,
            name: tr!("File"),
            items: vec![
                menu_item(NewTab),
                menu_item(NewBrowserTab),
                menu_item(NewHomeTab),
                menu_item(NewTabInProject),
                menu_item(NewWorktree),
                menu_item(SwitchWorktree),
                menu_item(AddProject),
                MenuItem::separator(),
                menu_item(CloseTab),
            ],
        },
        Menu {
            disabled: false,
            name: tr!("View"),
            items: view_items,
        },
        Menu {
            disabled: false,
            name: "Window".into(),
            items: window_items,
        },
    ]
}
