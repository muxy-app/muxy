pub(crate) use {activity::provider, agents::age};
mod activity;
mod agents;
mod floating;
pub(crate) mod move_drag;
mod pane_header;
pub(crate) mod quick;
pub(crate) mod rail;
mod sidebar;
mod splits;
mod status_bar;
mod tab_menu;
mod tab_strip;
pub(crate) mod tab_window;
mod titlebar;

use muxy_app_core::{PaneContent, PaneId, ProjectStatus, ServerId, Tab};
use muxy_protocol::SessionStatus;
use muxy_ui_next::{
    Button, ButtonKind, ContentState, Divider, Icon, Kit, OverlayStack, Text, help_look, motion,
    theme::Metrics, tr,
};
use rune::{Cx, El, col, row};

use crate::desktop::{Desktop, dispatch};
use crate::state::{
    S,
    messages::{Msg, ProjectCmd},
    tabs::{SplitOwner, TabCmd},
    window::{ServerStatus, Win, WindowUi},
};
use crate::terminal;

fn backdrop(s: &S, k: &Kit) -> rune::Color {
    let options = &s.terminal.options;
    let color = options
        .background
        .map_or(k.c.surface_base, rune::Color::srgb);
    let opacity = if cfg!(target_os = "macos") && s.quick.opaque {
        1.
    } else {
        options.background_opacity.unwrap_or(color.a)
    };
    color.alpha(opacity)
}

fn window_root(s: &S, k: &Kit, cx: &mut Cx<Desktop>) -> El {
    let color = backdrop(s, k);
    let root = motion::root(col(), cx, false)
        .key(crate::desktop::MAIN)
        .w_full()
        .h_full()
        .fill(color);
    #[cfg(target_os = "macos")]
    if Win::key(cx.window_key()) == Win::Main && !s.quick.opaque {
        let amount = s.terminal.options.background_vibrancy.min(100);
        if amount > 0 {
            let vibrancy = f32::from(amount) / 100.;
            let tint_opacity = color.a * (1. - vibrancy);
            let (key, scheme) = if k.dark {
                ("terminal-material-dark", rune::ColorScheme::Dark)
            } else {
                ("terminal-material-light", rune::ColorScheme::Light)
            };
            return root.system_material(rune::SystemMaterial::Popover).child(
                col()
                    .w_full()
                    .h_full()
                    .pin(Some(0.), Some(0.), None, None)
                    .fill(color.alpha(tint_opacity))
                    .key(key)
                    .on_mount_any(move |tx| tx.set_color_scheme(scheme))
                    .on_unmount_any(|tx| tx.set_color_scheme(rune::ColorScheme::System)),
            );
        }
    }
    root
}

fn main_header(
    d: &Desktop,
    k: &Kit,
    cx: &Cx<Desktop>,
    width: f32,
    stack: &mut OverlayStack<Desktop>,
) -> El {
    let m = k.ext::<Metrics>();
    let header = row()
        .key("titlebar")
        .fill(k.c.bg_base)
        .window_drag()
        .w_full()
        .h(m.control_large())
        .pr(if cfg!(target_os = "linux") {
            0.
        } else {
            cx.chrome_insets().trailing
        })
        .items_center()
        .child(titlebar::navigation(&d.model, k, cx, width))
        .child(
            tab_strip::build(&d.model, k, cx, None, stack)
                .min_w(0.0)
                .grow(1.0)
                .flex_basis(0.0),
        )
        .child(titlebar::actions(&d.model, k, cx, width, stack));
    #[cfg(target_os = "linux")]
    if !cx.is_full_screen() {
        return header.child(Button::window_controls(
            k,
            cx.is_maximized(),
            |d: &mut Desktop, tx| {
                dispatch(
                    d,
                    Msg::Session(Win::Main, crate::state::messages::SessionCmd::Quit),
                    tx,
                );
            },
        ));
    }
    header
}

