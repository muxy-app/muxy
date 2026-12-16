use muxy_ui_next::{
    Button, ButtonKind, Icon, ListRow, OverlayStack, Panel, PanelPlacement, Size, card, page,
    reorderable_list, scroll_area, section, tabs, theme::Metrics, tree, tree_row, virtual_list,
};
use rune::{El, col, row};
use rune_kit::{Tree, TreeModel, shell::Reorder};

use super::Gallery;

pub(super) struct Samples {
    files: TreeModel<&'static str>,
    projects: Vec<&'static str>,
    drag: Reorder,
    project: String,
    history: String,
    session: usize,
    size: Option<[f32; 2]>,
    placement: usize,
}

impl Default for Samples {
    fn default() -> Self {
        let mut files = TreeModel::new().key("files");
        files.insert(None, "src", "src");
        for file in ["main.rs", "state.rs", "view.rs"] {
            files.insert(Some("src"), file, file);
        }
        files.insert(None, "tests", "tests");
        files.insert(Some("tests"), "ui.rs", "ui.rs");
        files.insert(None, "manifest", "Cargo.toml");
        files.set_expanded("src", true);
        files.select("main.rs");
        Self {
            files,
            projects: vec![
                "Muxy", "Console", "Website", "Server", "Mobile", "Desktop", "Agent", "CLI",
                "Themes", "Docs", "Sandbox", "Examples",
            ],
            drag: Reorder::new(),
            project: "Muxy".into(),
            history: "Muxy".into(),
            session: 0,
            size: None,
            placement: 0,
        }
    }
}

fn columns(s: &Gallery) -> El {
    let k = &s.kit;
    let m = k.ext::<Metrics>();
    let demo = &s.lists;
    let action = |kit: &rune_kit::Kit, name: &'static str| {
        let label = format!("Show history for {name}");
        Button::icon_only(ButtonKind::Ghost, Icon::History, label)
            .size(Size::Compact)
            .build(kit)
            .on_press(move |s: &mut Gallery| name.clone_into(&mut s.lists.history))
    };
    let rows = demo.projects.iter().map(|&id| ListRow {
        id,
        label: id,
        selected: id == demo.project,
        actions: Some(action(k, id)),
    });
    let projects = reorderable_list(
        k,
        "Projects",
        rows,
        &demo.drag,
        |s: &mut Gallery| &mut s.lists.drag,
        |s, id, _| id.clone_into(&mut s.lists.project),
        |s, id, to, _| {
            let projects = &mut s.lists.projects;
            if let Some(i) = projects.iter().position(|v| *v == id) {
                let item = projects.remove(i);
                projects.insert(to, item);
            }
        },
    );
    let kit = k.clone();
    let files = Tree::new(|s: &Gallery| &s.lists.files, |s| &mut s.lists.files, |v| *v).row(
        move |&file, r| {
            let icon = r.expanded.map_or(Icon::File, |_| Icon::Folder);
            tree_row(&kit, file, [action(&kit, file)]).icon(icon.svg())
        },
    );
    let projects = scroll_area(k, "projects", "Projects", projects);
    let block = |label, content| {
        section(k, label, card(k, label, content).grow(1.0).min_h(0.0))
            .grow(1.0)
            .min_w(0.0)
            .min_h(0.0)
    };
    row()
        .padding(m.space_16())
        .gap(m.space_16())
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .child(block("Projects", projects))
        .child(block("Files", tree(k, s, "Files", files)))
}

pub(super) fn samples(s: &Gallery, _: &mut OverlayStack<Gallery>) -> El {
    let k = &s.kit;
    let m = k.ext::<Metrics>();
    let demo = &s.lists;
    let labels = ["Right", "Bottom", "Floating"];
    let picker = tabs(
        k,
        "Panel position",
        "workspace",
        &labels,
        demo.placement,
        |s: &mut Gallery, i, tx| {
            s.lists.placement = i;
            tx.scroll_into_view_in("sessions", format!("session-{}", s.lists.session));
        },
    );
    let placement = [
        PanelPlacement::Right,
        PanelPlacement::Bottom,
        PanelPlacement::Floating {
            x: m.dialog_width() + m.menu_width(),
            y: m.number_width(),
        },
    ][demo.placement];
    let panel = Panel {
        placement,
        size: demo.size.unwrap_or([m.notice_width(), m.menu_width()]),
        min: [m.menu_width(), m.number_width()],
        max: [m.dialog_width(), m.alert_height()],
    };
    let top = Button::icon_only(ButtonKind::Ghost, Icon::ArrowUp, "First session")
        .build(k)
        .on_press(|s: &mut Gallery, tx: &mut rune::Tx| {
            s.lists.session = 0;
            tx.scroll_to_y("sessions", 0.0);
        });
    let sessions = virtual_list(
        k,
        "sessions",
        "Sessions",
        10_000,
        Some(&format!("session-{}", demo.session)),
        |_, i| format!("session-{i}").into(),
        |s: &Gallery, i| {
            ListRow {
                id: &format!("session-{i}"),
                label: &format!("Session {}", i + 1),
                selected: i == s.lists.session,
                actions: None,
            }
            .build(&s.kit)
            .on_press(move |s: &mut Gallery| s.lists.session = i)
        },
    );
    let panel = panel.build(
        k,
        &format!("{} history", demo.history),
        top,
        col()
            .grow(1.0)
            .min_h(0.0)
            .padding(m.space_4())
            .child(sessions),
        |s: &mut Gallery, size, _, _| s.lists.size = Some(size),
    );
    let body = if placement == PanelPlacement::Bottom {
        col()
    } else {
        row()
    };
    let body = body
        .key("workspace")
        .role("tabpanel")
        .label(labels[demo.placement])
        .grow(1.0)
        .min_h(0.0)
        .child(columns(s))
        .child(panel);
    col()
        .w_full()
        .h(m.dialog_width() + m.space_20())
        .child(page(k, "Workspace", picker, body))
}
