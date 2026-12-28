use muxy_protocol::{ExitReason, SessionId};
use serde::{Deserialize, Serialize};

use crate::PaneId;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Pane {
    pub id: PaneId,
    pub title: String,
    pub content: PaneContent,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub proxy: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<ExitReason>,
}

impl Pane {
    pub fn session(&self) -> Option<SessionId> {
        match self.content {
            PaneContent::Terminal { session } => session,
            PaneContent::Settings
            | PaneContent::Webview(_)
            | PaneContent::Browser(_)
            | PaneContent::Servers => None,
        }
    }
}

pub fn failed_exit(reason: ExitReason) -> bool {
    matches!(reason, ExitReason::Exited(code) if code != 0)
        || matches!(reason, ExitReason::Signaled(_))
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PaneContent {
    Terminal { session: Option<SessionId> },
    Settings,
    Webview(crate::webview::WebviewDescriptor),
    Browser(crate::browser::BrowserPane),
    Servers,
}
