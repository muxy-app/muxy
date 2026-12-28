use super::{AppModel, ConnectionState};
use muxy_ui::motion::VisibilityMotion;
use muxy_ui::runtime;
use muxy_ui::task::after;
use muxy_ui::toast::ToastKind;
use std::time::Duration;

pub(crate) const TOAST_TRANSITION: Duration = Duration::from_millis(200);
const SHORTEST_NOTICE: Duration = Duration::from_secs(3);
const LONGEST_NOTICE: Duration = Duration::from_secs(20);
const READING_TIME_PER_CHARACTER: Duration = Duration::from_millis(60);
const KEPT_PROBLEMS: usize = 8;
const SHOWN_PROBLEMS: usize = 3;

pub(crate) type Covers =
    std::rc::Rc<std::cell::RefCell<Vec<(runtime::WindowId, runtime::Bounds<runtime::Pixels>)>>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ToastSource {
    Error(u64),
    Configuration,
    Notice(u64),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Problem<'a> {
    pub(crate) source: ToastSource,
    pub(crate) kind: ToastKind,
    pub(crate) title: &'a str,
    pub(crate) detail: Option<&'a str>,
}

pub(crate) struct KeptProblem {
    kind: ToastKind,
    title: String,
    detail: Option<String>,
    serial: u64,
    outage: bool,
}

pub(crate) struct EarlierErrors {
    raised: u64,
    standing: Vec<String>,
}

pub(crate) struct Toast {
    pub(crate) source: ToastSource,
    pub(crate) kind: ToastKind,
    pub(crate) message: String,
    pub(crate) body: Option<String>,
    pub(crate) motion: VisibilityMotion,
    closing: bool,
}

impl Toast {
    fn showing(problem: Problem<'_>, cx: &runtime::Context<AppModel>) -> Self {
        Self {
            source: problem.source,
            kind: problem.kind,
            message: problem.title.to_owned(),
            body: problem.detail.map(str::to_owned),
            motion: VisibilityMotion::showing(TOAST_TRANSITION, cx.background_executor().clone()),
            closing: false,
        }
    }

    fn matches(&self, problem: Problem<'_>) -> bool {
        !self.closing
            && self.source == problem.source
            && self.kind == problem.kind
            && self.message == problem.title
            && self.body.as_deref() == problem.detail
    }

    fn close(&mut self) {
        self.closing = true;
        self.motion.hide();
    }
}

