use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use muxy_core::tr_key;
use muxy_protocol::PROJECT_COLORS as PALETTE;
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

use crate::{AppError, ProjectId, ServerId, Tab};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Color(String);

impl Color {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Color {
    type Err = AppError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.len() == 7
            && value.starts_with('#')
            && value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
        {
            Ok(Self(value.to_ascii_lowercase()))
        } else {
            Err(AppError::InvalidState(
                "project color must be a #RRGGBB hex string".into(),
            ))
        }
    }
}

impl TryFrom<String> for Color {
    type Error = AppError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl From<Color> for String {
    fn from(color: Color) -> Self {
        color.0
    }
}

impl Default for Color {
    fn default() -> Self {
        Self("#808080".into())
    }
}

impl fmt::Display for Color {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

pub fn initial(name: &str) -> &str {
    name.graphemes(true).next().unwrap_or("?")
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    #[serde(default, rename = "home", skip_serializing_if = "std::ops::Not::not")]
    pub(crate) server_required: bool,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<std::time::SystemTime>,
    pub icon: Option<String>,
    #[serde(default)]
    pub logo: Option<std::sync::Arc<[u8]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) logo_hash: Option<String>,
    pub color: Color,
    pub server_id: ServerId,
    #[serde(with = "crate::catalog::directory")]
    pub directory: PathBuf,
    pub kind: Option<ProjectKind>,
    pub parent_id: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    pub tabs: Vec<Tab>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) groups: Option<crate::TabGroups>,
    #[serde(default, skip_serializing_if = "crate::PanelSizes::is_empty")]
    pub panel_sizes: crate::PanelSizes,
    #[serde(skip)]
    pub(crate) status: ProjectStatus,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RemovedProject {
    pub server_id: ServerId,
    #[serde(with = "crate::catalog::directory")]
    pub directory: PathBuf,
    pub name: String,
    pub icon: Option<String>,
    #[serde(default)]
    pub logo: Option<std::sync::Arc<[u8]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) logo_hash: Option<String>,
    pub color: Color,
}

impl From<&Project> for RemovedProject {
    fn from(project: &Project) -> Self {
        Self {
            server_id: project.server_id,
            directory: project.directory.clone(),
            name: project.name.clone(),
            icon: project.icon.clone(),
            logo: project.logo.clone(),
            logo_hash: project.logo_hash.clone(),
            color: project.color.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ProjectStatus {
    #[default]
    Available,
    Missing,
}

pub const PROJECT_COLORS: [(&str, &str); 12] = [
    (tr_key!("Red"), PALETTE[0]),
    (tr_key!("Orange"), PALETTE[1]),
    (tr_key!("Amber"), PALETTE[2]),
    (tr_key!("Yellow"), PALETTE[3]),
    (tr_key!("Lime"), PALETTE[4]),
    (tr_key!("Green"), PALETTE[5]),
    (tr_key!("Teal"), PALETTE[6]),
    (tr_key!("Cyan"), PALETTE[7]),
    (tr_key!("Blue"), PALETTE[8]),
    (tr_key!("Indigo"), PALETTE[9]),
    (tr_key!("Violet"), PALETTE[10]),
    (tr_key!("Pink"), PALETTE[11]),
];

impl Project {
    pub fn root_id(&self) -> ProjectId {
        self.parent_id.unwrap_or(self.id)
    }

    pub fn status(&self) -> ProjectStatus {
        self.status
    }

    pub(crate) fn logo_missing(&self) -> bool {
        self.logo.is_none() && self.logo_hash.is_some()
    }

    pub(crate) fn refresh_status(&mut self) {
        if !self.server_id.is_local() {
            return;
        }
        self.status = if self.directory.is_dir()
            && (self.kind != Some(ProjectKind::Worktree) || self.directory.join(".git").is_file())
        {
            ProjectStatus::Available
        } else {
            ProjectStatus::Missing
        };
    }

    pub(crate) fn require_available(&self) -> Result<(), AppError> {
        if self.status == ProjectStatus::Missing {
            Err(AppError::Refused(tr_key!(
                "The project's folder is missing."
            )))
        } else {
            Ok(())
        }
    }
}

pub use muxy_protocol::ProjectKind;