pub(crate) fn view(d: &Desktop, cx: &mut Cx<Desktop>) -> El {
    if Win::key(cx.window_key()) == Win::Quick
        || cfg!(feature = "tooling") && rune::is_headless() && d.model.quick.visible
    {
        return quick::view(d, cx);
    }
    let a = &d.model.settings.appearance;
    let m = Metrics::new(a.interface_size.multiplier());
    let dark = cx.system_dark();
    let scheme = d
        .model
        .scheme(d.model.theme(Win::key(cx.window_key()), dark), dark);
    let k = &scheme.kit(m);
    let mut root = window_root(&d.model, k, cx);
    cx.help_look(help_look(k));
    let custom = cfg!(target_os = "linux") && Win::key(cx.window_key()) == Win::Main;
    cx.set_titlebar(m.titlebar(cx.env().scale).controls(!custom));
    cx.caption_color(k.c.text_base);
    if let Win::Tab(id) = Win::key(cx.window_key()) {
        return tab_window::view(d, cx, k, id, root);
    }
    let mut stack = OverlayStack::new(k, cx);
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    d.pages.overlays(&d.model, Win::Main, &mut stack);
    let (width, panel) = sidebar::build(&d.model, k, cx, &mut stack);
    #[cfg(not(windows))]
    let panel = if width > 0.
        && let Some((&id, _)) = d.model.host.views.iter().find(|(_, v)| v.kind == "sidebar")
    {
        Some(
            crate::state::webview::pane(d, Win::Main, id, col().w_full().h_full(), k)
                .w(width)
                .pin(Some(0.), Some(m.control_large()), None, Some(0.)),
        )
    } else {
        panel
    };
    let header = main_header(d, k, cx, width, &mut stack);
    root = root.child(header).child(
        Divider::horizontal()
            .build(k)
            .ml(width)
            .w((cx.window_width() - width).max(0.0)),
    );
    let mut body = col().grow(1.0).min_w(0.0).flex_basis(0.0).ml(width);
    let mut content = col()
        .key("workspace-content")
        .w_full()
        .grow(1.0)
        .flex_basis(0.0)
        .min_h(0.0)
        .center()
        .clip_rounded(0.0);
    if let Some(space) = d.model.state.active_workspace() {
        content = content.role("region").label(space.name.clone());
    }
    let workspace = rail::content(content.child(workspace(d, k, cx, &mut stack)), &d.model, k);
    let (workspace, panels) = agents::panels(workspace, &d.model, k, cx, width, &mut stack);
    #[cfg(not(windows))]
    let (workspace, panels) = {
        let (space, extra) =
            crate::state::extensions::surfaces::panels(d, k, cx, width, workspace, &mut stack);
        (space, panels.into_iter().chain(extra))
    };
    let (workspace, composer) =
        crate::state::composer::panel(&d.model, k, cx, workspace, width, &mut stack);
    body = body.child(workspace);
    let body = overlays(d, cx, k, body, &mut stack);
    let root = crate::commands::keymap::workspace(root, &d.model, Win::Main)
        .child(body)
        .children(panel);
    #[cfg(target_os = "linux")]
    let root = if cx.is_full_screen() || cx.is_maximized() {
        root
    } else {
        col()
            .w_full()
            .h_full()
            .fill(k.c.bg_base)
            .px(m.space_3())
            .pt(m.stroke())
            .pb(m.space_3())
            .child(root)
    };
    stack
        .mount(move_drag::overlay(
            floating::mount(root, d, k, cx)
                .children(panels)
                .children(composer),
            &d.model,
            k,
            cx,
        ))
        .children(d.model.onboarding(k, cx))
        .on_paste_content(crate::state::input::paste)
}

fn dialogs(s: &S, ui: &WindowUi, win: Win, k: &Kit, stack: &mut OverlayStack<Desktop>) {
    if let Some(request) = &ui.popup {
        stack.popup_menu(request, move |d: &mut Desktop| {
            d.model.windows.entry(win).or_default().popup = None;
        });
    }
    if s.active(win).is_some_and(|p| s.state.is_settings_pane(p)) {
        s.setting_popup(k, stack);
    }
    ui.palette_dialog(s, win, k, stack);
    ui.server_editor(s, k, stack);
    ui.native_dialog(win, k, stack);
    ui.git_dialog(s, win, k, stack);
    stack.dialog(
        "tab-dialog",
        &ui.tab_dialog,
        move |d| &mut d.model.windows.entry(win).or_default().tab_dialog,
        None,
    );
}

