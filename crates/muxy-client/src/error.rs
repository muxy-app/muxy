use std::borrow::Cow;
use std::error::Error;
use std::fmt;
use std::io;

use muxy_core::tr;
use muxy_protocol::wire::WireError;
use muxy_protocol::{ErrorCode, ErrorReply, ReplyBody};

#[derive(Debug)]
pub enum ClientError {
    Io(io::Error),
    Wire(WireError),
    VersionUnsupported,
    Protocol(String),
    Invalid(ErrorCode),
    Server(ErrorReply),
    UnexpectedReply(Box<ReplyBody>),
    Timeout,
    Disconnected,
    IdentityMismatch,
    Remote {
        reason: RemoteReason,
        destination: String,
        detail: String,
    },
    ServerElsewhere(ServerElsewhere),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServerElsewhere {
    Session,
    Elevated,
    NotElevated,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RemoteReason {
    HostKeyUnknown,
    HostKeyChanged,
    AuthenticationFailed,
    Unreachable,
    NotInstalled,
    NotRunning,
    SshMissing,
    UnexpectedOutput,
    BridgeFailed,
    Timeout,
    Incompatible,
    Unpaired,
    IdentityChanged,
}

impl RemoteReason {
    pub fn recoverable(self) -> bool {
        matches!(self, Self::Unreachable | Self::Timeout | Self::BridgeFailed)
    }
}

impl ClientError {
    pub fn remote_reason(&self) -> Option<RemoteReason> {
        match self {
            Self::Remote { reason, .. } => Some(*reason),
            Self::IdentityMismatch => Some(RemoteReason::IdentityChanged),
            Self::Server(error) if error.code == ErrorCode::Unauthorized => {
                Some(RemoteReason::Unpaired)
            }
            _ => None,
        }
    }

    pub fn recoverable(&self) -> bool {
        match self {
            Self::Remote { reason, .. } => reason.recoverable(),
            Self::ServerElsewhere(_) => false,
            _ => true,
        }
    }
}

impl fmt::Display for ClientError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Io(error) | Self::Wire(WireError::Io(error)) => {
                tr!("The connection to the server failed: %@", error.to_string())
            }
            Self::Wire(_) | Self::Protocol(_) | Self::UnexpectedReply(_) => tr!(
                "The server sent a reply Muxy didn't understand. Try again. If it keeps happening, update Muxy and the server."
            ),
            Self::VersionUnsupported => tr!(
                "This app and the running server can't talk to each other. Restarting the server will end active terminal sessions."
            ),
            Self::Invalid(code) => refusal(*code, ""),
            Self::Server(error) => refusal(error.code, &error.message),
            Self::Timeout => tr!("The server didn't answer in time. Try again."),
            Self::Disconnected => tr!("Muxy lost its connection to the server."),
            Self::IdentityMismatch => tr!(
                "The server's identity changed since this device paired. Pair again to trust it."
            ),
            Self::Remote {
                reason,
                destination,
                detail,
            } => remote(*reason, destination, detail),
            Self::ServerElsewhere(place) => match place {
                ServerElsewhere::Session => tr!(
                    "Muxy's server runs in another Windows session, such as an SSH login. Run muxy server stop there, then try again."
                ),
                ServerElsewhere::Elevated => tr!(
                    "Muxy's server runs as administrator. Run muxy server stop from an administrator terminal, then try again."
                ),
                ServerElsewhere::NotElevated => tr!(
                    "Muxy's server doesn't run as administrator, but this program does. Run muxy server stop from a normal terminal, or run this program without administrator rights."
                ),
            },
        };
        formatter.write_str(&text)
    }
}

