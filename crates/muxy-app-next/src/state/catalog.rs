use muxy_app_core::{AppError, LocalCatalog, ServerId, restore};
use muxy_client::ClientError;
use muxy_core::tr;
use muxy_desktop_core::boot::Work;
use muxy_protocol::{CatalogPage, ErrorCode, Feature, OperationId, SessionId, SessionInfo};

use super::{Effect, Effects, Epoch, Pending, Reply, Request, S, Then};

#[derive(Clone, Copy)]
pub(super) enum Cleanup {
    Discard(SessionId),
    Cancel(OperationId),
}

impl S {
    pub(super) fn refresh_catalog(&mut self, epoch: Epoch, out: &mut Effects) {
        if let Some(server) = self.server(epoch)
            && server.ready()
            && !server.catalog.pending
        {
            server.catalog.pending = true;
            out.push(epoch.send(Work::ReadCatalog));
        }
    }

    fn waiting_for_local(&self, id: ServerId) -> bool {
        let local = &self.servers[&ServerId::local()];
        let identifying = !local.disconnected() && (!local.ready() || local.catalog.pending);
        !id.is_local()
            && !local.catalog.identified
            && (self.state.server_identity(ServerId::local()).is_none()
                || (identifying && self.state.server_identity(id).is_none()))
    }

    pub(super) fn refresh_unidentified(&mut self, out: &mut Effects) {
        let remotes: Vec<_> = self
            .epochs()
            .filter(|e| {
                !e.server.is_local()
                    && !self.servers[&e.server].catalog.identified
                    && !self.waiting_for_local(e.server)
            })
            .collect();
        for epoch in remotes {
            self.refresh_catalog(epoch, out);
        }
    }

    pub(super) fn catalog(&mut self, epoch: Epoch, result: Reply<CatalogPage>, out: &mut Effects) {
        let id = epoch.server;
        let Some(server) = self.server(epoch) else {
            return;
        };
        server.catalog.pending = false;
        let page = match result {
            Ok(page) if server.ready() => page,
            result => {
                if let Err(error) = result
                    && !matches!(error, ClientError::Disconnected)
                {
                    self.server_problem(
                        id,
                        tr!("Could not refresh projects: %@", error.to_string()).to_string(),
                        out,
                    );
                }
                if id.is_local() && !self.servers[&id].catalog.identified {
                    self.refresh_unidentified(out);
                }
                return;
            }
        };
        let known = self.state.server_identity(id);
        if self.waiting_for_local(id) {
            return;
        }
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        let alias = id
            .is_local()
            .then(|| self.state.provisional_alias(page.server))
            .flatten();
        if id.is_local() && known.is_some_and(|identity| identity != page.server) {
            server.catalog.dirty = 0;
        } else if page.revision < self.state.catalog_revision(id) {
            return;
        }
        if page.revision < server.catalog.dirty
            || alias.is_some_and(|a| self.state.catalog_revision(a) > page.revision)
        {
            self.refresh_catalog(epoch, out);
            return;
        }
        let kept = id.is_local() && server.kept_catalog().is_some();
        let provisional = known.is_none() && !self.servers[&ServerId::local()].catalog.identified;
        out.push(Effect::edit(move |next| {
            let applied = if id.is_local() {
                next.apply_local_catalog(&page, kept)
            } else if provisional {
                next.apply_provisional_catalog(id, &page)
                    .map(|()| LocalCatalog::Applied)
            } else {
                next.apply_catalog(id, &page)
                    .map(|()| LocalCatalog::Applied)
            };
            let outcome = applied.map_err(|error| super::EditError::Catalog(id, error))?;
            Ok(Then::Catalog(epoch, outcome, alias))
        }));
    }

    pub(super) fn catalog_failed(&mut self, id: ServerId, error: &AppError, out: &mut Effects) {
        let message = matches!(error, AppError::ServerChanged(_))
            .then(|| self.unreadable_message(id))
            .flatten();
        self.server_problem(id, message.unwrap_or_else(|| error.to_string()), out);
        if id.is_local() && !self.servers[&id].catalog.identified {
            self.refresh_unidentified(out);
        }
    }

