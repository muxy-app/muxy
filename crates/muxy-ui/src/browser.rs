use crate::webview::{Failure, Snapshot};
use crate::{ServiceError, Support};
pub use polybrowser;
use polybrowser::{BrowserEvent, Engine, Profile};

pub const CAPABILITY: Support = if cfg!(windows) {
    Err(ServiceError::Unsupported)
} else {
    Ok(())
};

#[cfg(not(windows))]
pub const ENGINE: Engine = Engine::WebKit;
#[cfg(windows)]
pub const ENGINE: Engine = Engine::WebView2;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod unsupported;
#[cfg(target_os = "linux")]
pub use crate::webview::linux::browser::{
    NativeBrowser, clear_site_data, close_profile, import_cookies,
};
#[cfg(target_os = "linux")]
pub use linux::installed_browsers;
#[cfg(target_os = "macos")]
pub use macos::{NativeBrowser, installed_browsers};
#[cfg(not(target_os = "linux"))]
pub use polybrowser::{clear_site_data, import_cookies};
#[cfg(windows)]
pub use unsupported::{NativeBrowser, close_profile, installed_browsers};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FindStep {
    First,
    Next,
    Previous,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Matches {
    pub number: usize,
    pub total: usize,
}

#[cfg(not(windows))]
pub(crate) const FOCUS_PAGE: &str = "window.focus()";

#[cfg(not(windows))]
pub(crate) const CLEAR_MATCH: &str = "(() => { const clear = (frame) => { try { frame.getSelection()?.removeAllRanges(); } catch {} for (let i = 0; i < frame.length; i++) clear(frame[i]); }; clear(window); })()";

#[cfg(not(windows))]
pub(crate) type Found = Box<dyn FnOnce(Option<Matches>)>;

#[cfg(not(windows))]
#[derive(Default)]
pub(crate) struct Finder {
    query: String,
    number: usize,
    total: usize,
    waiting: usize,
    done: Option<Found>,
}

#[cfg(not(windows))]
impl Finder {
    pub(crate) fn ask(&mut self, query: &str, step: FindStep, done: Found) -> FindStep {
        let step = if self.total == 0 || self.query != query {
            FindStep::First
        } else {
            step
        };
        self.number = match step {
            FindStep::First => {
                query.clone_into(&mut self.query);
                self.total = 0;
                1
            }
            FindStep::Next => self.number % self.total + 1,
            FindStep::Previous if self.number <= 1 => self.total,
            FindStep::Previous => self.number - 1,
        };
        self.waiting += 1;
        self.done = Some(done);
        step
    }

    pub(crate) fn counted(&mut self, total: usize) -> Option<(Found, Matches)> {
        self.waiting = self.waiting.checked_sub(1)?;
        if self.waiting > 0 {
            return None;
        }
        self.total = total;
        self.number = self.number.min(total);
        let matches = Matches {
            number: self.number,
            total,
        };
        self.done.take().map(|done| (done, matches))
    }

    pub(crate) fn lose_place(&mut self) {
        self.query.clear();
    }
}

#[derive(Debug)]
pub enum ProfileError {
    Runtime(Failure),
    Browser(polybrowser::Error),
}

impl From<polybrowser::Error> for ProfileError {
    fn from(error: polybrowser::Error) -> Self {
        Self::Browser(error)
    }
}

#[derive(Debug)]
pub enum Event {
    Page {
        navigation: u64,
        event: BrowserEvent,
    },
    Surface(crate::webview::Event),
    ContextMenu(gpui::Point<gpui::Pixels>),
    Escape,
    Shortcut(gpui::Keystroke),
    Clicked,
    Snapshot {
        id: u64,
        image: Snapshot,
    },
}

#[derive(Debug)]
pub struct Options<'a> {
    pub profile: &'a Profile,
    pub url: Option<&'a str>,
    pub allows: fn(&str) -> bool,
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::{FindStep, Finder, Matches};
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn the_match_number_follows_each_step_and_only_the_last_request_is_answered() {
        let answers = Rc::new(RefCell::new(Vec::new()));
        let ask = |finder: &mut Finder, query, step| {
            let answers = answers.clone();
            let done = move |matches: Option<Matches>| answers.borrow_mut().extend(matches);
            finder.ask(query, step, Box::new(done))
        };
        let count = |finder: &mut Finder, total| {
            let (done, matches) = finder.counted(total)?;
            done(Some(matches));
            answers
                .borrow()
                .last()
                .map(|last| (last.number, last.total))
        };
        let mut finder = Finder::default();
        assert_eq!(ask(&mut finder, "a", FindStep::First), FindStep::First);
        assert_eq!(count(&mut finder, 3), Some((1, 3)));
        assert_eq!(
            ask(&mut finder, "a", FindStep::Previous),
            FindStep::Previous
        );
        assert_eq!(count(&mut finder, 3), Some((3, 3)));
        ask(&mut finder, "a", FindStep::Next);
        ask(&mut finder, "a", FindStep::Next);
        assert_eq!(count(&mut finder, 3), None);
        assert_eq!(count(&mut finder, 3), Some((2, 3)));
        finder.lose_place();
        assert_eq!(ask(&mut finder, "a", FindStep::Next), FindStep::First);
        finder.lose_place();
        assert_eq!(count(&mut finder, 3), Some((1, 3)));
        assert_eq!(ask(&mut finder, "a", FindStep::Next), FindStep::First);
        assert_eq!(count(&mut finder, 3), Some((1, 3)));
        assert_eq!(ask(&mut finder, "ab", FindStep::Next), FindStep::First);
        assert_eq!(count(&mut finder, 0), Some((0, 0)));
        assert_eq!(answers.borrow().len(), 6);
    }
}
