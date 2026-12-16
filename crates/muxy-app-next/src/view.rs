mod splits;
mod status_bar;

use muxy_app_core::{
    PaneContent, PaneId, ProjectStatus, ServerId, Tab,
    settings::{Appearance, SidebarCollapsedStyle},
};
use muxy_protocol::SessionStatus;
use muxy_ui_next::{
    Button, ButtonKind, ContentState, Divider, Icon, Kit, OverlayStack, Text, help_look, motion,
    theme::{ColorScheme, Metrics},
    tr,
};
use rune::{Cx, El, col, row};

use crate::desktop::{Desktop, dispatch};
use crate::state::{
    S,
    messages::{Msg, ProjectCmd},
    tabs::{SplitOwner, TabCmd},
    window::{ServerStatus, Win},
};
use crate::terminal;

pub(crate) fn view(d: &Desktop, cx: &mut Cx<Desktop>) -> El {
    let a = &d.model.settings.appearance;
    let m = Metrics::new(a.interface_size.multiplier());
    let dark = cx.system_dark();
    let scheme = ColorScheme::named(a.theme(dark), dark);
    let k = &scheme.kit(m);
    let mut root = motion::root(row(), cx, false)
        .key(crate::desktop::MAIN)
        .w_full()
        .h_full();
    if d.model.main_tab().is_none() {
        root = root.fill(k.c.bg_base);
    }
    cx.help_look(help_look(k));
    cx.set_titlebar(m.titlebar(cx.env().scale));
    cx.caption_color(k.c.text_base);
    let insets = cx.chrome_insets();
    let width =
        sidebar_width(a, m).min((cx.window_width() - insets.trailing - m.control_large()).max(0.0));
    if width > 0.0 {
        root = root
            .child(
                col()
                    .key("sidebar")
                    .w(width - m.stroke())
                    .h_full()
                    .fill(k.c.layer_03)
                    .child(row().w_full().h(m.control_large()).window_drag()),
            )
            .child(Divider::vertical().build(k));
    }
    let ringing = d
        .model
        .main_tab()
        .is_some_and(|tab| tab.panes.iter().any(|p| d.model.bells.contains(&p.id)));
    let header = row()
        .key("titlebar")
        .fill(k.c.bg_base)
        .window_drag()
        .w_full()
        .h(m.control_large())
        .pl((insets.leading - width).max(0.0))
        .pr(insets.trailing)
        .child(bell(row().key("tab-strip").grow(1.0).h_full(), k, ringing));
    let mut body = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(header)
        .child(Divider::horizontal().build(k));
    let problems = &d.model.problems;
    for message in [&problems.configuration, &problems.error]
        .into_iter()
        .flatten()
    {
        body = body.child(
            Text::Body
                .truncated(k, message)
                .color(k.c.danger.fg)
                .px(m.space_8()),
        );
    }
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
    body = body.child(content.child(workspace(d, k, cx)));
    let mut stack = OverlayStack::new(k, cx);
    d.model.path_popup(k, &mut stack);
    if a.status_bar_visible {
        body = body
            .child(Divider::horizontal().build(k))
            .child(status_bar::build(&d.model, k, cx, &mut stack));
    }
    if let Some(ui) = d.model.windows.get(&Win::Main) {
        if let Some(request) = &ui.popup {
            stack.popup_menu(request, |d| {
                d.model.windows.entry(Win::Main).or_default().popup = None;
            });
        }
        stack.dialog(
            "background-stop",
            &ui.background,
            |d| &mut d.model.windows.entry(Win::Main).or_default().background,
            None,
        );
    }
    let root = crate::commands::keymap::workspace(root, &d.model, Win::Main);
    stack
        .mount(root.child(body))
        .on_paste_content(crate::state::input::paste)
}

fn bell(host: El, k: &Kit, ringing: bool) -> El {
    if !ringing {
        return host;
    }
    host.items_center()
        .px(k.ext::<Metrics>().space_8())
        .label(tr!("Bell"))
        .child(Icon::Bell.build(k, muxy_ui_next::Size::Default, k.c.text_accent))
}

fn sidebar_width(a: &Appearance, m: Metrics) -> f32 {
    if a.sidebar_auto_hide {
        0.0
    } else if a.sidebar_expanded {
        a.sidebar_expanded_width
            .filter(|w| w.is_finite())
            .map_or_else(|| m.sidebar_expanded(), |w| m.scaled(w))
            .clamp(m.sidebar_min(), m.sidebar_max())
    } else if a.sidebar_collapsed_style == SidebarCollapsedStyle::Icons {
        m.sidebar_collapsed()
    } else {
        0.0
    }
}

