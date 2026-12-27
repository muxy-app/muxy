use muxy_app_core::Direction;
use muxy_app_core::extensions::{Extension, Icon, Manifest};
use muxy_app_core::project_layouts::Descriptor;
use muxy_app_core::settings::SidebarView;
use muxy_protocol::{ProjectSession, ProjectSessions, ServerPath, SessionInfo};
use muxy_ui::runtime::{Pixels, TestAppContext, px, size};
use serde_json::json;

use super::*;
use crate::views::overlays::Overlay;

pub(super) fn add_extensions(model: &mut AppModel) {
    let manifest: Manifest = serde_json::from_value(json!({
        "permissions": ["panels:write"],
        "commands": [
            {"id": "graph", "title": "Git Graph"},
            {"id": "ci", "title": "CI Status", "action": {"kind": "openPopover", "popover": "ci"}},
        ],
        "topbarItems": [
            {"id": "graph", "icon": "point.3.connected.trianglepath.dotted", "command": "graph", "tooltip": "Git Graph"},
            {"id": "ci", "icon": "checkmark.shield", "command": "ci", "tooltip": "CI Status"},
        ],
        "railItems": [{"id": "notes", "icon": "note.text", "command": "graph", "tooltip": "Notes"}],
        "popovers": [{"id": "ci", "entry": "panel.html", "width": 260, "height": 180}],
    }))
    .expect("manifest");
    let registry = &mut model.extensions.registry;
    registry.extensions.insert(
        "sample".into(),
        Extension {
            name: "sample".into(),
            version: "1.0.0".into(),
            directory: crate::test_support::project_directory(),
            manifest,
        },
    );
    registry.set_enabled("sample", true).expect("enabled");
}

pub(super) fn set_icon(model: &mut AppModel, icon: Option<&str>) {
    let key = ("sample".into(), "ci".into());
    model.extensions.items.topbar.entry(key).or_default().icon =
        icon.map(|icon| Icon::Symbol(icon.into()));
}

type Requests = std::sync::mpsc::Receiver<(u64, Work)>;

fn open(
    extensions: bool,
    cx: &mut TestAppContext,
) -> (Entity<AppModel>, &mut VisualTestContext, Requests) {
    let mut state = state_with_project();
    let project = state.current_project_id().expect("project");
    state.open_terminal_tab(project).expect("tab");
    let pane = state.window().active_pane.expect("pane");
    state.split_pane(pane, Direction::Right).expect("split");
    let (mut boot, requests) = stub_boot(state);
    boot.settings.appearance.sidebar_view = SidebarView::Tabs;
    boot.settings.appearance.sidebar_expanded = true;
    cx.update(|cx| cx.set_global(muxy_ui::testing::native::NativeFixtures));
    let (view, cx) = launch(boot, cx);
    cx.simulate_resize(size(px(1200.0), px(800.0)));
    if extensions {
        view.update(cx, |model, _| add_extensions(model));
    }
    refresh(&view, cx);
    (view, cx, requests)
}

fn refresh(view: &Entity<AppModel>, cx: &mut VisualTestContext) {
    view.update(cx, |_, cx| cx.notify());
    redraw(cx);
    redraw(cx);
}

fn fill_project(view: &Entity<AppModel>, requests: &Requests, cx: &mut VisualTestContext) {
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        acknowledge_catalog(model, cx);
        let project = model.state.current_project_id().expect("project");
        model.receive_session_page(
            project,
            Ok(ProjectSessions {
                revision: 1,
                sessions: vec![ProjectSession {
                    info: SessionInfo {
                        project,
                        id: SessionId::new(90).expect("session"),
                        directory: ServerPath(b"/home/dev".to_vec()),
                    },
                    status: muxy_protocol::SessionStatus::Live,
                    owner: None,
                    attached: false,
                    name: None,
                }],
                next: None,
            }),
            cx,
        );
        let layout = Descriptor {
            name: "dev".into(),
            path: ServerPath(b".muxy/layouts/dev.yaml".to_vec()),
        };
        model.open_layout_picker(project, cx);
        let request = requests
            .try_iter()
            .filter_map(|(_, work)| match work {
                Work::ProjectLayouts { request, .. } => Some(request),
                _ => None,
            })
            .last()
            .expect("request");
        model.receive_project_layouts(project, request, Ok(vec![layout]), cx);
        model.dismiss_overlay(cx);
    });
}

