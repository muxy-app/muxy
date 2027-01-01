use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::rc::Rc;

use async_channel::{Receiver, Sender};
use gpui::{Bounds, CursorStyle, Pixels, Window};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSView, NSWorkspace};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString, NSURL};
use objc2_web_kit::WKWebView;
use polybrowser::{Browser, FindOptions, NewWindowPolicy, Rect};
use raw_window_handle::{
    AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle,
};

use super::{CLEAR_MATCH, ENGINE, Event, FOCUS_PAGE, FindStep, Finder, Matches, Options};
use crate::webview::host::{Host, Signal};

const COUNT_IGNORES_CASE: usize = 1;
const COUNT_LIMIT: usize = u32::MAX as usize - 1;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MuxyUIFindDelegate"]
    #[ivars = RefCell<Finder>]
    struct FindDelegate;

    unsafe impl NSObjectProtocol for FindDelegate {}

    impl FindDelegate {
        #[unsafe(method(_webView:didCountMatches:forString:))]
        fn counted(&self, _: &WKWebView, total: usize, _: &NSString) {
            let answer = self.ivars().borrow_mut().counted(total);
            if let Some((done, matches)) = answer {
                done(Some(matches));
            }
        }
    }
);

impl FindDelegate {
    fn attach(page: &WKWebView, mtm: MainThreadMarker) -> Option<Retained<Self>> {
        let supported = page.respondsToSelector(sel!(_countStringMatches:options:maxCount:))
            && page.respondsToSelector(sel!(_setFindDelegate:));
        supported.then(|| {
            let this = Self::alloc(mtm).set_ivars(RefCell::default());
            let delegate: Retained<Self> = unsafe { msg_send![super(this), init] };
            let _: () = unsafe { msg_send![page, _setFindDelegate: &*delegate] };
            delegate
        })
    }
}

pub struct NativeBrowser {
    browser: Browser,
    page: Retained<WKWebView>,
    finder: Option<Retained<FindDelegate>>,
    host: Host,
    sender: Sender<Event>,
    snapshot_id: Cell<u64>,
}

impl std::fmt::Debug for NativeBrowser {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NativeBrowser")
            .field("browser", &self.browser)
            .finish_non_exhaustive()
    }
}

impl NativeBrowser {
    pub const DRAWN_BY_APP: bool = false;

    #[allow(clippy::unused_self)]
    pub fn is_current_navigation(&self, navigation: u64) -> bool {
        navigation == 0
    }
    pub fn capture(
        &self,
        done: impl FnOnce(polybrowser::Result<polybrowser::Image>) + 'static,
    ) -> polybrowser::Result<()> {
        self.browser.snapshot(done)
    }
    #[allow(clippy::unused_self)]
    pub fn accept_frame(&self, _id: u64, _generation: u64) -> bool {
        false
    }

    #[allow(clippy::unused_self)]
    pub fn pointer(&self, _event: crate::webview::Pointer) {}
    #[allow(clippy::unused_self)]
    pub fn key(
        &self,
        _key: &gpui::Keystroke,
        _pressed: bool,
        _clipboard: impl FnOnce() -> Option<String>,
    ) {
    }
    #[allow(clippy::unused_self)]
    pub fn choose(&self, _option: Option<usize>) {}

    pub fn new(
        window: &Window,
        options: &Options<'_>,
    ) -> Result<(Self, Receiver<Event>), crate::ServiceError> {
        let mtm = MainThreadMarker::new().ok_or("browser must be created on the main thread")?;
        let parent = crate::appkit::gpui_view(window)?;
        let mut host = Host::new(parent.clone(), mtm);
        host.container().setFrame(parent.bounds());
        let (sender, receiver) = async_channel::unbounded();
        let events = sender.clone();
        let allows = options.allows;
        let mut builder = Browser::builder()
            .engine(ENGINE)
            .profile(options.profile)
            .devtools(true)
            .new_window_policy(NewWindowPolicy::Block)
            .on_navigation(allows)
            .on_event(move |event| {
                let _ = events.try_send(Event::Page {
                    navigation: 0,
                    event,
                });
            });
        if let Some(url) = options.url {
            builder = builder.url(url);
        }
        let browser = builder
            .build(&Container(host.container()), Rect::default())
            .map_err(|error| error.to_string())?;
        let page = host
            .container()
            .subviews()
            .lastObject()
            .and_then(|view| view.downcast::<WKWebView>().ok())
            .ok_or("the browser view is missing")?;
        let finder = FindDelegate::attach(&page, mtm);
        let keys = sender.clone();
        let clicked = finder.clone();
        host.attach(page.clone(), move |signal| {
            if let (Signal::Clicked, Some(finder)) = (&signal, &clicked) {
                finder.ivars().borrow_mut().lose_place();
            }
            keys.try_send(match signal {
                Signal::Escape => Event::Escape,
                Signal::Shortcut(keystroke) => Event::Shortcut(keystroke),
                Signal::Clicked => Event::Clicked,
            })
            .is_ok()
        });
        Ok((
            Self {
                browser,
                page,
                finder,
                host,
                sender,
                snapshot_id: Cell::new(0),
            },
            receiver,
        ))
    }

