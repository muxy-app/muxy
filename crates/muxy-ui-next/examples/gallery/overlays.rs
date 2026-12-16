use muxy_ui_next::{
    Button, ButtonKind, Icon, Menu,
    MenuEntry::{Heading, Item, Separator},
    MenuItem, MenuMark, MenuState, OverlayStack, Placement, Popover, Text, motion,
    theme::Metrics,
};
use rune::{Cx, El, col, row};

use super::Gallery;

#[derive(Default)]
pub(super) struct Samples {
    popover: Option<Placement>,
    menus: [MenuState; 2],
    hidden: bool,
    pub(super) popup: Option<rune::PopupMenuRequest>,
}

pub(super) fn samples(s: &Gallery, stack: &mut OverlayStack<Gallery>) -> El {
    let k = &s.kit;
    let m = k.ext::<Metrics>();
    let mut bar = row().w_full().center_y().gap(m.space_8()).flex_wrap();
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

pub(super) fn preview(s: &Gallery, cx: &mut Cx<Gallery>) -> El {
    let k = &s.kit;
    cx.help_look(muxy_ui_next::help_look(k));
    let root = motion::root(col(), cx, false)
        .key("samples")
        .w_full()
        .h_full()
        .center()
        .padding(k.ext::<Metrics>().space_32())
        .fill(k.c.bg_base);
    let mut stack = OverlayStack::new(k, cx);
    let bar = samples(s, &mut stack);
    stack.mount(root.child(bar))
}
