use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::thread;

use muxy_client::{Client, ClientError, ClientEvent, RemoteEndpoint};
use muxy_protocol::{DeviceCredential, OperationId, ProjectDescriptor, ProjectId, SessionId, Size};

use crate::MobileError;
use crate::channel::BridgeChannel;
use crate::files::ProjectFiles;
use crate::git::GitRepository;
use crate::push::{PushEnvironment, PushPlatform, PushRegistration};
use crate::records::{
    Activity, Project, ResizeMode, ServerCredential, Session, SessionStatus, text,
};
use crate::terminal::Terminal;
use crate::terminals::{Delivery, Terminals};
use crate::titles::Titles;

#[doc = " Receives connection events on an SDK thread; hop to the main thread before touching UI."]
#[uniffi::export(with_foreign)]
pub trait ConnectionListener: Send + Sync {
    fn on_event(&self, event: ConnectionEvent);
}

#[derive(Clone, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum ConnectionEvent {
    #[doc = " The terminal's screen changed; read it again."]
    ScreenChanged {
        session_id: u64,
    },
    #[doc = " The terminal's title, directory, history size, or mouse modes changed."]
    MetadataChanged {
        session_id: u64,
    },
    #[doc = " What to call the session changed, for its tab whether or not it is attached."]
    TitleChanged {
        session_id: u64,
        title: String,
    },
    SessionEnded {
        session_id: u64,
    },
    #[doc = " Projects changed; read them again."]
    CatalogChanged,
    #[doc = " Sessions were created, ended, or attached; read them again."]
    SessionsChanged,
    #[doc = " Agent activity changed; read it again."]
    ActivityChanged,
    #[doc = " The repository that `GitRepository::watch` watches changed."]
    GitChanged {
        project_id: String,
    },
    #[doc = " Files changed in a project that `ProjectFiles::watch` watches. `paths`"]
    #[doc = " are relative to the project's folder; empty means anything may have changed."]
    FilesChanged {
        project_id: String,
        paths: Vec<String>,
    },
    #[doc = " The server is restarting for an update; connect again shortly."]
    ServerRestarting,
    #[doc = " The connection closed; connect again, then attach again."]
    Disconnected,
}

#[doc = " A live connection to one server, paired or reached over SSH."]
#[derive(uniffi::Object)]
pub struct Connection {
    client: Client,
    terminals: Arc<Terminals>,
    titles: Arc<Titles>,
    paired: bool,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Connection")
            .field("client", &self.client)
            .finish_non_exhaustive()
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.client.disconnect();
    }
}

#[uniffi::export]
impl Connection {
    #[doc = " Connects with a saved pairing, trying each of the server's addresses."]
    #[uniffi::constructor]
    pub fn connect(
        credential: ServerCredential,
        listener: Arc<dyn ConnectionListener>,
    ) -> Result<Arc<Self>, MobileError> {
        let endpoint = RemoteEndpoint {
            hosts: credential.hosts,
            port: credential.port,
            fingerprint: credential
                .fingerprint
                .as_slice()
                .try_into()
                .map_err(|_| MobileError::InvalidCredential)?,
        };
        let device = DeviceCredential {
            device: credential
                .device_id
                .parse()
                .map_err(|_| MobileError::InvalidCredential)?,
            token: credential
                .token
                .as_slice()
                .try_into()
                .map_err(|_| MobileError::InvalidCredential)?,
        };
        Self::start(Client::connect_remote(&endpoint, device)?, listener, true)
    }

    #[doc = " Connects through an SSH exec channel that the app opened to run"]
    #[doc = " `bridge_command()`. `host` names the computer in errors. The server"]
    #[doc = " sees a local client, which older servers keep calling a CLI."]
    #[uniffi::constructor]
    pub fn connect_channel(
        channel: Arc<BridgeChannel>,
        host: String,
        listener: Arc<dyn ConnectionListener>,
    ) -> Result<Arc<Self>, MobileError> {
        let client = channel.connect(&host)?;
        match client.identify(muxy_protocol::ClientKind::Mobile) {
            Ok(_) | Err(ClientError::Server(_)) => {}
            Err(error) => return Err(error.into()),
        }
        Self::start(client, listener, false)
    }