    pub(super) fn catalog_saved(
        &mut self,
        epoch: Epoch,
        outcome: LocalCatalog,
        alias: Option<ServerId>,
        first: bool,
        out: &mut Effects,
    ) {
        let id = epoch.server;
        let Some(server) = self.server(epoch) else {
            return;
        };
        if outcome != LocalCatalog::Applied {
            server.shown = None;
        }
        let kept = server.kept_catalog();
        if outcome == LocalCatalog::Fresh || (first && id.is_local() && kept.is_some()) {
            self.problems.notice = Some((
                tr!("The server started with a fresh project list").into_owned(),
                kept.map(|path| tr!("Your previous projects are kept in %@", path).to_string()),
            ));
        }
        if let Some(alias) = alias {
            let error = AppError::DuplicateServer {
                server: alias,
                existing: id,
            };
            self.server_problem(alias, error.to_string(), out);
            if let Some(server) = self.server(epoch) {
                server.catalog.pending = true;
                out.push(epoch.send(Work::ReadRestoreSessions));
            }
        } else {
            self.finish_catalog(epoch, out);
        }
    }

    pub(super) fn restore_sessions(
        &mut self,
        epoch: Epoch,
        result: Reply<Vec<SessionInfo>>,
        out: &mut Effects,
    ) {
        let id = epoch.server;
        let Some(server) = self.server(epoch).filter(|s| s.ready()) else {
            return;
        };
        server.catalog.pending = false;
        match result {
            Ok(sessions) => {
                server.catalog.restore = Some(sessions);
                if self.servers[&id].catalog.dirty > self.state.catalog_revision(id) {
                    self.refresh_catalog(epoch, out);
                } else {
                    self.finish_catalog(epoch, out);
                }
            }
            Err(error) => {
                self.disconnect(id, out);
                self.fail(error.to_string(), out);
                self.connect(id, Work::Connect, out);
            }
        }
    }

    fn finish_catalog(&mut self, epoch: Epoch, out: &mut Effects) {
        let id = epoch.server;
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        server.catalog.identified = true;
        let can_move = server.features.contains(&Feature::SESSION_MOVE);
        let restore = server
            .catalog
            .restore
            .take_if(|_| self.state.project_intents(id).is_empty());
        if id.is_local() {
            self.refresh_unidentified(out);
        }
        if let Some(live) = restore {
            out.push(Effect::edit(move |next| {
                next.retain_dismissed(id, &live.iter().map(|s| s.id).collect());
                next.settle_session_moves(id, &live);
                let mut plan = restore::plan(next, id, &live);
                if !can_move {
                    for (moved, _) in plan.moves.drain(..) {
                        plan.close.extend(
                            next.session_panes(id, moved.session)
                                .map(|p| (p, moved.session)),
                        );
                    }
                }
                for &(pane, _) in &plan.close {
                    next.close_ended_pane(pane)?;
                }
                next.prepare_closes(id);
                Ok(Then::Restored(epoch, Box::new(plan)))
            }));
            return;
        }
        if let Some(live) = &self.servers[&id].catalog.restore
            && self
                .state
                .retain_dismissed(id, &live.iter().map(|s| s.id).collect())
        {
            out.push(Effect::save());
        }
        self.replay(id, out);
        self.catalog_ready(id, out);
    }

    pub(super) fn restored(&mut self, epoch: Epoch, plan: restore::RestorePlan, out: &mut Effects) {
        let id = epoch.server;
        if self.server(epoch).is_none() {
            return;
        }
        for (moved, origin) in plan.moves {
            self.send_move(moved, origin, out);
        }
        self.discard_pending(id, out);
        self.pending.retain(|_, p| p.owner.server != id);
        for (pane, session) in plan.restart {
            self.pending
                .insert(pane, Pending::new(epoch, Request::EndReason(session)));
            out.push(epoch.send(Work::ReadEndReason { pane, session }));
        }
        self.catalog_ready(id, out);
        let commands = plan
            .attach
            .into_iter()
            .filter_map(|(pane, _)| self.state.startup_command(pane).map(|_| pane));
        for pane in plan.create.into_iter().chain(commands) {
            out.push(Effect::attach(pane, self.size(pane)));
        }
    }

    fn catalog_ready(&mut self, id: ServerId, out: &mut Effects) {
        use super::RemoteIntent::{AddProject, HomeTab, NewTab};
        self.scan_all(id, out);
        self.select_created(self.servers[&id].epoch(id), out);
        if id.is_local()
            && std::mem::take(&mut self.fresh_launch)
            && !self.state.projects().iter().any(|p| !p.tabs.is_empty())
        {
            super::transact(out, Then::Project(Some(id)), move |s| {
                s.open_home_tab(id).map(drop)
            });
        } else {
            self.sync_visible(out);
        }
        match self.pending_remote {
            Some(HomeTab(owner))
                if owner == id && self.state.server_home_directory(id).is_some() =>
            {
                self.pending_remote = None;
                out.push(
                    super::Msg::Tab(super::Win::Main, super::tabs::TabCmd::Home(id, None))
                        .dispatch(),
                );
            }
            Some(NewTab(owner) | AddProject(owner))
                if owner == id && self.state.server_home_directory(id).is_some() =>
            {
                let tab = matches!(self.pending_remote.take(), Some(NewTab(_)));
                self.open_folders(super::Win::Main, id, tab, out);
            }
            _ => {}
        }
        self.resume_link(out);
        if id.is_local() {
            self.resume_folders(out);
        }
    }

