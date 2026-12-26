use super::{Release, Result};
use std::path::Path;

pub const CAPABILITY: muxy_core::capability::Capability =
    muxy_core::capability::Capability::Unsupported;

#[derive(Clone, Debug)]
pub enum Installation {}

#[derive(Clone, Debug)]
pub struct PreparedUpdate {
    pub version: String,
    pub build: Option<muxy_protocol::BuildInfo>,
    installation: Installation,
}

fn unavailable<T>() -> Result<T> {
    Err(muxy_core::capability::Feature::Updates
        .unsupported_reason()
        .into())
}

impl Installation {
    pub fn detect() -> Result<Self> {
        unavailable()
    }
    pub fn latest() -> Result<Option<Release>> {
        unavailable()
    }
    pub fn prepare(&self, _release: Release) -> Result<PreparedUpdate> {
        match *self {}
    }
    pub fn restore(&self, _path: &Path) -> Result<Option<(PreparedUpdate, bool)>> {
        match *self {}
    }
    pub fn cleanup(&self, _socket: &Path) -> Result<()> {
        match *self {}
    }
}

impl PreparedUpdate {
    pub fn discard(&self, _socket: &Path) -> Result<()> {
        match self.installation {}
    }
    pub fn compatible_with(&self, server: &muxy_protocol::ServerInfo) -> bool {
        self.build
            .as_ref()
            .is_some_and(|build| build.shares_protocol_with(&server.build))
    }
    pub(crate) fn validate(&self) -> Result<()> {
        match self.installation {}
    }
    pub fn persist(&self, _path: &Path, _scheduled: bool) -> Result<()> {
        match self.installation {}
    }
    pub fn install(
        &self,
        _lock: muxy_core::file_lock::FileLock,
        _server: &muxy_protocol::ServerInfo,
    ) -> Result<()> {
        match self.installation {}
    }
}
