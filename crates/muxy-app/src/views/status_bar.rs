use muxy_app_core::extensions::Side;
use muxy_protocol::{GitAction, GitPullRequestAction, WorktreeAction, WorktreeIntent};
use muxy_ui::bars::{StatusItem, split_status, status_text};
use muxy_ui::components::Separator;
use muxy_ui::icon::Icon;
use muxy_ui::popover::PopoverAnchor;
use muxy_ui::runtime::{
    AnyElement, Color, Context, FluentBuilder, IntoElement, Role, SharedString,
};
use muxy_ui::{Align, BorderWidth, Length, LiveRegion, Paint, PressInfo, Sides, Space, Stack};

use super::git::Kind;
use super::menu::{Command, Item};
use super::overlays::Overlay;
use crate::l10n::{tr, translate};
use crate::model::{AppModel, ai::Availability, git::Presence};
use muxy_desktop_core::repository_actions::Action as AiAction;

pub(crate) fn status_bar(model: &AppModel, cx: &mut Context<AppModel>) -> impl IntoElement {
    let m = model.metrics;

    Stack::new(&model.style())
        .align(Align::Center)
        .id("project-status-bar")
        .role(Role::Group)
        .accessibility_id("project-status-bar")
        .label(tr!("Status Bar"))
        .test_selector(|| "project-status-bar".into())
        .fixed()
        .height(m.status_bar_height())
        .background(Paint::Bg)
        .border_width(Sides::TOP, BorderWidth::Hairline)
        .border_paint(Paint::Border)
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .grow(1.)
                .min_width(Length::ZERO)
                .clip(true)
                .gap(Space::S1)
                .height(Length::FULL)
                .padding_on(Sides::HORIZONTAL, Space::S2)
                .children(path_chip(model, cx))
                .children(path_actions(model, cx))
                .children(git_controls(model, cx))
                .children(
                    model
                        .extension_status_items(Side::Left, cx)
                        .into_iter()
                        .flat_map(|item| [item, item_separator(model)]),
                ),
        )
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .fixed()
                .gap(Space::S1)
                .height(Length::FULL)
                .padding_on(Sides::HORIZONTAL, Space::S2)
                .children(update_control(model, cx).into_iter().flatten())
                .children(
                    super::disconnected::status(model, cx)
                        .map(|status| status.fixed().padding_on(Sides::RIGHT, Space::S3)),
                )
                .child(item_separator(model))
                .child(super::proxy::control(model, cx))
                .child(item_separator(model))
                .child(super::server_status::control(model, cx))
                .children(
                    model
                        .extension_status_items(Side::Right, cx)
                        .into_iter()
                        .flat_map(|item| [item_separator(model), item]),
                ),
        )
}

fn item_separator(model: &AppModel) -> AnyElement {
    Separator::themed(&model.style()).into_any_element()
}

fn update_control(model: &AppModel, cx: &mut Context<AppModel>) -> Option<[AnyElement; 2]> {
    let details = model.update_details();
    let open = matches!(model.overlay, Some(Overlay::Updates));
    if details.is_none() && !open {
        model.update_anchor().set(None);
        return None;
    }

    let color = if details.as_ref().is_some_and(|details| details.failed) {
        model.theme.warning
    } else {
        model.theme.accent
    };
    let label = SharedString::from(
        details.map_or_else(|| tr!("Updates").to_string(), |details| details.label),
    );
    let item = StatusItem::new(&model.style(), "beta-update-status", label.clone())
        .anchor(model.update_anchor())
        .mark(super::remote_servers::dot(color, model))
        .label(label)
        .gap(Space::S3)
        .open(open)
        .on_activate(cx.listener(|model, _, window, cx| model.toggle_update_popover(window, cx)));
    Some([item_separator(model), item.into_any_element()])
}

fn folder_name(path: &str) -> SharedString {
    tr!("Folder: %@", path)
}

fn branch_name(branch: &str) -> SharedString {
    tr!("Branch: %@", branch)
}

fn changes_name(changes: &str) -> SharedString {
    tr!("Git Changes: %@", changes)
}

