use muxy_app_core::{PaneId, ServerId};
use muxy_client::ClientError;
use muxy_protocol::{ForegroundProcess, SessionId, Size};
use muxy_ui::runtime::Context;

use super::AppModel;
use super::quick_terminal::QuickClose;
use crate::boot::{CloseCheckId, Work, missing_session};
use crate::l10n::tr;
use crate::views::terminal::pane::PaneState;

pub(super) enum CloseCheck {
    Running(String),
    Safe,
    Asked(CloseCheckId),
    Unsent,
}

impl AppModel {
    pub(super) fn check_close(
        &mut self,
        server: ServerId,
        pane: PaneId,
        session: SessionId,
        cx: &mut Context<Self>,
    ) -> CloseCheck {
        if self.ready(server) && !self.pane_retained(pane) {
            let size = self
                .terminal(&pane)
                .and_then(|pane| pane.view.read(cx).viewport())
                .unwrap_or(Size { cols: 80, rows: 24 });
            let check = CloseCheckId::new();
            return if self.send(
                server,
                Work::CheckClose {
                    check,
                    session,
                    size,
                },
                cx,
            ) {
                CloseCheck::Asked(check)
            } else {
                CloseCheck::Unsent
            };
        }
        let running = self.terminal(&pane).and_then(|pane| {
            let view = pane.view.read(cx);
            (view.channel().is_some() && view.state == PaneState::Live)
                .then(|| running_program(view.process.as_ref()))
                .flatten()
        });
        running.map_or(CloseCheck::Safe, CloseCheck::Running)
    }

    pub(super) fn receive_close_checked(
        &mut self,
        check: CloseCheckId,
        session: SessionId,
        result: Result<Option<ForegroundProcess>, ClientError>,
        cx: &mut Context<Self>,
    ) {
        let running = match result {
            Ok(process) => Ok(running_program(process.as_ref())),
            Err(error) if missing_session(&error) => Ok(None),
            Err(error) => {
                Err(tr!("Could not check the running process: %@", error.to_string()).to_string())
            }
        };
        if self.quick.closing == Some(QuickClose::Checking(check)) {
            self.receive_quick_close_checked(running, cx);
        } else if self.pending_close == Some(check) {
            self.receive_tab_close_checked(session, running, cx);
        }
    }
}

fn running_program(process: Option<&ForegroundProcess>) -> Option<String> {
    process
        .filter(|process| !process.is_shell)
        .map(|process| process.name.trim().to_owned())
}
