use std::borrow::Cow;

use super::rail::{Bar, append};
use muxy_app_core::extensions::Side;
use muxy_app_core::{Project, ProjectStatus, ServerId};
use muxy_ui_next::{
    Button, ButtonKind, Divider, Icon, Kit, Menu, MenuEntry, MenuItem, OverlayStack, Size, Status,
    Text, theme::Metrics, tr,
};
use muxy_ui_next::{Placement, Popover};
use rune::{Color, Cursor, Cx, El, Tx, row};

use crate::desktop::{Desktop, dispatch};
use crate::state::{
    S,
    messages::{Msg, ProjectCmd},
    window::{ServerStatus, Win},
};

impl ServerStatus {
    pub(crate) fn label(self) -> Cow<'static, str> {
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
    if s.updates.open
        || !s.items.is_empty()
        || s.proxy_form.is_some()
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
        s.git_progress(),
        s.proxy.as_ref().is_some_and(|p| p.global),
        s.update_status(),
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
        .gap(m.space_8());
    if let Some(project) = project {
        left = folder(left, s, project, k, stack);
    }
    let id = project.map_or_else(ServerId::local, |p| p.server_id);
    let left = git(left, s, k);
    let mut right = row()
        .key("status-right")
        .items_center()
        .h_full()
        .gap(m.space_8())
        .shrink();
    let update = update_trigger(s, k, cx, stack);
    let show_update = update.is_some();
    if let Some(trigger) = update {
        right.push_child(trigger);
    }
    if let Some(label) = s.exit_label() {
        let caption = Text::Caption.truncated(k, label);
        right.push_child(caption.color(k.c.text_muted).shrink());
    }
    let global = s.proxy.as_ref().is_some_and(|p| p.global);
    let proxy = if global {
        tr!("Proxy · On")
    } else {
        tr!("Proxy")
    };
    let right = right
        .child(
            status_chip(k, &proxy)
                .gap(m.space_5())
                .key("proxy-status")
                .expanded(s.proxy_form.is_some())
                .child(Icon::Network.glyph(
                    m.icon_sm(),
                    if global {
                        k.c.bg_accent
                    } else {
                        k.c.text_muted
                    },
                ))
                .child(Text::Button.truncated(k, &*proxy).color(if global {
                    k.c.text_base
                } else {
                    k.c.text_muted
                }))
                .on_press(crate::state::proxy::open),
        )
        .child(server(s, k, cx, stack, id));
    let right = append(right, s, k, Bar::Status(Side::Right));
    let right = if show_update {
        row()
            .h_full()
            .gap(m.space_8())
            .shrink()
            .children([divider(k), right])
    } else {
        right
    };
    row()
        .key("project-status-bar")
        .fill(k.c.bg_base)
        .role("group")
        .label(tr!("Status Bar"))
        .w_full()
        .h(m.control() - m.stroke())
        .items_center()
        .px(m.space_10())
        .gap(m.space_20())
        .child(append(left, s, k, Bar::Status(Side::Left)))
        .child(right)
}

fn folder_label(s: &S, project: &Project) -> (Cow<'static, str>, String) {
    let display = s.picker_path(project.id, &project.directory);
    let label = tr!("Folder: %@", &display);
    let count = display.chars().count();
    let short = if count > 40 {
        format!("…{}", display.chars().skip(count - 39).collect::<String>())
    } else {
        display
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
        .child(Icon::Folder.glyph(k.ext::<Metrics>().icon_xs(), k.c.icon_muted))
        .child(
            Text::Button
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
            trigger
                .pin(None, Some(0.0), Some(0.0), Some(0.0))
                .fill(k.c.bg_base)
                .group_opacity(0.0, 1.0)
        });
    }
    left.child(group)
}

fn divider(k: &Kit) -> El {
    Divider::vertical().build(k).h_full()
}

