use muxy_core::shortcuts::ShortcutId as Id;
use muxy_desktop_core::opener::ProjectApp;
use muxy_ui_next::{Menu, MenuEntry, MenuItem, Size, State, Tooltip};
use rune::{Tx, el, memo};

use super::{
    Button, ButtonKind, Cx, Desktop, El, Icon, Kit, Metrics, Msg, OverlayStack, ProjectStatus, S,
    Win, dispatch, row, sidebar, tr,
};

pub(super) fn command(d: &mut Desktop, id: Id, tx: &mut Tx) {
    if let Some(cmd) = crate::commands::all().find(|c| c.shortcut == Some(id)) {
        dispatch(d, cmd.message(Win::Main), tx);
    }
}

fn help(s: &S, id: Id, label: &str, button: El) -> El {
    let Some(key) = s.settings.keymap.chord(id) else {
        return button;
    };
    Tooltip::new(label).shortcut(key.as_str()).build(button)
}

pub(super) fn button(s: &S, k: &Kit, id: Id, icon: Icon, label: impl Into<String>) -> El {
    let name = label.into();
    let mut button = Button::icon_only(ButtonKind::Ghost, icon, &name).ink(k.c.icon_muted);
    if matches!(id, Id::NavigateBack | Id::NavigateForward)
        && s.history_step(id == Id::NavigateForward).is_none()
    {
        button = button.state(State::Disabled);
    }
    help(s, id, &name, button.build(k))
        .key(id.name())
        .on_press(move |d: &mut Desktop, tx: &mut Tx| command(d, id, tx))
}

pub(super) fn navigation(s: &S, k: &Kit, cx: &Cx<Desktop>, width: f32) -> El {
    let a = &s.settings.appearance;
    let m = k.ext::<Metrics>();
    let open = if a.sidebar_auto_hide {
        s.sidebar.peek.open()
    } else {
        a.sidebar_expanded
    };
    let version = (
        sidebar::appearance(s, k, cx),
        open,
        a.top_bar_buttons_visible,
        width.to_bits(),
        [false, true].map(|f| s.history_step(f).is_some()),
        [Id::ToggleSidebar, Id::NavigateBack, Id::NavigateForward].map(|id| {
            s.settings
                .keymap
                .chord(id)
                .map(muxy_app_core::settings::KeyChord::as_str)
        }),
    );
    memo("titlebar-navigation", version, || {
        let inset = cx.chrome_insets().leading + m.space_6();
        let mut bar = row()
            .min_w(width)
            .items_center()
            .pl(inset)
            .pr(m.space_4())
            .child(
                button(
                    s,
                    k,
                    Id::ToggleSidebar,
                    Icon::PanelLeft,
                    tr!("Toggle Sidebar"),
                )
                .key("toggle-sidebar")
                .expanded(open),
            );
        if a.top_bar_buttons_visible {
            bar = bar
                .child(el().grow(1.0).min_w(m.space_4()))
                .child(
                    button(s, k, Id::NavigateBack, Icon::ChevronLeft, tr!("Back")).key("nav-back"),
                )
                .child(
                    button(
                        s,
                        k,
                        Id::NavigateForward,
                        Icon::ChevronRight,
                        tr!("Forward"),
                    )
                    .key("nav-forward"),
                );
        }
        bar
    })
}

pub(super) fn actions(
    s: &S,
    k: &Kit,
    cx: &Cx<Desktop>,
    width: f32,
    stack: &mut OverlayStack<Desktop>,
) -> El {
    let mut render = || buttons(s, k, width, stack);
    if !s.items.is_empty() || s.windows.get(&Win::Main).is_none_or(|ui| ui.apps.is_open()) {
        return render();
    }
    let a = &s.settings.appearance;
    let version = (
        sidebar::appearance(s, k, cx),
        a.top_bar_buttons_visible,
        width == 0.0 && a.sidebar_footer_visible,
        s.state
            .current_project()
            .is_some_and(|p| p.status() == ProjectStatus::Available),
        a.open_in_app_button
            .then(|| s.project_app().map(|app| (&app.id, &app.name))),
        s.status.has_layouts,
        s.existing_count(),
        s.browser_enabled(),
        s.main_tab()
            .filter(|_| !a.pane_headers)
            .map(|t| (t.zoomed.is_some(), t.panes.len() > 1)),
        [
            Id::OpenProjectInDefaultApp,
            Id::ApplyLayout,
            Id::ExistingTerminals,
            Id::NewBrowserTab,
            Id::ToggleZoomPane,
            Id::ToggleAgentSessions,
            Id::OpenSettings,
        ]
        .map(|id| s.settings.keymap.chord(id)),
    );
    memo("titlebar-actions", version, render)
}

