use muxy_protocol::ExitReason;
use muxy_ui::Stack;
use muxy_ui::runtime::Context;
use muxy_ui::toast::{ToastKind, compact_status};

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
