use muxy_app_core::{ProjectId, ProjectStatus, extensions::Side};
use muxy_protocol::{
    GitAction, GitChecks, GitPullRequestAction, GitSummary, WorktreeAction, WorktreeIntent,
};
use muxy_ui::bars::{StatusItem, split_status, status_text};
use muxy_ui::components::{IconGlyph, Separator};
use muxy_ui::icon::Icon;
use muxy_ui::popover::PopoverAnchor;
use muxy_ui::runtime::{
    self, AnyElement, Color, Context, FluentBuilder, IntoElement, Role, SharedString, Window,
};
use muxy_ui::{
    Align, BorderWidth, Length, LiveRegion, Measure, Paint, PressInfo, Sides, Space, Stack,
};
use std::sync::Arc;

use super::extension_items::item_name;
use super::git::Kind;
use super::menu::{Command, Item, MenuIcon};
use super::overlays::Overlay;
use super::server_status::Detail;
use crate::l10n::{tr, translate};
use crate::model::{
    AppModel,
    ai::Availability,
    extensions::Item as ExtensionItem,
    git::{Presence, Repository},
};
use muxy_desktop_core::repository_actions::Action as AiAction;

const PATH: &str = "status-path";

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Density {
    Full,
    Trimmed,
    Compact,
    Tight,
    Icons,
    BranchOnly,
    Minimal,
}

impl Density {
    const ALL: [Self; 7] = [
        Self::Full,
        Self::Trimmed,
        Self::Compact,
        Self::Tight,
        Self::Icons,
        Self::BranchOnly,
        Self::Minimal,
    ];

    fn path_limit(self) -> Option<usize> {
        match self {
            Self::Full => Some(40),
            Self::Trimmed => Some(18),
            _ => None,
        }
    }

    fn branch_limit(self) -> usize {
        match self {
            Self::Full => usize::MAX,
            Self::Trimmed | Self::Compact => 24,
            Self::Tight => 16,
            Self::Icons | Self::BranchOnly | Self::Minimal => 12,
        }
    }

    fn server(self) -> Detail {
        match self {
            Self::Full | Self::Trimmed => Detail::Full,
            Self::Compact | Self::Tight => Detail::Name,
            Self::Icons | Self::BranchOnly | Self::Minimal => Detail::Dot,
        }
    }

    fn folded(self) -> bool {
        self >= Self::BranchOnly
    }
}

fn chip_anchors(model: &AppModel) -> Vec<PopoverAnchor> {
    let mut anchors = vec![
        model.git.branch_anchor.clone(),
        model.git.changes_anchor.clone(),
        model.git.pull_request_anchor.clone(),
        model.proxy.anchor.clone(),
        model.update_anchor(),
    ];
    anchors.extend(model.ai.anchors.iter().cloned());
    anchors
}

pub(crate) fn status_bar(model: &AppModel, cx: &mut Context<AppModel>) -> impl IntoElement {
    let m = model.metrics;
    let levels = Density::ALL.map(|density| level(model, density, cx));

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
        .child(muxy_ui::fit(levels))
}

fn level(model: &AppModel, density: Density, cx: &mut Context<AppModel>) -> AnyElement {
    let left = Stack::new(&model.style())
        .align(Align::Center)
        .grow(1.)
        .min_width(Length::ZERO)
        .clip(true)
        .gap(Space::S1)
        .height(Length::FULL)
        .padding_on(Sides::HORIZONTAL, Space::S2)
        .children(left_items(model, density, cx));
    let right = Stack::new(&model.style())
        .align(Align::Center)
        .fixed()
        .gap(Space::S1)
        .height(Length::FULL)
        .padding_on(Sides::HORIZONTAL, Space::S2);
    let right = if density.folded() {
        right.child(super::server_status::control(model, density.server(), cx))
    } else {
        right
            .children(
                update_control(model, density < Density::Tight, cx)
                    .into_iter()
                    .flatten(),
            )
            .children(
                super::disconnected::status(model, cx)
                    .filter(|_| density < Density::Tight)
                    .map(|status| status.fixed().padding_on(Sides::RIGHT, Space::S3)),
            )
            .child(item_separator(model))
            .child(super::proxy::control(model, density < Density::Compact, cx))
            .child(item_separator(model))
            .child(super::server_status::control(model, density.server(), cx))
            .children(
                model
                    .extension_status_items(Side::Right, density < Density::Icons, cx)
                    .into_iter()
                    .flat_map(|item| [item_separator(model), item]),
            )
    };
    Stack::new(&model.style())
        .align(Align::Center)
        .width(Length::FULL)
        .height(Length::FULL)
        .child(left)
        .child(right)
        .into_any_element()
}