fn pull_request_name(number: u64, checks: Option<SharedString>) -> SharedString {
    let pull_request = tr!("PR #%lld", number);
    match checks {
        Some(checks) => format!("{pull_request} · {checks}").into(),
        None => pull_request,
    }
}

fn path_actions(model: &AppModel, cx: &Context<AppModel>) -> Option<AnyElement> {
    let project = model.state.current_project()?;
    let id = project.id;
    let local = project.server_id.is_local();
    (project.status() == muxy_app_core::ProjectStatus::Available).then(|| {
        muxy_ui::accessibility::action(
            &model.style(),
            "status-path-actions",
            tr!("Actions for %@", tr!("Folder").as_ref()),
            cx.listener(move |model, position, window, cx| {
                model.open_menu(path_items(id, local), *position, window, cx);
            }),
        )
        .into_any_element()
    })
}

fn path_items(project: muxy_app_core::ProjectId, local: bool) -> Vec<Item> {
    let mut items = vec![Item::action(tr!("Copy Path"), Command::CopyPath(project))];
    if local {
        items.push(Item::action(
            crate::opener::reveal_label(),
            Command::RevealPath(project),
        ));
    }
    items
}

fn path_chip(model: &AppModel, cx: &mut Context<AppModel>) -> Option<impl IntoElement> {
    let project = model.state.current_project()?;
    let id = project.id;
    let available = project.status() == muxy_app_core::ProjectStatus::Available;
    let local = project.server_id.is_local();
    let display = model.project_path_label(project);
    let name = folder_name(&display);
    let full = display.clone();
    let count = display.chars().count();
    let display = if count > 40 {
        format!("…{}", display.chars().skip(count - 39).collect::<String>())
    } else {
        display
    };
    let mut item = StatusItem::new(&model.style(), "status-path", name)
        .icon(Icon::Folder)
        .label(display)
        .tooltip(full)
        .shrinks()
        .passive(!(available && local));
    if available {
        item = item
            .on_click(cx.listener(move |model, _, _, cx| {
                if let Some(project) = model.state.project(id) {
                    cx.reveal_path(&project.directory);
                }
            }))
            .on_menu(cx.listener(move |model, event: &PressInfo, window, cx| {
                model.open_menu(path_items(id, local), event.position, window, cx);
            }));
    }
    Some(item)
}

fn separator(model: &AppModel) -> AnyElement {
    Separator::themed(&model.style())
        .test_selector(|| "git-status-separator".into())
        .into_any_element()
}

fn git_controls(model: &AppModel, cx: &mut Context<AppModel>) -> Vec<AnyElement> {
    let Some(project) = model.state.current_project_id() else {
        return vec![];
    };
    let repository = model.git.projects.get(&project);
    let Some(summary) = repository.and_then(|r| r.summary.as_ref()) else {
        return vec![];
    };
    let enabled = model.session_listing_ready() && !model.ai.running(project);
    let branch = summary.branch.clone().unwrap_or_else(|| {
        summary.head.as_ref().map_or_else(
            || tr!("Unborn HEAD").to_string(),
            |h| tr!("Detached %@", &h[..h.len().min(8)]).to_string(),
        )
    });
    let changes = match summary.changed {
        0 => tr!("Clean").to_string(),
        1 => tr!("1 Change").to_string(),
        count => tr!("%lld Changes", count).to_string(),
    };
    let color = if summary.conflicted > 0 {
        model.theme.danger
    } else if summary.changed > 0 {
        model.theme.warning
    } else {
        model.theme.accent
    };
    let mut controls = vec![
        separator(model),
        repository_chip(Kind::Branches, branch, None, enabled, model, cx),
        separator(model),
        repository_chip(Kind::Changes, changes, Some(color), enabled, model, cx),
    ];
    if let Some(chip) = ai_action_chip(AiAction::Commit, model, cx) {
        controls.push(separator(model));
        controls.push(chip);
    }
    let label = repository
        .and_then(crate::model::git::Repository::mutation)
        .and_then(progress_label)
        .or_else(|| {
            model
                .worktree_children(project)
                .iter()
                .any(|child| model.worktree_removing(child.id))
                .then(|| tr!("Removing worktree"))
        });
    if let Some(label) = label {
        controls.push(separator(model));
        controls.push(progress(label, model));
        return controls;
    }
    match repository.map_or(
        Presence::Loading,
        crate::model::git::Repository::pull_request_presence,
    ) {
        Presence::Loading => (),
        Presence::Found => {
            if let Some(pr) = repository.and_then(|r| r.pull_request.as_ref()) {
                controls.push(separator(model));
                controls.push(pull_request_chip(
                    pr.number, &pr.state, &pr.checks, enabled, model, cx,
                ));
            }
        }
        Presence::Unavailable => {
            controls.push(separator(model));
            let reason = repository.and_then(crate::model::git::Repository::pull_request_error);
            controls.push(pull_request_unavailable(reason, model, cx));
        }
        Presence::None => {
            if let Some(chip) = ai_action_chip(AiAction::CreatePullRequest, model, cx) {
                controls.push(separator(model));
                controls.push(chip);
            }
        }
    }
    controls
}

