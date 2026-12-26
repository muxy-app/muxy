use muxy_protocol::{GitAction, GitMergeMethod, GitPullRequest, GitPullRequestAction, ProjectId};
use muxy_ui::bars::fact;
use muxy_ui::components::IconGlyph;
use muxy_ui::controls::{self, ControlSize, Glyph, IconButton, Style};
use muxy_ui::icon::Icon;
use muxy_ui::popover::Popover;
use muxy_ui::runtime::{
    AnyElement, Color, Context, FluentBuilder, FontWeight, IntoElement, Role, SharedString, Window,
    px,
};
use muxy_ui::theme::Theme;
use muxy_ui::{
    Align, Direction, FontFamily, Length, Paint, Scroll, Space, Stack, TextStyle, accessibility,
};

use crate::l10n::{tr, tr_key, translate};
use crate::model::AppModel;
use crate::views::overlays::{Dismissal, Mark, Overlay, OverlayView, Placement};

pub(crate) struct PullRequestPopover {
    project: ProjectId,
    number: u64,
    merge_method: GitMergeMethod,
    remove_worktree: bool,
}

fn can_merge(pr: &GitPullRequest) -> bool {
    pr.state == "OPEN"
        && !pr.draft
        && pr.mergeable != Some(false)
        && !matches!(
            pr.merge_state.as_str(),
            "DIRTY" | "BEHIND" | "BLOCKED" | "DRAFT"
        )
}

fn merge_action_label(method: GitMergeMethod) -> SharedString {
    match method {
        GitMergeMethod::Merge => tr!("Merge Commit"),
        GitMergeMethod::Squash => tr!("Squash and Merge"),
        GitMergeMethod::Rebase => tr!("Rebase and Merge"),
    }
}

impl AppModel {
    pub(crate) fn open_pull_request(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        if matches!(self.overlay, Some(Overlay::PullRequest(PullRequestPopover { project: current, .. })) if current == project)
        {
            self.dismiss_overlay(cx);
            return;
        }
        let Some(pr) = self
            .git
            .projects
            .get(&project)
            .and_then(|repo| repo.pull_request.as_ref())
        else {
            return;
        };
        self.open_overlay(
            Overlay::PullRequest(PullRequestPopover {
                project,
                number: pr.number,
                merge_method: GitMergeMethod::Squash,
                remove_worktree: false,
            }),
            cx,
        );
        self.focus_owner.request(&self.overlay_focus);
        self.queue_git_refresh(
            project,
            vec![GitAction::PullRequest(GitPullRequestAction::Info)],
            cx,
        );
        cx.notify();
    }

    pub(crate) fn show_pull_request_status(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.state.current_project_id() else {
            return;
        };
        let Some(repository) = self.git.projects.get(&project) else {
            return;
        };
        if repository.pull_request.is_some() {
            self.open_pull_request(project, cx);
            return;
        }
        let reason = repository
            .pull_request_error()
            .unwrap_or_default()
            .to_owned();
        self.fail_detail(
            tr!("Pull request status is unavailable").to_string(),
            &reason,
            cx,
        );
        self.refresh_pull_request(project, cx);
    }

    pub(crate) fn refresh_pull_request(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        self.queue_git_refresh(
            project,
            vec![GitAction::PullRequest(GitPullRequestAction::Info)],
            cx,
        );
    }

    pub(crate) fn set_pull_request_merge_method(
        &mut self,
        project: ProjectId,
        method: GitMergeMethod,
        cx: &mut Context<Self>,
    ) {
        if let Some(Overlay::PullRequest(popover)) = &mut self.overlay
            && popover.project == project
        {
            popover.merge_method = method;
            cx.notify();
        }
    }

    fn toggle_merge_removal(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        if let Some(Overlay::PullRequest(popover)) = &mut self.overlay
            && popover.project == project
        {
            popover.remove_worktree = !popover.remove_worktree;
            cx.notify();
        }
    }