fn status_chip(k: &Kit, name: &str) -> El {
    let m = k.ext::<Metrics>();
    chip(k, name)
        .pl(m.space_8() + m.stroke())
        .border_sides([0., 0., 0., m.stroke()], k.c.border_base)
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
        .hover_group_pointer()
}

fn route(
    k: &Kit,
    key: &'static str,
    icon: Icon,
    label: &str,
    name: &str,
    color: Color,
    enabled: bool,
) -> El {
    let name = name.to_owned();
    let m = k.ext::<Metrics>();
    let color = if enabled { color } else { k.c.text_faint };
    let mut chip = chip(k, &name)
        .key(key)
        .child(icon.glyph(m.icon_xs(), color));
    if label.is_empty() {
        chip = chip.px(m.space_2());
    }
    if !label.is_empty() {
        chip = chip.shrink().child(
            Text::Button
                .truncated(k, label)
                .color(color)
                .group_color(if enabled { k.c.text_base } else { color })
                .shrink(),
        );
    }
    if !enabled {
        return chip.disabled(true).cursor(Cursor::Default);
    }
    chip.on_press(move |d: &mut Desktop, tx: &mut Tx| {
        dispatch(d, Msg::git_route(key, name.clone()), tx);
    })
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
        .map_or_else(|| tr!("Server"), |e| Cow::Borrowed(&e.name));
    let name = format!("{label} · {}", status.label());
    let open = s.windows.get(&Win::Main).and_then(|ui| ui.server_popup) == Some(id);
    let status_text = Text::Button
        .truncated(k, &name)
        .color(k.c.text_muted)
        .shrink();
    let trigger = status_chip(k, &name)
        .gap(k.ext::<Metrics>().space_6())
        .shrink();
    let trigger = trigger.children([color.dot(k, cx), status_text]);
    let trigger = trigger.on_press(move |d: &mut Desktop| {
        d.model.windows.entry(Win::Main).or_default().server_popup = (!open).then_some(id);
    });
    let title = tr!("Server");
    let popup = open.then(|| Popover {
        name: &title,
        placement: Popover::STATUS_PLACEMENT,
        width: Some(k.ext::<Metrics>().server_width()),
        boundary: None,
        body: server_body(s, k, id, status, cx.window_height()),
    });
    stack.popover("project-connection-status", trigger, popup, close_server)
}
fn close_server(d: &mut Desktop, _: &mut Tx) {
    d.model.windows.entry(Win::Main).or_default().server_popup = None;
}
fn server_body(s: &S, k: &Kit, id: ServerId, status: ServerStatus, height: f32) -> El {
    let m = k.ext::<Metrics>();
    let title = tr!("Server");
    let close = Button::new(ButtonKind::Secondary, tr!("Close")).build(k);
    let close = close.key("close-server").on_press(close_server);
    let font = m.popover_text(k.ty.body);
    let line = |v: &str, c| rune::text(v).wrap_anywhere().font(font).color(c);
    let ink = match status {
        ServerStatus::Connected => k.c.bg_accent,
        ServerStatus::Disconnected => k.c.danger.icon,
        _ => k.c.warning.icon,
    };
    let name = super::sidebar::server_name(s, id);
    let name = line(&name, k.c.text_base).grow(1.).shrink();
    let head = row()
        .gap(m.space_12())
        .children([name, line(&status.label(), ink)]);
    let mut body = Popover::body(k).child(head);
    if let Some(v) = s.server_version(id) {
        body.push_child(line(&tr!("Muxy %@", v), k.c.text_muted));
    }
    if let Some(note) = s.update_note(id) {
        body.push_child(line(&note, k.c.warning.icon));
    }
    if let Some(e) = s.server_error(id) {
        body.push_child(line(e, k.c.danger.icon));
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
    Popover::above_status(k, height)
        .child(Popover::header(k, &title).child(close))
        .child(body.child(line(&note, k.c.text_muted).mr(m.space_4())))
        .child(s.server_actions(k, Some(id)))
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
    let enabled = s.git_progress().is_none();
    let color = if summary.conflicted > 0 {
        k.c.danger.icon
    } else if summary.changed > 0 {
        k.c.warning.icon
    } else {
        k.c.bg_accent
    };
    let can_run =
        enabled && summary.branch.is_some() && summary.conflicted == 0 && summary.changed > 0;
    let item = |key, icon, label: &str, name: &str, color| {
        route(k, key, icon, label, name, color, enabled)
    };
    let muted = k.c.text_muted;
    let ai = |key, provider, name: Cow<'_, str>| {
        let choose = tr!("Choose Provider for %@", name.as_ref());
        let icon = if key == "ai-commit-status" {
            Icon::ArrowUpCircle
        } else {
            Icon::GitPullRequest
        };
        let available = can_run && s.can_run_ai(key);
        let action = route(k, key, icon, &name, &name, muted, available);
        let arrow = item(provider, Icon::ChevronDown, "", &choose, k.c.icon_muted);
        row()
            .key(format!("{key}-trigger"))
            .h_full()
            .items_center()
            .gap(k.ext::<Metrics>().space_4())
            .child(action)
            .child(arrow)
    };
    let title = tr!("Branch: %@", &branch);
    let branch = item("git-branch-status", Icon::GitBranch, &branch, &title, muted);
    let title = tr!("Git Changes: %@", changes.as_ref());
    let key = "git-changes-status";
    let changes = item(key, Icon::ArrowUpDown, &changes, &title, color);
    let commit = ai("ai-commit-status", "ai-commit-provider", tr!("Commit"));
    for item in [branch, changes, commit] {
        left = left.child(divider(k)).child(item);
    }
    if let Some(label) = s.git_progress() {
        let busy = muxy_ui_next::spinner(k, Size::Compact, muted);
        let text = Text::Button
            .truncated(k, label)
            .color(muted)
            .key("git-progress");
        return left.child(divider(k)).child(
            row()
                .items_center()
                .gap(k.ext::<Metrics>().space_4())
                .child(busy)
                .child(text.shrink()),
        );
    }
    let create = "ai-create-pr-status";
    let item = match &s.status.pr {
        None => return left,
        Some(Ok(None)) => ai(create, "ai-create-pr-provider", tr!("Create PR")),
        Some(Err(())) => {
            let tip = tr!(
                "Pull request status is unavailable. Click to retry. GitHub pull requests require an installed and authenticated gh CLI."
            );
            chip(k, &tr!("Retry Pull Request Status"))
                .key("git-pr-unavailable")
                .help(tip)
                .px(k.ext::<Metrics>().space_2())
                .child(Icon::GitBranch.glyph(k.ext::<Metrics>().icon_xs(), k.c.text_faint))
                .on_press(|d: &mut Desktop, tx: &mut Tx| dispatch(d, Msg::RetryPr, tx))
        }
        Some(Ok(Some(pr))) => pull_request(k, pr, enabled),
    };
    left.child(divider(k)).child(item)
}

