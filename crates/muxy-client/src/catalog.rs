use std::future::Future;

use crate::{Client, ClientError};
use muxy_protocol::{
    CatalogPage, ErrorCode, MAX_PROJECTS, ProjectId, ProjectIntent, ProjectSession,
    ProjectSessions, ReplyBody, RequestBody, ServerPath, SessionId, SessionStatus, WireCatalogPage,
};

const PAGED_ATTEMPTS: usize = 8;
const MAX_LISTED_SESSIONS: usize = 16_384;

#[cfg(test)]
mod pagination_tests;

fn catalog_changed<T>(result: &Result<T, ClientError>) -> bool {
    matches!(result, Err(ClientError::Server(error)) if error.code == ErrorCode::CatalogChanged)
}

pub(crate) fn consistent<T>(
    mut read: impl FnMut() -> Result<T, ClientError>,
) -> Result<T, ClientError> {
    for _ in 0..PAGED_ATTEMPTS {
        let result = read();
        if !catalog_changed(&result) {
            return result;
        }
    }
    Err(ClientError::Timeout)
}

pub(crate) async fn consistent_async<T, F: Future<Output = Result<T, ClientError>>>(
    mut read: impl FnMut() -> F,
) -> Result<T, ClientError> {
    for _ in 0..PAGED_ATTEMPTS {
        let result = read().await;
        if !catalog_changed(&result) {
            return result;
        }
    }
    Err(ClientError::Timeout)
}

pub(crate) fn append_page(
    result: &mut WireCatalogPage,
    page: WireCatalogPage,
    after: ProjectId,
) -> Result<(), ClientError> {
    if page.server != result.server
        || page.home != result.home
        || page.home_placeholder != result.home_placeholder
        || page.home_directory != result.home_directory
        || page.next.is_some_and(|next| next <= after)
        || page
            .projects
            .first()
            .is_some_and(|project| project.id <= after)
        || result.projects.len() + page.projects.len() > MAX_PROJECTS
    {
        return Err(ClientError::Protocol("invalid catalog pagination".into()));
    }
    if let Some(children) = page.home_children {
        result
            .home_children
            .get_or_insert_default()
            .extend(children);
    }
    result.projects.extend(page.projects);
    result.next = page.next;
    Ok(())
}

fn running(session: &ProjectSession) -> bool {
    matches!(
        session.status,
        SessionStatus::Live | SessionStatus::Starting
    )
}

fn available(session: &ProjectSession) -> bool {
    !session.attached && running(session)
}

impl Client {
    pub fn exec(
        &self,
        request: muxy_protocol::ExecRequest,
    ) -> Result<muxy_protocol::ExecResult, ClientError> {
        let timeout = std::time::Duration::from_millis(u64::from(request.timeout_ms) + 10_000);
        match self.request_with_timeout(RequestBody::Exec(request), timeout)? {
            ReplyBody::Exec(result) => Ok(result),
            body => Err(ClientError::UnexpectedReply(Box::new(body))),
        }
    }

    pub fn activity(&self) -> Result<muxy_protocol::ActivitySnapshot, ClientError> {
        match self.request(RequestBody::ReadActivity)? {
            ReplyBody::Activity(snapshot) => Ok(snapshot),
            body => Err(ClientError::UnexpectedReply(Box::new(body))),
        }
    }

    pub fn acknowledge_activity(&self, events: Vec<u64>) -> Result<(), ClientError> {
        match self.request(RequestBody::AcknowledgeActivity(events))? {
            ReplyBody::ActivityAcknowledged => Ok(()),
            body => Err(ClientError::UnexpectedReply(Box::new(body))),
        }
    }

    pub fn claim_activity(&self, events: Vec<u64>) -> Result<Vec<u64>, ClientError> {
        match self.request(RequestBody::ClaimActivity(events))? {
            ReplyBody::ActivityClaimed(events) => Ok(events),
            body => Err(ClientError::UnexpectedReply(Box::new(body))),
        }
    }

    pub fn list_folders(&self, directory: ServerPath) -> Result<Vec<ServerPath>, ClientError> {
        match self.request(RequestBody::ListFolders(directory))? {
            ReplyBody::Folders(names) => Ok(names),
            body => Err(ClientError::UnexpectedReply(Box::new(body))),
        }
    }

    pub fn list_entries(
        &self,
        directory: ServerPath,
    ) -> Result<Vec<muxy_protocol::PathEntry>, ClientError> {
        match self.request(RequestBody::ListEntries(directory))? {
            ReplyBody::Entries(entries) => Ok(entries),
            body => Err(ClientError::UnexpectedReply(Box::new(body))),
        }
    }