const PLACES: [(&str, &str); 11] = [
    ("existing-terminals-button", "Existing Terminals…"),
    ("browser-button", "New Browser Tab"),
    ("maximize-pane", "Maximize Pane"),
    ("restore-pane", "Restore Pane"),
    ("project-layouts-button", "Apply Layout…"),
    ("top:sample:graph", "Git Graph"),
    ("top:sample:ci", "CI Status"),
    ("rail:sample:notes", "Notes"),
    ("toggle-agent-sessions", "Toggle Agent Sessions"),
    ("settings-button", "Settings…"),
    ("toggle-rail", "Toggle Rail"),
];

fn icon(
    view: &Entity<AppModel>,
    key: &str,
    cx: &VisualTestContext,
) -> Option<runtime::Bounds<Pixels>> {
    view.read_with(cx, |model, _| model.extensions.items.anchor(key).get())
}

fn bar(view: &Entity<AppModel>, cx: &mut VisualTestContext) -> Vec<&'static str> {
    view.update(cx, |model, _| {
        model.appearance.tab_view_top_bar = true;
        for (key, _) in PLACES {
            model.extensions.items.anchor(key).set(None);
        }
    });
    refresh(view, cx);
    assert!(cx.debug_bounds("more-actions").is_none());
    let actions = cx.debug_bounds("titlebar-actions").expect("bar");
    let mut found: Vec<(Pixels, &str)> = PLACES
        .iter()
        .filter_map(|(selector, label)| {
            let bounds = cx
                .debug_bounds(selector)
                .or_else(|| icon(view, selector, cx))?;
            actions
                .contains(&bounds.center())
                .then_some((bounds.left(), *label))
        })
        .collect();
    found.sort_by(|a, b| a.0.partial_cmp(&b.0).expect("place"));
    view.update(cx, |model, _| model.appearance.tab_view_top_bar = false);
    refresh(view, cx);
    found.into_iter().map(|(_, label)| label).collect()
}

fn menu(view: &Entity<AppModel>, cx: &mut VisualTestContext) -> Vec<&'static str> {
    click(cx, "more-actions");
    redraw(cx);
    let mut found: Vec<(Pixels, &str)> = PLACES
        .iter()
        .filter_map(|(_, label)| {
            let bounds = cx.debug_bounds(format!("menu-icon-{label}").leak())?;
            Some((bounds.top(), *label))
        })
        .collect();
    found.sort_by(|a, b| a.0.partial_cmp(&b.0).expect("place"));
    view.update(cx, |model, cx| {
        assert!(matches!(model.overlay, Some(Overlay::Menu(_))));
        model.dismiss_overlay(cx);
    });
    redraw(cx);
    found.into_iter().map(|(_, label)| label).collect()
}

type Change = fn(&mut AppModel, &mut Context<AppModel>);

#[muxy_ui::test]
fn the_menu_offers_what_the_bar_shows(cx: &mut TestAppContext) {
    let (view, cx, requests) = open(true, cx);
    fill_project(&view, &requests, cx);
    let states: [(&str, usize, Change); 6] = [
        ("everything", 7, |_, _| ()),
        ("without pane headers", 8, |model, _| {
            model.appearance.pane_headers = false;
        }),
        ("zoomed", 8, |model, cx| model.toggle_zoom_pane(cx)),
        ("sidebar hidden", 9, |model, _| {
            model.appearance.sidebar_expanded = false;
        }),
        ("rail off", 9, |model, _| {
            model.appearance.rail_enabled = false;
        }),
        ("buttons off", 3, |model, _| {
            model.appearance.top_bar_buttons_visible = false;
        }),
    ];
    for (name, count, change) in states {
        view.update(cx, change);
        let shown = bar(&view, cx);
        assert_eq!(menu(&view, cx), shown, "{name}");
        assert_eq!(shown.len(), count, "{name}: {shown:?}");
    }
}

