use std::borrow::Cow;

use super::rail::{Bar, append};
use crate::state::{messages::ServerCmd, sidebar::Action};
use muxy_app_core::extensions::Side;
use muxy_app_core::{Project, ProjectStatus, ServerId};
use muxy_ui_next::{
    Button, ButtonKind, Divider, Icon, Kit, Menu, MenuEntry, MenuItem, OverlayStack, Size, Status,
    Text, theme::Metrics, tr,
};
use muxy_ui_next::{Placement, Popover, State};
use rune::{Color, Cursor, Cx, El, Tx, col, row};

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
    let mut render = || bar(s, k, cx, stack);
    if !s.items.is_empty()
        || s.windows.get(&Win::Main).is_none_or(|ui| {
            ui.server_popup.is_some()
                || ui.folder_menus.iter().any(muxy_ui_next::MenuState::is_open)
        })
    {
        return render();
    }
    let project = s.state.current_project();
    let id = project.map_or_else(ServerId::local, |p| p.server_id);
    let version = (
        super::sidebar::appearance(s, k, cx),
        project.map(|p| (p.id, &p.directory, p.status() == ProjectStatus::Available)),
        id,
        s.server_status(id),
        s.settings.server(id).map(|e| &e.name),
        (!id.is_local()).then(|| s.state.server_home_directory(id)),
        s.status.revision,
        &s.status.progress,
        s.proxy.as_ref().is_some_and(|p| p.global),
        &s.update_status,
        s.exit_label(),
    );
    rune::memo("project-status-bar", version, render)
}

fn bar(s: &S, k: &Kit, cx: &Cx<Desktop>, stack: &mut OverlayStack<Desktop>) -> El {
    let m = k.ext::<Metrics>();
    let project = s.state.current_project();
    let mut left = row()
        .key("status-left")
        .h_full()
        .clip_rounded(0.0)
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .items_center()
        .gap(m.space_4());
    if let Some(project) = project {
        left = folder(left, s, project, k, stack);
    }
    let id = project.map_or_else(ServerId::local, |p| p.server_id);
    let left = git(left, s, k);
    let mut right = row()
        .key("status-right")
        .items_center()
        .h_full()
        .gap(m.space_6())
        .shrink();
    if let Some((label, failed)) = &s.update_status {
        let color = if *failed {
            k.c.warning.fg
        } else {
            k.c.text_accent
        };
        right.push_child(route(
            k,
            "beta-update-status",
            Icon::Refresh,
            label,
            label,
            color,
            true,
        ));
    }
    if let Some(label) = s.exit_label() {
        right.push_child(
            Text::Caption
                .truncated(k, label)
                .color(k.c.text_muted)
                .shrink(),
        );
    }
    let global = s.proxy.as_ref().is_some_and(|p| p.global);
    let proxy = if global {
        tr!("Proxy · On")
    } else {
        tr!("Proxy")
    };
    let right = right
        .child(divider(k))
        .child(route(
            k,
            "proxy-status",
            Icon::Globe,
            &proxy,
            &proxy,
            if global {
                k.c.text_accent
            } else {
                k.c.text_muted
            },
            true,
        ))
        .child(divider(k))
        .child(server(s, k, cx, stack, id));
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
        .child(append(right, s, k, Bar::Status(Side::Right)))
}

fn folder_label(s: &S, project: &Project) -> (Cow<'static, str>, String) {
    let home = if project.server_id.is_local() {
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
    (label, short)
}

fn folder(left: El, s: &S, project: &Project, k: &Kit, stack: &mut OverlayStack<Desktop>) -> El {
    let id = project.id;
    let local = project.server_id.is_local();
    let (label, short) = folder_label(s, project);
    let mut chip = row()
        .gap(k.ext::<Metrics>().space_4())
        .items_center()
        .shrink()
        .min_w(0.0)
        .key("status-path")
        .h_full()
        .role("button")
        .help(label.as_ref())
        .label(label.clone())
        .child(Icon::Folder.build(k, Size::Compact, k.c.icon_muted))
        .child(
            Text::Caption
                .truncated(k, short)
                .color(k.c.text_muted)
                .shrink(),
        );
    let Some(ui) = s
        .windows
        .get(&Win::Main)
        .filter(|_| project.status() == ProjectStatus::Available)
    else {
        return left.child(chip.disabled(true));
    };
    if local {
        chip = chip
            .cursor(Cursor::Pointer)
            .tab_always(true)
            .press_on_return()
            .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                dispatch(d, Msg::Project(Win::Main, ProjectCmd::RevealPath(id)), tx);
            });
    }
    let actions = tr!("Actions for %@", tr!("Folder").as_ref());
    let button = Button::icon_only(ButtonKind::Ghost, Icon::Ellipsis, actions.clone())
        .size(Size::Compact)
        .build(k);
    let mut group = row()
        .hover_group()
        .items_center()
        .h_full()
        .shrink()
        .min_w(0.0);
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
        group.push_child(if index == 0 {
            trigger.shrink().min_w(0.0).clip_rounded(0.0)
        } else {
            trigger.group_opacity(0.0, 1.0)
        });
    }
    left.child(group)
}