    pub fn upload(
        &self,
        session: SessionId,
        name: &str,
        bytes: &[u8],
    ) -> Result<ServerPath, ClientError> {
        if u64::try_from(bytes.len())
            .ok()
            .is_none_or(|length| length > muxy_protocol::MAX_UPLOAD_BYTES)
        {
            return Err(ClientError::Invalid(ErrorCode::BadRequest));
        }
        let upload = muxy_protocol::OperationId::new();
        let mut chunks = bytes.chunks(muxy_protocol::MAX_UPLOAD_CHUNK).peekable();
        let mut offset = 0;
        loop {
            let chunk = chunks.next().unwrap_or_default();
            let last = chunks.peek().is_none();
            let reply = self.request_with_timeout(
                RequestBody::Upload(muxy_protocol::UploadChunk {
                    session,
                    upload,
                    name: name.into(),
                    offset,
                    bytes: chunk.to_vec(),
                    last,
                }),
                std::time::Duration::from_secs(60),
            )?;
            offset += chunk.len() as u64;
            match (reply, last) {
                (ReplyBody::Uploaded(Some(path)), true) => return Ok(path),
                (ReplyBody::Uploaded(None), false) => {}
                (body, _) => return Err(ClientError::UnexpectedReply(Box::new(body))),
            }
        }
    }

    pub fn cancel_creation(
        &self,
        operation: muxy_protocol::OperationId,
    ) -> Result<(), ClientError> {
        match self.request(RequestBody::CancelCreation(operation))? {
            ReplyBody::CreationCancelled => Ok(()),
            body => Err(ClientError::UnexpectedReply(Box::new(body))),
        }
    }

    pub fn catalog_page(
        &self,
        after: Option<ProjectId>,
        revision: Option<u64>,
    ) -> Result<WireCatalogPage, ClientError> {
        match self.request(RequestBody::ReadCatalog { after, revision })? {
            ReplyBody::Catalog(page)
                if revision.is_none_or(|revision| page.revision == revision)
                    && page
                        .projects
                        .first()
                        .is_none_or(|project| after.is_none_or(|after| project.id > after)) =>
            {
                Ok(page)
            }
            body => Err(ClientError::UnexpectedReply(Box::new(body))),
        }
    }

    pub fn catalog(&self) -> Result<CatalogPage, ClientError> {
        consistent(|| self.catalog_snapshot())
    }

    fn catalog_snapshot(&self) -> Result<CatalogPage, ClientError> {
        let mut result = self.catalog_page(None, None)?;
        while let Some(after) = result.next {
            let page = self.catalog_page(Some(after), Some(result.revision))?;
            append_page(&mut result, page, after)?;
        }
        result.into_catalog().map_err(ClientError::Invalid)
    }

    pub fn mutate_project(&self, intent: ProjectIntent) -> Result<u64, ClientError> {
        match self.request(RequestBody::MutateProject(intent))? {
            ReplyBody::ProjectMutated { revision } => Ok(revision),
            body => Err(ClientError::UnexpectedReply(Box::new(body))),
        }
    }

    pub fn set_worktree_hidden(
        &self,
        project: ProjectId,
        hidden: bool,
    ) -> Result<u64, ClientError> {
        match self.request(RequestBody::SetWorktreeHidden { project, hidden })? {
            ReplyBody::ProjectMutated { revision } => Ok(revision),
            body => Err(ClientError::UnexpectedReply(Box::new(body))),
        }
    }

    pub fn set_project_directory(
        &self,
        project: ProjectId,
        directory: ServerPath,
    ) -> Result<u64, ClientError> {
        match self.request(RequestBody::SetProjectDirectory { project, directory })? {
            ReplyBody::ProjectMutated { revision } => Ok(revision),
            body => Err(ClientError::UnexpectedReply(Box::new(body))),
        }
    }

    pub fn available_project_sessions(
        &self,
        project: ProjectId,
    ) -> Result<ProjectSessions, ClientError> {
        self.all_project_sessions(project, available)
    }

    pub fn running_project_sessions(
        &self,
        project: ProjectId,
    ) -> Result<ProjectSessions, ClientError> {
        self.all_project_sessions(project, running)
    }

    pub fn all_project_sessions(
        &self,
        project: ProjectId,
        keep: impl Fn(&ProjectSession) -> bool,
    ) -> Result<ProjectSessions, ClientError> {
        consistent(|| self.project_sessions_snapshot(project, &keep))
    }

    fn project_sessions_snapshot(
        &self,
        project: ProjectId,
        keep: &impl Fn(&ProjectSession) -> bool,
    ) -> Result<ProjectSessions, ClientError> {
        let mut result = self.project_sessions(project, None, None)?;
        result.sessions.retain(|session| keep(session));
        while let Some(after) = result.next {
            let page = self.project_sessions(project, Some(after), Some(result.revision))?;
            if page.next.is_some_and(|next| next <= after) {
                return Err(ClientError::Protocol("invalid session pagination".into()));
            }
            result
                .sessions
                .extend(page.sessions.into_iter().filter(|session| keep(session)));
            if result.sessions.len() > MAX_LISTED_SESSIONS {
                return Err(ClientError::Protocol("too many terminals".into()));
            }
            result.next = page.next;
        }
        Ok(result)
    }

