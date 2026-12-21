use muxy_app_core::extensions::Side;
use muxy_protocol::{GitAction, GitPullRequestAction, WorktreeAction, WorktreeIntent};
use muxy_ui::{
    Align, BorderWidth, Cursor, Justify, Length, LiveRegion, Measure, Paint, PressInfo, Sides,
    Space, Stack, TextStyle,
};

use muxy_ui::components::IconGlyph;
use muxy_ui::icon::Icon;
use muxy_ui::popover::PopoverAnchor;
use muxy_ui::runtime::{
    AccessibleAction, AnyElement, Color, Context, FluentBuilder, FontWeight, IntoElement,
    MouseButton, Role, SharedString,
};

use super::git::Kind;
use super::menu::{Command, Item};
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
                .gap(Space::S4)
                .height(Length::FULL)
                .padding_on(Sides::HORIZONTAL, Space::S5)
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
                .gap(Space::S4)
                .height(Length::FULL)
                .padding_on(Sides::HORIZONTAL, Space::S5)
                .children(update_control(model, cx))
                .children(super::disconnected::status(model, cx))
                .child(super::proxy::control(model, cx))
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
    Stack::block(&model.style())
        .width(Length::px(1.0))
        .height(Length::FULL)
        .fixed()
        .background(Paint::Border)
        .into_any_element()
}

fn update_control(model: &AppModel, cx: &mut Context<AppModel>) -> Option<AnyElement> {
    let details = model.update_details();
    if details.is_none() && !matches!(model.overlay, Some(super::overlays::Overlay::Updates)) {
        model.update_anchor().set(None);
        return None;
    }

    let theme = &model.theme;
    let color = if details.as_ref().is_some_and(|details| details.failed) {
        theme.warning
    } else {
        theme.accent
    };
    let label = SharedString::from(
        details.map_or_else(|| tr!("Updates").to_string(), |details| details.label),
    );
    let anchor = model.update_anchor();
    Some(
        Stack::new(&model.style())
            .align(Align::Center)
            .id("beta-update-status")
            .role(Role::Button)
            .accessibility_id("beta-update-status")
            .label(label.clone())
            .test_selector(|| "beta-update-status".into())
            .relative()
            .fixed()
            .height(Length::FULL)
            .gap(Space::S3)
            .padding_on(Sides::LEFT, Space::S4)
            .border_width(Sides::LEFT, BorderWidth::Hairline)
            .border_paint(Paint::Border)
            .text_paint(Paint::FgMuted)
            .cursor(Cursor::PointingHand)
            .hover(|style| style.text_paint(Paint::Fg))
            .focused(|style| style.background(Paint::Hover))
            .on_activate(
                cx.listener(|model, _, window, cx| model.toggle_update_popover(window, cx)),
            )
            .child(
                Measure::new(&model.style(), move |bounds| {
                    anchor.set(Some(bounds));
                })
                .into_element()
                .inset(Sides::ALL, Length::auto())
                .fill(),
            )
            .child(super::remote_servers::dot(color, model))
            .child(
                Stack::block(&model.style())
                    .text_style(TextStyle::FOOTNOTE.weight(FontWeight::MEDIUM))
                    .child(label),
            )
            .into_any_element(),
    )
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
    let count = display.chars().count();
    let display = if count > 40 {
        format!("…{}", display.chars().skip(count - 39).collect::<String>())
    } else {
        display
    };
    Some(
        Stack::new(&model.style())
            .align(Align::Center)
            .id("status-path")
            .role(Role::Button)
            .accessibility_id("status-path")
            .label(name)
            .disabled(!(available && local))
            .test_selector(|| "status-path".into())
            .grow(0.0)
            .shrink(1.0)
            .basis(Length::auto())
            .min_width(Length::ZERO)
            .gap(Space::S2)
            .height(Length::FULL)
            .text_paint(Paint::FgMuted)
            .when(available, |path| {
                path.when(local, |row| row.cursor(Cursor::PointingHand))
                    .on_click(cx.listener(move |model, _, _, cx| {
                        if let Some(project) = model.state.project(id)
                            && local
                        {
                            cx.reveal_path(&project.directory);
                        }
                    }))
                    .on_press(
                        MouseButton::Right,
                        cx.listener(move |model, event: &PressInfo, window, cx| {
                            model.open_menu(path_items(id, local), event.position, window, cx);
                        }),
                    )
            })
            .child(IconGlyph::new(
                Icon::Folder,
                model.metrics.icon_xs(),
                model.theme.fg_muted,
            ))
            .child(
                Stack::block(&model.style())
                    .min_width(Length::ZERO)
                    .truncate()
                    .text_style(TextStyle::FOOTNOTE.weight(FontWeight::MEDIUM))
                    .child(display),
            ),
    )
}

