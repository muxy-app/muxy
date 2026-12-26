use std::fmt;
use std::str::FromStr;

use minicbor::{Decode, Encode};
use serde::{Deserialize, Serialize};

use crate::wire::cbor::open_enum;
use uuid::Uuid;

macro_rules! id {
    ($name:ident) => {
        #[derive(
            Clone,
            Copy,
            Debug,
            Eq,
            Hash,
            Ord,
            PartialEq,
            PartialOrd,
            Serialize,
            Deserialize,
            Encode,
            Decode,
        )]
        #[serde(transparent)]
        #[cbor(transparent)]
        pub struct $name(
            #[n(0)]
            #[cbor(with = "crate::wire::cbor::bytes")]
            #[serde(with = "uuid::serde::simple")]
            Uuid,
        );

        impl $name {
            pub const fn from_u128(value: u128) -> Self {
                Self(Uuid::from_u128(value))
            }

            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.simple().fmt(formatter)
            }
        }

        impl FromStr for $name {
            type Err = uuid::Error;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                Uuid::parse_str(value).map(Self)
            }
        }
    };
}

id!(ProjectId);
id!(OperationId);
id!(ClientId);
id!(ServerIdentity);
id!(DeviceId);

use crate::{ErrorCode, ServerPath, SessionId, SessionInfo, validate_absolute_path};
use unicode_segmentation::UnicodeSegmentation;

pub const CATALOG_PAGE_SIZE: usize = 128;
pub const MAX_PROJECTS: usize = 4096;

open_enum! {
    #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum ProjectKind {
        Worktree = 0,
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Encode, Decode)]
pub struct ProjectDescriptor {
    #[n(0)]
    pub id: ProjectId,
    #[n(1)]
    #[serde(default)]
    pub home: bool,
    #[n(2)]
    pub directory: ServerPath,
    #[n(3)]
    pub name: String,
    #[n(4)]
    pub icon: Option<String>,
    #[serde(default)]
    #[n(5)]
    #[cbor(with = "crate::wire::cbor::bytes")]
    pub logo: Option<std::sync::Arc<[u8]>>,
    #[n(6)]
    pub color: String,
    #[n(7)]
    pub kind: Option<ProjectKind>,
    #[n(8)]
    pub parent_id: Option<ProjectId>,
    #[n(9)]
    #[cbor(default)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

pub const PROJECT_COLORS: [&str; 12] = [
    "#e5484d", "#f76b15", "#f5a623", "#ebcb00", "#9bcd1e", "#30a46c", "#12a594", "#05a2c2",
    "#3e63dd", "#5b5bd6", "#8e4ec6", "#d6409f",
];

impl ProjectDescriptor {
    pub fn new<'a>(directory: ServerPath, taken: impl IntoIterator<Item = &'a str>) -> Self {
        let name = crate::title::folder_name(&directory);
        Self::create(false, name, directory, taken)
    }

    pub fn home(directory: ServerPath) -> Self {
        Self::create(true, "Home".into(), directory, [])
    }

    fn create<'a>(
        home: bool,
        name: String,
        directory: ServerPath,
        taken: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        let id = ProjectId::new();
        let taken: Vec<_> = taken.into_iter().collect();
        let mut colors: Vec<_> = PROJECT_COLORS
            .into_iter()
            .filter(|color| !taken.iter().any(|used| used.eq_ignore_ascii_case(color)))
            .collect();
        if colors.is_empty() {
            colors = PROJECT_COLORS.to_vec();
        }
        let color = colors[usize::from(id.0.as_bytes()[15]) % colors.len()];
        Self {
            id,
            home,
            directory,
            name,
            icon: None,
            logo: None,
            color: color.into(),
            kind: None,
            parent_id: None,
            hidden: false,
        }
    }

    pub fn validate(&self) -> Result<(), ErrorCode> {
        validate_name(&self.name)?;
        validate_icon(self.icon.as_deref())?;
        validate_color(&self.color)?;
        validate_logo(self.logo.as_deref())?;
        validate_absolute_path(&self.directory).map_err(|_| ErrorCode::BadRequest)?;
        if self.parent_id == Some(self.id)
            || (self.kind == Some(ProjectKind::Worktree) && self.parent_id.is_none())
            || (self.home && (self.kind.is_some() || self.parent_id.is_some()))
        {
            return Err(ErrorCode::BadRequest);
        }
        Ok(())
    }
}

pub const MAX_SESSION_NAME: usize = 256;