fn left_items(model: &AppModel, density: Density, cx: &mut Context<AppModel>) -> Vec<AnyElement> {
    let mut items = Vec::new();
    if density.folded() {
        if density == Density::BranchOnly {
            items.extend(branch_chip(model, density, cx));
        }
        items.push(more_button(model, density == Density::Minimal, cx));
        return items;
    }
    items.extend(path_chip(model, density.path_limit(), cx));
    items.extend(path_actions(model, cx));
    items.extend(git_controls(model, density, cx));
    for item in model.extension_status_items(Side::Left, density < Density::Icons, cx) {
        if !items.is_empty() {
            items.push(item_separator(model));
        }
        items.push(item);
    }
    items
}

fn more_button(model: &AppModel, branch_folded: bool, cx: &mut Context<AppModel>) -> AnyElement {
    let style = &model.style();
    let anchor = model.status_more_anchor.clone();
    let mut folded = chip_anchors(model);
    if !branch_folded {
        folded.retain(|chip| !std::rc::Rc::ptr_eq(chip, &model.git.branch_anchor));
    }
    folded.extend(
        status_extensions(model)
            .iter()
            .map(|item| model.extensions.items.anchor(&item.key)),
    );
    let name = tr!("More Actions");
    let button = StatusItem::new(style, "status-more", name.clone())
        .template(IconGlyph::new(
            Icon::More,
            model.metrics.icon_xs(),
            model.theme.fg,
        ))
        .tooltip(name)
        .anchor(anchor.clone())
        .open(model.menu_rises_from(&anchor))
        .on_activate(cx.listener(move |model, _, window, cx| {
            model.open_status_menu(branch_folded, window, cx);
        }));
    Stack::new(style)
        .fixed()
        .relative()
        .height(Length::FULL)
        .child(Measure::new(style, move |bounds| {
            for chip in &folded {
                chip.set(Some(bounds));
            }
        }))
        .child(button)
        .into_any_element()
}

fn status_extensions(model: &AppModel) -> Vec<ExtensionItem> {
    [Side::Left, Side::Right]
        .into_iter()
        .flat_map(|side| model.status_items(side))
        .collect()
}

fn item_separator(model: &AppModel) -> AnyElement {
    Separator::themed(&model.style()).into_any_element()
}

fn update_control(
    model: &AppModel,
    labelled: bool,
    cx: &mut Context<AppModel>,
) -> Option<[AnyElement; 2]> {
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
        .when(labelled, |item| item.label(label.clone()))
        .when(!labelled, |item| item.tooltip(label))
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
    (project.status() == ProjectStatus::Available).then(|| {
        muxy_ui::accessibility::action(
            &model.style(),
            "status-path-actions",
            tr!("Actions for %@", tr!("Folder").as_ref()),
            cx.listener(move |model, position, window, cx| {
                model.open_menu_from(&PATH.into(), path_items(id, local), *position, window, cx);
            }),
        )
        .into_any_element()
    })
}

fn path_items(project: ProjectId, local: bool) -> Vec<Item> {
    let mut items = vec![Item::action(tr!("Copy Path"), Command::CopyPath(project))];
    if local {
        items.push(Item::action(
            crate::opener::reveal_label(),
            Command::RevealPath(project),
        ));
    }
    items
}

