use super::SurfaceKind;
use crate::diagnostics::{self, Span};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Phase {
    Created,
    Shown,
    Asset,
    Navigated,
    Loaded,
    Request,
    Failed,
    Closed,
}

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Shown => "shown",
            Self::Asset => "asset",
            Self::Navigated => "navigated",
            Self::Loaded => "loaded",
            Self::Request => "request",
            Self::Failed => "failed",
            Self::Closed => "closed",
        }
    }
}

pub(super) struct Opening {
    span: Option<Span>,
    reached: Vec<Phase>,
}

impl Opening {
    pub(super) fn new(owner: &str, instance: &str, kind: SurfaceKind, spare: bool) -> Self {
        Self {
            span: diagnostics::enabled().then(|| {
                Span::new(
                    "webview.open",
                    format_args!("owner={owner} instance={instance} kind={kind:?} spare={spare}"),
                )
            }),
            reached: Vec::new(),
        }
    }

    pub(super) fn reached(&mut self, phase: Phase) {
        let Some(span) = &self.span else {
            return;
        };
        if self.reached.contains(&phase) {
            return;
        }
        span.stage(format_args!("phase={}", phase.name()));
        self.reached.push(phase);
        let opened = [Phase::Shown, Phase::Loaded, Phase::Request]
            .iter()
            .all(|phase| self.reached.contains(phase));
        if opened || matches!(phase, Phase::Failed | Phase::Closed) {
            self.span = None;
        }
    }
}