    pub fn move_to_window(&self, window: &Window) -> Result<(), String> {
        self.host.move_to(crate::appkit::gpui_view(window)?);
        Ok(())
    }

    pub fn browser(&self) -> &Browser {
        &self.browser
    }

    pub fn find(&self, query: &str, step: FindStep, done: impl FnOnce(Option<Matches>) + 'static) {
        let options = |step| FindOptions {
            backwards: step == FindStep::Previous,
            ..FindOptions::default()
        };
        let Some(finder) = &self.finder else {
            let _ = self.browser.find(query, options(step), move |found| {
                done((!found.unwrap_or(false)).then(Matches::default));
            });
            return;
        };
        let step = finder.ivars().borrow_mut().ask(query, step, Box::new(done));
        if step == FindStep::First {
            let _ = self.browser.evaluate_script(FOCUS_PAGE);
            let _ = self.browser.evaluate_script(CLEAR_MATCH);
        }
        let _ = self.browser.find(query, options(step), |_| {});
        let query = NSString::from_str(query);
        unsafe {
            let _: () = msg_send![&*self.page, _countStringMatches: &*query, options: COUNT_IGNORES_CASE, maxCount: COUNT_LIMIT];
        }
    }

    pub fn clear_find(&self) {
        if let Some(finder) = &self.finder {
            finder.ivars().take();
        }
        if self.page.respondsToSelector(sel!(_hideFindUI)) {
            let _: () = unsafe { msg_send![&*self.page, _hideFindUI] };
        }
        let _ = self.browser.evaluate_script(CLEAR_MATCH);
    }

    pub fn set_shortcuts(&self, modal: bool, shortcuts: Rc<Vec<gpui::Keystroke>>) {
        self.host.set_shortcuts(modal, shortcuts);
    }

    pub fn set_focused(&self, focused: bool) {
        self.host.set_focused(focused);
    }

    pub fn set_grips(&self, grips: &[(Bounds<Pixels>, CursorStyle)]) {
        self.host.set_grips(grips);
    }

    pub fn set_mouse_passthrough(&self, enabled: bool) {
        self.host.set_mouse_passthrough(enabled);
    }

    pub fn sync(&self, bounds: Bounds<Pixels>, clip: Bounds<Pixels>, radius: f64, _scale: f32) {
        self.host.sync(bounds, clip, radius);
    }

    pub fn occlude(&self, occlusions: &[crate::webview::Cover], window: &mut Window) {
        self.host.occlude(occlusions, window);
    }

    pub fn occlude_also(&self, cover: impl Into<crate::webview::Cover>) {
        self.host.occlude_also(cover.into());
    }

    pub fn clicked_within(&self, elapsed: std::time::Duration) -> bool {
        self.host.clicked_within(elapsed)
    }

    pub fn set_visible(&self, visible: bool) {
        self.host.set_visible(visible);
    }

    pub fn focus(&self) {
        self.host.focus();
    }

    pub fn blur(&self) {
        self.host.blur();
    }

    pub fn snapshot(&self) -> u64 {
        let id = self.snapshot_id.get() + 1;
        self.snapshot_id.set(id);
        let sender = self.sender.clone();
        self.host.snapshot(move |image| {
            let _ = sender.try_send(Event::Snapshot { id, image });
        });
        id
    }

    pub fn is_current_snapshot(&self, id: u64) -> bool {
        self.snapshot_id.get() == id
    }
}

impl Drop for NativeBrowser {
    fn drop(&mut self) {
        self.host.blur();
        self.sender.close();
    }
}

struct Container<'a>(&'a NSView);

impl HasWindowHandle for Container<'_> {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let view = NonNull::from(self.0).cast::<c_void>();
        let raw = RawWindowHandle::AppKit(AppKitWindowHandle::new(view));
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

pub fn installed_browsers() -> Vec<(String, std::path::PathBuf)> {
    let Some(page) = NSURL::URLWithString(&NSString::from_str("https://example.com")) else {
        return Vec::new();
    };
    let mut found: Vec<_> = NSWorkspace::sharedWorkspace()
        .URLsForApplicationsToOpenURL(&page)
        .iter()
        .filter_map(|app| {
            let path = std::path::PathBuf::from(app.path()?.to_string());
            let name = path.file_stem()?.to_string_lossy().into_owned();
            Some((name, path))
        })
        .collect();
    found.sort_by_key(|(name, _)| name.to_lowercase());
    found.dedup_by(|a, b| a.0 == b.0);
    found
}
