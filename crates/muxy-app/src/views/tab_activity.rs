use crate::l10n::{tr, tr_key, translate};
use crate::model::AppModel;
use crate::model::agents_panel::RunningAgent;
use muxy_app_core::{
    Pane, Project, ProjectId, ServerId, Tab,
    activity::{ActivityIndicator, indicator},
};
use muxy_protocol::{AgentProvider, ProgressState, SessionId, TerminalProgress};
use muxy_ui::activity::{LampSize, lamp};
use muxy_ui::runtime::{self, AnyElement, FluentBuilder, IntoElement, Pixels, SharedString};
use muxy_ui::{Align, Justify, Length, Paint, Stack};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Status {
    None,
    Busy(&'static str),
    Progress(TerminalProgress),
    Blocked,
    Unread(usize),
    Completed,
}

fn resolve(
    server: ServerId,
    sessions: &[SessionId],
    completion: bool,
    count_unread: bool,
    model: &AppModel,
) -> Status {
    let Some(runtime) = model.servers.get(server) else {
        return Status::None;
    };
    let snapshot = &runtime.activity.snapshot;
    let activity = indicator(snapshot, |session| sessions.contains(&session));
    if activity == ActivityIndicator::Blocked {
        return Status::Blocked;
    }
    let progress = sessions.iter().find_map(|session| {
        let agent = snapshot
            .agents
            .iter()
            .find(|agent| agent.session == *session);
        muxy_app_core::activity::effective_progress(
            agent.map(|agent| agent.state),
            runtime
                .progress
                .get(session)
                .and_then(|state| state.progress),
        )
    });
    if let Some(progress) = progress {
        return Status::Progress(progress);
    }
    let unread = snapshot
        .events
        .iter()
        .filter(|event| !event.read && sessions.contains(&event.session))
        .count();
    if count_unread && unread > 0 {
        Status::Unread(unread)
    } else if completion || activity == ActivityIndicator::Completed {
        Status::Completed
    } else {
        Status::None
    }
}

pub(super) fn tab_status(tab: &Tab, model: &AppModel) -> Status {
    let server = tab
        .panes
        .first()
        .and_then(|pane| model.state.pane_server(pane.id))
        .unwrap_or_else(ServerId::local);
    let sessions: Vec<_> = tab.panes.iter().filter_map(Pane::session).collect();
    resolve(
        server,
        &sessions,
        tab.panes.iter().any(|pane| model.pane_completed(pane.id)),
        false,
        model,
    )
}

pub(super) fn agent_status(agent: &RunningAgent, model: &AppModel) -> Status {
    resolve(
        agent.server,
        &[agent.session],
        model.pane_completed(agent.pane),
        false,
        model,
    )
}

pub(super) fn project_status(id: ProjectId, model: &AppModel) -> Status {
    let worktrees_shown = model.appearance.sidebar_expanded
        && model.expanded_worktrees.contains(&id)
        && model
            .state
            .project(id)
            .is_some_and(|project| model.has_worktrees(project));
    if worktrees_shown {
        return hidden_worktrees_status(id, model);
    }
    if let Some(busy) = worktree_work(id, model) {
        return busy;
    }
    scope_status(
        id,
        |project| project.id == id || project.parent_id == Some(id),
        model,
    )
}

fn hidden_worktrees_status(parent: ProjectId, model: &AppModel) -> Status {
    let hidden =
        |project: &Project| project.parent_id == Some(parent) && model.hidden_worktree(project);
    let removing = model
        .state
        .projects()
        .iter()
        .any(|project| hidden(project) && model.worktree_removing(project.id));
    if removing {
        return Status::Busy(REMOVING);
    }
    scope_status(parent, hidden, model)
}

pub(super) fn worktree_status(id: ProjectId, model: &AppModel) -> Status {
    if model.worktree_removing(id) {
        return Status::Busy(REMOVING);
    }
    scope_status(id, |project| project.id == id, model)
}

pub(super) fn activity_description(status: Status) -> Option<SharedString> {
    Some(match status {
        Status::None => return None,
        Status::Busy(key) => translate(key),
        Status::Progress(progress) => match progress.state {
            ProgressState::Error => tr!("Work reported an error."),
            ProgressState::Paused => tr!("Work is paused."),
            ProgressState::Running
            | ProgressState::Indeterminate
            | ProgressState::Unrecognized(_) => tr!("Work is in progress."),
        },
        Status::Blocked => tr!("An agent is waiting for your attention."),
        Status::Completed => tr!("Work finished and is ready to review."),
        Status::Unread(1) => tr!("1 unread notification"),
        Status::Unread(count) => tr!("%lld unread notifications", count),
    })
}

pub(super) const CREATING: &str = tr_key!("Creating worktree");
const REMOVING: &str = tr_key!("Removing worktree");

fn worktree_work(id: ProjectId, model: &AppModel) -> Option<Status> {
    let removing = model.worktree_removing(id)
        || model
            .worktree_children(id)
            .iter()
            .any(|child| model.worktree_removing(child.id));
    if removing {
        Some(Status::Busy(REMOVING))
    } else if model.worktree_creations(id).next().is_some() {
        Some(Status::Busy(CREATING))
    } else {
        None
    }
}

fn scope_status(id: ProjectId, within: impl Fn(&Project) -> bool, model: &AppModel) -> Status {
    let panes: Vec<_> = model
        .state
        .projects()
        .iter()
        .filter(|project| within(project))
        .flat_map(|project| &project.tabs)
        .flat_map(|tab| &tab.panes)
        .collect();
    let sessions: Vec<_> = panes.iter().filter_map(|pane| pane.session()).collect();
    let completion = panes.iter().any(|pane| model.pane_completed(pane.id));
    resolve(
        model
            .state
            .project_server(id)
            .unwrap_or_else(ServerId::local),
        &sessions,
        completion,
        model.appearance.worktree_show_unread,
        model,
    )
}

pub(super) fn icon(tab: &Tab, model: &AppModel, size: Pixels, fallback: AnyElement) -> AnyElement {
    let provider = tab
        .displayed_pane(model.state.shown_pane(tab))
        .and_then(|pane| model.pane_agent(pane.id))
        .map(|agent| agent.provider);
    let id = tab.id;
    if let Some(provider) = provider {
        Stack::new(&model.style())
            .test_selector(move || format!("tab-provider-{id}-{provider:?}"))
            .fixed()
            .size(size)
            .child(provider_icon(provider, size, model))
            .into_any_element()
    } else {
        fallback
    }
}

pub(super) fn glyph(tab: &Tab, model: &AppModel, size: Pixels, fallback: AnyElement) -> AnyElement {
    let fallback = if tab.pinned {
        fallback
    } else {
        icon(tab, model, size, fallback)
    };
    decorated("tab", tab.id, tab_status(tab, model), fallback, size, model)
}

pub(super) fn pane_glyph(
    pane: &Pane,
    model: &AppModel,
    size: Pixels,
    fallback: AnyElement,
) -> AnyElement {
    let id = pane.id;
    let Some(provider) = model.pane_agent(id).map(|agent| agent.provider) else {
        return fallback;
    };
    let status =
        model
            .state
            .pane_session(id)
            .map_or(Status::None, |(server, session)| {
                match resolve(server, &[session], model.pane_completed(id), false, model) {
                    Status::Progress(_) => Status::None,
                    status => status,
                }
            });
    decorated(
        "pane",
        id,
        status,
        Stack::new(&model.style())
            .test_selector(move || format!("pane-provider-{id}-{provider:?}"))
            .fixed()
            .size(size)
            .child(provider_icon(provider, size, model))
            .into_any_element(),
        size,
        model,
    )
}

fn decorated(
    kind: &str,
    id: impl std::fmt::Display,
    status: Status,
    icon: AnyElement,
    size: Pixels,
    model: &AppModel,
) -> AnyElement {
    let dot = match status {
        Status::Blocked => Some(model.theme.warning),
        Status::Completed | Status::Unread(_) => Some(model.theme.accent),
        _ => None,
    };
    let completion = format!("{kind}-completion-{id}");
    Stack::new(&model.style())
        .align(Align::Center)
        .relative()
        .fixed()
        .justify(Justify::Center)
        .size(size)
        .child(if matches!(status, Status::Progress(_)) {
            status_glyph(format!("{kind}-{id}"), status, size, model)
        } else {
            icon
        })
        .when_some(dot, |glyph, color| {
            glyph.child(
                lamp(&model.style(), LampSize::ExtraSmall, color)
                    .test_selector(move || completion.clone())
                    .absolute()
                    .top(Length::scaled(-3.0))
                    .right(Length::scaled(-3.0)),
            )
        })
        .into_any_element()
}

pub(crate) type Spinners = muxy_ui::activity::Spinners<{ cfg!(test) }>;

pub(super) fn spinner(id: impl Into<String>, size: Pixels, model: &AppModel) -> AnyElement {
    model
        .spinners
        .glyph(
            &model.style(),
            SharedString::from(id.into()),
            size,
            Paint::Accent,
        )
        .into_any_element()
}

pub(super) fn spinner_in(
    id: impl Into<String>,
    size: Pixels,
    owner: runtime::EntityId,
    model: &AppModel,
) -> AnyElement {
    model
        .spinners
        .glyph_in(
            &model.style(),
            SharedString::from(id.into()),
            size,
            Paint::Accent,
            Some(owner),
        )
        .into_any_element()
}

pub(super) fn status_glyph(
    id: String,
    status: Status,
    size: Pixels,
    model: &AppModel,
) -> AnyElement {
    status_glyph_in(id, status, size, None, model)
}

pub(super) fn status_glyph_in(
    id: String,
    status: Status,
    size: Pixels,
    owner: Option<runtime::EntityId>,
    model: &AppModel,
) -> AnyElement {
    let theme = &model.theme;
    let (kind, tooltip, glyph) = match status {
        Status::None => return muxy_ui::empty(),
        Status::Busy(key) => (
            "busy",
            translate(key).to_string(),
            model
                .spinners
                .glyph_in(
                    &model.style(),
                    SharedString::from(id.clone()),
                    size,
                    Paint::Accent,
                    owner,
                )
                .into_any_element(),
        ),
        Status::Progress(progress) => {
            let tooltip = match progress.state {
                ProgressState::Error => tr!("Work reported an error."),
                ProgressState::Paused => tr!("Work is paused."),
                ProgressState::Running
                | ProgressState::Indeterminate
                | ProgressState::Unrecognized(_) => tr!("Work is in progress."),
            };
            (
                "progress",
                tooltip.to_string(),
                progress_circle(&id, progress, size, owner, model),
            )
        }
        Status::Blocked | Status::Completed => {
            let blocked = status == Status::Blocked;
            let color = if blocked { theme.warning } else { theme.accent };
            let tooltip = if blocked {
                tr!("An agent is waiting for your attention.")
            } else {
                tr!("Work finished and is ready to review.")
            };
            let lamp_size = if id.starts_with("tab-") || id.starts_with("agents-panel-") {
                LampSize::Small
            } else {
                LampSize::Medium
            };
            (
                if blocked { "blocked" } else { "completion" },
                tooltip.to_string(),
                lamp(&model.style(), lamp_size, color).into_any_element(),
            )
        }
        Status::Unread(count) => (
            "unread",
            if count == 1 {
                tr!("1 unread notification").to_string()
            } else {
                tr!("%lld unread notifications", count).to_string()
            },
            lamp(&model.style(), LampSize::Medium, Paint::Accent).into_any_element(),
        ),
    };
    let selector = if let Some(tab) = id.strip_prefix("tab-") {
        format!("tab-{kind}-{tab}")
    } else {
        format!("{id}-{kind}")
    };
    Stack::new(&model.style())
        .align(Align::Center)
        .id(SharedString::from(id))
        .test_selector(move || selector.clone())
        .fixed()
        .justify(Justify::Center)
        .min_width(size)
        .height(size)
        .tooltip(tooltip)
        .child(glyph)
        .into_any_element()
}

fn progress_circle(
    id: &str,
    progress: TerminalProgress,
    size: Pixels,
    owner: Option<runtime::EntityId>,
    model: &AppModel,
) -> AnyElement {
    let theme = &model.theme;
    let color = match progress.state {
        ProgressState::Error => theme.danger,
        ProgressState::Paused => theme.warning,
        ProgressState::Running | ProgressState::Indeterminate | ProgressState::Unrecognized(_) => {
            theme.accent
        }
    };
    if progress.state == ProgressState::Indeterminate {
        return model
            .spinners
            .glyph_in(
                &model.style(),
                SharedString::from(id.to_owned()),
                size,
                color,
                owner,
            )
            .into_any_element();
    }
    muxy_ui::activity::progress_ring(
        &model.style(),
        size,
        f32::from(progress.percent.unwrap_or(100)) / 100.0,
        color,
    )
    .into_any_element()
}

pub(super) fn provider_icon(provider: AgentProvider, size: Pixels, model: &AppModel) -> AnyElement {
    let style = &model.style();
    let image = match crate::assets::agent_icon_path(provider) {
        None => muxy_ui::Image::icon(style, muxy_ui::icon::Icon::Terminal, Paint::Fg),
        Some(path) if provider == AgentProvider::Claude => muxy_ui::Image::asset(style, path),
        Some(path) => muxy_ui::Image::svg(style, path, Paint::Fg),
    };
    image.size(size).into_any_element()
}