fn separator(model: &AppModel) -> AnyElement {
    Stack::block(&model.style())
        .test_selector(|| "git-status-separator".into())
        .width(Length::px(1.0))
        .height(Length::FULL)
        .fixed()
        .background(Paint::Border)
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
    let enabled = model.session_listing_ready()
        && repository.is_some_and(|r| !r.busy())
        && !model.ai.running(project);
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
        repository_chip(
            Kind::Branches,
            branch,
            model.theme.fg_muted,
            enabled,
            model,
            cx,
        ),
        separator(model),
        repository_chip(Kind::Changes, changes, color, enabled, model, cx),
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
            controls.push(pull_request_unavailable(model, cx));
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

#[allow(
    clippy::too_many_lines,
    reason = "Split action button with independent hover targets"
)]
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
    let m = model.metrics;
    let theme = &model.theme;
    let label = translate(step.map_or_else(|| action.title(), |step| step.title(action)));
    let title = translate(action.title());
    let id = match action {
        AiAction::Commit => "ai-commit-status",
        AiAction::CreatePullRequest => "ai-create-pr-status",
    };
    let menu_id = match action {
        AiAction::Commit => "ai-commit-provider",
        AiAction::CreatePullRequest => "ai-create-pr-provider",
    };
    let color = if can_run || running {
        theme.fg_muted
    } else {
        theme.fg_dim
    };
    let menu_enabled = !model.ai.running(project);
    let menu_color = if menu_enabled {
        theme.fg_muted
    } else {
        theme.fg_dim
    };
    let chevron = IconGlyph::new(Icon::ChevronDown, m.icon_xs(), menu_color);
    let anchor = model.ai.anchors[action.index()].clone();
    Some(
        Stack::new(&model.style())
            .align(Align::Center)
            .relative()
            .fixed()
            .height(Length::FULL)
            .gap(Space::S2)
            .child(
                Measure::new(&model.style(), move |bounds| {
                    anchor.set(Some(bounds));
                })
                .into_element()
                .inset(Sides::ALL, Length::auto())
                .fill(),
            )
            .child(
                Stack::new(&model.style())
                    .align(Align::Center)
                    .id(id)
                    .role(Role::Button)
                    .accessibility_id(id)
                    .label(label.clone())
                    .disabled(!can_run)
                    .test_selector(move || id.into())
                    .height(Length::FULL)
                    .gap(Space::S2)
                    .text_paint(color)
                    .when(can_run, |button| {
                        button
                            .cursor(Cursor::PointingHand)
                            .hover(|style| style.text_paint(Paint::Fg))
                            .on_activate(cx.listener(move |model, _, window, cx| {
                                model.open_ai_action(action, window, cx);
                            }))
                    })
                    .child(if running {
                        super::tab_activity::spinner(format!("{id}-progress"), m.icon_xs(), model)
                    } else {
                        let icon = match action {
                            AiAction::Commit => Icon::Commit,
                            AiAction::CreatePullRequest => Icon::PullRequest,
                        };
                        IconGlyph::new(icon, m.icon_xs(), color).into_any_element()
                    })
                    .child(
                        Stack::block(&model.style())
                            .text_style(TextStyle::FOOTNOTE.weight(FontWeight::MEDIUM))
                            .child(label),
                    ),
            )
            .child(
                Stack::new(&model.style())
                    .align(Align::Center)
                    .id(menu_id)
                    .role(Role::Button)
                    .accessibility_id(menu_id)
                    .label(tr!("Choose Provider for %@", title.as_ref()))
                    .disabled(!menu_enabled)
                    .test_selector(move || menu_id.into())
                    .justify(Justify::Center)
                    .height(Length::FULL)
                    .padding_on(Sides::HORIZONTAL, Space::S1)
                    .text_paint(menu_color)
                    .when(menu_enabled, |button| {
                        button
                            .group(menu_id)
                            .cursor(Cursor::PointingHand)
                            .on_activate(cx.listener(move |model, _, window, cx| {
                                model.open_ai_provider_menu(action, window, cx);
                            }))
                    })
                    .child(if menu_enabled {
                        chevron.hover_in_group(menu_id, theme.fg)
                    } else {
                        chevron
                    }),
            )
            .into_any_element(),
    )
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
    let region = Stack::new(&model.style())
        .align(Align::Center)
        .id("git-progress-status")
        .accessibility_id("git-progress")
        .test_selector(|| "git-progress".into())
        .fixed()
        .gap(Space::S2)
        .height(Length::FULL)
        .text_paint(Paint::FgMuted);
    region
        .label(label.clone())
        .live_region(LiveRegion::Polite)
        .child(super::tab_activity::spinner(
            "git-progress",
            model.metrics.icon_xs(),
            model,
        ))
        .child(
            Stack::block(&model.style())
                .text_style(TextStyle::FOOTNOTE.weight(FontWeight::MEDIUM))
                .child(label),
        )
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
    let anchor = model.git.pull_request_anchor.clone();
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
    Stack::new(&model.style())
        .align(Align::Center)
        .id("git-pr-status")
        .role(Role::Button)
        .accessibility_id("git-pr-status")
        .label(pull_request_name(number, checks_label.clone()))
        .disabled(!enabled)
        .test_selector(|| "git-pr-status".into())
        .relative()
        .fixed()
        .gap(Space::S2)
        .height(Length::FULL)
        .text_paint(color)
        .when(enabled, |chip| {
            chip.cursor(Cursor::PointingHand)
                .hover(|style| style.text_paint(Paint::Fg))
                .on_activate(
                    cx.listener(move |model, _, _, cx| model.open_pull_request(project, cx)),
                )
        })
        .child(
            Measure::new(&model.style(), move |bounds| {
                anchor.set(Some(bounds));
            })
            .into_element()
            .inset(Sides::ALL, Length::auto())
            .fill(),
        )
        .child(IconGlyph::new(Icon::Branch, model.metrics.icon_xs(), color))
        .child(
            Stack::block(&model.style())
                .text_style(TextStyle::FOOTNOTE.weight(FontWeight::MEDIUM))
                .child(tr!("PR #%lld", number)),
        )
        .children(checks_label.map(|label| {
            Stack::block(&model.style())
                .text_style(TextStyle::CAPTION)
                .child(format!("· {label}"))
        }))
        .into_any_element()
}

