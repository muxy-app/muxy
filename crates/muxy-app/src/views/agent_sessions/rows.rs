use muxy_ui::grouped_list::{self, RowState};
use muxy_ui::runtime::{
    AnyElement, Context, FluentBuilder, Focusable, IntoElement, Role, SharedString,
};
use muxy_ui::{Length, Sides, Space, Stack};

use super::{AppModel, provider_icon};
use crate::l10n::tr;
use crate::model::agent_sessions::{Entry, Recency};
use muxy_app_core::agent_sessions::Session;

pub(super) fn list(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    let owner = cx.weak_entity();
    let scrollbar = model.agent_sessions.list.scrollbar.clone();
    let list = muxy_ui::VirtualList::new(
        &model.style(),
        &model.agent_sessions.list.state,
        move |index, is_focused, cx| {
            owner
                .update(cx, |model, cx| {
                    match model.agent_sessions.list.entries.get(index).cloned() {
                        Some(Entry::Section(recency)) => section(recency, model).into_any_element(),
                        Some(Entry::Session { index, key }) => {
                            let focused = model
                                .agent_sessions
                                .input
                                .as_ref()
                                .is_some_and(|input| is_focused(&input.focus_handle(cx)));
                            let selected = focused
                                && model.agent_sessions.list.selected.as_ref() == Some(&key);
                            row(
                                index,
                                model.agent_sessions.listing.sessions[index].clone(),
                                selected,
                                focused,
                                model,
                                cx,
                            )
                        }
                        None => muxy_ui::empty(),
                    }
                })
                .unwrap_or_else(|_| muxy_ui::empty())
        },
    )
    .fill();
    Stack::block(&model.style())
        .id("agent-sessions-rows")
        .role(Role::Tree)
        .label(tr!("Agent Sessions"))
        .relative()
        .fill()
        .on_scroll(move |scroll, _, _| scrollbar.expect_wheel(scroll))
        .child(list)
        .child(
            Stack::block(&model.style())
                .absolute()
                .top(Length::ZERO)
                .right(Length::ZERO)
                .bottom(Length::ZERO)
                .child(
                    model
                        .agent_sessions
                        .list
                        .state
                        .scrollbar(&model.agent_sessions.list.scrollbar, &model.style()),
                ),
        )
        .into_any_element()
}

fn section(recency: Recency, model: &AppModel) -> Stack {
    let (id, label) = match recency {
        Recency::Recent => ("agent-session-section-recent", tr!("Last 24 hours")),
        Recency::Week => ("agent-session-section-week", tr!("Previous 7 days")),
        Recency::Older => ("agent-session-section-older", tr!("Older sessions")),
    };
    grouped_list::section(&model.style(), id, label)
}

fn age(session: &Session) -> SharedString {
    age_label(session.modified.elapsed().unwrap_or_default().as_secs())
}

pub(crate) fn age_label(age: u64) -> SharedString {
    match age {
        0..60 => tr!("Just now"),
        60..3600 => tr!("%lldm ago", age / 60),
        3600..86_400 => tr!("%lldh ago", age / 3600),
        _ => tr!("%lldd ago", age / 86_400),
    }
}

fn row(
    index: usize,
    session: Session,
    selected: bool,
    focused: bool,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let title: SharedString = if session.title == session.id {
        tr!("Untitled session")
    } else {
        session.title.clone().into()
    };
    let tooltip = muxy_ui::components::tooltip(
        format!(
            "{title}\n{} · {}\n{}",
            session.provider.name(),
            session.id,
            tr!("Resume in a new terminal")
        ),
        &model.theme,
    );
    let style = &model.style();
    let detail = format!("{} · {}", session.provider.name(), age(&session));
    let state = RowState {
        current: selected,
        follows_pointer: focused,
        ..RowState::default()
    };
    let key = (session.provider, session.id.clone());
    Stack::block(style)
        .padding_on(Sides::HORIZONTAL, Space::S2)
        .padding_on(Sides::BOTTOM, Space::scaled(1.0))
        .child(
            grouped_list::row(style, ("agent-session", index), state)
                .label(title.clone())
                .description(detail.clone())
                .selected(selected)
                .test_selector(move || format!("agent-session-{index}"))
                .padding_on(Sides::HORIZONTAL, Space::S3)
                .padding_on(Sides::VERTICAL, Space::S2)
                .tooltip_view(tooltip)
                .when(focused, |row| {
                    row.on_pointer_move(cx.listener(move |model, _, _, cx| {
                        model.highlight_agent_session(&key, cx);
                    }))
                })
                .child(Stack::block(style).fixed().child(provider_icon(
                    session.provider,
                    model.metrics.icon_sm(),
                    model,
                )))
                .child(grouped_list::labels(
                    style,
                    grouped_list::title(style)
                        .test_selector(move || format!("agent-session-title-{index}"))
                        .child(title),
                    grouped_list::detail(style).child(detail),
                ))
                .on_click(
                    cx.listener(move |model, _, _, cx| model.resume_agent_session(&session, cx)),
                ),
        )
        .into_any_element()
}