fn workspace(d: &Desktop, k: &Kit, cx: &Cx<Desktop>) -> El {
    let s = &d.model;
    let Some(project) = s.state.current_project() else {
        let buttons = row()
            .gap(k.ext::<Metrics>().space_8())
            .child(
                Button::new(ButtonKind::Primary, tr!("Add Project"))
                    .build(k)
                    .key("empty-add-project")
                    .on_press(|d: &mut Desktop, tx: &mut rune::Tx| {
                        dispatch(d, Msg::Project(Win::Main, ProjectCmd::PickFolder), tx);
                    }),
            )
            .child(
                Button::new(ButtonKind::Secondary, tr!("New Home Tab"))
                    .build(k)
                    .key("empty-new-home-tab")
                    .on_press(|d: &mut Desktop, tx: &mut rune::Tx| {
                        dispatch(
                            d,
                            Msg::Tab(Win::Main, TabCmd::Home(ServerId::local(), None)),
                            tx,
                        );
                    }),
            );
        return ContentState::Empty(Icon::AppWindow).build(
            k,
            tr!("No projects"),
            tr!("Add a project or open a terminal in your home folder."),
            Some(buttons),
        );
    };
    if project.status() == ProjectStatus::Missing {
        return ContentState::Error.build(k, tr!("Project folder is missing"), tr!("This project’s folder could not be found. Remove the project from the sidebar to clear its tabs."), None);
    }
    if let Some(groups) = project.groups() {
        return splits::tree(
            col(),
            SplitOwner::Groups(project.id),
            groups.layout(),
            k,
            cx,
            |id| {
                let selected = groups.group(id).map(muxy_app_core::TabGroup::selected);
                project
                    .tabs
                    .iter()
                    .find(|t| Some(t.id) == selected)
                    .map_or_else(col, |tab| tab_view(d, k, tab, cx))
            },
        );
    }
    if let Some(tab) = s.main_tab() {
        return tab_view(d, k, tab, cx);
    }
    let button = Button::new(ButtonKind::Primary, tr!("New Tab"))
        .build(k)
        .key("empty-new-tab")
        .on_press(|d: &mut Desktop, tx: &mut rune::Tx| {
            dispatch(d, Msg::Tab(Win::Main, TabCmd::New), tx);
        });
    ContentState::Empty(Icon::AppWindow).build(
        k,
        tr!("No tabs in %@", &project.name),
        tr!("Open a new terminal tab to start working in this project."),
        Some(button),
    )
}

fn tab_view(d: &Desktop, k: &Kit, tab: &Tab, cx: &Cx<Desktop>) -> El {
    let animated = d
        .model
        .windows
        .get(&Win::Main)
        .is_some_and(|ui| ui.animate_split == Some(tab.id));
    let pane = |id| {
        let mut host = col()
            .key(format!("pane-{id}"))
            .w_full()
            .h_full()
            .center()
            .clip_rounded(0.0);
        if let Some(pane) = tab.panes.iter().find(|p| p.id == id) {
            host = match pane.content {
                PaneContent::Terminal { .. } => {
                    let host = crate::commands::keymap::terminal(
                        host,
                        id,
                        Win::Main,
                        &d.model.terminal.keybindings,
                    );
                    terminal::pane(d, id, host, cx.env(), k)
                }
                PaneContent::Browser(_) => host.key_context("Browser"),
                PaneContent::Settings => host.key_context("SettingsTab"),
                _ => host,
            };
            let terminal = matches!(pane.content, PaneContent::Terminal { .. });
            if !terminal || !d.paint.contains_key(&(Win::Main, id)) {
                let name = &pane.title;
                let (icon, status) = match pane.content {
                    PaneContent::Terminal { .. } => (Icon::Terminal, session_status(&d.model, id)),
                    PaneContent::Settings => (Icon::Settings, tr!("Settings")),
                    PaneContent::Servers => (Icon::AppWindow, tr!("Servers")),
                    PaneContent::Webview(_) | PaneContent::Browser(_) => {
                        (Icon::Globe, tr!("Browser"))
                    }
                };
                host = host
                    .fill(k.c.bg_base)
                    .role("group")
                    .label(name)
                    .child(ContentState::Empty(icon).build(k, name, status, None));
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
            }
            if terminal && d.model.settings.appearance.pane_headers {
                let height = k.ext::<Metrics>().control_large();
                let header = row().w_full().h(height).fill(k.c.bg_base);
                host = col()
                    .w_full()
                    .h_full()
                    .child(bell(header, k, d.model.bells.contains(&id)))
                    .child(host.flex_basis(0.0).grow(1.0).min_h(0.0));
            }
        }
        let frame = col()
            .key(format!("frame-{id}"))
            .w_full()
            .h_full()
            .clip_rounded(0.0);
        let frame = if animated {
            motion::Token::Standard.apply(frame, cx).motion_snaps()
        } else {
            frame
        };
        frame.child(host.instant_changes())
    };
    let root = col()
        .role("tabpanel")
        .label(tab.title(d.model.state.window().active_pane))
        .clip_rounded(0.0);
    let owner = SplitOwner::Tab(tab.id);
    if let Some(id) = tab.zoomed {
        let m = k.ext::<Metrics>();
        let zoom = col()
            .w_full()
            .h_full()
            .clip_rounded(k.radius.lg)
            .border(m.stroke(), k.c.border_base)
            .child(pane(id));
        return root
            .key(owner.key())
            .w_full()
            .h_full()
            .padding(m.space_12())
            .fill(k.c.bg_base)
            .child(zoom);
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