fn workspace(d: &Desktop, k: &Kit, cx: &Cx<Desktop>, stack: &mut OverlayStack<Desktop>) -> El {
    use muxy_core::shortcuts::ShortcutId as Id;
    let s = &d.model;
    let action = |id, label, primary| {
        Button::workspace(
            k,
            label,
            primary,
            s.settings
                .keymap
                .chord(id)
                .map(muxy_app_core::settings::KeyChord::as_str),
        )
    };
    let Some(project) = s.state.current_project() else {
        let buttons = row()
            .gap(k.ext::<Metrics>().space_8())
            .child(
                action(Id::AddProject, tr!("Add Project"), true)
                    .key("empty-add-project")
                    .on_press(|d: &mut Desktop, tx: &mut rune::Tx| {
                        dispatch(
                            d,
                            Msg::Sidebar(crate::state::sidebar::Action::Folder(ServerId::local())),
                            tx,
                        );
                    }),
            )
            .child(
                action(Id::NewHomeTab, tr!("New Home Tab"), false)
                    .key("empty-new-home-tab")
                    .on_press(|d: &mut Desktop, tx: &mut rune::Tx| {
                        dispatch(
                            d,
                            Msg::Tab(Win::Main, TabCmd::Home(ServerId::local(), None)),
                            tx,
                        );
                    }),
            );
        return ContentState::workspace(
            k,
            tr!("No projects"),
            tr!("Add a project or open a terminal in your home folder."),
            Some(buttons),
        );
    };
    if project.status() == ProjectStatus::Missing {
        return ContentState::workspace(
            k,
            tr!("Project folder is missing"),
            tr!(
                "This project’s folder could not be found. Remove the project from the sidebar to clear its tabs."
            ),
            None,
        );
    }
    if let Some(groups) = project.groups() {
        return splits::tree(
            col(),
            SplitOwner::Groups(project.id),
            groups.layout(),
            k,
            cx,
            |id| {
                let Some(group) = groups.group(id) else {
                    return col();
                };
                project
                    .tabs
                    .iter()
                    .find(|t| t.id == group.selected())
                    .map_or_else(col, |tab| {
                        col()
                            .child(tab_strip::build(s, k, cx, Some(group), stack))
                            .child(tab_view(d, k, tab, cx).min_h(0.0).grow(1.0).flex_basis(0.0))
                    })
            },
        );
    }
    if let Some(tab) = s.main_tab() {
        return tab_view(d, k, tab, cx);
    }
    let button = action(Id::NewTab, tr!("New Tab"), true)
        .key("empty-new-tab")
        .on_press(|d: &mut Desktop, tx: &mut rune::Tx| {
            dispatch(d, Msg::Tab(Win::Main, TabCmd::New), tx);
        });
    ContentState::workspace(
        k,
        tr!("No tabs in %@", &project.name),
        tr!("Open a new terminal tab to start working in this project."),
        Some(button),
    )
}

fn pending_terminal(mut host: El, s: &S, k: &Kit, id: PaneId, title: &str) -> El {
    host = host
        .role("group")
        .label(title)
        .description(session_status(s, id));
    if let Some(server) = s.state.pane_server(id).filter(|s| !s.is_local())
        && s.server_status(server) != ServerStatus::Connected
    {
        let name = sidebar::server_name(s, server);
        let offline = s.server_status(server) == ServerStatus::Disconnected;
        let message = if offline {
            tr!("%@ is disconnected", &name)
        } else {
            tr!("Connecting to %@…", &name)
        };
        host = host
            .gap(k.ext::<Metrics>().space_8())
            .child(Text::Body.truncated(k, message).color(k.c.text_muted));
        if offline {
            host = host.child(
                Button::new(ButtonKind::Secondary, tr!("Connect"))
                    .build(k)
                    .on_press(move |d: &mut Desktop, tx: &mut rune::Tx| {
                        dispatch(
                            d,
                            Msg::Server(crate::state::messages::ServerCmd::Connect(server)),
                            tx,
                        );
                    }),
            );
        }
    }
    host
}

