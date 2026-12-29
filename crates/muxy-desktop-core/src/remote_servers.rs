use muxy_app_core::{ServerId, settings::ServerEntry};
use muxy_client::SshTarget;
use muxy_core::{executable::command_arguments, release, tr};

pub fn released_version() -> Option<&'static str> {
    let version = env!("CARGO_PKG_VERSION");
    (!cfg!(debug_assertions) && version != "2.0.0-beta-0").then_some(version)
}

pub fn manual_update_command(version: &str) -> String {
    format!(
        "curl -fsSL {}/v{version}/install-muxy.sh | sh -s -- --version {version} --replace",
        crate::updater::RELEASES
    )
}

pub const VERSION_COMMAND: &str =
    "sh -c 'export PATH=\"$PATH:$HOME/.local/bin\"; exec muxy --version'";

pub fn incompatible_guidance(name: &str, there: Option<&str>) -> String {
    let here = env!("CARGO_PKG_VERSION");
    if there == Some(here) {
        return tr!(
            "Muxy on %@ is %@, but its running server is another version. Restart it there, which ends its terminals: pkill -x muxy-server",
            name,
            here
        )
        .to_string();
    }
    let there = there.map_or_else(
        || tr!("Muxy on %@ is another version", name),
        |version| tr!("Muxy on %@ is %@", name, version),
    );
    let protocol = muxy_protocol::CURRENT.0;
    let fix = released_version().map_or_else(
        || tr!("Install a matching build there by hand, from scripts/build-linux-dev.sh."),
        |version| {
            tr!(
                "Update Muxy on %@: %@",
                name,
                manual_update_command(version)
            )
        },
    );
    tr!(
        "%@; this app needs a version that speaks protocol V%lld, like %@. %@",
        &there,
        protocol,
        here,
        &fix
    )
    .to_string()
}

#[derive(Clone, Default, Eq, PartialEq)]
pub struct ServerFields {
    pub name: String,
    pub host: String,
    pub ssh_command: Option<String>,
    pub user: String,
    pub port: String,
    pub identity_file: String,
    pub password_login: bool,
    pub password: String,
    pub group: String,
}

