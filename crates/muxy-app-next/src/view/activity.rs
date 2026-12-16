use muxy_protocol::AgentProvider;
use muxy_ui_next::Status;

use super::{Cx, Desktop, El, Icon, Kit, Metrics, row};
use crate::state::activity::Badge;

pub(super) fn provider(p: AgentProvider) -> Icon {
    match p {
        AgentProvider::Claude => Icon::Claude,
        AgentProvider::Codex => Icon::Codex,
        AgentProvider::OpenCode => Icon::OpenCode,
        AgentProvider::Cursor => Icon::Cursor,
        AgentProvider::Copilot => Icon::Copilot,
        AgentProvider::Droid => Icon::Factory,
        AgentProvider::Pi => Icon::Pi,
        AgentProvider::Grok => Icon::Grok,
        AgentProvider::Kiro => Icon::Kiro,
        AgentProvider::Xal => Icon::Xal,
        AgentProvider::Antigravity => Icon::Antigravity,
        AgentProvider::OhMyPi => Icon::Omp,
        AgentProvider::Hermes => Icon::Hermes,
        AgentProvider::Unrecognized(_) => Icon::Terminal,
    }
}

pub(super) fn decorate(icon: El, badge: Badge, k: &Kit, cx: &Cx<Desktop>) -> El {
    let dot = match badge {
        Badge::Waiting => Status::Warning,
        Badge::Done => Status::Accent,
        _ => return icon,
    };
    let m = k.ext::<Metrics>();
    row()
        .child(icon)
        .child(dot.dot(k, cx).absolute(m.space_8(), -m.space_4()))
}