#[allow(
    clippy::too_many_lines,
    reason = "The split tree shares its pane builder across content types"
)]
fn tab_view(d: &Desktop, k: &Kit, tab: &Tab, cx: &Cx<Desktop>) -> El {
    let win = Win::key(cx.window_key());
    let ui = d.model.windows.get(&win);
    let animated = ui.is_some_and(|ui| ui.animate_split == Some(tab.id));
    let pane = |id| {
        let mut host = col()
            .key(format!("pane-{id}"))
            .w_full()
            .h_full()
            .center()
            .clip_rounded(0.0);
        if let Some(pane) = tab.panes.iter().find(|p| p.id == id) {
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            if matches!(
                pane.content,
                PaneContent::Browser(_) | PaneContent::Webview(_)
            ) {
                let host = crate::state::webview::pane(d, win, id, host, k);
                return pane_header::frame(d, k, cx, tab, pane, host, animated);
            }
            host = match pane.content {
                PaneContent::Terminal { .. } => {
                    let host = crate::commands::keymap::terminal(
                        host,
                        id,
                        win,
                        &d.model.terminal.keybindings,
                    );
                    terminal::pane(d, win, id, host, cx.env(), k)
                }
                PaneContent::Browser(_) => host.key_context("Browser"),
                PaneContent::Settings => d.model.settings_view(host, id, k, cx),
                _ => host,
            };
            let terminal = matches!(pane.content, PaneContent::Terminal { .. });
            if terminal && !d.paint.contains_key(&(win, id)) {
                host = pending_terminal(host, &d.model, k, id, &pane.title);
            } else if !terminal && !matches!(pane.content, PaneContent::Settings) {
                let (icon, title, hint) = match &pane.content {
                    PaneContent::Browser(_) => (
                        Icon::Globe,
                        tr!("Built-in browser is disabled"),
                        tr!("Enable it in Settings → Browser."),
                    ),
                    PaneContent::Webview(w) => (
                        Icon::Puzzle,
                        tr!("Extension %@ is not loaded", &w.owner),
                        tr!("Tab type: %@", &w.kind),
                    ),
                    _ => (Icon::AppWindow, pane.title.clone().into(), tr!("Servers")),
                };
                host = host
                    .fill(k.c.bg_base)
                    .role("group")
                    .label(&pane.title)
                    .child(ContentState::Empty(icon).build(k, title, hint, None));
            }
            if terminal && let Some(bar) = d.model.find_bar(id, k) {
                host = col()
                    .key_context("TerminalFindOpen")
                    .w_full()
                    .h_full()
                    .on_action_id(
                        muxy_core::shortcuts::ShortcutId::TerminalCloseFind.name(),
                        move |d: &mut Desktop, tx| {
                            dispatch(d, Msg::Find(id, muxy_ui_next::FindEvent::Close), tx);
                            true
                        },
                    )
                    .child(bar)
                    .child(host.flex_basis(0.0).grow(1.0).min_h(0.0));
            } else if terminal {
                host = host.on_mount(move |d: &mut Desktop, tx: &mut rune::Tx| {
                    if d.model.windows.get(&win).and_then(WindowUi::focused_pane) == Some(id) {
                        tx.focus(format!("pane-{id}"), false);
                    }
                });
            }
            return pane_header::frame(d, k, cx, tab, pane, host, animated);
        }
        host
    };
    let root = move_drag::Zone::Body(tab.id)
        .watch(col())
        .role("tabpanel")
        .label(tab.title(d.model.state.shown_pane(tab)))
        .clip_rounded(0.0);
    let root = if tab.floating() {
        root.fill(backdrop(&d.model, k))
    } else {
        root
    };
    let owner = SplitOwner::Tab(tab.id);
    if let Some(id) = tab.zoomed {
        let m = k.ext::<Metrics>();
        let zoom = col()
            .w_full()
            .h_full()
            .fill(backdrop(&d.model, k))
            .clip_rounded(k.radius.lg)
            .border(m.stroke(), k.c.border_base)
            .padding(m.stroke())
            .child(pane(id));
        return root
            .key(owner.key())
            .w_full()
            .h_full()
            .padding(m.space_16())
            .child(k.elevate(zoom, &k.elevation.floating));
    }
    splits::tree(root, owner, &tab.layout, k, cx, pane)
}

fn session_status(s: &S, id: PaneId) -> std::borrow::Cow<'static, str> {
    let server = s.state.pane_server(id).unwrap_or_else(ServerId::local);
    match s.server_status(server) {
        ServerStatus::Connected => match s.session_status(id) {
            SessionStatus::Live => tr!("Running"),
            SessionStatus::Ended => tr!("Ended"),
            SessionStatus::Unavailable => tr!("Unavailable"),
            _ => tr!("Starting…"),
        },
        other => other.label(),
    }
}

fn overlays(
    d: &Desktop,
    cx: &Cx<Desktop>,
    k: &Kit,
    mut body: El,
    stack: &mut OverlayStack<Desktop>,
) -> El {
    d.model.layout_popup(k, stack);
    d.model.path_popup(k, stack);
    if d.model.settings.appearance.status_bar_visible {
        body = body
            .child(Divider::horizontal().build(k))
            .child(status_bar::build(&d.model, k, cx, stack));
    }
    if let Some(form) = &d.model.proxy_form {
        form.show(&d.model, k, cx.window_height(), stack);
    }
    pane_header::menu(&d.model, Win::Main, stack);
    if let Some(ui) = d.model.windows.get(&Win::Main) {
        dialogs(&d.model, ui, Win::Main, k, stack);
    }
    d.model.tip(k, stack);
    stack.toasts(
        &d.model.problems.toasts,
        |d| &mut d.model.problems.toasts,
        |_, _, _| {},
        |d, _, tx| {
            dispatch(d, Msg::DismissProblem, tx);
            dispatch(
                d,
                Msg::Window(Win::Main, crate::state::messages::WindowCmd::RefreshFocus),
                tx,
            );
        },
    );
    body
}