fn ai_action_chip(
    action: AiAction,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    let project = model.state.current_project_id()?;
    let step = model
        .ai
        .running_step(project)
        .filter(|_| model.ai.running_action(project) == Some(action));
    let running = step.is_some();
    let can_run = match model.ai_availability(action) {
        Availability::Hidden => return None,
        Availability::Available(_) => true,
        Availability::Disabled(_) => false,
    };
    let style = &model.style();
    let label = translate(step.map_or_else(|| action.title(), |step| step.title(action)));
    let title = translate(action.title());
    let (id, menu_id, icon) = match action {
        AiAction::Commit => ("ai-commit-status", "ai-commit-provider", Icon::Commit),
        AiAction::CreatePullRequest => (
            "ai-create-pr-status",
            "ai-create-pr-provider",
            Icon::PullRequest,
        ),
    };
    let open = matches!(&model.overlay, Some(Overlay::AiProvider(menu)) if menu.action == action);
    let primary = StatusItem::new(style, id, label.clone())
        .label(label)
        .enabled(can_run || running)
        .passive(!can_run)
        .on_activate(cx.listener(move |model, _, window, cx| {
            model.open_ai_action(action, window, cx);
        }));
    let primary = if running {
        primary.mark(super::tab_activity::spinner(
            format!("{id}-progress"),
            model.metrics.icon_xs(),
            model,
        ))
    } else {
        primary.icon(icon)
    };
    let menu = StatusItem::new(
        style,
        menu_id,
        tr!("Choose Provider for %@", title.as_ref()),
    )
    .enabled(!model.ai.running(project))
    .open(open)
    .on_activate(cx.listener(move |model, _, window, cx| {
        model.open_ai_provider_menu(action, window, cx);
    }));
    let anchor = model.ai.anchors[action.index()].clone();
    Some(split_status(style, anchor, primary, menu).into_any_element())
}

fn progress_label(action: &GitAction) -> Option<SharedString> {
    match action {
        GitAction::PullRequest(GitPullRequestAction::Merge { number, .. }) => {
            Some(tr!("Merging PR #%lld", *number))
        }
        GitAction::PullRequest(GitPullRequestAction::Close { number }) => {
            Some(tr!("Closing PR #%lld", *number))
        }
        GitAction::PullRequest(GitPullRequestAction::UpdateBranch { number, .. }) => {
            Some(tr!("Updating PR #%lld", *number))
        }
        GitAction::SwitchToBase(base) => Some(tr!("Updating %@", base)),
        GitAction::Worktree(WorktreeIntent {
            action: WorktreeAction::Create { .. },
            ..
        }) => Some(tr!("Creating worktree")),
        GitAction::Worktree(WorktreeIntent {
            action: WorktreeAction::Remove { .. },
            ..
        }) => Some(tr!("Removing worktree")),
        _ => None,
    }
}

fn progress(label: SharedString, model: &AppModel) -> AnyElement {
    status_text(&model.style())
        .id("git-progress-status")
        .accessibility_id("git-progress")
        .test_selector(|| "git-progress".into())
        .label(label.clone())
        .live_region(LiveRegion::Polite)
        .child(super::tab_activity::spinner(
            "git-progress",
            model.metrics.icon_xs(),
            model,
        ))
        .child(label)
        .into_any_element()
}