fn reading_time(message: &str, body: Option<&str>) -> Duration {
    let characters = message.chars().count() + body.map_or(0, |body| body.chars().count());
    READING_TIME_PER_CHARACTER
        .saturating_mul(u32::try_from(characters).unwrap_or(u32::MAX))
        .clamp(SHORTEST_NOTICE, LONGEST_NOTICE)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BannerKind {
    Error = 0,
    Configuration = 1,
}

impl AppModel {
    pub(crate) fn sync_toast(&mut self, cx: &mut runtime::Context<Self>) {
        self.toast_covers.borrow_mut().clear();
        self.sync_problem_toasts(cx);
        self.sync_notice_toast(cx);
    }

    fn sync_problem_toasts(&mut self, cx: &runtime::Context<Self>) {
        let mut previous = std::mem::take(&mut self.problem_toasts);
        let mut closing = Vec::new();
        for index in (0..previous.len()).rev() {
            if previous[index].closing {
                closing.push((index, previous.remove(index)));
            }
        }
        let mut toasts: Vec<_> = self
            .problems()
            .take(SHOWN_PROBLEMS)
            .map(
                |problem| match previous.iter().position(|toast| toast.matches(problem)) {
                    Some(index) => previous.remove(index),
                    None => Toast::showing(problem, cx),
                },
            )
            .collect();
        for (index, toast) in closing.into_iter().rev() {
            toasts.insert(index.min(toasts.len()), toast);
        }
        self.problem_toasts = toasts;
    }

    fn sync_notice_toast(&mut self, cx: &mut runtime::Context<Self>) {
        let Some(message) = self.notice.clone() else {
            if self
                .notice_toast
                .as_ref()
                .is_some_and(|toast| !toast.closing)
            {
                self.notice_toast = None;
                self.notice_task = None;
                self.notice_hovered = false;
            }
            return;
        };
        let problem = Problem {
            source: ToastSource::Notice(self.notice_serial),
            kind: self.notice_kind,
            title: &message,
            detail: self.notice_body.as_deref(),
        };
        if self
            .notice_toast
            .as_ref()
            .is_some_and(|toast| toast.matches(problem))
        {
            return;
        }
        self.notice_toast = Some(Toast::showing(problem, cx));
        self.notice_task = None;
        if !self.notice_hovered {
            self.start_notice_timer(cx);
        }
    }

    fn start_notice_timer(&mut self, cx: &mut runtime::Context<Self>) {
        let Some(toast) = self.notice_toast.as_ref().filter(|toast| !toast.closing) else {
            return;
        };
        let source = toast.source;
        let duration = reading_time(&toast.message, toast.body.as_deref());
        self.notice_task = Some(after(cx, duration, move |model, cx| {
            if source == ToastSource::Notice(model.notice_serial) {
                model.dismiss_notice(cx);
            }
        }));
    }

    pub(crate) fn hover_notice(&mut self, hovered: bool, cx: &mut runtime::Context<Self>) {
        if self.notice_toast.as_ref().is_none_or(|toast| toast.closing) {
            return;
        }
        self.notice_hovered = hovered;
        if hovered {
            self.notice_task = None;
        } else {
            self.start_notice_timer(cx);
        }
    }

    pub(crate) fn dismiss_notice(&mut self, cx: &mut runtime::Context<Self>) {
        let Some(toast) = self.notice_toast.as_mut().filter(|toast| !toast.closing) else {
            return;
        };
        let source = toast.source;
        toast.close();
        self.notice_hovered = false;
        if source == ToastSource::Notice(self.notice_serial) {
            self.notice = None;
            self.notice_body = None;
        }
        self.notice_task = Some(after(cx, TOAST_TRANSITION, move |model, cx| {
            if model
                .notice_toast
                .as_ref()
                .is_some_and(|toast| toast.closing && toast.source == source)
            {
                model.notice_toast = None;
            }
            cx.notify();
        }));
        cx.notify();
    }

    pub(crate) fn dismiss_top_toast(&mut self, cx: &mut runtime::Context<Self>) {
        if self.problems().next().is_some() {
            self.dismiss_problem(cx);
        } else {
            self.dismiss_notice(cx);
        }
    }

    pub(crate) fn has_toast(&self) -> bool {
        self.notice.is_some() || self.problems().next().is_some()
    }

    pub(crate) fn covered_by_toast(
        &self,
        window: &runtime::Window,
        position: runtime::Point<runtime::Pixels>,
    ) -> bool {
        let id = window.window_handle().window_id();
        self.toast_covers
            .borrow()
            .iter()
            .any(|(window, bounds)| *window == id && bounds.contains(&position))
    }

    pub(crate) fn problems(&self) -> impl Iterator<Item = Problem<'_>> {
        let kept = self.kept_problems.iter().map(|problem| Problem {
            source: ToastSource::Error(problem.serial),
            kind: problem.kind,
            title: &problem.title,
            detail: problem.detail.as_deref(),
        });
        let configuration = self
            .shown_banner(BannerKind::Configuration)
            .map(|title| Problem {
                source: ToastSource::Configuration,
                kind: ToastKind::Warning,
                title,
                detail: None,
            });
        self.current_error()
            .into_iter()
            .chain(kept)
            .chain(configuration)
    }

    fn current_error(&self) -> Option<Problem<'_>> {
        self.shown_banner(BannerKind::Error).map(|title| Problem {
            source: ToastSource::Error(self.error_serial),
            kind: ToastKind::Error,
            title,
            detail: self.error_detail.as_deref(),
        })
    }

    fn shown_banner(&self, kind: BannerKind) -> Option<&str> {
        match kind {
            BannerKind::Error => self.error.as_deref(),
            BannerKind::Configuration => self.configuration_error.as_deref(),
        }
        .filter(|message| {
            !message.trim().is_empty()
                && self.dismissed_banners[kind as usize].as_deref() != Some(*message)
        })
    }

    pub(crate) fn visible_error(&self) -> Option<&str> {
        self.problems()
            .find(|problem| problem.kind == ToastKind::Error)
            .map(|problem| problem.title)
    }

    pub(crate) fn dismiss_banner(&mut self, kind: BannerKind) {
        self.dismissed_banners[kind as usize].clone_from(match kind {
            BannerKind::Error => &self.error,
            BannerKind::Configuration => &self.configuration_error,
        });
    }

    pub(crate) fn dismiss_problem(&mut self, cx: &mut runtime::Context<Self>) {
        let Some(source) = self.problems().next().map(|problem| problem.source) else {
            return;
        };
        self.dismiss_toast(source, cx);
    }

    pub(crate) fn dismiss_error(&mut self, cx: &mut runtime::Context<Self>) {
        let Some(source) = self
            .problems()
            .find(|problem| problem.kind == ToastKind::Error)
            .map(|problem| problem.source)
        else {
            return;
        };
        self.dismiss_toast(source, cx);
    }

    pub(crate) fn dismiss_toast(&mut self, source: ToastSource, cx: &mut runtime::Context<Self>) {
        match source {
            ToastSource::Error(serial) => {
                if serial == self.error_serial {
                    self.dismiss_banner(BannerKind::Error);
                }
                self.kept_problems
                    .retain(|problem| problem.serial != serial);
            }
            ToastSource::Configuration => self.dismiss_banner(BannerKind::Configuration),
            ToastSource::Notice(_) => return self.dismiss_notice(cx),
        }
        if let Some(toast) = self
            .problem_toasts
            .iter_mut()
            .find(|toast| !toast.closing && toast.source == source)
        {
            toast.close();
        }
        self.problem_task = Some(after(cx, TOAST_TRANSITION, |model, cx| {
            model.problem_toasts.retain(|toast| !toast.closing);
            cx.notify();
        }));
        cx.notify();
    }

    fn next_problem_serial(&mut self) -> u64 {
        self.problem_serial = self.problem_serial.wrapping_add(1);
        self.problem_serial
    }

    fn keep_problem(&mut self, problem: KeptProblem) {
        self.kept_problems
            .retain(|kept| kept.title != problem.title || kept.detail != problem.detail);
        self.kept_problems.insert(0, problem);
        if self.kept_problems.len() > KEPT_PROBLEMS
            && let Some(oldest) = self
                .kept_problems
                .iter()
                .rposition(|kept| kept.kind == ToastKind::Error)
        {
            self.kept_problems.remove(oldest);
        }
    }

    fn replace_error(&mut self, error: Option<String>, detail: Option<String>) {
        let outage = self.servers.local.connection != ConnectionState::Ready;
        self.errors_raised = self.errors_raised.wrapping_add(u64::from(error.is_some()));
        if self.error == error && self.error_detail == detail {
            self.error_outage = outage;
            return;
        }
        if let Some(title) = &error {
            let previous = self.current_error().map(|problem| KeptProblem {
                kind: problem.kind,
                title: problem.title.to_owned(),
                detail: problem.detail.map(str::to_owned),
                serial: self.error_serial,
                outage: self.error_outage,
            });
            self.kept_problems
                .retain(|kept| kept.title != *title || kept.detail != detail);
            if let Some(previous) = previous {
                self.keep_problem(previous);
            }
        }
        if self.error != error {
            self.dismissed_banners[BannerKind::Error as usize] = None;
        }
        self.error = error;
        self.error_detail = detail;
        self.error_outage = outage;
        self.error_serial = self.next_problem_serial();
    }

    pub(super) fn set_banner_error(&mut self, error: Option<String>) {
        self.replace_error(error, None);
    }

    pub(super) fn resolve_outage_errors(&mut self) {
        self.kept_problems.retain(|kept| !kept.outage);
        if self.error_outage {
            self.set_banner_error(None);
        }
    }

    pub(crate) fn take_error_raised_since(&mut self, before: &EarlierErrors) -> Option<String> {
        let error = self
            .error
            .clone()
            .filter(|_| self.errors_raised != before.raised)?;
        if !before.standing.contains(&error) {
            self.resolve_error(&error);
        }
        Some(error)
    }

    pub(crate) fn earlier_errors(&self) -> EarlierErrors {
        EarlierErrors {
            raised: self.errors_raised,
            standing: self
                .kept_problems
                .iter()
                .filter(|kept| kept.kind == ToastKind::Error)
                .map(|kept| &kept.title)
                .chain(&self.error)
                .cloned()
                .collect(),
        }
    }

    pub(super) fn resolve_error(&mut self, message: &str) {
        self.kept_problems
            .retain(|kept| kept.kind != ToastKind::Error || kept.title != message);
        if self.error.as_deref() == Some(message) {
            self.set_banner_error(None);
        }
    }

    pub(crate) fn fail_detail(
        &mut self,
        title: String,
        detail: &str,
        cx: &mut runtime::Context<Self>,
    ) {
        let detail = Some(detail.trim().to_owned()).filter(|detail| !detail.is_empty());
        self.replace_error(Some(title), detail);
        self.dismissed_banners[BannerKind::Error as usize] = None;
        self.error_serial = self.next_problem_serial();
        cx.notify();
    }

    pub(crate) fn keep_warning(
        &mut self,
        title: String,
        detail: Option<String>,
        cx: &mut runtime::Context<Self>,
    ) {
        let serial = self.next_problem_serial();
        self.keep_problem(KeptProblem {
            kind: ToastKind::Warning,
            title,
            detail,
            serial,
            outage: false,
        });
        cx.notify();
    }

    pub(crate) fn show_notice(&mut self, notice: String, cx: &mut runtime::Context<Self>) {
        self.show_toast(notice, None, cx);
    }

    pub(crate) fn show_refusal(&mut self, notice: String, cx: &mut runtime::Context<Self>) {
        self.show_toast_as(ToastKind::Warning, notice, None, cx);
    }

    pub(crate) fn show_toast(
        &mut self,
        title: String,
        body: Option<String>,
        cx: &mut runtime::Context<Self>,
    ) {
        self.show_toast_as(ToastKind::Success, title, body, cx);
    }

    pub(crate) fn show_toast_as(
        &mut self,
        kind: ToastKind,
        title: String,
        body: Option<String>,
        cx: &mut runtime::Context<Self>,
    ) {
        self.notice_kind = kind;
        self.notice_body = body
            .map(|body| body.trim().to_owned())
            .filter(|body| !body.is_empty());
        self.notice = Some(if title.trim().is_empty() {
            self.notice_body.take().unwrap_or_default()
        } else {
            title
        });
        self.notice_serial = self.notice_serial.wrapping_add(1);
        cx.notify();
    }

    pub(super) fn set_configuration_error(&mut self, error: Option<String>) {
        if self.configuration_error != error {
            self.dismissed_banners[BannerKind::Configuration as usize] = None;
        }
        self.configuration_error = error;
    }
}
