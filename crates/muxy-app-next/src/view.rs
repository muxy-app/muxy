mod status_bar;

use muxy_app_core::{
    Axis, Layout, PaneContent, PaneId, ProjectStatus, ServerId, Tab,
    settings::{Appearance, SidebarCollapsedStyle},
};
use muxy_protocol::SessionStatus;
use muxy_ui_next::{
    Button, ButtonKind, ContentState, Divider, GRID_CELL, Icon, Kit, OverlayStack, Text, help_look,
    motion,
    theme::{ColorScheme, Metrics, THEMES},
    tr,
};
use rune::{Cx, El, col, grid, row};

use crate::desktop::{Desktop, PanePaint, dispatch};
use crate::state::{
    S,
    messages::{Msg, ProjectCmd},
    tabs::TabCmd,
    window::{ServerStatus, Win},
};

pub(crate) fn view(d: &Desktop, cx: &mut Cx<Desktop>) -> El {
    let a = &d.model.settings.appearance;
    let m = Metrics::new(a.interface_size.multiplier());
    let dark = cx.system_dark();
    let source = |name: &str| THEMES.iter().find(|(n, _)| *n == name).map(|(_, s)| *s);
    let scheme = source(a.theme(dark))
        .or_else(|| source(if dark { "Muxy" } else { "Muxy Light" }))
        .map(ColorScheme::parse)
        .unwrap_or_default();
    let k = &scheme.kit(m);
    let mut root = motion::root(row(), cx, false)
        .key(crate::desktop::MAIN)
        .w_full()
        .h_full()
        .fill(k.c.bg_base);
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
    let header = row()
        .key("titlebar")
        .window_drag()
        .w_full()
        .h(m.control_large())
        .pl((insets.leading - width).max(0.0))
        .pr(insets.trailing)
        .child(row().key("tab-strip").grow(1.0).h_full());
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
    body = body.child(content.child(workspace(d, k)));
    let mut stack = OverlayStack::new(k, cx);
    if a.status_bar_visible {
        body = body
            .child(Divider::horizontal().build(k))
            .child(status_bar::build(&d.model, k, cx, &mut stack));
    }
    if let Some(ui) = d.model.windows.get(&Win::Main) {
        stack.dialog(
            "background-stop",
            &ui.background,
            |d| &mut d.model.windows.entry(Win::Main).or_default().background,
            None,
        );
    }
    let root = crate::commands::keymap::workspace(root, &d.model, Win::Main);
    stack.mount(root.child(body))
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

fn workspace(d: &Desktop, k: &Kit) -> El {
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
        return split(k, groups.layout(), &|id| {
            let selected = groups.group(id).map(muxy_app_core::TabGroup::selected);
            project
                .tabs
                .iter()
                .find(|t| Some(t.id) == selected)
                .map_or_else(col, |tab| tab_view(d, k, tab))
        });
    }
    if let Some(tab) = s.main_tab() {
        return tab_view(d, k, tab);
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

fn split<L: Copy>(k: &Kit, layout: &Layout<L>, leaf: &impl Fn(L) -> El) -> El {
    match layout {
        Layout::Leaf(id) => leaf(*id),
        Layout::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let (container, divider) = match axis {
                Axis::Horizontal => (row(), Divider::vertical()),
                Axis::Vertical => (col(), Divider::horizontal()),
            };
            let branch = |layout, weight| {
                split(k, layout, leaf)
                    .flex_basis(0.0)
                    .grow(weight)
                    .min_w(0.0)
                    .min_h(0.0)
            };
            container
                .w_full()
                .h_full()
                .child(branch(first, *ratio))
                .child(divider.build(k))
                .child(branch(second, 1.0 - ratio))
        }
    }
}

fn tab_view(d: &Desktop, k: &Kit, tab: &Tab) -> El {
    let pane = |id| {
        let key = (Win::Main, id);
        let mut host = col()
            .key(format!("pane-{id}"))
            .w_full()
            .h_full()
            .center()
            .clip_rounded(0.0);
        let pane = tab.panes.iter().find(|p| p.id == id);
        if let Some(pane) = pane {
            host = match pane.content {
                PaneContent::Terminal { .. } => crate::commands::keymap::terminal(
                    host,
                    id,
                    Win::Main,
                    &d.model.terminal.keybindings,
                ),
                PaneContent::Browser(_) => host.key_context("Browser"),
                PaneContent::Settings => host.key_context("SettingsTab"),
                _ => host,
            };
        }
        if d.model.has_viewport(id)
            && let Some(paint) = d.paint.get(&key)
        {
            return host.child(paint.view(key, k.c.text_base));
        }
        if let Some(pane) = pane {
            let name = &pane.title;
            let (icon, status) = match pane.content {
                PaneContent::Terminal { .. } => (Icon::Terminal, session_status(&d.model, id)),
                PaneContent::Settings => (Icon::Settings, tr!("Settings")),
                PaneContent::Servers => (Icon::AppWindow, tr!("Servers")),
                PaneContent::Webview(_) | PaneContent::Browser(_) => (Icon::Globe, tr!("Browser")),
            };
            host = host
                .role("group")
                .label(name)
                .child(ContentState::Empty(icon).build(k, name, status, None));
        }
        host
    };
    let body = tab
        .zoomed
        .map_or_else(|| split(k, &tab.layout, &pane), pane);
    col()
        .key(format!("tab-{}", tab.id))
        .role("tabpanel")
        .label(tab.title(d.model.state.window().active_pane))
        .w_full()
        .h_full()
        .child(body)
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

impl PanePaint {
    fn view(&self, key: (Win, PaneId), ink: rune::Color) -> El {
        let (cw, ch) = GRID_CELL;
        let w = f32::from(self.size.cols) * cw;
        let h = f32::from(self.size.rows) * ch;
        self.region
            .view(format!("screen-{}", key.1), move |d: &Desktop, _| {
                let pane = &d.paint[&key];
                grid(pane.size.cols, cw, ch, pane.rows.clone())
                    .key(format!("grid-{}", key.1))
                    .size(w, h)
                    .color(ink)
            })
            .size(w, h)
    }
}
