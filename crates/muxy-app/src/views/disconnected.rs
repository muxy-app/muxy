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
            unavailable: true, ..
        } => Some(tr!("Session exited · Saved output unavailable").to_string()),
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

pub(crate) fn status(model: &AppModel, cx: &mut Context<AppModel>) -> Option<Stack> {
    let state = model.status(cx);
    let PaneState::Exited {
        reason,
        unavailable,
    } = state
    else {
        return None;
    };
    let kind = match reason {
        _ if unavailable => Some(ToastKind::Warning),
        Some(ExitReason::Signaled(_)) => Some(ToastKind::Warning),
        Some(ExitReason::Exited(code)) if code != 0 => Some(ToastKind::Error),
        _ => None,
    };
    Some(compact_status(&model.style(), label(state)?, kind))
}

const LINE_HEIGHT: Length = Length::relative(1.2);

pub(crate) struct Offline {
    id: String,
    server: String,
    connecting: bool,
    strip: Option<Strip>,
}

#[derive(Clone, Copy)]
enum Strip {
    Top,
    Bottom,
}

impl Offline {
    pub(crate) fn of(
        id: &impl ToString,
        pane: &TerminalPane,
        server: String,
        local: bool,
    ) -> Option<Self> {
        let connecting = match pane.state {
            PaneState::Connecting => true,
            PaneState::Disconnected => false,
            PaneState::Live | PaneState::Exited { .. } => return None,
        };
        let strip = pane.displayed_grid().map(|screen| {
            let rows = pane.viewport().unwrap_or(screen.size).rows;
            if pane.find.is_some() || screen.cursor.row < rows / 2 {
                Strip::Bottom
            } else {
                Strip::Top
            }
        });
        if connecting && local && strip.is_none() {
            return None;
        }
        Some(Self {
            id: id.to_string(),
            server,
            connecting,
            strip,
        })
    }

    pub(crate) fn render(
        self,
        style: &Style,
        connect: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
    ) -> Stack {
        let Self {
            id,
            server,
            connecting,
            strip,
        } = self;
        let title = if connecting {
            tr!("Connecting to %@…", &server)
        } else {
            tr!("%@ is disconnected", &server)
        };
        let title =
            accessibility::label(SharedString::from(format!("pane-offline-text-{id}")), title);
        let button = (!connecting).then(|| {
            let selector = format!("pane-connect-{id}");
            let name = tr!("Connect");
            let button = Button::new(style, format!("settings-button-pane-connect-{id}"), &name);
            let button = if strip.is_some() {
                button.size(ControlSize::Small)
            } else {
                button
            };
            Stack::block(style)
                .fixed()
                .test_selector(move || selector.clone())
                .child(button.on_activate(connect))
        });
        let detail_id = SharedString::from(format!("pane-offline-detail-{id}"));
        let notice = Stack::new(style)
            .test_selector(move || format!("pane-offline-{id}"))
            .absolute()
            .align(Align::Center)
            .text_style(TextStyle::BODY.line_height(LINE_HEIGHT));
        if let Some(strip) = strip {
            let detail = accessibility::label(detail_id, tr!("What you type isn't sent"));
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
                    Icon::Alert,
                    style.metrics.icon_md(),
                    style.theme.readable(style.theme.warning),
                )))
                .child(
                    Stack::new(style)
                        .direction(Direction::Column)
                        .flexible()
                        .min_width(Length::ZERO)
                        .child(Stack::block(style).text_paint(Paint::Fg).child(title))
                        .child(
                            Stack::block(style)
                                .text_style(TextStyle::FOOTNOTE.line_height(LINE_HEIGHT))
                                .text_paint(Paint::FgMuted)
                                .child(detail),
                        ),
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