    pub(crate) fn open_pull_request_url(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        let url = self
            .git
            .projects
            .get(&project)
            .and_then(|repo| repo.pull_request.as_ref())
            .map(|pr| pr.url.clone());
        if let Some(url) = url.filter(|url| url.starts_with("https://")) {
            cx.open_url(&url);
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "Keep confirmation and PR identity checks together"
    )]
    pub(crate) fn request_pull_request_action(
        &mut self,
        project: ProjectId,
        action: GitPullRequestAction,
        cx: &mut Context<Self>,
    ) {
        let Some(pr) = self
            .git
            .projects
            .get(&project)
            .and_then(|repo| repo.pull_request.as_ref())
        else {
            return;
        };
        let number = pr.number;
        let head_oid = pr.head_oid.clone();
        let matches_current = match &action {
            GitPullRequestAction::Merge { number: target, .. }
            | GitPullRequestAction::Close { number: target }
            | GitPullRequestAction::UpdateBranch { number: target, .. } => *target == number,
            _ => false,
        };
        let reviewed_head = match &action {
            GitPullRequestAction::UpdateBranch { expected_head, .. } => Some(expected_head),
            GitPullRequestAction::Merge { expected_head, .. } => expected_head.as_ref(),
            _ => None,
        };
        if !matches_current || reviewed_head.is_some_and(|head| *head != head_oid) {
            return;
        }
        let remove_worktree = matches!(action, GitPullRequestAction::Merge { .. })
            && matches!(
                &self.overlay,
                Some(Overlay::PullRequest(popover))
                    if popover.project == project && popover.remove_worktree
            );
        if self.ai.running(project)
            || self
                .git
                .projects
                .get(&project)
                .is_some_and(super::Repository::busy)
            || !self.session_listing_ready()
        {
            return;
        }
        let (title, message, label) = match &action {
            GitPullRequestAction::Merge { method, .. } if can_merge(pr) && remove_worktree => (
                tr!("Merge pull request?"),
                tr!(
                    "Apply %@ to pull request #%lld (%@) at its reviewed commit %@? Afterwards Muxy asks to remove this worktree and switches to the primary checkout.",
                    &merge_action_label(*method),
                    number,
                    &pr.title,
                    &pr.head_oid[..pr.head_oid.len().min(7)]
                ),
                merge_action_label(*method),
            ),
            GitPullRequestAction::Merge { method, .. } if can_merge(pr) => (
                tr!("Merge pull request?"),
                tr!(
                    "Apply %@ to pull request #%lld (%@) at its reviewed commit %@? Afterwards Muxy switches this repository to %@ and fast-forwards it, unless another worktree has it checked out.",
                    &merge_action_label(*method),
                    number,
                    &pr.title,
                    &pr.head_oid[..pr.head_oid.len().min(7)],
                    &pr.base_branch
                ),
                merge_action_label(*method),
            ),
            GitPullRequestAction::Close { .. } if pr.state == "OPEN" => (
                tr!("Close pull request?"),
                tr!(
                    "Close pull request #%lld (%@) without merging?",
                    number,
                    &pr.title
                ),
                tr!("Close PR"),
            ),
            GitPullRequestAction::UpdateBranch { .. }
                if pr.state == "OPEN" && pr.merge_state == "BEHIND" && !pr.cross_repository =>
            {
                (
                    tr!("Update pull request branch?"),
                    tr!(
                        "Merge %@ into %@ and push the updated branch?",
                        &pr.base_branch,
                        &pr.head_branch
                    ),
                    tr!("Update"),
                )
            }
            _ => return,
        };
        let role = if matches!(&action, GitPullRequestAction::Close { .. }) {
            muxy_ui::dialog::ConfirmRole::Destructive
        } else {
            muxy_ui::dialog::ConfirmRole::Normal
        };
        self.dismiss_overlay(cx);
        let context = self.git.interaction;
        self.ask_dialog(
            self.window,
            async move |parent, cx| {
                let question = muxy_ui::dialog::Question::Confirm {
                    title: &title,
                    message: &message,
                    confirm: &label,
                    checkbox: None,
                    role,
                };
                muxy_ui::dialog::ask(parent, question, cx)
                    .await
                    .map(|answer| answer.is_some())
                    .map_err(|error| error.to_string())
            },
            move |model, confirmed, cx| {
                model.focus_owner.request_active_pane();
                match confirmed {
                    Ok(true) => {}
                    Ok(false) => return,
                    Err(error) => {
                        model.fail(
                            tr!("Could not show confirmation: %@", error).to_string(),
                            cx,
                        );
                        return;
                    }
                }
                let fresh = model
                    .git
                    .projects
                    .get(&project)
                    .and_then(|repo| repo.pull_request.as_ref())
                    .is_some_and(|pr| {
                        pr.number == number && pr.head_oid == head_oid && pr.state == "OPEN"
                    });
                if model.git.interaction != context || !fresh {
                    model.fail_detail(
                        tr!("Pull request changed").into(),
                        &tr!("It changed after you confirmed. Refresh and try again."),
                        cx,
                    );
                    return;
                }
                if remove_worktree {
                    model.merge_and_remove_worktree(project, action, cx);
                } else {
                    model.git_request(project, GitAction::PullRequest(action), cx);
                }
            },
            cx,
        );
    }
}