fn path_chip(
    model: &AppModel,
    limit: Option<usize>,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    let project = model.state.current_project()?;
    let id = project.id;
    let available = project.status() == ProjectStatus::Available;
    let local = project.server_id.is_local();
    let path = model.project_path_label(project);
    let name = folder_name(&path);
    let shown = limit.map(|limit| keep_end(&path, limit));
    let mut item = StatusItem::new(&model.style(), PATH, name)
        .when(model.menu_opened_from(&PATH.into()), |item| item.open(true))
        .icon(Icon::Folder)
        .when_some(shown, StatusItem::label)
        .tooltip(path)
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
                model.open_menu_from(
                    &PATH.into(),
                    path_items(id, local),
                    event.position,
                    window,
                    cx,
                );
            }));
    }
    Some(item.into_any_element())
}

fn keep_end(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.into();
    }
    let kept = text.chars().skip(count - limit.saturating_sub(1));
    format!("…{}", kept.collect::<String>())
}

fn keep_start(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.into();
    }
    let kept = text.chars().take(limit.saturating_sub(1));
    format!("{}…", kept.collect::<String>())
}

fn separator(model: &AppModel) -> AnyElement {
    Separator::themed(&model.style())
        .test_selector(|| "git-status-separator".into())
        .into_any_element()
}

struct Git<'a> {
    project: ProjectId,
    repository: &'a Repository,
    summary: &'a GitSummary,
    enabled: bool,
}

fn git(model: &AppModel) -> Option<Git<'_>> {
    let project = model.state.current_project_id()?;
    let repository = model.git.projects.get(&project)?;
    Some(Git {
        project,
        repository,
        summary: repository.summary.as_ref()?,
        enabled: model.session_listing_ready() && !model.ai.running(project),
    })
}

fn branch_label(summary: &GitSummary) -> String {
    summary.branch.clone().unwrap_or_else(|| {
        summary.head.as_ref().map_or_else(
            || tr!("Unborn HEAD").to_string(),
            |h| tr!("Detached %@", &h[..h.len().min(8)]).to_string(),
        )
    })
}

fn changes_label(changed: u32) -> String {
    match changed {
        0 => tr!("Clean").to_string(),
        1 => tr!("1 Change").to_string(),
        count => tr!("%lld Changes", count).to_string(),
    }
}

fn mutation_label(model: &AppModel, git: &Git) -> Option<SharedString> {
    git.repository
        .mutation()
        .and_then(progress_label)
        .or_else(|| {
            model
                .worktree_children(git.project)
                .iter()
                .any(|child| model.worktree_removing(child.id))
                .then(|| tr!("Removing worktree"))
        })
}

fn branch_chip(
    model: &AppModel,
    density: Density,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    let git = git(model)?;
    let branch = branch_label(git.summary);
    let shown = keep_start(&branch, density.branch_limit());
    Some(repository_chip(
        Kind::Branches,
        branch,
        Some(shown),
        None,
        git.enabled,
        model,
        cx,
    ))
}

fn git_controls(model: &AppModel, density: Density, cx: &mut Context<AppModel>) -> Vec<AnyElement> {
    let Some(git) = git(model) else {
        return vec![];
    };
    let changed = git.summary.changed;
    let summary = changes_label(changed);
    let shown = if density < Density::Tight {
        Some(summary.clone())
    } else {
        (changed > 0).then(|| changed.to_string())
    };
    let color = if git.summary.conflicted > 0 {
        model.theme.danger
    } else if changed > 0 {
        model.theme.warning
    } else {
        model.theme.accent
    };
    let mut controls = vec![separator(model)];
    controls.extend(branch_chip(model, density, cx));
    controls.push(separator(model));
    controls.push(repository_chip(
        Kind::Changes,
        summary,
        shown,
        Some(color),
        git.enabled,
        model,
        cx,
    ));
    let labelled = density < Density::Icons;
    if let Some(chip) = ai_action_chip(AiAction::Commit, labelled, model, cx) {
        controls.push(separator(model));
        controls.push(chip);
    }
    if let Some(label) = mutation_label(model, &git) {
        controls.push(separator(model));
        controls.push(progress(label, labelled, model));
        return controls;
    }
    match git.repository.pull_request_presence() {
        Presence::Loading => (),
        Presence::Found => {
            if let Some(pr) = git.repository.pull_request.as_ref() {
                controls.push(separator(model));
                controls.push(pull_request_chip(
                    pr.number,
                    &pr.state,
                    &pr.checks,
                    git.enabled,
                    density,
                    model,
                    cx,
                ));
            }
        }
        Presence::Unavailable => {
            controls.push(separator(model));
            let reason = git.repository.pull_request_error();
            controls.push(pull_request_unavailable(reason, labelled, model, cx));
        }
        Presence::None => {
            if let Some(chip) = ai_action_chip(AiAction::CreatePullRequest, labelled, model, cx) {
                controls.push(separator(model));
                controls.push(chip);
            }
        }
    }
    controls
}