fn refusal(code: ErrorCode, message: &str) -> Cow<'_, str> {
    match code {
        ErrorCode::UnknownProject => tr!("That project is no longer on the server."),
        ErrorCode::CatalogChanged => {
            tr!("The projects changed while Muxy was reading them. Try again.")
        }
        ErrorCode::UnknownSession => tr!("That terminal is no longer running."),
        ErrorCode::UnknownChannel => {
            tr!("Muxy is no longer connected to that terminal. Try again.")
        }
        ErrorCode::StaleHistoryCursor => tr!("The terminal's history changed. Try again."),
        ErrorCode::Unsupported if message.is_empty() => {
            tr!("The server doesn't support this. Update Muxy on the server's computer.")
        }
        ErrorCode::Unauthorized => tr!(
            "The server doesn't allow this device to do that. If it keeps happening, pair again."
        ),
        _ if message.is_empty() => tr!("The server couldn't do that."),
        _ => Cow::Borrowed(message),
    }
}

fn remote<'a>(reason: RemoteReason, destination: &str, detail: &str) -> Cow<'a, str> {
    match reason {
        RemoteReason::HostKeyUnknown => tr!(
            "%@ isn't a trusted SSH host yet. Run ssh %@ once to check and trust its key.",
            destination,
            destination
        ),
        RemoteReason::HostKeyChanged => tr!(
            "The SSH host key for %@ changed. If you expect that, run ssh %@ and follow its steps to update known_hosts.",
            destination,
            destination
        ),
        RemoteReason::AuthenticationFailed => tr!(
            "SSH refused the login to %@. Muxy connects without prompts, so use ssh-agent, a key in ~/.ssh/config, or a certificate.",
            destination
        ),
        RemoteReason::Unreachable => tr!("Can't reach %@: %@", destination, detail),
        RemoteReason::NotInstalled => tr!(
            "Muxy isn't installed on %@ (looked on PATH and in ~/.local/bin).",
            destination
        ),
        RemoteReason::NotRunning => tr!("Muxy's server isn't running on %@.", destination),
        RemoteReason::SshMissing => tr!(
            "Muxy needs %@ to reach %@, but it isn't installed.",
            detail,
            destination
        ),
        RemoteReason::UnexpectedOutput if detail.is_empty() => tr!(
            "The shell on %@ printed output before Muxy could start. Keep its startup files quiet when it isn't interactive.",
            destination
        ),
        RemoteReason::UnexpectedOutput => tr!(
            "The shell on %@ printed \"%@\" before Muxy could start. Keep its startup files quiet when it isn't interactive.",
            destination,
            detail
        ),
        RemoteReason::BridgeFailed => tr!("Muxy on %@ failed: %@", destination, detail),
        RemoteReason::Timeout if detail.is_empty() => {
            tr!("Timed out connecting to %@.", destination)
        }
        RemoteReason::Timeout => tr!("Timed out connecting to %@: %@", destination, detail),
        RemoteReason::Incompatible => tr!(
            "Muxy on %@ can't accept connections from this version of Muxy (%@). Install the same version on both computers.",
            destination,
            detail
        ),
        RemoteReason::Unpaired => tr!(
            "%@ no longer accepts this device. Pair again with a new link.",
            destination
        ),
        RemoteReason::IdentityChanged => tr!(
            "%@'s identity changed since pairing. Pair again with a new link to trust it.",
            destination
        ),
    }
}

impl Error for ClientError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Wire(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for ClientError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<WireError> for ClientError {
    fn from(error: WireError) -> Self {
        match error {
            WireError::Closed => Self::Disconnected,
            WireError::Io(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::BrokenPipe
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::NotConnected
                ) =>
            {
                Self::Disconnected
            }
            other => Self::Wire(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_details_stay_out_of_what_people_read() {
        for (error, internal) in [
            (
                ClientError::Protocol("invalid catalog pagination".into()),
                "pagination",
            ),
            (
                ClientError::UnexpectedReply(Box::new(ReplyBody::ImagesShared)),
                "ImagesShared",
            ),
        ] {
            let message = error.to_string();
            assert!(!message.contains(internal), "{message}");
        }
        for code in [ErrorCode::BadRequest, ErrorCode::Unsupported] {
            let refused = ClientError::Server(ErrorReply {
                code,
                message: "what the server said".into(),
            });
            assert_eq!(refused.to_string(), "what the server said");
        }
    }
}