    pub fn server_version(&self) -> String {
        self.client.server_info().build.version.clone()
    }

    #[doc = " The server's stable id, the same as `serverId` from pairing with it."]
    pub fn server_id(&self) -> Result<String, MobileError> {
        Ok(self.client.catalog_page(None, None)?.server.to_string())
    }

    pub fn projects(&self) -> Result<Vec<Project>, MobileError> {
        Ok(self
            .client
            .catalog()?
            .projects
            .iter()
            .map(Project::from)
            .collect())
    }

    #[doc = " Every session of a project, including ended ones whose content is kept."]
    pub fn sessions(&self, project_id: String) -> Result<Vec<Session>, MobileError> {
        let project = project(&project_id)?;
        Ok(self
            .client
            .all_project_sessions(project, |_| true)?
            .sessions
            .iter()
            .map(|listed| {
                let title =
                    self.titles
                        .listed(listed.info.id, listed.name.clone(), &listed.info.directory);
                Session::listed(listed, title)
            })
            .collect())
    }

    #[doc = " Starts a shell in the project's directory."]
    pub fn create_session(
        &self,
        project_id: String,
        columns: u16,
        rows: u16,
    ) -> Result<Session, MobileError> {
        let project = project(&project_id)?;
        let catalog = self.client.catalog()?;
        let descriptor = find_project(&catalog.projects, project)?;
        let info = self.client.create_project_session(
            project,
            OperationId::new(),
            descriptor.directory.as_path(),
            Size {
                cols: columns,
                rows,
            },
        )?;
        Ok(Session {
            id: info.id.get(),
            project_id,
            directory: String::from_utf8_lossy(&info.directory.0).into_owned(),
            status: SessionStatus::Live,
            owner: None,
            attached: false,
            title: self.titles.listed(info.id, None, &info.directory),
        })
    }

    #[doc = " The session with this id, under the project it belongs to now, for"]
    #[doc = " opening a notification's pane. `None` when it is no longer running. A"]
    #[doc = " session that moves between the two reads is looked up again."]
    pub fn find_session(&self, session_id: u64) -> Result<Option<Session>, MobileError> {
        let id = session(session_id)?;
        let running = |listed: &muxy_protocol::ProjectSession| {
            listed.info.id == id
                && matches!(
                    listed.status,
                    muxy_protocol::SessionStatus::Live | muxy_protocol::SessionStatus::Starting
                )
        };
        for _ in 0..2 {
            let Some(live) = self
                .client
                .list_sessions()?
                .into_iter()
                .find(|live| live.id == id)
            else {
                return Ok(None);
            };
            let page = self.client.all_project_sessions(live.project, running)?;
            if let Some(listed) = page.sessions.first() {
                let title =
                    self.titles
                        .listed(listed.info.id, listed.name.clone(), &listed.info.directory);
                return Ok(Some(Session::listed(listed, title)));
            }
        }
        Ok(None)
    }

    #[doc = " Whether this server takes `registerPush`: a paired connection to a"]
    #[doc = " server new enough. Doesn't talk to the server."]
    pub fn supports_push_notifications(&self) -> bool {
        self.paired
            && self
                .client
                .supports(muxy_protocol::Feature::PUSH_NOTIFICATIONS)
    }

    #[doc = " Gives this phone's push token to the server, on every connect while"]
    #[doc = " notifications are on and whenever the token changes. Keep the"]
    #[doc = " returned key for this server. Can take up to 20 seconds."]
    pub fn register_push(
        &self,
        platform: PushPlatform,
        token: String,
        environment: Option<PushEnvironment>,
    ) -> Result<PushRegistration, MobileError> {
        self.require_pairing()?;
        let token = crate::push::token(platform, token, environment);
        if token.validate().is_err() {
            return Err(MobileError::Server {
                reason: "The push token isn't valid.".into(),
            });
        }
        Ok(self.client.register_push(token)?.into())
    }

