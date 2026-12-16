use muxy_ui_next::{Status, Toast, ToastRegion, motion::NOTICE_TIMEOUT};
use rune::Tx;

use super::{Runner, TimerKey};

#[derive(Default)]
pub(crate) struct Problems {
    pub(crate) error: Option<String>,
    pub(super) notice: Option<(String, Option<String>)>,
    pub(crate) toasts: ToastRegion,
    pub(super) configuration: Option<String>,
    pub(super) dismissed: [Option<String>; 2],
}

impl Problems {
    pub(crate) fn set_error(&mut self, message: Option<String>) {
        if self.dismissed[0].is_none() || self.dismissed[0] != message {
            self.dismissed[0] = None;
            self.error = message.filter(|s| !s.trim().is_empty());
        }
    }

    pub(super) fn configure(&mut self, message: Option<String>) {
        if self.configuration != message {
            self.dismissed[1] = None;
            self.configuration = message;
        }
    }

    pub(super) fn dismiss(&mut self) {
        if self.error.is_some() {
            self.dismissed[0] = self.error.take();
        } else {
            self.dismissed[1].clone_from(&self.configuration);
        }
    }

    pub(super) fn problem(&self) -> Option<(Status, &str)> {
        self.error
            .as_deref()
            .map(|t| (Status::Danger, t))
            .or_else(|| {
                self.configuration
                    .as_deref()
                    .filter(|t| !t.trim().is_empty() && self.configuration != self.dismissed[1])
                    .map(|t| (Status::Warning, t))
            })
    }

    pub(crate) fn sync(&mut self, runner: &mut Runner, tx: &mut Tx) -> bool {
        let problem = self.problem().map(|(status, text)| {
            let (title, body) = match status {
                Status::Danger => text.trim().split_once('\n').unwrap_or((text, "")),
                _ => (text, ""),
            };
            (status, title, body.trim())
        });
        let visible = self
            .toasts
            .get("problem")
            .map(|t| (t.status, t.title.as_str(), t.message.as_str()));
        let changed = problem != visible;
        if changed {
            if let Some((status, title, body)) = problem {
                let toast = Toast {
                    status,
                    title: title.into(),
                    message: body.into(),
                    action: None,
                    timeout: None,
                };
                self.toasts.show("problem", toast, tx);
            } else {
                self.toasts.dismiss("problem", tx);
            }
        }
        let Some((mut title, body)) = self.notice.take() else {
            return changed;
        };
        let mut message = body.unwrap_or_default().trim().to_owned();
        if title.trim().is_empty() {
            title = std::mem::take(&mut message);
        }
        self.toasts.show_managed(
            "notice",
            Toast {
                status: Status::Success,
                title,
                message,
                action: None,
                timeout: Some(NOTICE_TIMEOUT),
            },
            tx,
        );
        runner.timer(TimerKey::Notice, Some(NOTICE_TIMEOUT), tx);
        true
    }
}