impl std::fmt::Debug for ServerFields {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ServerFields")
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServerField {
    Name,
    Group,
    Host,
    Command,
    User,
    Port,
    Identity,
    Password,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormError<F> {
    pub field: Option<F>,
    pub message: String,
}

impl<F> FormError<F> {
    pub fn at(field: F, message: impl Into<String>) -> Self {
        Self {
            field: Some(field),
            message: message.into(),
        }
    }
}

impl<F> From<String> for FormError<F> {
    fn from(message: String) -> Self {
        Self {
            field: None,
            message,
        }
    }
}

impl ServerFields {
    pub fn destination(&self) -> Result<String, FormError<ServerField>> {
        match &self.ssh_command {
            Some(command) => Ok(command.trim().to_owned()),
            None => join_destination(&self.host, &self.user, &self.port),
        }
    }

    pub fn probe_key(&self) -> String {
        self.destination()
            .unwrap_or_else(|_| self.host.trim().to_owned())
    }

    pub fn entry(&self, id: Option<ServerId>) -> Result<ServerEntry, FormError<ServerField>> {
        let destination = self.destination()?;
        let name = match self.name.trim() {
            "" => destination.clone(),
            name => name.to_owned(),
        };
        let mut entry = ServerEntry::new(name, String::new());
        if self.ssh_command.is_some() {
            entry.ssh_command = Some(destination);
        } else {
            entry.ssh = destination;
            entry.identity_file =
                Some(self.identity_file.trim().to_owned()).filter(|path| !path.is_empty());
            entry.password_login = self.password_login;
        }
        if let Some(id) = id {
            entry.id = id;
        }
        entry.group = group_name(&self.group);
        if let Some(command) = &entry.ssh_command {
            command_arguments(command)
                .map_err(|error| FormError::at(ServerField::Command, error.to_string()))?;
        }
        ServerEntry::validate_name(&entry.name)
            .map_err(|error| FormError::at(ServerField::Name, error.message()))?;
        if let Some(group) = &entry.group {
            ServerEntry::validate_group(group)
                .map_err(|error| FormError::at(ServerField::Group, error.message()))?;
        }
        entry
            .validate()
            .map_err(|error| FormError::at(ServerField::Identity, error.message()))?;
        Ok(entry)
    }
}

pub fn group_name(typed: &str) -> Option<String> {
    Some(typed.trim().to_owned()).filter(|group| !group.is_empty())
}

pub fn join_destination(
    host: &str,
    user: &str,
    port: &str,
) -> Result<String, FormError<ServerField>> {
    let (host, user, port) = (host.trim(), user.trim(), port.trim());
    SshTarget::new(host).map_err(|_| {
        FormError::at(
            ServerField::Host,
            tr!("Enter an SSH host: a ~/.ssh/config alias, a host name, or an address").to_string(),
        )
    })?;
    let destination = if user.is_empty() && port.is_empty() {
        host.to_owned()
    } else {
        if host.contains('@') || host.starts_with("ssh://") {
            return Err(FormError::at(
                ServerField::Host,
                tr!("Put the user and port either in the host or in their own fields").to_string(),
            ));
        }
        if user.starts_with('-')
            || user.contains(|character: char| {
                matches!(character, '@' | ':')
                    || character.is_whitespace()
                    || character.is_control()
            })
        {
            return Err(FormError::at(
                ServerField::User,
                tr!("Enter a user name that has no spaces, @ or : and doesn't start with -")
                    .to_string(),
            ));
        }
        let login = if user.is_empty() {
            host.to_owned()
        } else {
            format!("{user}@{host}")
        };
        if port.is_empty() {
            login
        } else {
            let port: u16 = port.parse().ok().filter(|port| *port > 0).ok_or_else(|| {
                FormError::at(
                    ServerField::Port,
                    tr!("Use a port from 1 to 65535").to_string(),
                )
            })?;
            let login = if host.contains(':') && !host.starts_with('[') {
                login.replacen(host, &format!("[{host}]"), 1)
            } else {
                login
            };
            format!("ssh://{login}:{port}")
        }
    };
    Ok(destination)
}

pub fn split_destination(destination: &str) -> (String, String, String) {
    let Some(rest) = destination.strip_prefix("ssh://") else {
        return match destination.split_once('@') {
            Some((user, host)) => (host.into(), user.into(), String::new()),
            None => (destination.into(), String::new(), String::new()),
        };
    };
    let (user, address) = rest.rsplit_once('@').unwrap_or(("", rest));
    let (host, port) = match address.rsplit_once(':') {
        Some((host, port)) if port.parse::<u16>().is_ok() && !host.ends_with(':') => {
            (host.trim_start_matches('[').trim_end_matches(']'), port)
        }
        _ => (address, ""),
    };
    (host.into(), user.into(), port.into())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConnectionTest {
    Testing,
    UntrustedHost(String),
    Installing,
    NotInstalled(String),
    InstallFailed(String),
    Succeeded(String),
    Failed(String),
}

pub fn ssh_target(
    entry: &ServerEntry,
    proxy: Option<&muxy_client::ProxyCommand>,
) -> std::io::Result<SshTarget> {
    if let Some(command) = &entry.ssh_command {
        return SshTarget::custom_command(command);
    }
    let mut target = SshTarget::new(&entry.ssh)?;
    if let Some(identity) = &entry.identity_file {
        target = target.with_identity(identity);
    }
    if let Some(proxy) = proxy {
        target = target.with_proxy(proxy.clone());
    }
    Ok(target)
}

const MANAGED_LINK: &str = ".muxy/current/muxy";

pub const INSTALLED_COMMAND: &str = r#"sh -c 'export PATH="$PATH:$HOME/.local/bin"; muxy=$(command -v muxy) || exit 127; printf "%s\n%s\n" "$muxy" "$(readlink "$muxy")"; exec "$muxy" --version'"#;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Installed {
    pub version: String,
    pub path: String,
    pub managed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Outdated {
    pub running: String,
    pub installed: Option<Installed>,
}

impl Outdated {
    pub fn waiting(&self) -> Option<&str> {
        self.installed
            .as_ref()
            .filter(|installed| release::is_newer(&installed.version, &self.running))
            .map(|installed| installed.version.as_str())
    }

    pub fn updatable(&self) -> bool {
        released_version().is_some_and(|version| {
            self.installed.as_ref().is_some_and(|installed| {
                installed.managed && release::is_newer(version, &installed.version)
            })
        })
    }
}

pub fn parse_installed(printed: &str) -> Option<Installed> {
    let mut lines = printed.lines().map(str::trim);
    let path = lines.next().filter(|path| path.starts_with('/'))?;
    let link = lines.next()?;
    let version = lines.next()?.strip_prefix("muxy ")?.trim();
    release::Version::parse(version)?;
    Some(Installed {
        version: version.into(),
        path: path.into(),
        managed: link == MANAGED_LINK,
    })
}

pub fn managed_update(version: &str) -> String {
    format!(
        r#"sh -c 'export PATH="$PATH:$HOME/.local/bin"; muxy=$(command -v muxy) && [ "$(readlink "$muxy")" = {MANAGED_LINK} ] || {{ echo "Muxy there was not installed by install-muxy.sh" >&2; exit 1; }}; installer=$(curl -fsSL {}/v{version}/install-muxy.sh) || exit 1; printf "%s\n" "$installer" | sh -s -- --version {version} --install-dir "${{muxy%/*}}" --replace'"#,
        crate::updater::RELEASES
    )
}