fn ai_action_chip(
    action: AiAction,
    labelled: bool,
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
        .when(labelled, |item| item.label(label.clone()))
        .when(!labelled, |item| item.tooltip(label))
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

fn progress(label: SharedString, labelled: bool, model: &AppModel) -> AnyElement {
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
        .when(labelled, |status| status.child(label.clone()))
        .when(!labelled, |status| status.tooltip(label))
        .into_any_element()
}

fn checks_label(checks: &GitChecks) -> Option<SharedString> {
    if checks.failing > 0 {
        Some(tr!("%lld failing", checks.failing))
    } else if checks.pending > 0 {
        Some(tr!("%lld running", checks.pending))
    } else if checks.passing > 0 {
        Some(tr!("%lld passed", checks.passing))
    } else {
        None
    }
}

fn pull_request_chip(
    number: u64,
    state: &str,
    checks: &GitChecks,
    enabled: bool,
    density: Density,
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
    let checks_label = checks_label(checks);
    let name = pull_request_name(number, checks_label.clone());
    let labelled = density < Density::Icons;
    let detailed = density < Density::Tight;
    StatusItem::new(&model.style(), "git-pr-status", name.clone())
        .anchor(model.git.pull_request_anchor.clone())
        .icon(Icon::PullRequest)
        .when(labelled, |item| item.label(tr!("PR #%lld", number)))
        .when(!detailed, |item| item.tooltip(name))
        .when_some(checks_label.filter(|_| detailed), |item, checks| {
            item.detail(format!("· {checks}"))
        })
        .tone(color)
        .enabled(enabled)
        .open(matches!(model.overlay, Some(Overlay::PullRequest(_))))
        .on_activate(cx.listener(move |model, _, _, cx| model.open_pull_request(project, cx)))
        .into_any_element()
}

fn pull_request_unavailable(
    reason: Option<&str>,
    labelled: bool,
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
    .icon(Icon::PullRequest)
    .when(labelled, |item| item.label(tr!("PR unavailable")))
    .description(help.clone())
    .tooltip(help)
    .on_activate(cx.listener(move |model, _, _, cx| model.refresh_pull_request(project, cx)))
    .into_any_element()
}

fn repository_chip(
    kind: Kind,
    value: String,
    shown: Option<String>,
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
        Kind::Branches => branch_name(&value),
        Kind::Changes => changes_name(&value),
    };
    let shortened = shown.as_deref() != Some(value.as_str());
    let open = matches!(&model.overlay, Some(Overlay::Git(picker)) if picker.kind == kind);
    let full = match kind {
        Kind::Branches => !open,
        Kind::Changes => shortened,
    }
    .then_some(value);
    StatusItem::new(&model.style(), id, name)
        .when_some(full, StatusItem::tooltip)
        .anchor(anchor)
        .icon(icon)
        .when_some(shown, StatusItem::label)
        .when_some(color, StatusItem::tone)
        .enabled(enabled)
        .open(open)
        .on_press(cx.listener(move |model, (): &(), _, cx| {
            model.open_git_picker(project, kind, cx);
        }))
        .into_any_element()
}

