use std::time::Duration;

use muxy_core::capability::Feature;
use muxy_ui::runtime::{Context, Task};
use muxy_ui::task::after;

use super::AppModel;
use crate::views::webview::Spare;

pub(in crate::model) const SETTLE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(in crate::model) struct SpareWebview {
    view: Option<Spare>,
    refill: Option<Task<()>>,
}

impl SpareWebview {
    pub(in crate::model) fn ready(&self) -> bool {
        self.view.as_ref().is_some_and(Spare::ready)
    }

    pub(super) fn take(&mut self) -> Option<Spare> {
        if self.ready() { self.view.take() } else { None }
    }
}

impl AppModel {
    pub(super) fn schedule_spare_webview(&mut self, cx: &mut Context<Self>) {
        let wanted = self.capabilities.check(Feature::ExtensionWebviews).is_ok()
            && self
                .extensions
                .registry
                .active()
                .any(|extension| extension.manifest.has_pages());
        if !wanted {
            self.webviews.spare = SpareWebview::default();
            return;
        }
        self.webviews.spare.refill = Some(after(cx, SETTLE, |model, cx| {
            model.refill_spare_webview(cx);
        }));
    }

    #[cfg_attr(
        not(test),
        allow(unused_variables, reason = "Only the test webview needs the context")
    )]
    fn refill_spare_webview(&mut self, cx: &mut Context<Self>) {
        if self.webviews.spare.ready() {
            return;
        }
        self.webviews.spare.view = None;
        let span = crate::diagnostics::Span::new("webview.spare", format_args!(""));
        match Spare::new(
            #[cfg(test)]
            cx,
        ) {
            Ok(spare) => self.webviews.spare.view = Some(spare),
            Err(error) => span.stage(format_args!("phase=failed error={error:?}")),
        }
    }
}
