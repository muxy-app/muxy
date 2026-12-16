use muxy_ui_next::{
    Button, ButtonKind, ContentState, Dialog, DialogAnswer, DialogState, Icon, Menu,
    MenuEntry::{Heading, Item, Separator},
    MenuItem, MenuMark, MenuState, OverlayStack, Picker, PickerRow, PickerTab, Placement, Popover,
    Size, Status, Text, Toast, ToastRegion, motion,
    theme::Metrics,
};
use rune::{Cx, El, col, row};

use super::Gallery;

#[derive(Default)]
pub(super) struct Samples {
    popover: Option<Placement>,
    projects: muxy_ui_next::PickerState,
    picking: Option<&'static str>,
    dialog: DialogState<Gallery>,
    pub(super) parent: Option<(rune::WindowHandle, rune::AppHandle<Gallery>)>,
    name: String,
    menus: [MenuState; 2],
    hidden: bool,
    pub(super) notices: ToastRegion,
    pub(super) popup: Option<rune::PopupMenuRequest>,
}

pub(super) fn samples(s: &Gallery, stack: &mut OverlayStack<Gallery>) -> El {
    let k = &s.kit;
    let m = k.ext::<Metrics>();
    let mut bar = row().w_full().center_y().gap(m.space_8()).flex_wrap();
    menus(s, stack, &mut bar);
    for (key, side) in [
        ("Below", Placement::BottomStart),
        ("Above", Placement::Top),
        ("Left", Placement::Left),
    ] {
        let trigger = Button::new(ButtonKind::Secondary, key)
            .build(k)
            .on_press(move |s: &mut Gallery| s.samples.popover = Some(side));
        let popup = (s.samples.popover == Some(side)).then(|| Popover {
            name: "Current project",
            width: None,
            placement: side,
            boundary: Some("samples"),
            body: col()
                .gap(m.space_8())
                .child(Text::Title.truncated(k, "Current project"))
                .child(
                    Text::Mono
                        .truncated(k, "~/Projects/muxy")
                        .color(k.c.text_muted),
                )
                .child(
                    Button::new(ButtonKind::Primary, "Done")
                        .build(k)
                        .on_press(|s: &mut Gallery| s.samples.popover = None),
                ),
        });
        bar.push_child(stack.popover(key, trigger, popup, |s, _| s.samples.popover = None));
    }
    notices(s, stack, &mut bar);
    dialogs(s, stack, &mut bar);
    let icon = Button::icon_only(ButtonKind::Ghost, Icon::PanelLeft, "Sidebar")
        .build(k)
        .key("Tooltip")
        .tab_always(true)
        .on_press(|s: &mut Gallery| s.samples.hidden = !s.samples.hidden);
    bar.child(
        muxy_ui_next::Tooltip::new("Toggle sidebar")
            .shortcut("cmd-b")
            .build(icon),
    )
}

pub(super) fn preview(
    s: &Gallery,
    cx: &mut Cx<Gallery>,
    build: fn(&Gallery, &mut OverlayStack<Gallery>) -> El,
    centered: bool,
) -> El {
    let k = &s.kit;
    cx.help_look(muxy_ui_next::help_look(k));
    let root = motion::root(col(), cx, false)
        .key("samples")
        .w_full()
        .h_full()
        .items_center()
        .padding(k.ext::<Metrics>().space_32())
        .fill(k.c.bg_base);
    let mut stack = OverlayStack::new(k, cx);
    let root = if centered { root.center() } else { root };
    let bar = build(s, &mut stack);
    stack.mount(root.child(bar))
}