fn buttons(s: &S, k: &Kit, width: f32, stack: &mut OverlayStack<Desktop>) -> El {
    let a = &s.settings.appearance;
    let mut bar = row().items_center();
    let extensions = |bar| super::rail::append(bar, s, k, super::rail::Bar::Top);
    let toggle = super::rail::toggle(s, k);
    if !a.top_bar_buttons_visible {
        return extensions(bar).children(toggle);
    }
    if s.state
        .current_project()
        .is_some_and(|p| p.status() == ProjectStatus::Available)
    {
        if a.open_in_app_button
            && let Some(app) = s.project_app()
        {
            bar = bar.child(launcher(s, k, app, stack));
        }
        if s.status.has_layouts {
            bar = bar.child(
                button(
                    s,
                    k,
                    Id::ApplyLayout,
                    Icon::LayoutSplit,
                    tr!("Apply Layout…"),
                )
                .key("project-layouts-button"),
            );
        }
        let count = s.existing_count();
        if count > 0 {
            let name = if count == 1 {
                tr!("1 Existing Terminal")
            } else {
                tr!("%lld Existing Terminals", count)
            };
            bar = bar.child(
                button(s, k, Id::ExistingTerminals, Icon::TerminalStack, name)
                    .key("existing-terminals-button"),
            );
        }
        if s.browser_enabled() {
            bar = bar.child(
                button(
                    s,
                    k,
                    Id::NewBrowserTab,
                    Icon::Globe,
                    tr!("Open Browser Tab"),
                )
                .key("browser-button"),
            );
        }
        if !a.pane_headers
            && let Some(tab) = s
                .main_tab()
                .filter(|t| t.zoomed.is_some() || t.panes.len() > 1)
        {
            let (icon, label) = if tab.zoomed.is_some() {
                (Icon::Restore, tr!("Restore Pane"))
            } else {
                (Icon::Maximize, tr!("Maximize Pane"))
            };
            bar = bar.child(button(s, k, Id::ToggleZoomPane, icon, label).key("toggle-zoom-pane"));
        }
    }
    bar = extensions(bar).child(
        button(
            s,
            k,
            Id::ToggleAgentSessions,
            Icon::History,
            tr!("Agent Sessions"),
        )
        .key("toggle-agent-sessions"),
    );
    if width == 0.0 && a.sidebar_footer_visible {
        bar = bar.child(
            button(s, k, Id::OpenSettings, Icon::Settings, tr!("Settings")).key("open-settings"),
        );
    }
    bar.children(toggle)
}

fn glyph(app: &ProjectApp) -> Icon {
    if app.is_file_manager() {
        Icon::Folder
    } else {
        Icon::Code
    }
}

fn launcher(s: &S, k: &Kit, app: &ProjectApp, stack: &mut OverlayStack<Desktop>) -> El {
    let m = k.ext::<Metrics>();
    let name = tr!("Open Project in %@", &app.name);
    let primary = row()
        .w(m.control_large())
        .h_full()
        .center()
        .role("button")
        .label(name.as_ref())
        .key("open-in-ide-primary")
        .tab_always(true)
        .press_on_return()
        .hover_fill(k.c.hover)
        .cursor(rune::Cursor::Pointer)
        .on_press(|d: &mut Desktop, tx: &mut Tx| command(d, Id::OpenProjectInDefaultApp, tx))
        .child(s.app_icons.get(&app.id).map_or_else(
            || glyph(app).build(k, Size::Default, k.c.icon_muted),
            |image| {
                el().size(m.icon_md(), m.icon_md())
                    .pixels_fit(image, rune::SurfaceFit::Fit)
            },
        ));
    let mut group = row()
        .key("open-in-ide")
        .h(m.control_compact())
        .items_center()
        .clip_rounded(k.radius.md)
        .border(m.stroke(), k.c.border_base)
        .fill(k.c.layer_03)
        .child(help(
            s,
            Id::OpenProjectInDefaultApp,
            &name,
            primary.help(name.as_ref()),
        ))
        .child(el().w(m.stroke()).h(m.icon_sm()).fill(k.c.border_base));
    let name = tr!("Choose App to Open Project");
    let Some(ui) = s.windows.get(&Win::Main) else {
        return group;
    };
    let mut entries = Vec::new();
    if ui.apps.is_open() {
        let mut apps = s.apps.iter().collect::<Vec<_>>();
        apps.sort_by_cached_key(|a| (!a.is_file_manager(), a.name.to_lowercase()));
        let mut heading = true;
        for a in apps {
            if !a.is_file_manager() && heading {
                entries.extend([
                    MenuEntry::Separator,
                    MenuEntry::Heading(tr!("Editors & IDEs").into_owned()),
                ]);
                heading = false;
            }
            let mut item = MenuItem::new(&a.id, &a.name);
            item.image = s.app_icons.get(&a.id).cloned();
            item.icon = Some(glyph(a));
            entries.push(MenuEntry::Item(item));
        }
    }
    let menu = Menu {
        key: "open-in-ide-menu",
        name: &name,
        context: false,
        entries,
    };
    let trigger = Button::icon_only(ButtonKind::Ghost, Icon::ChevronDown, name.as_ref())
        .ink(k.c.icon_muted)
        .size(Size::Compact)
        .build(k);
    group.push_child(stack.menu(
        menu,
        trigger,
        &ui.apps,
        |d| &mut d.model.windows.entry(Win::Main).or_default().apps,
        |d, app, tx| dispatch(d, Msg::Launch(app.into()), tx),
    ));
    group
}
