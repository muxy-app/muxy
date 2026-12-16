use muxy_protocol::AgentProvider;
use muxy_ui_next::Status;

use super::{Cx, Desktop, El, Icon, Kit, Metrics, row};
use crate::state::activity::Badge;

pub(crate) fn provider(p: AgentProvider) -> Icon {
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
        .size(m.icon_md(), m.icon_md())
        .center()
        .child(icon)
        .child(dot.dot_sized(k, cx, m.space_6()).pin(
            None,
            Some(-m.space_3()),
            Some(-m.space_3()),
            None,
        ))
}

impl Badge {
    pub(super) fn mark(self, k: &Kit, cx: &Cx<Desktop>, side: f32, dot: f32) -> Option<El> {
        match self {
            Self::Waiting => Some(Status::Warning.dot_sized(k, cx, dot)),
            Self::Done => Some(Status::Accent.dot_sized(k, cx, dot)),
            _ => self.progress(k, side),
        }
    }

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
        let side = k.ext::<Metrics>().icon_md();
        self.progress(k, side).unwrap_or_else(|| {
            row()
                .size(side, side)
                .center()
                .child(decorate(icon, self, k, cx))
        })
    }

    pub(super) fn progress(self, k: &Kit, side: f32) -> Option<El> {
        use muxy_ui_next::{ProgressCircle, Size, spinner};
        let (n, color) = match self {
            Self::Running(None) => {
                return Some(spinner(k, Size::Default, k.c.bg_accent).size(side, side));
            }
            Self::Running(Some(n)) => (n, k.c.bg_accent),
            Self::Error(n) => (n, k.c.danger.icon),
            Self::Paused(n) => (n, k.c.warning.icon),
            _ => return None,
        };
        Some(
            ProgressCircle::new(f32::from(n) / 100.0)
                .size(side)
                .color(color)
                .build(k),
        )
    }
}
