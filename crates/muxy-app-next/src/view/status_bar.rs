use std::borrow::Cow;

use super::rail::{Bar, append};
use muxy_app_core::extensions::Side;
use muxy_app_core::{Project, ProjectStatus, ServerId};
use muxy_ui_next::{
    Button, ButtonKind, Divider, Icon, Kit, Menu, MenuEntry, MenuItem, OverlayStack, Size, Status,
    Text, theme::Metrics, tr,
};
use rune::{Cx, El, row};

use crate::desktop::{Desktop, dispatch};
use crate::state::{
    S,
    messages::{Msg, ProjectCmd},
    window::{ServerStatus, Win},
};

impl ServerStatus {
    pub(super) fn label(self) -> Cow<'static, str> {
        match self {
            Self::Connected => tr!("Connected"),
            Self::Disconnected => tr!("Disconnected"),
            Self::Connecting => tr!("Connecting…"),
            Self::Stopping => tr!("Stopping…"),
            Self::Restarting => tr!("Restarting…"),
        }
    }
}

pub(super) fn build(s: &S, k: &Kit, cx: &Cx<Desktop>, stack: &mut OverlayStack<Desktop>) -> El {
    let m = k.ext::<Metrics>();
    let project = s.state.current_project();
    let mut left = row()
        .key("status-left")
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .items_center()
        .gap(m.space_4());
    if let Some(project) = project {
        left = folder(left, s, project, k, stack);
    }
    let id = project.map_or_else(ServerId::local, |p| p.server_id);
    let status = s.server_status(id);
    let color = match status {
        ServerStatus::Connected => Status::Accent,
        ServerStatus::Disconnected => Status::Danger,
        _ => Status::Warning,
    };
    let server = s
        .settings
        .server(id)
        .map_or_else(|| tr!("Server"), |entry| Cow::Borrowed(entry.name.as_str()));
    let name = format!("{server} · {}", status.label());
    let right = row()
        .key("status-right")
        .items_center()
        .gap(m.space_6())
        .shrink()
        .child(color.dot(k, cx))
        .child(
            Text::Label
                .truncated(k, &name)
                .key("project-connection-status")
                .label(name)
                .color(k.c.text_muted)
                .shrink(),
        );
    row()
        .key("project-status-bar")
        .fill(k.c.bg_base)
        .role("group")
        .label(tr!("Status Bar"))
        .w_full()
        .h(m.control() - m.stroke())
        .items_center()
        .px(m.space_8())
        .gap(m.space_8())
        .child(append(left, s, k, Bar::Status(Side::Left)))
        .child(Divider::vertical().build(k))
        .child(append(right, s, k, Bar::Status(Side::Right)))
}

fn folder(left: El, s: &S, project: &Project, k: &Kit, stack: &mut OverlayStack<Desktop>) -> El {
    let id = project.id;
    let local = project.server_id.is_local();
    let home = if local {
        muxy_core::paths::home_dir().ok()
    } else {
        s.state.server_home_directory(project.server_id)
    };
    let path = &project.directory;
    let display = home.map_or_else(
        || path.clone(),
        |home| muxy_core::paths::shorten_home(path, &home),
    );
    let display = display.to_string_lossy();
    let label = tr!("Folder: %@", display.as_ref());
    let count = display.chars().count();
    let short = if count > 40 {
        format!("…{}", display.chars().skip(count - 39).collect::<String>())
    } else {
        display.into_owned()
    };
    let mut chip = row()
        .gap(k.ext::<Metrics>().space_4())
        .items_center()
        .shrink()
        .min_w(0.0)
        .label(label.clone())
        .child(Icon::Folder.build(k, Size::Compact, k.c.icon_muted))
        .child(
            Text::Label
                .truncated(k, short)
                .color(k.c.text_muted)
                .shrink(),
        );
    let Some(ui) = s
        .windows
        .get(&Win::Main)
        .filter(|_| project.status() == ProjectStatus::Available)
    else {
        return left.child(chip);
    };
    if local {
        chip = chip
            .role("button")
            .on_press(move |d: &mut Desktop, tx: &mut rune::Tx| {
                dispatch(d, Msg::Project(Win::Main, ProjectCmd::RevealPath(id)), tx);
            });
    }
    let actions = tr!("Actions for %@", tr!("Folder").as_ref());
    let button = Button::icon_only(ButtonKind::Ghost, Icon::Ellipsis, actions.clone())
        .size(Size::Compact)
        .build(k);
    let mut left = left;
    for (index, (key, name, trigger)) in [
        ("status-path", label, chip),
        ("status-path-actions", actions, button),
    ]
    .into_iter()
    .enumerate()
    {
        let mut entries = vec![MenuEntry::Item(MenuItem::new("copy", tr!("Copy Path")))];
        if local {
            entries.push(MenuEntry::Item(MenuItem::new(
                "reveal",
                muxy_desktop_core::opener::reveal_label(),
            )));
        }
        let menu = Menu {
            key,
            name: &name,
            context: index == 0,
            entries,
        };
        let trigger = stack.menu(
            menu,
            trigger,
            &ui.folder_menus[index],
            move |d| &mut d.model.windows.entry(Win::Main).or_default().folder_menus[index],
            move |d, item, tx| {
                let cmd = if item == "copy" {
                    ProjectCmd::CopyPath(id)
                } else {
                    ProjectCmd::RevealPath(id)
                };
                dispatch(d, Msg::Project(Win::Main, cmd), tx);
            },
        );
        left = left.child(if index == 0 {
            trigger.shrink().min_w(0.0).clip_rounded(0.0)
        } else {
            trigger
        });
    }
    left
}