fn detail_row(
    style: &Style,
    label: &str,
    value: String,
    family: FontFamily,
    color: Color,
) -> Stack {
    fact(
        style,
        accessibility::label(
            SharedString::from(format!("pr-detail-{label}")),
            label.to_owned(),
        ),
        Stack::block(style)
            .truncate()
            .text_style(TextStyle::default().family(family))
            .child(accessibility::label(
                SharedString::from(format!("pr-detail-value-{label}")),
                value,
            )),
        color,
    )
}

const MERGE_METHODS: [(GitMergeMethod, &str, &str); 3] = [
    (GitMergeMethod::Squash, "squash", tr_key!("Squash")),
    (GitMergeMethod::Merge, "merge", tr_key!("Merge")),
    (GitMergeMethod::Rebase, "rebase", tr_key!("Rebase")),
];

fn merge_selector(
    popover: &PullRequestPopover,
    style: &Style,
    enabled: bool,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let project = popover.project;
    let choices = MERGE_METHODS.map(|(_, value, label)| controls::Choice {
        enabled,
        ..controls::Choice::new(value, translate(label))
    });
    let selected = MERGE_METHODS
        .iter()
        .find(|(method, ..)| *method == popover.merge_method)
        .map_or("", |(_, value, _)| value);
    controls::segmented_fill(
        style,
        ControlSize::Small,
        "pr-merge-method",
        &tr!("Merge method"),
        &choices,
        selected,
        cx.listener(move |model, selected: &SharedString, _, cx| {
            if let Some((method, ..)) = MERGE_METHODS
                .iter()
                .find(|(_, value, _)| *value == selected.as_ref())
            {
                model.set_pull_request_merge_method(project, *method, cx);
            }
        }),
    )
    .into_any_element()
}

fn merge_removal(
    popover: &PullRequestPopover,
    style: &Style,
    enabled: bool,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let project = popover.project;
    Stack::new(style)
        .align(Align::Center)
        .fixed()
        .gap(Space::S3)
        .text_style(TextStyle::FOOTNOTE)
        .text_paint(Paint::FgMuted)
        .child(
            controls::Switch::new(
                style,
                "settings-toggle-pr-remove-worktree",
                &tr!("Remove worktree after merge"),
                popover.remove_worktree,
            )
            .enabled(enabled)
            .on_activate(cx.listener(move |model, _, _, cx| {
                model.toggle_merge_removal(project, cx);
            })),
        )
        .child(tr!("Remove worktree after merge"))
        .into_any_element()
}

fn merge_status(pr: &GitPullRequest, theme: &Theme) -> Option<(SharedString, Color)> {
    if pr.draft {
        return Some((tr!("Draft"), theme.fg_muted));
    }
    match pr.merge_state.as_str() {
        "DIRTY" => Some((tr!("Conflicts"), theme.danger)),
        "BEHIND" => Some((tr!("Behind base"), theme.danger)),
        "BLOCKED" => Some((tr!("Blocked"), theme.danger)),
        "DRAFT" => Some((tr!("Draft"), theme.fg_muted)),
        "UNSTABLE" if pr.checks.failing > 0 => Some((tr!("Checks failing"), theme.warning)),
        "UNSTABLE" if pr.checks.pending > 0 => Some((tr!("Checks running"), theme.warning)),
        "CLEAN" | "HAS_HOOKS" | "UNSTABLE" => Some((tr!("Ready"), theme.diff_add)),
        _ if pr.mergeable == Some(true) => Some((tr!("Ready"), theme.diff_add)),
        _ if pr.mergeable == Some(false) => Some((tr!("Conflicts"), theme.danger)),
        _ => None,
    }
}

fn checks_status(pr: &GitPullRequest, theme: &Theme) -> Option<(String, Color)> {
    let checks = &pr.checks;
    if checks.failing > 0 {
        Some((tr!("%lld failing", checks.failing).into(), theme.danger))
    } else if checks.pending > 0 {
        Some((tr!("%lld running", checks.pending).into(), theme.warning))
    } else if checks.passing > 0 {
        Some((
            tr!("%lld/%lld passing", checks.passing, checks.passing).into(),
            theme.diff_add,
        ))
    } else {
        None
    }
}