#[muxy_ui::test]
fn without_entries_there_is_no_button_and_the_row_is_shorter(cx: &mut TestAppContext) {
    let (view, cx, _requests) = open(false, cx);
    let least = |cx: &mut VisualTestContext| {
        view.update(cx, |model, _| {
            model.appearance.sidebar_expanded_width = Some(1.0);
        });
        refresh(&view, cx);
        view.read_with(cx, |model, _| model.sidebar_width())
    };
    let with_button = least(cx);
    let button = cx.debug_bounds("more-actions").expect("button");
    let plus = cx.debug_bounds("new-tab-in").expect("plus");
    assert!(button.left() >= plus.right());
    assert!(button.right() <= px(with_button));
    view.update(cx, |model, _| {
        model.appearance.top_bar_buttons_visible = false;
    });
    let without = least(cx);
    assert!(cx.debug_bounds("more-actions").is_none());
    assert!(view.read_with(cx, |model, _| model.top_bar_entries().is_empty()));
    assert!(without < with_button);
}

#[muxy_ui::test]
fn an_extensions_popover_opens_at_the_button(cx: &mut TestAppContext) {
    let (view, cx, _requests) = open(true, cx);
    let button = cx.debug_bounds("more-actions").expect("button");
    click(cx, "more-actions");
    redraw(cx);
    click(cx, "menu-icon-CI Status");
    redraw(cx);
    redraw(cx);
    view.read_with(cx, |model, _| {
        assert!(matches!(model.overlay, Some(Overlay::Popover)));
        let popover = model.webviews.popover.as_ref().expect("popover");
        let anchor = model.popover_anchor(&popover.anchor_key, popover.placement);
        assert_eq!(anchor.get().expect("place").center(), button.center());
    });
    view.update(cx, |model, _| model.appearance.tab_view_top_bar = true);
    refresh(&view, cx);
    let icon = icon(&view, "top:sample:ci", cx).expect("icon");
    view.read_with(cx, |model, _| {
        let popover = model.webviews.popover.as_ref().expect("still open");
        let anchor = model.popover_anchor(&popover.anchor_key, popover.placement);
        assert_eq!(anchor.get().expect("place").center(), icon.center());
    });
}

#[muxy_ui::test]
fn a_dot_shows_until_the_changed_icon_was_seen(cx: &mut TestAppContext) {
    let (view, cx, _requests) = open(true, cx);
    let dot = |icon: Option<Option<&str>>, cx: &mut VisualTestContext| {
        if let Some(icon) = icon {
            view.update(cx, |model, _| set_icon(model, icon));
        }
        refresh(&view, cx);
        cx.debug_bounds("more-actions-dot").is_some()
    };
    assert!(!dot(None, cx));
    assert!(dot(Some(Some("xmark.shield")), cx));
    assert!(!dot(Some(None), cx), "changed back");
    assert!(dot(Some(Some("xmark.shield")), cx));
    click(cx, "more-actions");
    assert!(!dot(None, cx), "seen in the menu");
    view.update(cx, AppModel::dismiss_overlay);
    assert!(!dot(None, cx));
    assert!(dot(Some(None), cx), "differs from the one seen");
}