fn pull_request(k: &Kit, pr: &muxy_protocol::GitPullRequest, enabled: bool) -> El {
    let checks = &pr.checks;
    let (suffix, color) = if checks.failing > 0 {
        (Some(tr!("%lld failing", checks.failing)), k.c.danger.icon)
    } else if checks.pending > 0 {
        (Some(tr!("%lld running", checks.pending)), k.c.warning.icon)
    } else {
        (
            (checks.passing > 0).then(|| tr!("%lld passed", checks.passing)),
            k.c.bg_accent,
        )
    };
    let label = tr!("PR #%lld", pr.number);
    let name = suffix
        .as_ref()
        .map_or_else(|| label.to_string(), |checks| format!("{label} · {checks}"));
    let color = if pr.state == "OPEN" {
        color
    } else {
        k.c.text_muted
    };
    let mut item = route(
        k,
        "git-pr-status",
        Icon::GitBranch,
        &label,
        &name,
        color,
        enabled,
    );
    if let Some(summary) = suffix {
        let m = k.ext::<Metrics>();
        item.push_child(
            Text::Caption
                .truncated(k, format!("· {summary}"))
                .font(m.caption())
                .color(color),
        );
    }
    item
}

fn update_trigger(
    s: &S,
    k: &Kit,
    cx: &Cx<Desktop>,
    stack: &mut OverlayStack<Desktop>,
) -> Option<El> {
    let (label, detail, action) = s.update_status()?;
    let m = k.ext::<Metrics>();
    let tone = s
        .updates
        .error
        .as_ref()
        .map_or(Status::Accent, |_| Status::Warning);
    if s.updates.open {
        let popup = Popover {
            name: &tr!("Muxy updates"),
            placement: Placement::TopStart,
            width: Some(m.server_width()),
            boundary: None,
            body: update_body(s, k, cx.window_height(), &label, &detail, action),
        };
        stack.anchored_popover("status-right", popup, close_updates);
    }
    Some(
        chip(k, &label)
            .gap(m.space_6())
            .child(tone.dot(k, cx))
            .child(Text::Button.truncated(k, &*label).color(k.c.text_muted))
            .on_press(|d: &mut Desktop| d.model.updates.open = !d.model.updates.open)
            .key("beta-update-status")
            .expanded(s.updates.open)
            .has_popup(rune::HasPopup::Dialog)
            .on_unmount(close_updates),
    )
}