fn header(
    pr: &GitPullRequest,
    project: ProjectId,
    busy: bool,
    style: &Style,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let Style { theme, metrics: m } = style;
    let (icon, state, state_color) = match (pr.state.as_str(), pr.draft) {
        ("OPEN", true) => (Icon::Pencil, tr!("Draft · Open"), theme.fg_muted),
        ("OPEN", false) if pr.checks.failing > 0 => (Icon::OctagonX, tr!("Open"), theme.danger),
        ("OPEN", false) if pr.checks.pending > 0 => (Icon::Clock, tr!("Open"), theme.warning),
        ("OPEN", false) => (Icon::PullRequest, tr!("Open"), theme.diff_add),
        ("MERGED", _) => (Icon::CheckCircle, tr!("Merged"), theme.accent),
        _ => (Icon::XCircle, tr!("Closed"), theme.danger),
    };
    let title: SharedString = match pr.title.trim() {
        "" => tr!("Pull Request #%lld", pr.number),
        title => title.to_owned().into(),
    };
    Stack::new(style)
        .align(Align::Center)
        .fixed()
        .gap(Space::S4)
        .child(IconGlyph::new(icon, m.font_headline(), state_color))
        .child(
            Stack::new(style)
                .direction(Direction::Column)
                .flexible()
                .min_width(Length::ZERO)
                .gap(Space::S1)
                .child(
                    Stack::block(style)
                        .line_clamp(2)
                        .text_style(TextStyle::EMPHASIS.weight(FontWeight::SEMIBOLD))
                        .child(accessibility::label("pr-title", title)),
                )
                .child(
                    Stack::block(style)
                        .truncate()
                        .text_style(TextStyle::CAPTION)
                        .text_paint(Paint::FgMuted)
                        .child(accessibility::label(
                            "pr-state",
                            tr!("Pull Request #%lld · %@", pr.number, &state),
                        )),
                ),
        )
        .child(
            IconButton::glyph(
                style,
                "pr-refresh",
                tr!("Refresh"),
                Glyph::new(Icon::Refresh, ControlSize::ExtraSmall.icon()).enabled(!busy),
                ControlSize::ExtraSmall.height(),
                None,
            )
            .on_activate(cx.listener(move |model, _, _, cx| {
                model.refresh_pull_request(project, cx);
            })),
        )
        .child(crate::views::overlays::close_button(
            style,
            "close-pull-request",
            cx,
        ))
        .into_any_element()
}

fn details(pr: &GitPullRequest, has_local_changes: bool, style: &Style) -> AnyElement {
    let theme = &style.theme;
    let mut details = Stack::new(style)
        .direction(Direction::Column)
        .fixed()
        .gap(Space::S3)
        .child(detail_row(
            style,
            &tr!("Base"),
            pr.base_branch.clone(),
            FontFamily::Monospace,
            theme.fg,
        ));
    if let Some((label, color)) = merge_status(pr, theme) {
        details = details.child(detail_row(
            style,
            &tr!("Merge"),
            label.into(),
            FontFamily::Ui,
            color,
        ));
    }
    if let Some((label, color)) = checks_status(pr, theme) {
        details = details.child(detail_row(
            style,
            &tr!("Checks"),
            label,
            FontFamily::Ui,
            color,
        ));
    }
    if has_local_changes {
        details = details.child(detail_row(
            style,
            &tr!("Local"),
            tr!("Uncommitted changes").into(),
            FontFamily::Ui,
            theme.warning,
        ));
    }
    details.into_any_element()
}

impl OverlayView for PullRequestPopover {
    fn render(
        &self,
        _: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        render_pr(self, model, window, cx)
    }

    fn placement(&self, model: &AppModel) -> Placement {
        Placement::StatusBar(model.git.pull_request_anchor.clone())
    }

    fn marks_bounds(&self, _: &AppModel) -> bool {
        true
    }

    fn on_dismiss(&self, model: &mut AppModel, _: &mut Context<AppModel>) -> Dismissal {
        super::end_git_interaction(model)
    }
}

fn surface(model: &AppModel, window: &Window, cx: &mut Context<AppModel>) -> Scroll {
    let height = window.viewport_size().height - model.metrics.status_bar_height() - px(16.0);
    Popover::new(&model.style())
        .scroll("pull-request-popover")
        .max_height(height.max(px(0.0)))
        .role(Role::Group)
        .accessibility_id("pull-request-popover")
        .test_selector(|| "pull-request-popover".into())
        .key_context(muxy_ui::menu::KEY_CONTEXT)
        .contain_focus(&model.overlay_focus)
        .on_action(
            cx.listener(|model, _: &crate::views::menu::DismissMenu, _, cx| {
                model.dismiss_overlay(cx);
            }),
        )
        .width(Length::scaled(320.0))
}