    pub fn project_sessions(
        &self,
        project: ProjectId,
        after: Option<SessionId>,
        revision: Option<u64>,
    ) -> Result<ProjectSessions, ClientError> {
        match self.request(RequestBody::ListProjectSessions {
            project,
            after,
            revision,
        })? {
            ReplyBody::ProjectSessions(page)
                if revision.is_none_or(|revision| page.revision == revision)
                    && page
                        .sessions
                        .iter()
                        .all(|session| session.info.project == project)
                    && page.sessions.first().is_none_or(|session| {
                        after.is_none_or(|after| session.info.id > after)
                    }) =>
            {
                Ok(page)
            }
            body => Err(ClientError::UnexpectedReply(Box::new(body))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::Fake;
    use muxy_protocol::{ErrorReply, ProjectSession, ServerPath, SessionInfo};

    fn changed() -> ReplyBody {
        ReplyBody::Error(ErrorReply {
            code: ErrorCode::CatalogChanged,
            message: "changed".into(),
        })
    }

    fn page(revision: u64, sessions: Vec<ProjectSession>, next: Option<SessionId>) -> ReplyBody {
        ReplyBody::ProjectSessions(ProjectSessions {
            revision,
            sessions,
            next,
        })
    }

    fn session(project: ProjectId, id: u64, attached: bool) -> ProjectSession {
        ProjectSession {
            info: SessionInfo {
                id: SessionId::new(id).expect("id"),
                project,
                directory: ServerPath(b"/tmp".to_vec()),
            },
            status: SessionStatus::Live,
            attached,
            owner: None,
            name: None,
        }
    }

    #[test]
    fn a_listing_starts_over_when_the_catalog_changes_between_pages() {
        let fake = Fake::start();
        let project = ProjectId::new();
        let first = session(project, 1, false);
        let second = session(project, 2, true);
        let third = session(project, 3, false);
        fake.queue(page(1, vec![first.clone()], Some(first.info.id)));
        fake.queue(changed());
        fake.queue(page(
            2,
            vec![first.clone(), second],
            Some(SessionId::new(2).expect("id")),
        ));
        fake.queue(page(2, vec![third.clone()], None));
        let listing = fake
            .client
            .available_project_sessions(project)
            .expect("listing");
        assert_eq!(listing.revision, 2);
        assert_eq!(listing.sessions, [first, third]);
        assert_eq!(fake.answered().len(), 4);
    }

    #[test]
    fn running_terminals_include_attached_ones_but_not_ended_ones() {
        let fake = Fake::start();
        let project = ProjectId::new();
        let attached = session(project, 1, true);
        let detached = session(project, 2, false);
        let mut ended = session(project, 3, false);
        ended.status = SessionStatus::Ended;
        fake.queue(page(
            1,
            vec![attached.clone(), detached.clone(), ended],
            None,
        ));
        let listing = fake
            .client
            .running_project_sessions(project)
            .expect("listing");
        assert_eq!(listing.sessions, [attached, detached]);
    }

    #[test]
    fn a_listing_gives_up_after_eight_changes() {
        let fake = Fake::start();
        for _ in 0..PAGED_ATTEMPTS {
            fake.queue(changed());
        }
        let listing = fake.client.all_project_sessions(ProjectId::new(), |_| true);
        assert!(matches!(listing, Err(ClientError::Timeout)), "{listing:?}");
        assert_eq!(fake.answered().len(), PAGED_ATTEMPTS);
    }

    #[test]
    fn other_errors_are_not_retried() {
        let fake = Fake::start();
        fake.queue(ReplyBody::Error(ErrorReply {
            code: ErrorCode::BadRequest,
            message: "bad".into(),
        }));
        let listing = fake.client.all_project_sessions(ProjectId::new(), |_| true);
        assert!(
            matches!(listing, Err(ClientError::Server(_))),
            "{listing:?}"
        );
        assert_eq!(fake.answered().len(), 1);
    }

    #[test]
    fn listing_entries_sends_the_folder_and_reports_an_older_server() {
        let fake = Fake::start();
        let folder = ServerPath(b"/home/dev".to_vec());
        let entries = vec![
            muxy_protocol::PathEntry {
                name: ServerPath(b"code".to_vec()),
                is_directory: true,
            },
            muxy_protocol::PathEntry {
                name: ServerPath(b"notes.txt".to_vec()),
                is_directory: false,
            },
        ];
        let (request, listed) = fake.answer(ReplyBody::Entries(entries.clone()), |client| {
            client.list_entries(folder.clone())
        });
        assert_eq!(request, RequestBody::ListEntries(folder.clone()));
        assert_eq!(listed.expect("entries"), entries);

        let (_, listed) = fake.answer(ReplyBody::Folders(Vec::new()), |client| {
            client.list_entries(folder.clone())
        });
        assert!(matches!(listed, Err(ClientError::UnexpectedReply(_))));

        let unsupported = ReplyBody::Error(ErrorReply {
            code: ErrorCode::Unsupported,
            message: "update".into(),
        });
        let (_, listed) = fake.answer(unsupported, |client| client.list_entries(folder));
        assert!(matches!(
            listed,
            Err(ClientError::Server(error)) if error.code == ErrorCode::Unsupported
        ));
    }
}