fn pull_request_unavailable(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    let Some(project) = model.state.current_project_id() else {
        return muxy_ui::empty();
    };
    Stack::new(&model.style()).align(Align::Center)
        .id("git-pr-unavailable")
        .role(Role::Button)
        .accessibility_id("git-pr-unavailable")
        .label(tr!("Retry Pull Request Status"))
        .description(tr!("Pull request status is unavailable. Click to retry. GitHub pull requests require an installed and authenticated gh CLI."))
        .test_selector(|| "git-pr-unavailable".into())
        .fixed()
        .height(Length::FULL)
        .padding_on(Sides::HORIZONTAL, Space::S1)
        .cursor(Cursor::PointingHand)
        .hover(|style| style.text_paint(Paint::Fg))
        .tooltip(tr!("Pull request status is unavailable. Click to retry. GitHub pull requests require an installed and authenticated gh CLI.").to_string())
        .on_activate(
            cx.listener(move |model, _, _, cx| model.refresh_pull_request(project, cx)),
        )
        .child(IconGlyph::new(
            Icon::Branch,
            model.metrics.icon_xs(),
            model.theme.fg_dim,
        ))
        .into_any_element()
}

fn repository_chip(
    kind: Kind,
    label: String,
    color: Color,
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
    let color = if enabled { color } else { model.theme.fg_dim };
    let name = match kind {
        Kind::Branches => branch_name(&label),
        Kind::Changes => changes_name(&label),
    };
    Stack::new(&model.style())
        .align(Align::Center)
        .id(id)
        .role(Role::Button)
        .accessibility_id(id)
        .label(name)
        .disabled(!enabled)
        .test_selector(move || id.into())
        .relative()
        .fixed()
        .gap(Space::S2)
        .height(Length::FULL)
        .text_paint(color)
        .when(enabled, |chip| {
            chip.cursor(Cursor::PointingHand)
                .hover(|style| style.text_paint(Paint::Fg))
                .on_press(
                    MouseButton::Left,
                    cx.listener(move |model, _, _, cx| {
                        model.open_git_picker(project, kind, cx);
                    }),
                )
                .on_accessible_action(
                    AccessibleAction::Click,
                    muxy_ui::accessibility::press(cx, move |model, _, cx| {
                        model.open_git_picker(project, kind, cx);
                    }),
                )
        })
        .child(
            Measure::new(&model.style(), move |bounds| {
                anchor.set(Some(bounds));
            })
            .into_element()
            .inset(Sides::ALL, Length::auto())
            .fill(),
        )
        .child(IconGlyph::new(icon, model.metrics.icon_xs(), color))
        .child(
            Stack::block(&model.style())
                .text_style(TextStyle::FOOTNOTE.weight(FontWeight::MEDIUM))
                .child(label),
        )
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