fn menus(s: &Gallery, stack: &mut OverlayStack<Gallery>, bar: &mut El) {
    let k = &s.kit;
    for (i, key) in ["Menu", "Right-click"].into_iter().enumerate() {
        let menu = Menu {
            key,
            name: "Project actions",
            context: i == 1,
            entries: vec![
                Heading("Project".into()),
                Item(MenuItem {
                    icon: Some(Icon::Plus),
                    shortcut: Some("cmd-t".into()),
                    ..MenuItem::new("tab", "New tab")
                }),
                Item(MenuItem {
                    icon: Some(Icon::FolderOpen),
                    submenu: vec![
                        Item(MenuItem {
                            mark: Some(MenuMark::Check(true)),
                            ..MenuItem::new("muxy", "Muxy")
                        }),
                        Item(MenuItem::new("docs", "Documentation")),
                    ],
                    ..MenuItem::new("recent", "Recent projects")
                }),
                Item(MenuItem {
                    disabled: true,
                    icon: Some(Icon::Archive),
                    ..MenuItem::new("archive", "Archive")
                }),
                Separator,
                Item(MenuItem {
                    mark: Some(MenuMark::Checkbox(!s.samples.hidden)),
                    ..MenuItem::new("sidebar", "Show sidebar")
                }),
                Item(MenuItem {
                    mark: Some(MenuMark::Swatch(k.c.bg_accent)),
                    ..MenuItem::new("color", "Project color")
                }),
            ],
        };
        bar.push_child(
            stack.menu(
                menu,
                Button::new(ButtonKind::Secondary, key)
                    .build(k)
                    .focusable(true),
                &s.samples.menus[i],
                move |s| &mut s.samples.menus[i],
                |s, id, _| {
                    if id == "sidebar" {
                        s.samples.hidden = !s.samples.hidden;
                    }
                },
            ),
        );
    }
    if let Some(request) = &s.samples.popup {
        stack.popup_menu(request, |s| s.samples.popup = None);
    }
}

fn notices(s: &Gallery, stack: &mut OverlayStack<Gallery>, bar: &mut El) {
    let k = &s.kit;
    bar.push_child(
        Button::new(ButtonKind::Secondary, "Toasts")
            .build(k)
            .key("Toasts")
            .on_press(|s: &mut Gallery, tx: &mut rune::Tx| {
                s.samples.notices.show(
                    "save",
                    Toast {
                        status: Status::Success,
                        title: "Changes saved".into(),
                        message: "Project settings are up to date.".into(),
                        action: None,
                        timeout: Some(motion::NOTICE_TIMEOUT),
                    },
                    tx,
                );
                s.samples.notices.show(
                    "connect",
                    Toast {
                        status: Status::Danger,
                        title: "Connection lost".into(),
                        message: "The server is offline.".into(),
                        action: Some("Retry".into()),
                        timeout: None,
                    },
                    tx,
                );
            }),
    );
    stack.toasts(
        &s.samples.notices,
        |s| &mut s.samples.notices,
        |s, _, tx| {
            s.samples.notices.show(
                "ready",
                Toast {
                    status: Status::Info,
                    title: "Connected".into(),
                    message: "Your session is ready.".into(),
                    action: None,
                    timeout: Some(motion::NOTICE_TIMEOUT),
                },
                tx,
            );
        },
        |_, _, _| {},
    );
}

fn dialogs(s: &Gallery, stack: &mut OverlayStack<Gallery>, bar: &mut El) {
    for name in ["Alert", "Confirm", "Danger", "Form", "System"] {
        bar.push_child(
            Button::new(ButtonKind::Secondary, name)
                .build(&s.kit)
                .key(name)
                .tab_always(true)
                .press_on_return()
                .on_press(move |s: &mut Gallery, tx: &mut rune::Tx| {
                    let mut dialog = match name {
                        "Alert" => Dialog::alert(
                            "Server unavailable",
                            "Check your connection and try again.",
                            "OK",
                        ),
                        "Confirm" => Dialog::confirm(
                            "Close tab?",
                            "The session will keep running on the server.",
                            "Close",
                            "Cancel",
                        ),
                        "System" => Dialog::confirm(
                            "Open project?",
                            "A new window will open for this project.",
                            "Open",
                            "Cancel",
                        ),
                        "Danger" => Dialog::confirm(
                            "Delete workspace?",
                            "This permanently removes the workspace and its settings.",
                            "Delete",
                            "Cancel",
                        )
                        .danger(),
                        _ => {
                            let mut dialog = Dialog::form("Rename project", "Rename", "Cancel");
                            dialog.input = Some((s.samples.name.clone(), "Project name".into()));
                            dialog
                        }
                    };
                    if matches!(name, "Confirm" | "System") {
                        dialog.checkbox = Some("Don’t ask again".into());
                    }
                    let parent = if name == "System" {
                        s.samples.parent.as_ref()
                    } else {
                        None
                    };
                    if let Err(error) = s.samples.dialog.present(dialog, parent, |s, answer, _| {
                        if let DialogAnswer::Chosen {
                            input: Some(name), ..
                        } = answer
                        {
                            s.samples.name = name;
                        }
                    }) {
                        s.samples.notices.show(
                            "error",
                            Toast {
                                status: Status::Danger,
                                title: "Unable to open dialog".into(),
                                message: error,
                                action: None,
                                timeout: Some(motion::NOTICE_TIMEOUT),
                            },
                            tx,
                        );
                    }
                }),
        );
    }
    let body = s
        .samples
        .dialog
        .request()
        .filter(|r| r.input.is_some())
        .map(|_| {
            Text::Label
                .truncated(&s.kit, "Only the display name changes.")
                .color(s.kit.c.text_muted)
        });
    stack.dialog(
        "gallery-dialog",
        &s.samples.dialog,
        |s| &mut s.samples.dialog,
        body,
    );
}