    #[doc = " Stops this server's notifications to the phone; the server forgets its key."]
    pub fn unregister_push(&self) -> Result<(), MobileError> {
        self.require_pairing()?;
        Ok(self.client.unregister_push()?)
    }

    #[doc = " Ends the session for every client; its panes close everywhere."]
    pub fn end_session(&self, session_id: u64) -> Result<(), MobileError> {
        Ok(self.client.end_session(session(session_id)?)?)
    }

    #[doc = " Chooses when this phone changes a session's size, for attached terminals"]
    #[doc = " and later ones. `Auto` until called. Doesn't talk to the server."]
    pub fn set_resize_mode(&self, mode: ResizeMode) {
        self.terminals.set_resize_mode(mode);
    }

    #[doc = " Attaches without resizing a session other clients already show. Outside"]
    #[doc = " `ResizeMode::Auto`, it never resizes."]
    pub fn attach(
        &self,
        session_id: u64,
        columns: u16,
        rows: u16,
    ) -> Result<Arc<Terminal>, MobileError> {
        let session = session(session_id)?;
        let (tag, attached) = self.terminals.start_attach();
        let size = Size {
            cols: columns,
            rows,
        };
        let resizes = self.terminals.resize_mode() == ResizeMode::Auto;
        let requested = if resizes {
            self.client.attach(tag, session, size)
        } else {
            self.client.attach_without_resize(tag, session)
        };
        if let Err(error) = requested {
            self.terminals.cancel_attach(tag);
            return Err(error.into());
        }
        let view = attached.recv().map_err(|_| MobileError::Disconnected)?;
        if resizes {
            view.lock().claim_if_shown(size);
        }
        Ok(Arc::new(Terminal {
            client: self.client.clone(),
            view,
            terminals: Arc::clone(&self.terminals),
            titles: Arc::clone(&self.titles),
        }))
    }

    pub fn activity(&self) -> Result<Activity, MobileError> {
        Ok(self.client.activity()?.into())
    }

    #[doc = " Marks events as seen on every client."]
    pub fn acknowledge_activity(&self, event_ids: Vec<u64>) -> Result<(), MobileError> {
        Ok(self.client.acknowledge_activity(event_ids)?)
    }

    #[doc = " Git in the project's repository. Doesn't talk to the server."]
    pub fn git(&self, project_id: String) -> Result<Arc<GitRepository>, MobileError> {
        let project = project(&project_id)?;
        Ok(Arc::new(GitRepository::new(self.client.clone(), project)))
    }

    #[doc = " The project's folder. Doesn't talk to the server."]
    pub fn files(&self, project_id: String) -> Result<Arc<ProjectFiles>, MobileError> {
        let project = project(&project_id)?;
        Ok(Arc::new(ProjectFiles::new(self.client.clone(), project)))
    }

    pub fn disconnect(&self) {
        self.client.disconnect();
    }
}

impl Connection {
    fn require_pairing(&self) -> Result<(), MobileError> {
        if self.paired {
            Ok(())
        } else {
            Err(MobileError::Server {
                reason: "Push notifications need a paired connection, not SSH.".into(),
            })
        }
    }

    pub(crate) fn start(
        client: Client,
        listener: Arc<dyn ConnectionListener>,
        paired: bool,
    ) -> Result<Arc<Self>, MobileError> {
        let events = client.events().ok_or(MobileError::Disconnected)?;
        let terminals = Arc::<Terminals>::default();
        let titles = Arc::<Titles>::default();
        let pump = Pump {
            client: client.clone(),
            terminals: Arc::clone(&terminals),
            titles: Arc::clone(&titles),
        };
        thread::Builder::new()
            .name("muxy-mobile-events".into())
            .spawn(move || deliver(&pump, &events, listener.as_ref()))
            .map_err(|error| MobileError::Unreachable {
                reason: error.to_string(),
            })?;
        let _ = client.defer_images();
        if client.watch_session_metadata().is_ok() {
            titles.watching();
        }
        Ok(Arc::new(Self {
            client,
            terminals,
            titles,
            paired,
        }))
    }
}