#[muxy_ui::test]
fn a_narrow_top_header_keeps_its_handle_and_close(cx: &mut TestAppContext) {
    let (view, cx, _requests) = open(true, cx);
    view.update(cx, |model, _| {
        let tab = model.active_tab().expect("tab");
        model.state.set_ratio(tab, &[], 0.92).expect("ratio");
    });
    cx.simulate_resize(size(px(800.0), px(600.0)));
    refresh(&view, cx);
    let pane = view.read_with(cx, |model, _| model.active_pane().expect("pane"));
    let mut bounds = |name: String| cx.debug_bounds(name.leak());
    let header = bounds(format!("pane-header-{pane}")).expect("header");
    let glyph = bounds(format!("pane-move-{pane}")).expect("glyph");
    let actions = bounds(format!("pane-header-actions-{pane}")).expect("actions");
    let close = bounds(format!("pane-close-{pane}")).expect("close");
    let split = bounds(format!("pane-split-right-{pane}"));
    assert!(header.size.width < px(110.0), "{header:?}");
    assert!(header.contains(&glyph.origin) && glyph.right() <= actions.left());
    assert!(actions.contains(&close.center()));
    assert!(split.is_none_or(|split| !actions.contains(&split.center())));
}

#[cfg(target_os = "macos")]
#[muxy_ui::test]
fn more_actions_stays_whole_beside_the_window_controls(cx: &mut TestAppContext) {
    let (view, cx, _requests) = open(false, cx);
    let window = 800.0;
    cx.simulate_resize(size(px(window), px(600.0)));
    let panes = view.update(cx, |model, _| {
        model.appearance.sidebar_expanded = false;
        let tab = model.active_tab().expect("tab");
        model.tab(tab).expect("tab").layout.leaves()
    });
    let pane = panes[0];
    let controls = view.read_with(cx, |model, _| {
        px(crate::views::titlebar::navigation_width(model))
    });
    let button = view.read_with(cx, |model, _| model.metrics.control_small());
    let rooms = [32.0, 48.0, 56.0, 64.0, 80.0, 120.0];
    for (room, focused) in rooms
        .into_iter()
        .flat_map(|room| [(room, true), (room, false)])
    {
        let case = format!("{room} focused: {focused}");
        view.update(cx, |model, cx| {
            let tab = model.active_tab().expect("tab");
            let ratio = (f32::from(controls) + room) / window;
            model.state.set_ratio(tab, &[], ratio).expect("ratio");
            model.focus_pane(panes[usize::from(!focused)], cx);
        });
        refresh(&view, cx);
        let mut bounds = |name: String| cx.debug_bounds(name.leak());
        let hovered = bounds(format!("pane-{pane}")).expect("pane").center();
        cx.simulate_mouse_move(hovered, None, Modifiers::none());
        refresh(&view, cx);
        let mut bounds = |name: String| cx.debug_bounds(name.leak());
        let edge = bounds(format!("pane-{pane}")).expect("pane").right();
        let actions = bounds(format!("pane-header-actions-{pane}")).expect("actions");
        let more = bounds(format!("pane-more-{pane}")).expect("more");
        assert_eq!(more.size.width, button, "{case}");
        assert!(more.left() >= controls, "{case}: {more:?}");
        assert!(more.right() <= edge, "{case}: {more:?} {edge:?}");
        assert!(
            actions.contains(&more.origin) && more.bottom() <= actions.bottom(),
            "{case}: {more:?} {actions:?}"
        );
        if focused && let Some(handle) = bounds(format!("pane-handle-{pane}")) {
            assert!(handle.left() < more.left(), "{case}: {handle:?} {more:?}");
        }
        if bounds(format!("pane-close-{pane}")).is_none() {
            click(cx, format!("pane-more-{pane}").leak());
            redraw(cx);
            assert!(cx.debug_bounds("menu-icon-Close Pane").is_some(), "{case}");
            view.update(cx, AppModel::dismiss_overlay);
        }
    }
}

#[muxy_ui::test]
fn an_entry_acts_after_the_menu_closed(cx: &mut TestAppContext) {
    let (view, cx, _requests) = open(true, cx);
    click(cx, "more-actions");
    redraw(cx);
    click(cx, "menu-icon-Toggle Rail");
    redraw(cx);
    view.read_with(cx, |model, _| {
        assert!(model.overlay.is_none());
        assert!(model.rail_shown());
    });
}