fn projects(s: &mut Gallery, key: &'static str) {
    use ContentState::{Error, Loading};
    s.samples.picking = Some(key);
    let picker = &mut s.samples.projects;
    picker.multiple = true;
    picker.tab = PickerTab::Focus;
    picker.set_query("");
    let recent = ["Recent", "Muxy", "Metrics", "Archive"];
    let more = ["More", "Muxy docs", "Matrix", "Web", "CLI"];
    let rows = recent.into_iter().chain(more).map(|name| PickerRow {
        heading: matches!(name, "Recent" | "More"),
        disabled: name == "Archive",
        ..PickerRow::new(name, name)
    });
    picker.set_rows(rows.collect());
    let (state, title, message) = match key {
        "Loading" => (Loading, "Loading projects", "Connecting to server…"),
        "Error" => (Error, "Couldn’t load projects", "Server offline"),
        _ => return,
    };
    picker.status = Some((state, title.into(), message.into()));
}

pub(super) fn picker(s: &Gallery, stack: &mut OverlayStack<Gallery>) -> El {
    fn access(s: &mut Gallery) -> &mut muxy_ui_next::PickerState {
        &mut s.samples.projects
    }
    let k = &s.kit;
    let m = k.ext::<Metrics>();
    let state = &s.samples.projects;
    let close = |s: &mut Gallery| s.samples.picking = None;
    let panel = || {
        let count = format!("{} selected", state.selected().len());
        let done = Button::new(ButtonKind::Primary, "Done")
            .build(k)
            .tab_always(true)
            .press_on_return()
            .on_press(close);
        let label = Text::Label.truncated(k, count).color(k.c.text_muted);
        let footer = row()
            .w_full()
            .justify_between()
            .center_y()
            .child(label)
            .child(done);
        let view = Picker {
            key: "projects",
            name: "Search projects",
            max_rows: None,
            compact_footer: false,
            empty: None,
            trailing: Some(Box::new(|k, item| {
                let name = item.title.clone();
                let action =
                    Button::icon_only(ButtonKind::Ghost, Icon::Filter, format!("Filter to {name}"));
                let button = action.size(Size::Compact).build(k);
                let button = button.tab_always(true).press_on_return();
                Some(button.on_press(move |s: &mut Gallery, tx: &mut rune::Tx| {
                    s.samples.projects.set_query(&name);
                    tx.focus("projects-query", false);
                }))
            })),
            preview: state.active().map(|item| {
                let path = format!("~/Projects/{}", item.title);
                col()
                    .w(m.menu_width())
                    .padding(m.space_12())
                    .gap(m.space_8())
                    .fill(k.c.layer_02)
                    .radius(k.radius.md)
                    .child(Icon::FolderOpen.build(k, Size::Large, k.c.text_accent))
                    .child(Text::Title.truncated(k, &item.title))
                    .child(Text::Mono.truncated(k, path).color(k.c.text_muted))
            }),
            footer: Some(footer),
        };
        Popover {
            name: view.name,
            placement: Placement::Bottom,
            boundary: None,
            width: Some(m.dialog_width()),
            body: view.build(k, state, access, |_, _, _| {}),
        }
    };
    let triggers = ["Projects", "Loading", "Error"].map(|key| {
        let button = Button::new(ButtonKind::Secondary, key)
            .build(k)
            .on_press(move |s: &mut Gallery| projects(s, key));
        let popup = (s.samples.picking == Some(key)).then(panel);
        stack.popover(key, button, popup, move |s, _| close(s))
    });
    row().gap(m.space_8()).children(triggers)
}
