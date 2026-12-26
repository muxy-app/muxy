use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use muxy_app_core::store::Writer;
use muxy_app_core::{AppError, AppState, PaneId, ServerId};
use muxy_protocol::Size;
use muxy_ui::runtime::{Context, Task};

use super::{AppModel, Quitting};
use crate::l10n::tr;

#[derive(Default)]
pub(super) struct Saves {
    writer: Arc<Writer>,
    wanted: u64,
    saved: u64,
    failed: u64,
    on_disk: Option<AppState>,
    task: Option<Task<()>>,
    attaches: BTreeMap<PaneId, Size>,
    cleanups: BTreeSet<ServerId>,
}

impl Saves {
    fn unsaved(&self) -> bool {
        self.saved < self.wanted
    }

    fn waiting(&self) -> bool {
        !self.attaches.is_empty() || !self.cleanups.is_empty()
    }

    pub(super) fn on_disk(&self, holds: impl FnOnce(&AppState) -> bool) -> bool {
        self.on_disk.as_ref().is_some_and(holds)
    }

    pub(super) fn attach_later(&mut self, pane: PaneId, size: Size) {
        self.attaches.insert(pane, size);
    }

    pub(super) fn attach_sent(&mut self, pane: PaneId) {
        self.attaches.remove(&pane);
    }

    pub(super) fn clean_up_later(&mut self, server: ServerId) {
        self.cleanups.insert(server);
    }

    pub(super) fn write_last(&mut self, path: &std::path::Path, state: &AppState) {
        self.wanted += 1;
        let _ = self.writer.write(path, self.wanted, state);
    }
}

impl AppModel {
    pub(super) fn save(&mut self, cx: &mut Context<Self>) {
        self.deferred_save = None;
        self.saves.wanted += 1;
        if self.saves.task.is_some() {
            return;
        }
        self.saves.task = Some(cx.spawn(async move |model, cx| {
            while let Ok(Some((path, revision, state))) =
                model.update(cx, |model, _| model.next_save())
            {
                let Ok(writer) = model.read_with(cx, |model, _| model.saves.writer.clone()) else {
                    return;
                };
                let write = cx.background_executor().spawn(async move {
                    let result = writer.write(&path, revision, &state);
                    (state, result)
                });
                let (state, result) = write.await;
                let retry = model.update(cx, |model, cx| {
                    model.settle_save(revision, state, result, cx)
                });
                if !matches!(retry, Ok(true)) {
                    break;
                }
            }
            let _ = model.update(cx, |model, cx| {
                model.saves.task = None;
                model.resume_saved(cx);
            });
        }));
    }

    pub(super) fn save_now(&mut self, cx: &mut Context<Self>) -> bool {
        self.save_state_now(self.state.clone(), cx)
    }

    pub(super) fn save_state_now(&mut self, state: AppState, cx: &mut Context<Self>) -> bool {
        match self.write_now(state, cx) {
            Ok(()) => true,
            Err(error) => {
                self.save_failed(&error, cx);
                false
            }
        }
    }

    pub(super) fn write_now(
        &mut self,
        state: AppState,
        cx: &mut Context<Self>,
    ) -> Result<(), AppError> {
        self.deferred_save = None;
        self.saves.wanted += 1;
        let revision = self.saves.wanted;
        if let Err(error) = self.saves.writer.write(&self.path, revision, &state) {
            self.saves.on_disk = None;
            self.saves.failed = revision;
            return Err(error);
        }
        self.saves.saved = revision;
        self.saves.on_disk = Some(state);
        if self.saves.waiting() && self.saves.task.is_none() {
            self.save(cx);
        }
        Ok(())
    }

    fn save_failed(&mut self, error: &AppError, cx: &mut Context<Self>) {
        self.fail(
            tr!("Could not save tabs: %@", error.to_string()).to_string(),
            cx,
        );
    }

    fn next_save(&self) -> Option<(std::path::PathBuf, u64, AppState)> {
        self.saves
            .unsaved()
            .then(|| (self.path.clone(), self.saves.wanted, self.state.clone()))
    }

    fn settle_save(
        &mut self,
        revision: u64,
        state: AppState,
        result: Result<bool, AppError>,
        cx: &mut Context<Self>,
    ) -> bool {
        if revision > self.saves.saved {
            match result {
                Ok(true) => {
                    self.saves.saved = revision;
                    self.saves.on_disk = (revision >= self.saves.failed).then_some(state);
                }
                Ok(false) => {}
                Err(error) => {
                    self.saves.on_disk = None;
                    self.save_failed(&error, cx);
                    return self.saves.wanted > revision;
                }
            }
        }
        true
    }

    fn resume_saved(&mut self, cx: &mut Context<Self>) {
        if self.saves.unsaved() {
            return;
        }
        for server in std::mem::take(&mut self.saves.cleanups) {
            self.discard_pending(server, cx);
        }
        if self.quitting != Quitting::Idle {
            return;
        }
        for (pane, size) in std::mem::take(&mut self.saves.attaches) {
            if self.state.pane_session(pane).is_none()
                && self
                    .state
                    .pane_server(pane)
                    .is_some_and(|server| self.ready(server))
            {
                self.start_attach(pane, size, cx);
            }
        }
    }

    pub(super) fn finish_cleanups(&mut self, cx: &mut Context<Self>) -> bool {
        let released = !self.saves.cleanups.is_empty() && self.save_now(cx);
        if released {
            self.resume_saved(cx);
        }
        released
    }
}

#[cfg(test)]
impl AppModel {
    pub(crate) fn finish_saves(&mut self, cx: &mut Context<Self>) {
        loop {
            if self.saves.unsaved() {
                assert!(self.save_now(cx), "{:?}", self.error);
            }
            self.resume_saved(cx);
            if !self.saves.unsaved() {
                return;
            }
        }
    }
}