pub fn validate_session_name(name: &str) -> Result<(), ErrorCode> {
    if name.is_empty()
        || name.len() > MAX_SESSION_NAME
        || name.trim() != name
        || name.chars().any(char::is_control)
    {
        Err(ErrorCode::BadRequest)
    } else {
        Ok(())
    }
}

fn validate_name(name: &str) -> Result<(), ErrorCode> {
    if name.trim().is_empty() || name.len() > 1024 {
        Err(ErrorCode::BadRequest)
    } else {
        Ok(())
    }
}

fn validate_icon(icon: Option<&str>) -> Result<(), ErrorCode> {
    if icon.is_some_and(|value| {
        value.len() > 128
            || value.trim().is_empty()
            || (value.graphemes(true).count() != 1 && !is_project_symbol(value))
    }) {
        Err(ErrorCode::BadRequest)
    } else {
        Ok(())
    }
}

pub fn is_project_symbol(value: &str) -> bool {
    value.strip_prefix("sf:").is_some_and(|name| {
        !name.is_empty()
            && name.len() <= 125
            && name
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'.')
    })
}

pub const MAX_PROJECT_LOGO_BYTES: usize = 300 * 1024;

fn validate_logo(logo: Option<&[u8]>) -> Result<(), ErrorCode> {
    let Some(bytes) = logo else {
        return Ok(());
    };
    if bytes.len() > MAX_PROJECT_LOGO_BYTES
        || bytes.len() < 33
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
    {
        return Err(ErrorCode::BadRequest);
    }
    let width = u32::from_be_bytes(
        bytes[16..20]
            .try_into()
            .map_err(|_| ErrorCode::BadRequest)?,
    );
    let height = u32::from_be_bytes(
        bytes[20..24]
            .try_into()
            .map_err(|_| ErrorCode::BadRequest)?,
    );
    if width == 0 || width > 256 || height != width {
        return Err(ErrorCode::BadRequest);
    }
    Ok(())
}

fn validate_color(color: &str) -> Result<(), ErrorCode> {
    if color.len() == 7
        && color.starts_with('#')
        && color.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
    {
        Ok(())
    } else {
        Err(ErrorCode::BadRequest)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Encode, Decode)]
