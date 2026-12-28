use std::error::Error;
use std::fmt;
use std::io;
use std::path::PathBuf;

use muxy_core::l10n::translate;
use muxy_core::tr;

use crate::{PaneId, ProjectId, ServerId, TabId};

#[derive(Debug)]
pub enum AppError {
    HomeDirectoryUnavailable,
    ServerChanged(ServerId),
    DuplicateServer {
        server: ServerId,
        existing: ServerId,
    },
    UnknownProject(ProjectId),
    UnknownTab {
        project: ProjectId,
        tab: TabId,
    },
    TabNotFound(TabId),
    UnknownPane(PaneId),
    NotTerminal(PaneId),
    InvalidTabIndex {
        index: usize,
        len: usize,
    },
    UnsupportedVersion(u32),
    InvalidState(String),
    Refused(&'static str),
    NotUnicode(String),
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },
}

impl fmt::Display for AppError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::HomeDirectoryUnavailable => tr!("Muxy couldn't find your home folder."),
            Self::ServerChanged(_) => tr!(
                "This server's identity changed, so Muxy kept your tabs and projects as they were."
            ),
            Self::DuplicateServer { .. } => tr!(
                "This server is already listed under another name, so Muxy kept your tabs and projects as they were."
            ),
            Self::UnknownProject(_) => tr!("That project no longer exists."),
            Self::UnknownTab { .. } => tr!("That tab is no longer in this project."),
            Self::TabNotFound(_) => tr!("That tab no longer exists."),
            Self::UnknownPane(_) => tr!("That pane no longer exists."),
            Self::NotTerminal(_) => tr!("That only works in a terminal."),
            Self::InvalidTabIndex { .. } => tr!("The tabs changed. Try again."),
            Self::UnsupportedVersion(_) => tr!(
                "Another version of Muxy saved your tabs and projects. Update Muxy to open them."
            ),
            Self::InvalidState(_) => {
                tr!("Muxy's tabs and projects don't add up, so nothing was changed.")
            }
            Self::Refused(reason) => translate(reason),
            Self::NotUnicode(folder) => tr!(
                "Muxy can't use the folder %@, because its name isn't valid Unicode.",
                folder
            ),
            Self::Io { path, source } => tr!(
                "Muxy couldn't read or write %@: %@",
                path.display().to_string(),
                source.to_string()
            ),
            Self::Json { path, source } => tr!(
                "Muxy couldn't read the data in %@: %@",
                path.display().to_string(),
                source.to_string()
            ),
        };
        formatter.write_str(&text)
    }
}

impl Error for AppError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Json { source, .. } => Some(source),
            _ => None,
        }
    }
}