fn close_updates(d: &mut Desktop, _: &mut Tx) {
    d.model.updates.open = false;
}
fn update_body(
    s: &S,
    k: &Kit,
    height: f32,
    label: &str,
    detail: &str,
    action: Option<Cow<'static, str>>,
) -> El {
    let m = k.ext::<Metrics>();
    let app = env!("CARGO_PKG_VERSION");
    let font = m.popover_text(k.ty.body);
    let line = |v: &str, c| rune::text(v).wrap().font(font).color(c);
    let version = |v: &str, target: &str| {
        let text = if muxy_core::release::is_newer(target, v) {
            format!("{v} → {target}")
        } else {
            v.into()
        };
        line(&text, k.c.text_muted).font(m.popover_text(k.caption()))
    };
    let column = || rune::col().gap(m.space_8());
    let titles = column().children([
        line(&tr!("App"), k.c.text_base),
        line(&tr!("Server"), k.c.text_base),
    ]);
    let server = s.server_version(ServerId::local());
    let button = |v| Button::new(ButtonKind::Secondary, v).build(k);
    let close = button(tr!("Close"))
        .key("close-updates")
        .on_press(close_updates);
    let versions = column().children([
        version(app, s.updates.version().unwrap_or(app)),
        version(server.unwrap_or(&tr!("Not connected")), app),
    ]);
    let ink = if s.updates.error.is_some() {
        k.c.warning.icon
    } else {
        k.c.text_muted
    };
    let body = Popover::body(k).children([
        row().gap(m.space_16()).children([titles, versions]),
        line(label, k.c.text_base).font(Metrics::semibold(font)),
        line(detail, ink).mr(m.space_8()),
    ]);
    let panel = Popover::above_status(k, height)
        .child(Popover::header(k, &tr!("Muxy updates")).child(close))
        .child(body);
    let mut footer = Popover::footer(k).flex_wrap();
    let run =
        |cancel| move |d: &mut Desktop, tx: &mut Tx| dispatch(d, Msg::ReviewUpdate(cancel), tx);
    if let Some(a) = action {
        footer.push_child(button(a).key("update-action").on_press(run(false)));
    } else if !s.updates.scheduled {
        return panel;
    }
    if s.updates.scheduled {
        footer.push_child(
            button(tr!("Cancel scheduled update"))
                .key("cancel-scheduled-update")
                .on_press(run(true)),
        );
    }
    panel.child(footer)
}
