use std::path::{Path, PathBuf};

use muxy_core::tr;

pub const RELEASES: &str = "https://github.com/muxy-app/muxy/releases/download";

#[derive(Clone, Debug)]
pub enum Source {
    Release(String),
    Development(PathBuf),
}

impl Source {
    pub fn current() -> Self {
        crate::remote_servers::released_version().map_or_else(
            || {
                Self::Development(
                    Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../target/linux-dev/muxy-dev-linux-x86_64.tar.gz"),
                )
            },
            |version| Self::Release(version.into()),
        )
    }

    pub fn command(&self) -> String {
        match self {
            Self::Release(version) => format!(
                "sh -c 'curl -fsSL {RELEASES}/v{version}/install-muxy.sh | sh -s -- --version {version}'"
            ),
            Self::Development(_) => {
                let installer = include_str!("../../../scripts/install-muxy.sh");
                format!(
                    "sh -c '{}' muxy-install --dev-archive",
                    installer.replace('\'', "'\\''")
                )
            }
        }
    }

    pub fn archive(&self) -> Option<&Path> {
        match self {
            Self::Release(_) => None,
            Self::Development(archive) => Some(archive),
        }
    }

    pub fn description(&self, name: &str) -> String {
        match self {
            Self::Release(version) => tr!(
                "Muxy %@ is downloaded from GitHub and installed in ~/.local/bin on %@. It needs curl and glibc 2.35 or newer there.",
                version,
                name
            ),
            Self::Development(archive) => tr!(
                "The development build at %@ is uploaded to %@. It installs muxy-server and its muxy helper in ~/.local/bin, then tests the connection. It requires x86_64 Linux with glibc 2.35 or newer.",
                archive.display().to_string(),
                name
            ),
        }
        .to_string()
    }
}