fn divider(k: &Kit) -> El {
    Divider::vertical().build(k).h(k.ext::<Metrics>().icon_sm())
}

fn chip(k: &Kit, name: &str) -> El {
    row()
        .items_center()
        .gap(k.ext::<Metrics>().space_4())
        .h_full()
        .min_w(0.0)
        .role("button")
        .label(name)
        .help(name)
        .tab_always(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .hover_fill(k.c.hover)
        .radius(k.radius.sm)
}

fn route(
    k: &Kit,
    key: &str,
    icon: Icon,
    label: &str,
    name: &str,
    color: Color,
    enabled: bool,
) -> El {
    let name = name.to_owned();
    let mut chip = chip(k, &name)
        .key(key)
        .child(icon.build(k, Size::Compact, color));
    if !label.is_empty() {
        chip = chip
            .shrink()
            .child(Text::Caption.truncated(k, label).color(color).shrink());
    }
    if !enabled {
        return chip.disabled(true).cursor(Cursor::Default);
    }
    chip.on_press(move |d: &mut Desktop, tx: &mut Tx| dispatch(d, Msg::Route(name.clone()), tx))
}

fn server(s: &S, k: &Kit, cx: &Cx<Desktop>, stack: &mut OverlayStack<Desktop>, id: ServerId) -> El {
    let status = s.server_status(id);
    let color = match status {
        ServerStatus::Connected => Status::Accent,
        ServerStatus::Disconnected => Status::Danger,
        _ => Status::Warning,
    };
    let label = s
        .settings
        .server(id)
        .map_or_else(|| tr!("Server"), |e| Cow::Borrowed(e.name.as_str()));
    let name = format!("{label} · {}", status.label());
    let open = s
        .windows
        .get(&Win::Main)
        .is_some_and(|ui| ui.server_popup == Some(id));
    let trigger = chip(k, &name)
        .shrink()
        .child(color.dot(k, cx))
        .child(
            Text::Caption
                .truncated(k, &name)
                .color(k.c.text_muted)
                .shrink(),
        )
        .on_press(move |d: &mut Desktop| {
            d.model.windows.entry(Win::Main).or_default().server_popup = (!open).then_some(id);
        });
    let popup = open.then(|| Popover {
        name: &name,
        placement: Placement::TopEnd,
        width: Some(k.ext::<Metrics>().dialog_width()),
        boundary: None,
        body: server_body(s, k, id, status, &name),
    });
    stack.popover("project-connection-status", trigger, popup, |d, _| {
        d.model.windows.entry(Win::Main).or_default().server_popup = None;
    })
}

fn server_body(s: &S, k: &Kit, id: ServerId, status: ServerStatus, name: &str) -> El {
    let m = k.ext::<Metrics>();
    let action = |key: &str, title: Cow<'static, str>, enabled, cmd: fn(ServerId) -> Msg| {
        Button::new(ButtonKind::Secondary, title)
            .state(if enabled {
                State::Rest
            } else {
                State::Disabled
            })
            .build(k)
            .key(key)
            .on_press(move |d: &mut Desktop, tx: &mut Tx| {
                d.model.windows.entry(Win::Main).or_default().server_popup = None;
                dispatch(d, cmd(id), tx);
            })
    };
    let mut body = col().gap(m.space_8()).padding(m.space_8()).child(
        row()
            .items_center()
            .gap(m.space_6())
            .child(Text::Title.truncated(k, name).grow(1.0).shrink())
            .child(
                Button::icon_only(ButtonKind::Ghost, Icon::X, tr!("Close"))
                    .build(k)
                    .key("close-server")
                    .on_press(|d: &mut Desktop| {
                        d.model.windows.entry(Win::Main).or_default().server_popup = None;
                    }),
            ),
    );
    if let Some(v) = s.server_version(id) {
        body.push_child(
            Text::Label
                .truncated(k, tr!("Muxy %@", v))
                .color(k.c.text_muted),
        );
    }
    if let Some(e) = s.server_error(id) {
        body.push_child(
            rune::text(e)
                .wrap()
                .w_full()
                .font(Text::Body.style(k))
                .color(k.c.danger.fg),
        );
    }
    let (active, update) = s.server_controls(id);
    if matches!(
        status,
        ServerStatus::Disconnected | ServerStatus::Connecting
    ) {
        return body.child(action(
            "connect-server",
            tr!("Connect"),
            active && status == ServerStatus::Disconnected,
            |i| Msg::Server(ServerCmd::Connect(i)),
        ));
    }
    let note = if let Some(entry) = s.settings.server(id) {
        tr!(
            "Restarting or stopping this server ends all terminal sessions on %@, including sessions in other projects and clients.",
            &entry.name
        )
    } else {
        tr!(
            "Restarting or stopping this server ends all terminal sessions on this computer, including sessions in other projects and clients."
        )
    };
    let ready = active && status == ServerStatus::Connected;
    let mut buttons = row().gap(m.space_6());
    if s.settings.server(id).is_none_or(|e| e.paired.is_none()) {
        if update {
            body.push_child(action(
                "update-project-server",
                tr!("Update Muxy…"),
                ready,
                |_| Msg::Route(tr!("Update Muxy…").into_owned()),
            ));
        }
        buttons.push_child(action(
            "restart-project-server",
            tr!("Restart server…"),
            ready,
            |i| Msg::Sidebar(Action::ConfirmServer(i, true)),
        ));
    }
    body.child(
        rune::text(note.as_ref())
            .wrap()
            .w_full()
            .font(Text::Body.style(k))
            .color(k.c.text_muted),
    )
    .child(buttons.child(action(
        "stop-project-server",
        tr!("Stop server…"),
        ready,
        |i| Msg::Sidebar(Action::ConfirmServer(i, false)),
    )))
}