pub enum ProjectPatch {
    #[n(0)]
    Name(#[n(0)] String),
    #[n(1)]
    Icon(#[n(0)] Option<String>),
    #[n(2)]
    Color(#[n(0)] String),
    #[n(3)]
    Logo(
        #[n(0)]
        #[cbor(with = "crate::wire::cbor::bytes")]
        Option<std::sync::Arc<[u8]>>,
    ),
}

impl ProjectPatch {
    pub fn validate(&self) -> Result<(), ErrorCode> {
        match self {
            Self::Name(name) => validate_name(name),
            Self::Icon(icon) => validate_icon(icon.as_deref()),
            Self::Color(color) => validate_color(color),
            Self::Logo(logo) => validate_logo(logo.as_deref()),
        }
    }
    pub fn apply(&self, project: &mut ProjectDescriptor) {
        match self {
            Self::Name(name) => project.name = name.trim().into(),
            Self::Icon(icon) => project.icon.clone_from(icon),
            Self::Color(color) => project.color = color.to_ascii_lowercase(),
            Self::Logo(logo) => project.logo.clone_from(logo),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Encode, Decode)]
pub enum ProjectMutation {
    #[n(0)]
    Create(#[n(0)] ProjectDescriptor),
    #[n(1)]
    Patch {
        #[n(0)]
        project: ProjectId,
        #[n(1)]
        patch: ProjectPatch,
    },
    #[n(2)]
    Delete(#[n(0)] ProjectId),
    #[n(3)]
    PruneWorktree(#[n(0)] ProjectId),
    #[n(4)]
    DeleteIfIdle(#[n(0)] ProjectId),
}

impl ProjectMutation {
    pub fn validate(&self) -> Result<(), ErrorCode> {
        match self {
            Self::Create(project)
                if project.home
                    || matches!(project.kind, Some(ProjectKind::Unrecognized(_)))
                    || (project.hidden && project.kind != Some(ProjectKind::Worktree)) =>
            {
                Err(ErrorCode::BadRequest)
            }
            Self::Create(project) => project.validate(),
            Self::Patch { patch, .. } => patch.validate(),
            Self::Delete(_) | Self::PruneWorktree(_) | Self::DeleteIfIdle(_) => Ok(()),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Encode, Decode)]
pub struct ProjectIntent {
    #[n(0)]
    pub operation: OperationId,
    #[n(1)]
    pub mutation: ProjectMutation,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CatalogPage {
    pub server: ServerIdentity,
    pub home_directory: ServerPath,
    pub revision: u64,
    pub projects: Vec<ProjectDescriptor>,
    pub next: Option<ProjectId>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Encode, Decode)]
pub struct WireCatalogPage {
    #[n(0)]
    pub server: ServerIdentity,
    #[n(1)]
    pub home: ProjectId,
    #[n(2)]
    pub revision: u64,
    #[n(3)]
    pub projects: Vec<ProjectDescriptor>,
    #[n(4)]
    pub next: Option<ProjectId>,
    #[n(5)]
    pub legacy_home: Option<ProjectId>,
    #[n(6)]
    pub home_placeholder: Option<bool>,
    #[n(7)]
    pub home_children: Option<Vec<(ProjectId, Option<ProjectKind>)>>,
    #[n(8)]
    pub home_directory: Option<ServerPath>,
}

open_enum! {
    #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
    pub enum SessionStatus {
        Starting = 0,
        Live = 1,
        Ended = 2,
        Unavailable = 3,
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Encode, Decode)]
pub struct ProjectSession {
    #[n(0)]
    pub info: SessionInfo,
    #[n(1)]
    pub status: SessionStatus,
    #[n(2)]
    pub owner: Option<crate::SessionClient>,
    #[n(3)]
    pub attached: bool,
    #[n(4)]
    #[cbor(default)]
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Encode, Decode)]
pub struct ProjectSessions {
    #[n(0)]
    pub revision: u64,
    #[n(1)]
    pub sessions: Vec<ProjectSession>,
    #[n(2)]
    pub next: Option<SessionId>,
}

impl WireCatalogPage {
    pub fn into_catalog(mut self) -> Result<CatalogPage, ErrorCode> {
        let index = self
            .projects
            .iter()
            .position(|project| project.id == self.home && project.home)
            .ok_or(ErrorCode::BadRequest)?;
        let home_directory = match self.home_placeholder {
            Some(true) => self.projects.remove(index).directory,
            Some(false) => {
                self.projects[index].home = false;
                self.projects[index].directory.clone()
            }
            None => self.projects[index].directory.clone(),
        };
        if let Some(children) = self.home_children {
            for (id, kind) in children {
                let index = self
                    .projects
                    .binary_search_by_key(&id, |project| project.id)
                    .map_err(|_| ErrorCode::BadRequest)?;
                let child = &mut self.projects[index];
                if child.parent_id.is_some()
                    || child.kind.is_some()
                    || child.id == self.home
                    || self.home_placeholder != Some(false)
                {
                    return Err(ErrorCode::BadRequest);
                }
                child.parent_id = Some(self.home);
                child.kind = kind;
            }
        }
        Ok(CatalogPage {
            server: self.server,
            home_directory: self.home_directory.unwrap_or(home_directory),
            revision: self.revision,
            projects: self.projects,
            next: self.next,
        })
    }

    pub fn validate(&self) -> Result<(), ErrorCode> {
        if self.projects.len() > CATALOG_PAGE_SIZE
            || self
                .home_directory
                .as_ref()
                .is_some_and(|path| validate_absolute_path(path).is_err())
            || self.home_children.as_ref().is_some_and(|children| {
                children.len() > self.projects.len()
                    || children.iter().any(|(id, _)| {
                        self.projects
                            .binary_search_by_key(id, |project| project.id)
                            .is_err()
                    })
            })
            || self
                .projects
                .windows(2)
                .any(|pair| pair[0].id >= pair[1].id)
            || self.next.is_some_and(|next| {
                self.projects
                    .last()
                    .is_none_or(|project| project.id != next)
            })
            || self
                .projects
                .iter()
                .any(|project| project.home != (project.id == self.home))
        {
            return Err(ErrorCode::BadRequest);
        }
        for project in &self.projects {
            project.validate()?;
        }
        Ok(())
    }
}

impl ProjectSessions {
    pub fn validate(&self) -> Result<(), ErrorCode> {
        if self.sessions.len() > CATALOG_PAGE_SIZE
            || self
                .sessions
                .windows(2)
                .any(|pair| pair[0].info.id >= pair[1].info.id)
            || self.next.is_some_and(|next| {
                self.sessions
                    .last()
                    .is_none_or(|session| session.info.id != next)
            })
        {
            return Err(ErrorCode::BadRequest);
        }
        for session in &self.sessions {
            crate::validate_path(&session.info.directory)?;
            if let Some(name) = &session.name {
                validate_session_name(name)?;
            }
        }
        Ok(())
    }
}
