use muxy_ui::runtime::{
    AnyElement, Context, FluentBuilder, Focusable, FontWeight, IntoElement, Role, SharedString,
};
use muxy_ui::{Align, Cursor, Direction, Length, Paint, Radius, Sides, Space, Stack, TextStyle};

use super::{AppModel, provider_icon};
use crate::l10n::tr;
use crate::model::agent_sessions::{Entry, Recency};
use muxy_app_core::agent_sessions::Session;

pub(super) fn list(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    let owner = cx.weak_entity();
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
                        .scrollbar(&model.agent_sessions.list.scrollbar, model.theme.fg_dim),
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
    Stack::block(&model.style())
        .padding_on(Sides::HORIZONTAL, Space::S2)
        .padding_on(Sides::TOP, Space::S3)
        .padding_on(Sides::BOTTOM, Space::S1)
        .child(
            Stack::block(&model.style())
                .id(id)
                .role(Role::Label)
                .value_only(label.clone())
                .padding_on(Sides::HORIZONTAL, Space::S3)
                .text_style(TextStyle::MICRO.weight(FontWeight::BOLD))
                .text_paint(Paint::FgDim)
                .child(label.to_uppercase()),
        )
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
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let m = model.metrics;
    let theme = &model.theme;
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
        theme,
    );
    Stack::block(&model.style())
        .padding_on(Sides::HORIZONTAL, Space::S2)
        .padding_on(Sides::BOTTOM, Space::scaled(1.0))
        .child(
            Stack::new(&model.style())
                .align(Align::Center)
                .id(("agent-session", index))
                .role(Role::TreeItem)
                .label(title.clone())
                .description(format!("{} · {}", session.provider.name(), age(&session)))
                .selected(selected)
                .test_selector(move || format!("agent-session-{index}"))
                .gap(Space::S3)
                .padding_on(Sides::HORIZONTAL, Space::S3)
                .padding_on(Sides::VERTICAL, Space::S2)
                .width(Length::FULL)
                .min_width(Length::ZERO)
                .radius(Radius::MD)
                .cursor(Cursor::PointingHand)
                .when(selected, |row| row.background(Paint::Hover))
                .hover(|row| row.background(Paint::Hover))
                .tooltip_view(tooltip)
                .child(Stack::block(&model.style()).fixed().child(provider_icon(
                    session.provider,
                    m.icon_sm(),
                    model,
                )))
                .child(
                    Stack::new(&model.style())
                        .direction(Direction::Column)
                        .flexible()
                        .min_width(Length::ZERO)
                        .child(
                            Stack::block(&model.style())
                                .test_selector(move || format!("agent-session-title-{index}"))
                                .ellipsis()
                                .line_clamp(1)
                                .text_style(TextStyle::BODY)
                                .text_paint(Paint::Fg)
                                .child(title),
                        )
                        .child(
                            Stack::block(&model.style())
                                .ellipsis()
                                .line_clamp(1)
                                .text_style(TextStyle::FOOTNOTE)
                                .text_paint(Paint::FgMuted)
                                .child(format!("{} · {}", session.provider.name(), age(&session))),
                        ),
                )
                .on_click(
                    cx.listener(move |model, _, _, cx| model.resume_agent_session(&session, cx)),
                ),
        )
        .into_any_element()
}
