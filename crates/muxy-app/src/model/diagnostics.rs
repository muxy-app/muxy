use muxy_ui::runtime::{self, Context};
use muxy_ui::task::every;

use super::AppModel;
use crate::diagnostics::event;
use crate::views::terminal::pane::TerminalPane;

impl AppModel {
    pub(super) fn start_diagnostics(cx: &mut Context<Self>) {
        if !crate::diagnostics::enabled() {
            return;
        }
        every(cx, std::time::Duration::from_secs(2), |model, cx| {
            model.trace_state(cx);
        })
        .detach();
    }

    fn trace_state(&self, cx: &runtime::App) {
        event(
            "model.state",
            format_args!(
                "quitting={:?} project={:?} tab={:?} active={:?} pending={:?} replacing={} panels={}",
                self.quitting,
                self.state.current_project_id(),
                self.active_tab(),
                self.active_pane(),
                self.pending,
                self.updates.replacing(),
                self.webviews.panels.len(),
            ),
        );
        for (server, runtime) in self.servers.iter() {
            event(
                "server.state",
                format_args!(
                    "server={server} generation={} connection={:?} discarding={} intents={} restore={}",
                    runtime.generation,
                    runtime.connection,
                    runtime.discarding.len(),
                    self.state.project_intents(server).len(),
                    runtime.catalog.restore.is_some(),
                ),
            );
        }
        for id in self.attached_panes() {
            let pane = self.terminal(&id).map(|pane| pane.view.read(cx));
            event(
                "terminal.state",
                format_args!(
                    "pane={id} view={} channel={:?} grid={} viewport={:?} geometry={:?} retained={}",
                    pane.is_some(),
                    pane.and_then(TerminalPane::channel),
                    pane.is_some_and(|pane| pane.grid.is_some()),
                    pane.and_then(TerminalPane::viewport),
                    pane.and_then(|pane| pane.geometry),
                    self.pane_retained(id),
                ),
            );
        }
    }
}