fn ai(k: &Kit, commit: bool, can_run: bool, enabled: bool) -> El {
    let (key, provider, name) = if commit {
        ("ai-commit-status", "ai-commit-provider", tr!("Commit"))
    } else {
        (
            "ai-create-pr-status",
            "ai-create-pr-provider",
            tr!("Create PR"),
        )
    };
    let choose = tr!("Choose Provider for %@", name.as_ref());
    row()
        .h_full()
        .items_center()
        .shrink()
        .child(route(
            k,
            key,
            Icon::Sparkles,
            &name,
            &name,
            k.c.text_muted,
            can_run,
        ))
        .child(route(
            k,
            provider,
            Icon::ChevronDown,
            "",
            &choose,
            k.c.icon_muted,
            enabled,
        ))
}

fn git(mut left: El, s: &S, k: &Kit) -> El {
    let Some(summary) = &s.status.summary else {
        return left;
    };
    let branch = summary
        .branch
        .clone()
        .unwrap_or_else(|| match &summary.head {
            Some(head) => tr!("Detached %@", head.chars().take(8).collect::<String>()).into_owned(),
            None => tr!("Unborn HEAD").into_owned(),
        });
    let changes = match summary.changed {
        0 => tr!("Clean"),
        1 => tr!("1 Change"),
        n => tr!("%lld Changes", n),
    };
    let enabled = s.status.progress.is_none();
    let color = if summary.conflicted > 0 {
        k.c.danger.fg
    } else if summary.changed > 0 {
        k.c.warning.fg
    } else {
        k.c.text_accent
    };
    let can_run =
        enabled && summary.branch.is_some() && summary.conflicted == 0 && summary.changed > 0;
    left = left
        .child(divider(k))
        .child(route(
            k,
            "git-branch-status",
            Icon::GitBranch,
            &branch,
            &tr!("Branch: %@", &branch),
            k.c.text_muted,
            enabled,
        ))
        .child(divider(k))
        .child(route(
            k,
            "git-changes-status",
            Icon::ArrowUpDown,
            &changes,
            &tr!("Git Changes: %@", changes.as_ref()),
            color,
            enabled,
        ))
        .child(divider(k))
        .child(ai(k, true, can_run, enabled));
    if let Some(label) = &s.status.progress {
        return left
            .child(divider(k))
            .child(muxy_ui_next::spinner(k, Size::Compact, k.c.text_accent))
            .child(
                Text::Caption
                    .truncated(k, label)
                    .key("git-progress")
                    .shrink(),
            );
    }
    let item = match &s.status.pr {
        None => return left,
        Some(Ok(None)) => ai(k, false, can_run, enabled),
        Some(Err(())) => {
            let tip = tr!(
                "Pull request status is unavailable. Click to retry. GitHub pull requests require an installed and authenticated gh CLI."
            );
            chip(k, &tr!("Retry Pull Request Status"))
                .key("git-pr-unavailable")
                .help(tip)
                .child(Icon::GitBranch.build(k, Size::Compact, k.c.warning.fg))
                .on_press(|d: &mut Desktop, tx: &mut Tx| dispatch(d, Msg::RetryPr, tx))
        }
        Some(Ok(Some(pr))) => pull_request(k, pr),
    };
    left.child(divider(k)).child(item)
}

fn pull_request(k: &Kit, pr: &muxy_protocol::GitPullRequest) -> El {
    let checks = &pr.checks;
    let (suffix, color) = if checks.failing > 0 {
        (Some(tr!("%lld failing", checks.failing)), k.c.danger.fg)
    } else if checks.pending > 0 {
        (Some(tr!("%lld running", checks.pending)), k.c.warning.fg)
    } else {
        (
            (checks.passing > 0).then(|| tr!("%lld passed", checks.passing)),
            k.c.text_accent,
        )
    };
    let color = if pr.state == "OPEN" {
        color
    } else {
        k.c.text_muted
    };
    let mut label = tr!("PR #%lld", pr.number).into_owned();
    if let Some(checks) = suffix {
        label = format!("{label} · {checks}");
    }
    route(
        k,
        "git-pr-status",
        Icon::GitBranch,
        &label,
        &label,
        color,
        true,
    )
}