fn ai_items(model: &AppModel, project: ProjectId, action: AiAction) -> Vec<Item> {
    let step = model
        .ai
        .running_step(project)
        .filter(|_| model.ai.running_action(project) == Some(action));
    let can_run = match model.ai_availability(action) {
        Availability::Hidden => return Vec::new(),
        Availability::Available(_) => true,
        Availability::Disabled(_) => false,
    };
    let label = translate(step.map_or_else(|| action.title(), |step| step.title(action)));
    let title = translate(action.title());
    vec![
        Item::action(label, Command::AiAction(action)).enabled(can_run || step.is_some()),
        Item::action(
            tr!("Choose Provider for %@", title.as_ref()),
            Command::AiProvider(action),
        )
        .enabled(!model.ai.running(project)),
    ]
}

fn git_items(model: &AppModel, branch_folded: bool) -> Vec<Item> {
    let Some(git) = git(model) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    if branch_folded {
        let name = branch_name(&branch_label(git.summary));
        items.push(Item::action(name, Command::GitPicker(Kind::Branches)).enabled(git.enabled));
    }
    let name = changes_name(&changes_label(git.summary.changed));
    items.push(Item::action(name, Command::GitPicker(Kind::Changes)).enabled(git.enabled));
    items.extend(ai_items(model, git.project, AiAction::Commit));
    if let Some(label) = mutation_label(model, &git) {
        items.push(Item::action(label, Command::GitPicker(Kind::Changes)).enabled(false));
        return items;
    }
    match git.repository.pull_request_presence() {
        Presence::Loading => (),
        Presence::Found => {
            if let Some(pr) = git.repository.pull_request.as_ref() {
                let name = pull_request_name(pr.number, checks_label(&pr.checks));
                items.push(
                    Item::action(name, Command::PullRequest(git.project)).enabled(git.enabled),
                );
            }
        }
        Presence::Unavailable => items.push(Item::action(
            tr!("Retry Pull Request Status"),
            Command::RefreshPullRequest(git.project),
        )),
        Presence::None => {
            items.extend(ai_items(model, git.project, AiAction::CreatePullRequest));
        }
    }
    items
}

fn menu_items(model: &AppModel, branch_folded: bool, extensions: &[ExtensionItem]) -> Vec<Item> {
    let path = model
        .state
        .current_project()
        .filter(|project| project.status() == ProjectStatus::Available)
        .map_or_else(Vec::new, |project| {
            path_items(project.id, project.server_id.is_local())
        });
    let proxy = if model.proxy.global() {
        tr!("Proxy · On")
    } else {
        tr!("Proxy")
    };
    let mut app = vec![Item::action(proxy, Command::ProxySettings)];
    if let Some(details) = model.update_details() {
        app.push(Item::action(details.label, Command::Updates));
    }
    let extensions = extensions
        .iter()
        .enumerate()
        .map(|(index, item)| {
            Item::action(item_name(item), Command::ExtensionItem(index)).icon(MenuIcon::Drawn(
                Arc::new(model.extension_glyph(&item.root, &item.icon)),
            ))
        })
        .collect();
    let mut items = Vec::new();
    for group in [git_items(model, branch_folded), path, app, extensions] {
        let separate = !items.is_empty();
        items.extend(
            group
                .into_iter()
                .enumerate()
                .map(|(index, item)| item.separated_if(separate && index == 0)),
        );
    }
    items
}

impl AppModel {
    fn open_status_menu(
        &mut self,
        branch_folded: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(anchor) = self.status_more_anchor.get() else {
            return;
        };
        let extensions = status_extensions(self);
        let items = menu_items(self, branch_folded, &extensions);
        self.top_bar_menu.offer(extensions);
        let position: runtime::Point<runtime::Pixels> = anchor.bottom_left();
        self.open_menu(items, position, window, cx);
        if let Some(Overlay::Menu(menu)) = &mut self.overlay {
            menu.popup.rises_from = Some(anchor);
        }
    }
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
