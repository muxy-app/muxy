use muxy_app_core::settings::{AgentsPanelDensity, AgentsPanelDock, AgentsPanelIcon};
use muxy_core::shortcuts::ShortcutId;
use muxy_ui::activity::{STATE_MARK_SIZE, StateMark, badge_mark, state_mark};
use muxy_ui::grouped_list::{self, ActionState, RowState};
use muxy_ui::icon::Icon;
use muxy_ui::navigation::{self, State};
use muxy_ui::panel::{PanelFrame, PanelSizeBounds, PanelSizing, PanelStyle};
use muxy_ui::picker::{Confirm, Dismiss, SelectNext, SelectPrevious, ShiftTabPressed};
use muxy_ui::runtime::{
    self, AnyElement, Color, Context, FluentBuilder, FontWeight, IntoElement, MouseButton, Role,
    SharedString, Window, px,
};
use muxy_ui::theme::contrasting_foreground;
use muxy_ui::{
    Align, BorderWidth, Direction, Identified, Justify, Length, Paint, PressInfo, Radius, Sides,
    Space, Stack, TextStyle, accessibility,
};

use crate::l10n::tr;
use crate::model::AppModel;
use crate::model::agents_panel::{
    AgentStatus, Entry, MIN_HEIGHT, MIN_WIDTH, PANEL, Placement, RunningAgent, in_background,
    starts_project_group,
};
use crate::views::overlays::{Mark, OverlayView};

const DOCKED_MAX_HEIGHT: f32 = 260.0;
const POPUP_WIDTH: f32 = 300.0;
const POPUP_MAX_HEIGHT: f32 = 380.0;
const RESIZE_GRIP: f32 = 18.0;
const RESIZE_EDGE: f32 = 6.0;

fn agent_mark(status: AgentStatus) -> Option<StateMark> {
    match status {
        AgentStatus::Blocked => Some(StateMark::Waiting),
        AgentStatus::Working => None,
        AgentStatus::Completed => Some(StateMark::Finished),
        AgentStatus::Idle => Some(StateMark::Idle),
    }
}

fn status_glyph(
    agent: &RunningAgent,
    owner: runtime::EntityId,
    model: &AppModel,
) -> Option<AnyElement> {
    let m = model.metrics;
    let key = agent.key();
    let status = if agent.hidden.is_some() {
        hidden_status(agent.status)
    } else {
        super::tab_activity::agent_status(agent, model)
    };
    if status == super::tab_activity::Status::None {
        return None;
    }
    Some(
        Stack::new(&model.style())
            .align(Align::Center)
            .test_selector(move || format!("agents-panel-status-{key}"))
            .fixed()
            .size(m.icon_sm())
            .justify(Justify::Center)
            .child(super::tab_activity::status_glyph_in(
                format!("agents-panel-{key}"),
                status,
                m.icon_sm(),
                Some(owner),
                model,
            ))
            .into_any_element(),
    )
}

fn hidden_status(status: AgentStatus) -> super::tab_activity::Status {
    if status == AgentStatus::Working {
        super::tab_activity::Status::Progress(muxy_protocol::TerminalProgress {
            state: muxy_protocol::ProgressState::Indeterminate,
            percent: None,
        })
    } else {
        super::tab_activity::Status::None
    }
}

impl AppModel {
    fn agents_location(&self, project: muxy_app_core::ProjectId) -> String {
        let Some(project) = self.state.project(project) else {
            return String::new();
        };
        match project
            .parent_id
            .and_then(|parent| self.state.project(parent))
        {
            Some(parent) => format!("{} › {}", parent.name, project.name),
            None => project.name.clone(),
        }
    }
}

fn compact(model: &AppModel) -> bool {
    model.appearance.agents_panel_density == AgentsPanelDensity::Compact
}

fn status_name(status: AgentStatus) -> SharedString {
    match status {
        AgentStatus::Blocked => tr!("Needs input"),
        AgentStatus::Working => tr!("Working"),
        AgentStatus::Completed => tr!("Completed"),
        AgentStatus::Idle => tr!("Idle"),
    }
}

