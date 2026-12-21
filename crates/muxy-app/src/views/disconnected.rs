use muxy_protocol::ExitReason;
use muxy_ui::runtime::Context;
use muxy_ui::{Align, Paint, Space, Stack, TextStyle};

use super::terminal::pane::PaneState;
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
    if !matches!(state, PaneState::Exited { .. }) {
        return None;
    }
    let text = label(state)?;
    Some(
        Stack::new(&model.style())
            .align(Align::Center)
            .gap(Space::S4)
            .text_paint(Paint::FgMuted)
            .text_style(TextStyle::FOOTNOTE)
            .child(text),
    )
}