fn pull_request_chip(
    number: u64,
    state: &str,
    checks: &muxy_protocol::GitChecks,
    enabled: bool,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let Some(project) = model.state.current_project_id() else {
        return muxy_ui::empty();
    };
    let color = if state == "OPEN" {
        if checks.failing > 0 {
            model.theme.danger
        } else if checks.pending > 0 {
            model.theme.warning
        } else {
            model.theme.accent
        }
    } else {
        model.theme.fg_muted
    };
    let checks_label = if checks.failing > 0 {
        Some(tr!("%lld failing", checks.failing))
    } else if checks.pending > 0 {
        Some(tr!("%lld running", checks.pending))
    } else if checks.passing > 0 {
        Some(tr!("%lld passed", checks.passing))
    } else {
        None
    };
    let item = StatusItem::new(
        &model.style(),
        "git-pr-status",
        pull_request_name(number, checks_label.clone()),
    )
    .anchor(model.git.pull_request_anchor.clone())
    .icon(Icon::Branch)
    .label(tr!("PR #%lld", number))
    .tone(color)
    .enabled(enabled)
    .open(matches!(model.overlay, Some(Overlay::PullRequest(_))))
    .on_activate(cx.listener(move |model, _, _, cx| model.open_pull_request(project, cx)));
    match checks_label {
        Some(checks) => item.detail(format!("· {checks}")),
        None => item,
    }
    .into_any_element()
}

fn pull_request_unavailable(
    reason: Option<&str>,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let Some(project) = model.state.current_project_id() else {
        return muxy_ui::empty();
    };
    let help = tr!(
        "Pull request status is unavailable. Click to retry. GitHub pull requests require an installed and authenticated gh CLI."
    );
    let help: SharedString = match reason.map(str::trim).filter(|reason| !reason.is_empty()) {
        Some(reason) => format!("{help}\n\n{reason}").into(),
        None => help,
    };
    StatusItem::new(
        &model.style(),
        "git-pr-unavailable",
        tr!("Retry Pull Request Status"),
    )
    .icon(Icon::Branch)
    .label(tr!("PR unavailable"))
    .description(help.clone())
    .tooltip(help)
    .on_activate(cx.listener(move |model, _, _, cx| model.refresh_pull_request(project, cx)))
    .into_any_element()
}

fn repository_chip(
    kind: Kind,
    label: String,
    color: Option<Color>,
    enabled: bool,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let (id, icon, anchor): (_, _, PopoverAnchor) = match kind {
        Kind::Branches => (
            "git-branch-status",
            Icon::Branch,
            model.git.branch_anchor.clone(),
        ),
        Kind::Changes => (
            "git-changes-status",
            Icon::ArrowUpDown,
            model.git.changes_anchor.clone(),
        ),
    };
    let Some(project) = model.state.current_project_id() else {
        return muxy_ui::empty();
    };
    let name = match kind {
        Kind::Branches => branch_name(&label),
        Kind::Changes => changes_name(&label),
    };
    let open = matches!(&model.overlay, Some(Overlay::Git(picker)) if picker.kind == kind);
    let full = (kind == Kind::Branches && !open).then(|| label.clone());
    StatusItem::new(&model.style(), id, name)
        .when_some(full, StatusItem::tooltip)
        .anchor(anchor)
        .icon(icon)
        .label(label)
        .when_some(color, StatusItem::tone)
        .enabled(enabled)
        .open(open)
        .on_press(cx.listener(move |model, (): &(), _, cx| {
            model.open_git_picker(project, kind, cx);
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_item_names_the_value_it_is_showing() {
        assert_eq!(folder_name("~/code/gamma").as_ref(), "Folder: ~/code/gamma");
        assert_eq!(branch_name("main").as_ref(), "Branch: main");
        assert_eq!(changes_name("Clean").as_ref(), "Git Changes: Clean");
        assert_eq!(pull_request_name(12, None).as_ref(), "PR #12");
        assert_eq!(
            pull_request_name(12, Some("1 failing".into())).as_ref(),
            "PR #12 · 1 failing",
        );
    }
}