fn counts_description(counts: &[usize; 4]) -> String {
    AgentStatus::ALL
        .into_iter()
        .zip(counts)
        .filter(|(_, count)| **count > 0)
        .map(|(status, count)| format!("{count} {}", status_name(status)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn entry_description(entry: &Entry, model: &AppModel) -> String {
    match entry {
        Entry::Agent(agent) if agent.hidden.is_some() => format!(
            "{}, {}, {}",
            model.agents_location(agent.project),
            tr!("Background tab"),
            status_name(agent.status)
        ),
        Entry::Agent(agent) => format!(
            "{}, {}",
            model.agents_location(agent.project),
            status_name(agent.status)
        ),
        Entry::Worktree { counts, .. } => counts_description(counts),
        Entry::Group { project, counts } => format!(
            "{}, {}",
            model.agents_location(*project),
            counts_description(counts)
        ),
    }
}

fn idle_age(agent: &RunningAgent, model: &AppModel) -> Option<SharedString> {
    if !model.appearance.agents_panel_idle_time {
        return None;
    }
    let finished_at = agent.finished_at?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    Some(super::agent_sessions::age_label(
        now.saturating_sub(finished_at),
    ))
}

fn idle_time(agent: &RunningAgent, model: &AppModel) -> Option<AnyElement> {
    let age = idle_age(agent, model)?;
    let key = agent.key();
    Some(
        Stack::block(&model.style())
            .test_selector(move || format!("agents-panel-idle-{key}"))
            .fixed()
            .text_style(TextStyle::FOOTNOTE)
            .text_paint(Paint::FgMuted)
            .child(age)
            .into_any_element(),
    )
}

fn details(entry: &Entry, title: &str, background: bool, model: &AppModel) -> Option<String> {
    let Entry::Agent(agent) = entry else {
        return None;
    };
    let provider = agent.provider.name();
    Some(
        [
            if model.agents_panel_headings() {
                String::new()
            } else {
                model.agents_location(agent.project)
            },
            if title == provider {
                String::new()
            } else {
                provider.to_owned()
            },
            if background {
                tr!("Background tab").to_string()
            } else {
                String::new()
            },
            status_name(agent.status).to_string(),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · "),
    )
}

fn trailing(entry: &Entry, owner: runtime::EntityId, model: &AppModel) -> AnyElement {
    match entry {
        Entry::Agent(agent) => Stack::new(&model.style())
            .align(Align::Center)
            .fixed()
            .gap(Space::S2)
            .children(status_glyph(agent, owner, model))
            .children(idle_time(agent, model))
            .into_any_element(),
        Entry::Worktree { counts, .. } | Entry::Group { counts, .. } => {
            status_counts(entry.key(), counts, model)
        }
    }
}

fn status_counts(
    key: crate::model::agents_panel::EntryKey,
    counts: &[usize; 4],
    model: &AppModel,
) -> AnyElement {
    let style = &model.style();
    let owner = model.agents_panel.owner.entity_id();
    grouped_list::counts(style)
        .children(
            AgentStatus::ALL
                .into_iter()
                .zip(counts)
                .filter(|(_, count)| **count > 0)
                .map(|(status, count)| {
                    let drawn = agent_mark(status);
                    let mark = match drawn {
                        Some(mark) => state_mark(style, mark).into_any_element(),
                        None => super::tab_activity::status_glyph_in(
                            format!("agents-panel-count-{key}"),
                            hidden_status(status),
                            model.metrics.icon_xs(),
                            Some(owner),
                            model,
                        ),
                    };
                    let tone = match drawn {
                        Some(StateMark::Idle) => Paint::FgMuted,
                        Some(mark) => mark.paint(),
                        None => Paint::Accent,
                    };
                    grouped_list::count(style, mark, *count, tone)
                }),
        )
        .into_any_element()
}

fn root_project<'a>(entry: &Entry, model: &'a AppModel) -> Option<&'a muxy_app_core::Project> {
    let project = match entry {
        Entry::Agent(agent) => agent.project,
        Entry::Worktree { project, .. } | Entry::Group { project, .. } => *project,
    };
    let project = model.state.project(project)?;
    Some(
        project
            .parent_id
            .and_then(|parent| model.state.project(parent))
            .unwrap_or(project),
    )
}

fn project_stripe(entry: &Entry, model: &AppModel) -> Option<AnyElement> {
    if !model.appearance.agents_panel_project_colors
        || !model.appearance.agents_panel_colors_apply()
    {
        return None;
    }
    let root = root_project(entry, model)?;
    let key = entry.key();
    Some(
        Stack::block(&model.style())
            .test_selector(move || format!("agents-panel-color-{key}"))
            .absolute()
            .left(Space::S1)
            .top(Space::S2)
            .bottom(Space::S2)
            .width(Length::scaled(3.0))
            .radius(Radius::FULL)
            .background(
                muxy_ui::color::hex(root.color.as_str())
                    .unwrap_or_else(|| muxy_ui::color::rgb(0x80_80_80)),
            )
            .into_any_element(),
    )
}

fn icon_size(model: &AppModel) -> runtime::Pixels {
    if compact(model) {
        model.metrics.icon_sm()
    } else {
        model.metrics.icon_lg()
    }
}

fn project_icon(entry: &Entry, model: &AppModel) -> Option<AnyElement> {
    let root = root_project(entry, model)?;
    let key = entry.key();
    Some(
        Stack::block(&model.style())
            .test_selector(move || format!("agents-panel-project-{key}"))
            .fixed()
            .child(super::sidebar::project_tile(root, model, icon_size(model)))
            .into_any_element(),
    )
}

fn leading(entry: &Entry, model: &AppModel) -> Option<AnyElement> {
    match (model.appearance.agents_panel_icon, entry) {
        (AgentsPanelIcon::Project, _) => project_icon(entry, model),
        (AgentsPanelIcon::Agent, Entry::Agent(agent)) => {
            let key = entry.key();
            Some(
                Stack::block(&model.style())
                    .test_selector(move || format!("agents-panel-icon-{key}"))
                    .fixed()
                    .child(super::tab_activity::provider_icon(
                        agent.provider,
                        icon_size(model),
                        model,
                    ))
                    .into_any_element(),
            )
        }
        (AgentsPanelIcon::Agent, Entry::Worktree { .. } | Entry::Group { .. }) => None,
    }
}

fn row_text(entry: &Entry, title: String, background: bool, model: &AppModel) -> Stack {
    let style = &model.style();
    let key = entry.key();
    let details = (!compact(model))
        .then(|| details(entry, &title, background, model))
        .flatten();
    let title = grouped_list::title(style)
        .test_selector(move || format!("agents-panel-title-{key}"))
        .child(title);
    let Some(details) = details else {
        return title.flexible().min_width(Length::ZERO);
    };
    grouped_list::labels(
        style,
        title,
        grouped_list::detail(style)
            .test_selector(move || format!("agents-panel-details-{key}"))
            .child(details),
    )
}

fn entry_row(
    entry: &Entry,
    state: RowState,
    background: bool,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let key = entry.key();
    let title = match entry {
        Entry::Agent(agent) => model.agent_title(agent),
        Entry::Worktree { project, .. } | Entry::Group { project, .. } => {
            model.agents_location(*project)
        }
    };
    let id = SharedString::from(format!("agents-panel-row-{key}"));
    grouped_list::row(&model.style(), id, state)
        .label(title.clone())
        .description(entry_description(entry, model))
        .selected(state.current)
        .test_selector(move || format!("agents-panel-row-{key}"))
        .padding_on(Sides::LEFT, Space::S4)
        .padding_on(
            Sides::RIGHT,
            if model.agents_panel_placement() == Placement::Docked {
                Space::S4
            } else {
                Space::S2
            },
        )
        .height(if compact(model) {
            m.control_medium()
        } else {
            m.control_large() + m.spacing2()
        })
        .when(background && !state.current && !state.highlighted, |row| {
            row.text_paint(Paint::FgMuted)
        })
        .when(state.follows_pointer, |row| {
            row.on_pointer_move(
                cx.listener(move |model, _, _, cx| model.highlight_agents_entry(key, cx)),
            )
        })
        .on_press(
            MouseButton::Left,
            cx.listener(move |model, _, _, cx| {
                model.agents_panel.selected = Some(key);
                cx.notify();
            }),
        )
        .on_accessible_click(cx.listener(move |model, _, window, cx| {
            model.open_agents_entry(key, window, cx);
        }))
        .children(project_stripe(entry, model))
        .children(leading(entry, model))
        .child(row_text(entry, title, background, model))
        .child(trailing(entry, model.agents_panel.owner.entity_id(), model))
        .into_any_element()
}

fn rows(
    entries: &[Entry],
    inset: runtime::Pixels,
    model: &AppModel,
    cx: &mut Context<AppModel>,
    window: &Window,
) -> AnyElement {
    let focused = model.agents_panel.focus.contains_focused(window, cx);
    let active = model.active_agents_entry(entries);
    let selected = focused
        .then(|| model.selected_agents_entry(entries))
        .flatten();
    let state = |entry: &Entry| {
        let highlighted = selected == Some(entry.key());
        RowState {
            current: active == Some(entry.key()),
            highlighted,
            focused: highlighted && window.last_input_was_keyboard(),
            follows_pointer: focused,
        }
    };
    let mut list = muxy_ui::Scroll::with_state(
        &model.style(),
        "agents-panel-rows",
        &model.agents_panel.scroll,
    )
    .role(Role::Tree)
    .label(tr!("Agents"))
    .flexible()
    .min_height(Length::ZERO)
    .gap(Space::S1)
    .padding_on(Sides::HORIZONTAL, Space::px(f32::from(inset)))
    .padding_on(Sides::BOTTOM, Space::S2);
    if entries.is_empty() {
        return list
            .child(
                Stack::block(&model.style())
                    .padding_on(Sides::HORIZONTAL, Space::S4)
                    .padding_on(Sides::VERTICAL, Space::S3)
                    .text_style(TextStyle::FOOTNOTE)
                    .text_paint(Paint::FgMuted)
                    .child(accessibility::label(
                        "agents-panel-empty",
                        tr!("No agents running"),
                    )),
            )
            .into_any_element();
    }
    let headings = model.agents_panel_headings();
    let switching = model.switching_agent_tab(entries);
    for (index, entry) in entries.iter().enumerate() {
        if let Entry::Agent(agent) = entry
            && headings
            && starts_project_group(entries, index)
        {
            let state = RowState {
                follows_pointer: focused,
                ..RowState::default()
            };
            list = list.child(group_heading(agent.project, None, state, model, cx));
        }
        if let Entry::Group { project, counts } = entry {
            list = list.child(group_heading(
                *project,
                Some(counts),
                state(entry),
                model,
                cx,
            ));
            continue;
        }
        let background = matches!(entry, Entry::Agent(agent)
            if in_background(agent, switching.as_ref()));
        list = list.child(entry_row(entry, state(entry), background, model, cx));
    }
    let scroll_reveal = model.agents_panel.scroll_reveal.clone();
    Stack::new(&model.style())
        .direction(Direction::Column)
        .relative()
        .flexible()
        .min_height(Length::ZERO)
        .on_scroll(move |scroll, _, _| scroll_reveal.expect_wheel(scroll))
        .child(list)
        .child(scrollbar(model, cx))
        .into_any_element()
}

fn header_buttons(detached: bool, model: &AppModel, cx: &mut Context<AppModel>) -> [AnyElement; 3] {
    let button = |id: &'static str, icon: Icon, tooltip: SharedString| {
        grouped_list::action(&model.style(), id, tooltip, icon, ActionState::default())
    };
    let right = model.appearance.agents_panel_dock == AgentsPanelDock::Right;
    let move_dock = button(
        "agents-panel-move",
        if right {
            Icon::Sidebar
        } else {
            Icon::PanelRight
        },
        if right {
            tr!("Move to Left Sidebar")
        } else {
            tr!("Move to Right")
        },
    )
    .on_accessible_click(cx.listener(move |model, _, window, cx| {
        cx.stop_propagation();
        model.set_agents_panel_dock(
            if right {
                AgentsPanelDock::Left
            } else {
                AgentsPanelDock::Right
            },
            window,
            cx,
        );
    }));
    let dock = button(
        if detached {
            "agents-panel-reattach"
        } else {
            "agents-panel-detach"
        },
        if detached {
            if right {
                Icon::PanelRight
            } else {
                Icon::Sidebar
            }
        } else {
            Icon::External
        },
        if detached {
            if right {
                tr!("Reattach to Right Panel")
            } else {
                tr!("Reattach to Sidebar")
            }
        } else {
            tr!("Detach")
        },
    )
    .on_accessible_click(cx.listener(move |model, _, window, cx| {
        cx.stop_propagation();
        model.set_agents_panel_detached(!detached, window, cx);
    }));
    let close = button("agents-panel-hide", Icon::X, tr!("Hide")).on_accessible_click(cx.listener(
        |model, _, window, cx| {
            cx.stop_propagation();
            model.hide_agents_panel(window, cx);
        },
    ));
    [
        ("agents-panel-move", move_dock),
        ("agents-panel-dock", dock),
        ("agents-panel-hide", close),
    ]
    .map(|(id, button)| {
        Stack::block(&model.style())
            .test_selector(move || id.into())
            .child(button)
            .into_any_element()
    })
}

fn inset(placement: Placement, model: &AppModel) -> runtime::Pixels {
    if placement == Placement::Docked {
        px(0.0)
    } else {
        model.metrics.spacing3()
    }
}

fn header(
    placement: Placement,
    agents: &[RunningAgent],
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let count = |status| agents.iter().filter(|agent| agent.status == status).count();
    let summary = [
        (
            AgentStatus::Blocked,
            tr!("%lld need input", count(AgentStatus::Blocked)),
        ),
        (
            AgentStatus::Working,
            tr!("%lld working", count(AgentStatus::Working)),
        ),
    ]
    .into_iter()
    .filter(|(status, _)| count(*status) > 0)
    .map(|(_, label)| label.to_string())
    .collect::<Vec<_>>()
    .join(" · ");
    let detached = placement == Placement::Floating;
    let trailing = if placement == Placement::Docked {
        m.spacing2()
    } else {
        inset(placement, model)
    };
    Stack::new(&model.style())
        .align(Align::Center)
        .id("agents-panel-header")
        .test_selector(|| "agents-panel-header".into())
        .fixed()
        .gap(Space::S2)
        .padding_on(
            Sides::LEFT,
            Space::px(f32::from(inset(placement, model) + m.spacing4())),
        )
        .padding_on(Sides::RIGHT, Space::px(f32::from(trailing)))
        .height(m.control_large())
        .when(detached, |header| {
            header.cursor(runtime::CursorStyle::OpenHand).on_press(
                MouseButton::Left,
                cx.listener(|model, event: &PressInfo, window, cx| {
                    model.begin_agents_panel_drag(None, event.position, window, cx);
                    model.focus_agents_panel(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                }),
            )
        })
        .child(
            Stack::block(&model.style())
                .test_selector(|| "agents-panel-name".into())
                .fixed()
                .text_style(TextStyle::FOOTNOTE.weight(FontWeight::SEMIBOLD))
                .text_paint(Paint::FgMuted)
                .child(tr!("Agents")),
        )
        .child(
            Stack::block(&model.style())
                .flexible()
                .min_width(Length::ZERO)
                .truncate()
                .text_style(TextStyle::FOOTNOTE)
                .text_paint(Paint::FgMuted)
                .when(!summary.is_empty(), |text| {
                    text.child(accessibility::label("agents-panel-summary", summary))
                }),
        )
        .child(
            Stack::new(&model.style())
                .fixed()
                .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .children(header_buttons(detached, model, cx)),
        )
        .into_any_element()
}

fn body(
    placement: Placement,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> Stack<Identified> {
    let agents = model.running_agents();
    let entries = model.agents_panel_entries_from(agents.clone());
    let owner = cx.weak_entity();
    Stack::new(&model.style())
        .direction(Direction::Column)
        .id("agents-panel")
        .role(Role::Group)
        .accessibility_id("agents-panel")
        .label(tr!("Agents"))
        .test_selector(|| "agents-panel".into())
        .track_focus(&model.agents_panel.focus)
        .key_context(muxy_ui::picker::KEY_CONTEXT)
        .on_press(
            MouseButton::Left,
            cx.listener(|model, _, window, cx| {
                model
                    .focus_owner
                    .place(&model.agents_panel.focus, window, cx);
                cx.notify();
            }),
        )
        .on_action(cx.listener(|model, _: &SelectNext, _, cx| {
            model.move_agents_selection(1, cx);
        }))
        .on_action(cx.listener(|model, _: &SelectPrevious, _, cx| {
            model.move_agents_selection(-1, cx);
        }))
        .on_action(cx.listener(|model, _: &ShiftTabPressed, _, cx| {
            model.move_agents_selection(-1, cx);
        }))
        .on_action(cx.listener(|model, _: &Confirm, window, cx| {
            model.open_agents_selection(window, cx);
        }))
        .on_action(cx.listener(move |model, _: &Dismiss, window, cx| {
            if placement == Placement::Popup {
                model.close_agents_popup(window, cx);
            } else {
                model.focus_active(window, cx);
                cx.notify();
            }
        }))
        .relative()
        .min_height(Length::ZERO)
        .child(header(placement, &agents, model, cx))
        .child(rows(&entries, inset(placement, model), model, cx, window))
        .track_drag(
            move |cx| {
                owner
                    .upgrade()
                    .is_some_and(|model| model.read(cx).agents_panel.drag.is_some())
            },
            cx.listener(|model, at, window, cx| model.move_agents_panel_drag(*at, window, cx)),
            cx.listener(|model, (), _, cx| model.finish_agents_panel_drag(cx)),
        )
}

pub(crate) fn right_panel_content(
    content: AnyElement,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    if model.agents_panel_placement() != Placement::Right || !model.agents_panel_shown() {
        return content;
    }
    let m = model.metrics;
    let scale = m.multiplier();
    let maximum = f32::from(window.viewport_size().width)
        - model.sidebar_width()
        - super::rail::width(model)
        - 100.0;
    let placement = AppModel::agents_right_placement();
    let sizing = PanelSizing::new(
        &placement,
        model.appearance.agents_panel_right_width.unwrap_or(320.0) * scale,
        PanelSizeBounds::new(
            f32::from(m.scaled(MIN_WIDTH)),
            maximum.min(f32::from(m.scaled(800.0))),
        ),
        model.agents_panel.resize.clone(),
    );
    let owner = cx.weak_entity();
    let frame = PanelFrame::new(
        placement,
        sizing,
        Stack::block(&model.style()),
        body(Placement::Right, model, window, cx).flexible(),
        move |width, _, cx| {
            let _ = owner.update(cx, |model, cx| {
                model.appearance.agents_panel_right_width = Some(width / scale);
                if !model.agents_panel.resize.is_active()
                    && model.appearance.agents_panel_right_width
                        != model.settings.appearance.agents_panel_right_width
                {
                    model.save_appearance(cx);
                }
                cx.notify();
            });
        },
        PanelStyle::new(model.theme.clone(), m),
    )
    .grip(model.webview_grip(None, runtime::CursorStyle::ResizeLeftRight));
    Stack::new(&model.style())
        .test_selector(|| "agents-panel-right".into())
        .fill()
        .min_width(Length::ZERO)
        .min_height(Length::ZERO)
        .child(
            Stack::block(&model.style())
                .flexible()
                .min_width(Length::ZERO)
                .min_height(Length::ZERO)
                .clip(true)
                .child(content),
        )
        .child(frame)
        .into_any_element()
}

pub(crate) fn docked(
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    if model.agents_panel_placement() != Placement::Docked || !model.agents_panel_enabled() {
        return None;
    }
    let m = model.metrics;
    let height = model
        .appearance
        .agents_panel_docked_height
        .filter(|height| height.is_finite())
        .map(|height| model.clamp_docked_height(height, window.viewport_size()));
    let measured = model.agents_panel.docked_height.clone();
    let start = measured.clone();
    let background = model.sidebar_background();
    let separator = Color::from(contrasting_foreground(background.into())).opacity(0.08);
    let panel = Stack::new(&model.style())
        .direction(Direction::Column)
        .relative()
        .fixed()
        .margin(Sides::HORIZONTAL, Space::S3)
        .margin(Sides::BOTTOM, Space::S3)
        .map(|panel| match height {
            Some(height) => panel.height(Length::scaled(height)),
            None => panel.max_height(Length::scaled(DOCKED_MAX_HEIGHT)),
        })
        .child(muxy_ui::Measure::new(&model.style(), move |bounds| {
            measured.set(bounds.size.height);
        }))
        .child(body(Placement::Docked, model, window, cx).flexible())
        .child(
            Stack::block(&model.style())
                .id("agents-panel-docked-resize")
                .test_selector(|| "agents-panel-docked-resize".into())
                .absolute()
                .top(-m.scaled(RESIZE_EDGE / 2.0))
                .left(-m.spacing3())
                .right(-m.spacing3())
                .height(Length::scaled(RESIZE_EDGE))
                .cursor(runtime::CursorStyle::ResizeUpDown)
                .on_press(
                    MouseButton::Left,
                    cx.listener(move |model, event: &PressInfo, window, cx| {
                        model.begin_agents_panel_docked_drag(event.position.y, start.get(), cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }),
                ),
        );
    Some(
        Stack::block(&model.style())
            .fixed()
            .background(background)
            .border_width(Sides::TOP, BorderWidth::Hairline)
            .border_paint(separator)
            .child(panel)
            .into_any_element(),
    )
}

fn scrollbar(model: &AppModel, cx: &mut Context<AppModel>) -> Stack<Identified> {
    use muxy_ui::scrollbar::{ScrollGrab, Scrollbar};

    Scrollbar::new(
        &model.style(),
        "agents-panel-scrollbar",
        &model.agents_panel.scroll,
    )
    .while_scrolling(&model.agents_panel.scroll_reveal)
    .on_grab(cx.listener(|model, grab: &ScrollGrab, _, cx| {
        model.begin_agents_panel_scroll_drag(grab.pointer, grab.ratio, cx);
    }))
    .test_selector(|| "agents-panel-scrollbar".into())
    .absolute()
    .top(Length::ZERO)
    .bottom(Space::S2)
    .right(Length::scaled(2.0))
}

pub(crate) fn collapsed_button(model: &AppModel, cx: &mut Context<AppModel>) -> Option<AnyElement> {
    const ID: &str = "agents-panel-button";
    let open = matches!(model.overlay, Some(super::overlays::Overlay::Agents));
    if model.agents_panel_placement() != Placement::Popup || !(open || model.agents_panel_enabled())
    {
        return None;
    }
    let style = &model.style();
    let state = State::open(open);
    let urgent = model.collapsed_agents_status();
    Some(
        navigation::tile(
            style,
            ID,
            tr!("Agents"),
            super::sidebar::collapsed_item_size(model),
            state,
        )
        .expanded(open)
        .margin(Sides::HORIZONTAL, Length::auto())
        .margin(Sides::BOTTOM, Space::S2)
        .when(!open, |button| {
            button.tooltip(model.tooltip(tr!("Agents"), ShortcutId::ToggleAgentsPanel))
        })
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_accessible_click(cx.listener(|model, _, window, cx| {
            if matches!(model.overlay, Some(super::overlays::Overlay::Agents)) {
                model.close_agents_popup(window, cx);
            } else {
                model.toggle_agents_panel(window, cx);
            }
        }))
        .child(navigation::tile_glyph(
            style,
            ID,
            Icon::TerminalStack,
            model.metrics.font_body(),
            state,
        ))
        .children(urgent.map(|status| {
            let mark = match agent_mark(status) {
                Some(mark) => badge_mark(style, mark).into_any_element(),
                None => super::tab_activity::spinner(
                    "agents-panel-button-spinner",
                    model.metrics.scaled(STATE_MARK_SIZE),
                    model,
                ),
            };
            Stack::block(style)
                .test_selector(|| "agents-panel-button-mark".into())
                .absolute()
                .top(Length::scaled(3.5))
                .right(Length::scaled(3.5))
                .child(mark)
        }))
        .into_any_element(),
    )
}

pub(crate) struct AgentsPopup;

impl OverlayView for AgentsPopup {
    fn render(
        &self,
        mark: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement {
        popup(mark, model, window, cx)
    }

    fn marks_bounds(&self, _: &AppModel) -> bool {
        true
    }
}

fn popup(
    mark: Option<Mark>,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let bottom = if model.appearance.status_bar_visible {
        m.scaled(36.0)
    } else {
        m.spacing4()
    };
    Stack::new(&model.style())
        .direction(Direction::Column)
        .absolute()
        .left(px(model.sidebar_width()) + m.spacing4())
        .bottom(bottom)
        .width(Length::scaled(POPUP_WIDTH))
        .max_height(Length::scaled(POPUP_MAX_HEIGHT))
        .floating_card()
        .occlude(true)
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(body(Placement::Popup, model, window, cx).flexible())
        .children(mark.map(|mark| mark.of_except(model, model.agents_panel.owner.entity_id())))
        .into_any_element()
}

fn resize_handle(
    id: &'static str,
    axes: [bool; 2],
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    Stack::block(&model.style())
        .id(id)
        .test_selector(move || id.into())
        .absolute()
        .map(|handle| match axes {
            [true, false] => handle
                .top(Length::ZERO)
                .bottom(Length::scaled(RESIZE_GRIP))
                .right(Length::ZERO)
                .width(Length::scaled(RESIZE_EDGE))
                .cursor(runtime::CursorStyle::ResizeLeftRight),
            [false, true] => handle
                .left(Length::ZERO)
                .right(Length::scaled(RESIZE_GRIP))
                .bottom(Length::ZERO)
                .height(Length::scaled(RESIZE_EDGE))
                .cursor(runtime::CursorStyle::ResizeUpDown),
            _ => handle
                .right(Length::ZERO)
                .bottom(Length::ZERO)
                .size(Length::scaled(RESIZE_GRIP))
                .cursor(runtime::CursorStyle::ResizeUpLeftDownRight),
        })
        .on_press(
            MouseButton::Left,
            cx.listener(move |model, event: &PressInfo, window, cx| {
                model.begin_agents_panel_drag(Some(axes), event.position, window, cx);
                window.prevent_default();
                cx.stop_propagation();
            }),
        )
        .into_any_element()
}

pub(crate) fn floating(
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    if model.agents_panel_placement() != Placement::Floating || !model.agents_panel_enabled() {
        return None;
    }
    let m = model.metrics;
    let [x, y, width, height] = model.agents_panel_frame(window.viewport_size());
    let panel = Stack::new(&model.style())
        .direction(Direction::Column)
        .absolute()
        .left(Length::scaled(x))
        .top(Length::scaled(y))
        .width(m.scaled(width.max(MIN_WIDTH)))
        .height(m.scaled(height.max(MIN_HEIGHT)))
        .floating_card()
        .occlude(true)
        .on_press_capture(cx.listener(|model, _, _, cx| {
            model.raise_floating(&muxy_ui::panel::PanelId::new(PANEL), cx);
        }))
        .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(body(Placement::Floating, model, window, cx).flexible())
        .child(resize_handle(
            "agents-panel-resize-right",
            [true, false],
            model,
            cx,
        ))
        .child(resize_handle(
            "agents-panel-resize-bottom",
            [false, true],
            model,
            cx,
        ))
        .child(resize_handle(
            "agents-panel-resize",
            [true, true],
            model,
            cx,
        ))
        .child(model.webview_occlusion_except(Some(model.agents_panel.owner.entity_id())));
    Some(panel.into_any_element())
}

fn group_heading(
    project: muxy_app_core::ProjectId,
    collapsed: Option<&[usize; 4]>,
    state: RowState,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let key = crate::model::agents_panel::EntryKey::Group(project);
    grouped_list::heading(
        &model.style(),
        format!("agents-panel-heading-{project}"),
        model.agents_location(project),
        collapsed.map(|counts| status_counts(key, counts, model)),
        collapsed.is_none(),
        state,
    )
    .when_some(collapsed.map(counts_description), |row, description| {
        row.description(description)
    })
    .selected(state.current)
    .when(state.follows_pointer && collapsed.is_some(), |row| {
        row.on_pointer_move(
            cx.listener(move |model, _, _, cx| model.highlight_agents_entry(key, cx)),
        )
    })
    .on_accessible_click(cx.listener(move |model, _, window, cx| {
        model.press_agents_group(project, window, cx);
    }))
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::counts_description;

    #[test]
    fn a_worktree_reads_only_the_statuses_it_has() {
        assert_eq!(counts_description(&[2, 0, 0, 1]), "2 Needs input, 1 Idle");
        assert_eq!(counts_description(&[0, 0, 0, 0]), "");
    }
}