fn project(id: &str) -> Result<ProjectId, MobileError> {
    id.parse().map_err(|_| MobileError::Server {
        reason: "Unknown project.".into(),
    })
}

pub(crate) fn find_project(
    projects: &[ProjectDescriptor],
    id: ProjectId,
) -> Result<&ProjectDescriptor, MobileError> {
    projects
        .iter()
        .find(|project| project.id == id)
        .ok_or_else(|| MobileError::Server {
            reason: "The project no longer exists.".into(),
        })
}

fn session(id: u64) -> Result<SessionId, MobileError> {
    SessionId::new(id).ok_or_else(|| MobileError::Server {
        reason: "Unknown session.".into(),
    })
}

struct Pump {
    client: Client,
    terminals: Arc<Terminals>,
    titles: Arc<Titles>,
}

fn deliver(pump: &Pump, events: &Receiver<ClientEvent>, listener: &dyn ConnectionListener) {
    let Pump {
        client,
        terminals,
        titles,
    } = pump;
    let retitled = |session: SessionId, title: Option<String>| {
        if let Some(title) = title {
            listener.on_event(ConnectionEvent::TitleChanged {
                session_id: session.get(),
                title,
            });
        }
    };
    for event in events {
        let notice = match event {
            ClientEvent::Attached {
                tag,
                session,
                attachment,
            } => {
                retitled(
                    session,
                    titles.attached(
                        session,
                        &attachment.title,
                        &attachment.directory,
                        attachment.process.as_ref(),
                    ),
                );
                if let Some(channel) = terminals.attached(tag, session, *attachment) {
                    client.detach_async(channel).on_complete(drop);
                }
                None
            }
            ClientEvent::Frame { channel, frame } => match terminals.frame(channel, frame) {
                Delivery::Applied { session, seq } => {
                    let _ = client.ack(channel, seq);
                    Some(ConnectionEvent::ScreenChanged {
                        session_id: session.get(),
                    })
                }
                Delivery::Closed { seq } => {
                    let _ = client.ack(channel, seq);
                    None
                }
                Delivery::Unknown => None,
            },
            ClientEvent::Metadata { channel, event } => {
                if let Some(session) = terminals.session(channel) {
                    retitled(session, titles.event(session, &event));
                }
                terminals
                    .metadata(channel, event)
                    .map(|session| ConnectionEvent::MetadataChanged {
                        session_id: session.get(),
                    })
            }
            ClientEvent::SessionMetadata { session, metadata } => {
                retitled(session, titles.metadata(session, metadata));
                None
            }
            ClientEvent::SessionEnded { session, .. } => {
                terminals.ended(session);
                titles.ended(session);
                Some(ConnectionEvent::SessionEnded {
                    session_id: session.get(),
                })
            }
            ClientEvent::CatalogChanged { .. } => Some(ConnectionEvent::CatalogChanged),
            ClientEvent::SessionsChanged { .. } => Some(ConnectionEvent::SessionsChanged),
            ClientEvent::ActivityChanged { .. } => Some(ConnectionEvent::ActivityChanged),
            ClientEvent::GitChanged { project } => Some(ConnectionEvent::GitChanged {
                project_id: project.to_string(),
            }),
            ClientEvent::FilesChanged { project, changes } => Some(ConnectionEvent::FilesChanged {
                project_id: project.to_string(),
                paths: if changes.rescan {
                    Vec::new()
                } else {
                    changes.paths.iter().map(text).collect()
                },
            }),
            ClientEvent::ServerRestarting => Some(ConnectionEvent::ServerRestarting),
            ClientEvent::Disconnected => {
                terminals.disconnected();
                listener.on_event(ConnectionEvent::Disconnected);
                return;
            }
            ClientEvent::ClipboardWrite { .. }
            | ClientEvent::Progress { .. }
            | ClientEvent::RemoteAccessChanged { .. } => None,
        };
        if let Some(notice) = notice {
            listener.on_event(notice);
        }
    }
}
