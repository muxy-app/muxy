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

impl Badge {
    pub(crate) fn description(self) -> Option<std::borrow::Cow<'static, str>> {
        use muxy_ui_next::tr;
        Some(match self {
            Self::Waiting => tr!("An agent is waiting for your attention."),
            Self::Done => tr!("Work finished and is ready to review."),
            Self::Error(_) => tr!("Work reported an error."),
            Self::Paused(_) => tr!("Work is paused."),
            Self::Running(_) => tr!("Work is in progress."),
            Self::None => return None,
        })
    }

    pub(super) fn glyph(self, icon: El, k: &Kit, cx: &Cx<Desktop>) -> El {
        use muxy_ui_next::{ProgressCircle, Size, spinner};
        let (n, color) = match self {
            Self::Running(None) => return spinner(k, Size::Default, k.c.text_accent),
            Self::Running(Some(n)) => (n, k.c.text_accent),
            Self::Error(n) => (n, k.c.danger.fg),
            Self::Paused(n) => (n, k.c.warning.fg),
            _ => return decorate(icon, self, k, cx),
        };
        ProgressCircle::new(f32::from(n) / 100.0)
            .size(k.ext::<Metrics>().icon_md())
            .color(color)
            .build(k)
    }
}
