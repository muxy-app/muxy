use muxy_protocol::ExitReason;
use muxy_ui::components::IconGlyph;
use muxy_ui::controls::{Button, ControlSize};
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{App, Context, SharedString, Window};
use muxy_ui::toast::{ToastKind, compact_status};
use muxy_ui::{
    Align, BorderWidth, ClickInfo, Direction, Justify, Length, Paint, Sides, Space, Stack, Style,
    TextStyle, accessibility,
};

use super::terminal::pane::{PaneState, TerminalPane};
use crate::l10n::tr;
use crate::model::AppModel;

pub(crate) fn label(state: PaneState) -> Option<String> {
    match state {
        PaneState::Live => None,
        PaneState::Connecting => Some(tr!("Connecting…").to_string()),
        PaneState::Disconnected => Some(tr!("Disconnected").to_string()),
        PaneState::Exited {
            reason,
            unavailable: true,
        } => Some(
            match reason {
                Some(ExitReason::Exited(code)) => {
                    tr!(
                        "Session exited · Exit code %lld · Saved output unavailable",
                        code
                    )
                }
                Some(ExitReason::Signaled(signal)) => {
                    tr!(
                        "Session exited · Signal %lld · Saved output unavailable",
                        signal
                    )
                }
                _ => tr!("Session exited · Saved output unavailable"),
            }
            .to_string(),
        ),
        PaneState::Exited { reason, .. } => Some(
            match reason {
                Some(ExitReason::Exited(code)) => tr!("Session exited · Exit code %lld", code),
                Some(ExitReason::Signaled(signal)) => {
                    tr!("Session exited · Signal %lld", signal)
                }
                Some(
                    ExitReason::Ended | ExitReason::ServerStopped | ExitReason::Unrecognized(_),
                )
                | None => tr!("Session exited"),
            }
            .to_string(),
        ),
    }
}

fn severity(state: PaneState) -> Option<ToastKind> {
    let PaneState::Exited {
        reason,
        unavailable,
    } = state
    else {
        return None;
    };
    match reason {
        _ if unavailable => Some(ToastKind::Warning),
        Some(ExitReason::Signaled(_)) => Some(ToastKind::Warning),
        Some(ExitReason::Exited(code)) if code != 0 => Some(ToastKind::Error),
        _ => None,
    }
}

pub(crate) fn status(model: &AppModel, cx: &mut Context<AppModel>) -> Option<Stack> {
    let state = model.status(cx);
    if !matches!(state, PaneState::Exited { .. }) {
        return None;
    }
    Some(compact_status(
        &model.style(),
        label(state)?,
        severity(state),
    ))
}

const LINE_HEIGHT: Length = Length::relative(1.2);
const STRIP_ROWS: u16 = 4;

fn clear_below(cursor: u16, rows: u16) -> bool {
    cursor.saturating_add(STRIP_ROWS) < rows
}

pub(crate) struct PaneNotice {
    id: String,
    subject: Subject,
    strip: Option<Strip>,
}

enum Subject {
    Connecting(String),
    Disconnected(String),
    Exited {
        title: String,
        severity: Option<ToastKind>,
    },
}

#[derive(Clone, Copy)]
enum Strip {
    Top,
    Bottom,
}

impl PaneNotice {
    pub(crate) fn of(
        id: &impl ToString,
        pane: &TerminalPane,
        server: String,
        local: bool,
    ) -> Option<Self> {
        let subject = match pane.state {
            PaneState::Connecting => Subject::Connecting(server),
            PaneState::Disconnected => Subject::Disconnected(server),
            PaneState::Exited { .. } => Subject::Exited {
                title: label(pane.state)?,
                severity: severity(pane.state),
            },
            PaneState::Live => return None,
        };
        let strip = pane.displayed_grid().map(|screen| {
            let rows = pane.viewport().unwrap_or(screen.size).rows;
            if pane.find.is_some() || pane.scrolled_to_top || clear_below(screen.cursor.row, rows) {
                Strip::Bottom
            } else {
                Strip::Top
            }
        });
        if matches!(subject, Subject::Connecting(_)) && local && strip.is_none() {
            return None;
        }
        Some(Self {
            id: id.to_string(),
            subject,
            strip,
        })
    }

    pub(crate) fn closes(&self) -> bool {
        matches!(self.subject, Subject::Exited { .. })
    }

    pub(crate) fn render(
        self,
        style: &Style,
        act: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
    ) -> Stack {
        let Self { id, subject, strip } = self;
        let warning = (Icon::Alert, style.theme.warning);
        let (name, title, detail, action, (icon, accent)) = match subject {
            Subject::Connecting(server) => (
                "offline",
                tr!("Connecting to %@…", &server),
                Some(tr!("What you type isn't sent")),
                None,
                warning,
            ),
            Subject::Disconnected(server) => (
                "offline",
                tr!("%@ is disconnected", &server),
                Some(tr!("What you type isn't sent")),
                Some(("connect", tr!("Connect"))),
                warning,
            ),
            Subject::Exited { title, severity } => (
                "ended",
                title.into(),
                None,
                Some(("close", tr!("Close"))),
                severity.map_or(warning, |kind| kind.accent(&style.theme)),
            ),
        };
        let title =
            accessibility::label(SharedString::from(format!("pane-{name}-text-{id}")), title);
        let button = action.map(|(verb, label)| {
            let selector = format!("pane-{verb}-{id}");
            let button = Button::new(style, format!("settings-button-pane-{verb}-{id}"), &label);
            let button = if strip.is_some() {
                button.size(ControlSize::Small)
            } else {
                button
            };
            Stack::block(style)
                .fixed()
                .test_selector(move || selector.clone())
                .child(button.on_activate(act))
        });
        let detail_id = SharedString::from(format!("pane-{name}-detail-{id}"));
        let notice = Stack::new(style)
            .test_selector(move || format!("pane-{name}-{id}"))
            .absolute()
            .align(Align::Center)
            .text_style(TextStyle::BODY.line_height(LINE_HEIGHT));
        if let Some(strip) = strip {
            let detail = detail.map(|detail| {
                Stack::block(style)
                    .text_style(TextStyle::FOOTNOTE.line_height(LINE_HEIGHT))
                    .text_paint(Paint::FgMuted)
                    .child(accessibility::label(detail_id, detail))
            });
            let (notice, edge) = match strip {
                Strip::Top => (notice.top(Length::ZERO), Sides::BOTTOM),
                Strip::Bottom => (notice.bottom(Length::ZERO), Sides::TOP),
            };
            notice
                .occlude(true)
                .inset(Sides::HORIZONTAL, Length::ZERO)
                .gap(Space::S4)
                .padding_on(Sides::VERTICAL, Space::S3)
                .padding_on(Sides::HORIZONTAL, Space::S5)
                .background(Paint::Raised)
                .border_width(edge, BorderWidth::Hairline)
                .border_paint(Paint::Border)
                .child(Stack::block(style).fixed().child(IconGlyph::new(
                    icon,
                    style.metrics.icon_md(),
                    style.theme.readable(accent),
                )))
                .child(
                    Stack::new(style)
                        .direction(Direction::Column)
                        .flexible()
                        .min_width(Length::ZERO)
                        .child(Stack::block(style).text_paint(Paint::Fg).child(title))
                        .children(detail),
                )
                .children(button)
        } else {
            notice
                .direction(Direction::Column)
                .inset(Sides::ALL, Length::ZERO)
                .justify(Justify::Center)
                .gap(Space::S4)
                .text_paint(Paint::FgMuted)
                .child(title)
                .children(button)
        }
    }
}