    pub(super) fn replay(&mut self, id: ServerId, out: &mut Effects) {
        if let Some(server) = self.servers.get_mut(&id)
            && server.ready()
            && (id.is_local() || server.catalog.identified)
            && !server.catalog.replaying
            && let Some(intent) = self.state.project_intents(id).first()
        {
            server.catalog.replaying = true;
            out.push(server.epoch(id).send(Work::MutateProject(intent.clone())));
        }
    }

    pub(super) fn mutated(
        &mut self,
        epoch: Epoch,
        operation: OperationId,
        result: Reply<u64>,
        out: &mut Effects,
    ) {
        let id = epoch.server;
        let first = self.state.project_intents(id).first();
        if first.is_none_or(|i| i.operation != operation) {
            return;
        }
        let Some(server) = self.server(epoch) else {
            return;
        };
        server.catalog.replaying = false;
        let accepted = result.is_ok();
        match result {
            Ok(revision) => server.catalog.dirty = server.catalog.dirty.max(revision),
            Err(ClientError::Server(error)) if error.code != ErrorCode::PersistenceFailed => {
                self.fail(self.server_message(id, &error.message), out);
            }
            Err(error) => {
                return self.fail(tr!("Project edit is pending: %@", error.to_string()), out);
            }
        }
        super::transact(out, Then::Mutation(epoch), move |state| {
            state.complete_project_intent(id, operation, accepted)
        });
    }

    pub(super) fn discard_pending(&mut self, id: ServerId, out: &mut Effects) {
        let Some(server) = self.servers.get_mut(&id).filter(|s| s.ready()) else {
            return;
        };
        if !id.is_local() && server.catalog.restore.is_some() {
            return;
        }
        let epoch = server.epoch(id);
        for &op in self.state.pending_cancellations(id) {
            if server.catalog.cancelling.insert(op) {
                out.push(epoch.send(Work::CancelCreation(op)));
            }
        }
        self.sync_references(out);
        let discards = self.state.pending_discards(id);
        if discards
            .iter()
            .any(|&s| self.state.close_operation(id, s).is_none())
        {
            super::transact(out, Then::Cleanup(id), move |state| {
                state.prepare_closes(id);
                Ok(())
            });
            return;
        }
        if let Some(server) = self.servers.get_mut(&id) {
            for &session in discards {
                if let Some(op) = self.state.close_operation(id, session)
                    && server.discarding.insert(session)
                {
                    out.push(epoch.send(Work::Discard(session, op)));
                }
            }
        }
    }

    pub(super) fn cleanup_result(
        &mut self,
        id: ServerId,
        item: Cleanup,
        result: Reply<()>,
        out: &mut Effects,
    ) {
        let Some(server) = self.servers.get_mut(&id) else {
            return;
        };
        match item {
            Cleanup::Discard(session) => server.discarding.remove(&session),
            Cleanup::Cancel(op) => server.catalog.cancelling.remove(&op),
        };
        match result {
            Ok(()) => super::transact(out, Then::Cleaned(id), move |state| {
                match item {
                    Cleanup::Discard(session) => state.complete_discard(id, session),
                    Cleanup::Cancel(op) => state.complete_cancellation(id, op),
                }
                Ok(())
            }),
            Err(ClientError::Disconnected) if matches!(item, Cleanup::Discard(_)) => {
                self.disconnect(id, out);
            }
            Err(error) if server.catalog.cleanup_failure.is_none() => {
                let detail = error.to_string();
                let message = if matches!(item, Cleanup::Discard(_)) {
                    tr!("Tab closed; server cleanup is pending: %@", detail)
                } else {
                    tr!("Closed pane cleanup is pending: %@", detail)
                }
                .to_string();
                server.catalog.cleanup_failure = Some(message.clone());
                self.fail(message, out);
            }
            Err(_) => {}
        }
    }

    pub(super) fn settle_cleanup(&mut self, id: ServerId) {
        if self.state.pending_discards(id).is_empty()
            && self.state.pending_cancellations(id).is_empty()
            && let Some(error) = self
                .servers
                .get_mut(&id)
                .and_then(|s| s.catalog.cleanup_failure.take())
            && self.problems.error.as_ref() == Some(&error)
        {
            self.problems.set_error(None);
        }
    }
}