#[allow(
    clippy::too_many_lines,
    reason = "Render the PR status and its actions together"
)]
fn render_pr(
    popover: &PullRequestPopover,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let style = &model.style();
    let repository = model.git.projects.get(&popover.project);
    let pr = repository
        .and_then(|repo| repo.pull_request.as_ref())
        .filter(|pr| pr.number == popover.number);
    let Some(pr) = pr else {
        return surface(model, window, cx)
            .label(tr!("Pull Request"))
            .child(Popover::new(style).body().child(accessibility::label(
                "pr-changed",
                tr!("Pull request changed. Reopen its status."),
            )))
            .into_any_element();
    };
    let project = popover.project;
    let number = pr.number;
    let merge_head = pr.head_oid.clone();
    let merge_method = popover.merge_method;
    let busy = model.ai.running(project) || repository.is_some_and(super::Repository::busy);
    let has_local_changes = repository
        .and_then(|repo| repo.summary.as_ref())
        .is_some_and(|summary| summary.changed > summary.untracked);
    surface(model, window, cx)
        .label(tr!("Pull Request #%lld", pr.number))
        .padding(Space::S5)
        .gap(Space::S5)
        .text_style(TextStyle::default().line_height(Length::relative(1.2)))
        .child(header(pr, project, busy, style, cx))
        .child(details(pr, has_local_changes, style))
        .child(
            Stack::block(style)
                .fixed()
                .height(Length::px(1.0))
                .background(Paint::Border),
        )
        .child(
            controls::Button::new(style, "settings-button-pr-open", &tr!("Open on GitHub"))
                .size(ControlSize::Small)
                .icon(Icon::External)
                .on_activate(
                    cx.listener(move |model, _, _, cx| model.open_pull_request_url(project, cx)),
                ),
        )
        .when(pr.state == "OPEN", |surface| {
            surface
                .when(
                    pr.merge_state == "BEHIND" && !pr.cross_repository,
                    |surface| {
                        let head_oid = pr.head_oid.clone();
                        surface.child(
                            controls::Button::new(
                                style,
                                "settings-button-pr-update-branch",
                                &tr!("Update from %@", &pr.base_branch),
                            )
                            .size(ControlSize::Small)
                            .icon(Icon::CircleArrowDown)
                            .enabled(!busy && !has_local_changes)
                            .on_activate(cx.listener(
                                move |model, _, _, cx| {
                                    model.request_pull_request_action(
                                        project,
                                        GitPullRequestAction::UpdateBranch {
                                            number,
                                            expected_head: head_oid.clone(),
                                        },
                                        cx,
                                    );
                                },
                            )),
                        )
                    },
                )
                .child(merge_selector(popover, style, !busy, cx))
                .when(
                    model
                        .state
                        .project(project)
                        .is_some_and(|project| project.parent_id.is_some()),
                    |surface| surface.child(merge_removal(popover, style, !busy, cx)),
                )
                .child(
                    controls::Button::new(
                        style,
                        "settings-button-pr-merge",
                        &merge_action_label(merge_method),
                    )
                    .size(ControlSize::Small)
                    .kind(controls::ButtonKind::Primary)
                    .icon(Icon::Merge)
                    .enabled(can_merge(pr) && !busy)
                    .on_activate(cx.listener(move |model, _, _, cx| {
                        model.request_pull_request_action(
                            project,
                            GitPullRequestAction::Merge {
                                number,
                                method: merge_method,
                                delete_branch: false,
                                expected_head: Some(merge_head.clone()),
                            },
                            cx,
                        );
                    })),
                )
                .child(
                    Stack::block(style)
                        .fixed()
                        .height(Length::px(1.0))
                        .background(Paint::Border),
                )
                .child(
                    controls::Button::new(style, "settings-button-pr-close", &tr!("Close PR…"))
                        .size(ControlSize::Small)
                        .kind(controls::ButtonKind::Danger)
                        .icon(Icon::XCircle)
                        .enabled(!busy)
                        .on_activate(cx.listener(move |model, _, _, cx| {
                            model.request_pull_request_action(
                                project,
                                GitPullRequestAction::Close { number },
                                cx,
                            );
                        })),
                )
        })
        .into_any_element()
}
