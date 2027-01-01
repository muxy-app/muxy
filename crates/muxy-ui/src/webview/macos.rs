use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::ptr;
use std::rc::Rc;

use async_channel::{Receiver, Sender};
use block2::{DynBlock, RcBlock};
use gpui::{Bounds, CursorStyle, Pixels, Rgba, Window};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::NSColor;
use objc2_foundation::{
    NSData, NSDictionary, NSError, NSJSONReadingOptions, NSJSONSerialization, NSJSONWritingOptions,
    NSNumber, NSObject, NSObjectNSKeyValueCoding, NSObjectProtocol, NSRect, NSString, NSURL,
    NSURLRequest, NSURLResponse,
};
use objc2_web_kit::{
    WKContentWorld, WKNavigation, WKNavigationAction, WKNavigationActionPolicy,
    WKNavigationDelegate, WKScriptMessage, WKScriptMessageHandlerWithReply, WKUIDelegate,
    WKURLSchemeHandler, WKURLSchemeTask, WKUserContentController, WKUserScript,
    WKUserScriptInjectionTime, WKWebView, WKWebViewConfiguration, WKWindowFeatures,
};

use super::host::{Host, Signal};
use super::queue::{AssetQueue, MAX_READS};
use super::{AssetResult, Event, Failure, Pointer, assets, assets::Source, rules};
use crate::worker::WorkerPool;
use crate::{ServiceError, Support, tr};
use std::path::Path;

pub const CAPABILITY: Support<Failure> = Ok(());
pub(super) const DRAWN_BY_APP: bool = false;
pub(super) fn probe() -> Support<Failure> {
    CAPABILITY
}
pub(super) fn set_data_directory(_directory: &Path) {}

type Reply = RcBlock<dyn Fn(*mut AnyObject, *mut NSString)>;

type AssetTask = Retained<ProtocolObject<dyn WKURLSchemeTask>>;

struct Page {
    source: Source,
    sender: Sender<Event>,
}

struct State {
    page: OnceCell<Page>,
    ready: Cell<bool>,
    worker: WorkerPool,
    sequence: Cell<u64>,
    generation: Cell<u64>,
    snapshot_id: Cell<u64>,
    replies: RefCell<HashMap<u64, Reply>>,
    assets: RefCell<AssetQueue<AssetTask>>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebviewState")
            .field("source", &self.page.get().map(|page| &page.source))
            .finish_non_exhaustive()
    }
}

impl State {
    fn next(&self) -> u64 {
        let id = self.sequence.get() + 1;
        self.sequence.set(id);
        id
    }
    fn cancel_replies(&self) {
        for (_, reply) in self.replies.take() {
            reject(&reply, rules::DOCUMENT_RETIRED);
        }
    }
    fn send(&self, event: Event) -> bool {
        self.page
            .get()
            .is_some_and(|page| page.sender.try_send(event).is_ok())
    }
    fn owns(&self, url: &NSURL) -> bool {
        self.page
            .get()
            .is_some_and(|page| own_url(url, &page.source.owner))
    }
    fn read_assets(&self) {
        let Some(page) = self.page.get() else {
            return;
        };
        loop {
            let Some((id, path)) = self.assets.borrow_mut().start_next() else {
                return;
            };
            let root = page.source.directory.clone();
            let sender = page.sender.clone();
            let spawned = self.worker.try_spawn(move || {
                let result = assets::read(&root, &path).map_err(|error| error.to_string());
                let _ = sender.send_blocking(Event::Asset { id, result });
            });
            if spawned.is_err() {
                let task = self.assets.borrow_mut().finish(id);
                if let Some(task) = task {
                    fail_asset(&task);
                }
            }
        }
    }
}

fn reject(reply: &DynBlock<dyn Fn(*mut AnyObject, *mut NSString)>, error: &str) {
    let error = NSString::from_str(error);
    reply.call((ptr::null_mut(), Retained::as_ptr(&error).cast_mut()));
}

fn own_url(url: &NSURL, owner: &str) -> bool {
    rules::owns(
        rules::scheme(),
        &part(url.scheme()),
        &part(url.host()),
        owner,
    )
}

fn part(text: Option<Retained<NSString>>) -> String {
    text.map_or_else(String::new, |text| text.to_string())
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MuxyUIWebviewDelegate"]
    #[ivars = State]
    #[derive(Debug)]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl WKScriptMessageHandlerWithReply for Delegate {
        #[unsafe(method(userContentController:didReceiveScriptMessage:replyHandler:))]
        fn message(
            &self,
            _: &WKUserContentController,
            message: &WKScriptMessage,
            reply: &DynBlock<dyn Fn(*mut AnyObject, *mut NSString)>,
        ) {
            let state = self.ivars();
            let frame = unsafe { message.frameInfo() };
            if !unsafe { frame.isMainFrame() }
                || !unsafe { frame.request() }
                    .URL()
                    .is_some_and(|url| state.owns(&url))
            {
                reject(reply, rules::NOT_MAIN_DOCUMENT);
                return;
            }
            let body = unsafe { message.body() };
            let data = unsafe {
                NSJSONSerialization::dataWithJSONObject_options_error(
                    &body,
                    NSJSONWritingOptions::FragmentsAllowed,
                )
            };
            let Ok(data) = data else {
                reject(reply, rules::INVALID_MESSAGE);
                return;
            };
            if !rules::admits_message(data.len(), state.replies.borrow().len()) {
                reject(reply, rules::REQUEST_LIMIT);
                return;
            }
            let json = String::from_utf8_lossy(&data.to_vec()).into_owned();
            let id = state.next();
            state.replies.borrow_mut().insert(id, reply.copy());
            if !state.send(Event::Message {
                id,
                generation: state.generation.get(),
                json,
            }) {
                state.replies.borrow_mut().remove(&id);
                reject(reply, rules::QUEUE_FULL);
            }
        }
    }

    unsafe impl WKNavigationDelegate for Delegate {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn policy(
            &self,
            _: &WKWebView,
            action: &WKNavigationAction,
            completion: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let allowed = unsafe { action.request() }.URL().is_some_and(|url| {
                rules::may_navigate(
                    rules::scheme(),
                    &part(url.scheme()),
                    &part(url.host()),
                    self.ivars()
                        .page
                        .get()
                        .map(|page| page.source.owner.as_str()),
                )
            });
            completion.call((if allowed {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            },));
        }
        #[unsafe(method(webView:didCommitNavigation:))]
        fn committed(&self, _: &WKWebView, _: Option<&WKNavigation>) {
            let state = self.ivars();
            if state.page.get().is_none() {
                return;
            }
            state.cancel_replies();
            state.generation.set(state.generation.get() + 1);
            state.send(Event::Navigated);
        }
        #[unsafe(method(webView:didFinishNavigation:))]
        fn loaded(&self, _: &WKWebView, _: Option<&WKNavigation>) {
            self.ivars().ready.set(true);
            self.ivars().send(Event::Loaded);
        }
        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn failed(&self, _: &WKWebView, _: Option<&WKNavigation>, error: &NSError) {
            self.ivars()
                .send(Event::Failed(error.localizedDescription().to_string()));
        }
        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn terminated(&self, _: &WKWebView) {
            self.ivars().ready.set(false);
            self.ivars().cancel_replies();
            self.ivars().send(Event::Failed(
                tr!("Web content process terminated").to_string(),
            ));
        }
    }

    unsafe impl WKUIDelegate for Delegate {
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn popup(
            &self,
            _: &WKWebView,
            _: &WKWebViewConfiguration,
            _: &WKNavigationAction,
            _: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            None
        }
    }

    unsafe impl WKURLSchemeHandler for Delegate {
        #[unsafe(method(webView:startURLSchemeTask:))]
        fn start(&self, _: &WKWebView, task: &ProtocolObject<dyn WKURLSchemeTask>) {
            let state = self.ivars();
            let path = (unsafe { task.request() })
                .URL()
                .filter(|url| state.owns(url))
                .and_then(|url| url.path());
            let Some(path) = path else {
                fail_asset(task);
                return;
            };
            let pushed = state.assets.borrow_mut().push(
                state.next(),
                Retained::from(task),
                path.to_string(),
            );
            match pushed {
                Ok(()) => state.read_assets(),
                Err(task) => fail_asset(&task),
            }
        }
        #[unsafe(method(webView:stopURLSchemeTask:))]
        fn stop(&self, _: &WKWebView, task: &ProtocolObject<dyn WKURLSchemeTask>) {
            self.ivars()
                .assets
                .borrow_mut()
                .cancel(|current| ptr::eq(&raw const **current, task));
        }
    }
);

fn fail_asset(task: &ProtocolObject<dyn WKURLSchemeTask>) {
    let error = unsafe {
        NSError::errorWithDomain_code_userInfo(&NSString::from_str("MuxyUIWebviewAsset"), 1, None)
    };
    unsafe {
        task.didFailWithError(&error);
    }
}

#[derive(Debug)]
struct Shell {
    view: Retained<WKWebView>,
    delegate: Retained<Delegate>,
}

impl Shell {
    fn new() -> Result<Self, ServiceError> {
        let mtm = MainThreadMarker::new().ok_or("webview must be created on the main thread")?;
        let delegate = Delegate::alloc(mtm).set_ivars(State {
            page: OnceCell::new(),
            ready: Cell::new(false),
            worker: WorkerPool::new("webview-assets", 2, MAX_READS)
                .map_err(|error| error.to_string())?,
            sequence: Cell::new(0),
            generation: Cell::new(0),
            snapshot_id: Cell::new(0),
            replies: RefCell::default(),
            assets: RefCell::default(),
        });
        let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
        let configuration = unsafe { WKWebViewConfiguration::new(mtm) };
        unsafe {
            configuration.setURLSchemeHandler_forURLScheme(
                Some(ProtocolObject::from_ref(&*delegate)),
                &NSString::from_str(rules::scheme()),
            );
            configuration
                .userContentController()
                .addScriptMessageHandlerWithReply_contentWorld_name(
                    ProtocolObject::from_ref(&*delegate),
                    &WKContentWorld::pageWorld(mtm),
                    &NSString::from_str(rules::handler()),
                );
        }
        disable_peer_connections(&configuration);
        let view = unsafe {
            WKWebView::initWithFrame_configuration(
                WKWebView::alloc(mtm),
                NSRect::ZERO,
                &configuration,
            )
        };
        unsafe {
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            view.setUIDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        }
        view.setWantsLayer(true);
        unsafe {
            view.setValue_forKey(
                Some(&NSNumber::new_bool(false)),
                &NSString::from_str("drawsBackground"),
            );
        }
        Ok(Self { view, delegate })
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        let state = self.delegate.ivars();
        state.cancel_replies();
        if let Some(page) = state.page.get() {
            page.sender.close();
        }
        unsafe {
            self.view.stopLoading();
            self.view.setNavigationDelegate(None);
            self.view.setUIDelegate(None);
            let controller = self.view.configuration().userContentController();
            controller.removeAllScriptMessageHandlers();
            controller.removeAllUserScripts();
        }
        let assets = state.assets.borrow_mut().drain();
        drop(assets);
        self.view.removeFromSuperview();
    }
}

#[derive(Debug)]
pub(super) struct Spare(Shell);

impl Spare {
    pub(super) fn new() -> Result<Self, ServiceError> {
        let shell = Shell::new()?;
        unsafe {
            shell
                .view
                .loadHTMLString_baseURL(&NSString::from_str("<!doctype html>"), None);
        }
        Ok(Self(shell))
    }

    pub(super) fn ready(&self) -> bool {
        self.0.delegate.ivars().ready.get()
    }
}

#[derive(Debug)]
pub(super) struct NativeWebview {
    shell: Shell,
    host: Host,
    background: Cell<Option<Rgba>>,
}

impl NativeWebview {
    pub(super) fn new(
        window: &Window,
        spare: Option<Spare>,
        source: Source,
        script: &str,
        background: Rgba,
    ) -> Result<(Self, Receiver<Event>), ServiceError> {
        let url = source.entry_url().map_err(|error| error.to_string())?;
        let url = NSURL::URLWithString(&NSString::from_str(&url)).ok_or("invalid entry URL")?;
        let parent = crate::appkit::gpui_view(window)?;
        let shell = spare.map_or_else(Shell::new, |spare| Ok(spare.0))?;
        let view = &shell.view;
        let (sender, receiver) = async_channel::bounded(256);
        shell
            .delegate
            .ivars()
            .page
            .set(Page {
                source,
                sender: sender.clone(),
            })
            .map_err(|_| "webview already shows a page")?;
        let mtm = view.mtm();
        let controller = unsafe { view.configuration().userContentController() };
        install_script(&controller, script, mtm);
        unsafe { view.setUnderPageBackgroundColor(Some(&background_color(background))) };
        let mut host = Host::new(parent, mtm);
        host.container().addSubview(view);
        host.attach(view.clone(), move |signal| match signal {
            Signal::Escape => sender.try_send(Event::Escape).is_ok(),
            Signal::Shortcut(keystroke) => sender.try_send(Event::Shortcut(keystroke)).is_ok(),
            Signal::Clicked => false,
        });
        unsafe {
            view.loadRequest(&NSURLRequest::requestWithURL(&url));
        }
        Ok((
            Self {
                shell,
                host,
                background: Cell::new(Some(background)),
            },
            receiver,
        ))
    }

    fn state(&self) -> &State {
        self.shell.delegate.ivars()
    }

    pub(super) fn set_shortcuts(&self, modal: bool, shortcuts: Rc<Vec<gpui::Keystroke>>) {
        self.host.set_shortcuts(modal, shortcuts);
    }

    pub(super) fn set_focused(&self, focused: bool) {
        self.host.set_focused(focused);
    }

    pub(super) fn take_click(&self) -> bool {
        self.host.take_click()
    }

    pub(super) fn set_grips(&self, grips: &[(Bounds<Pixels>, CursorStyle)]) {
        self.host.set_grips(grips);
    }

    pub(super) fn set_mouse_passthrough(&self, enabled: bool) {
        self.host.set_mouse_passthrough(enabled);
    }

    pub(super) fn set_hit_regions(&self, regions: Option<&[Bounds<Pixels>]>) {
        self.host.set_hit_regions(regions);
    }

    pub(super) fn move_to_window(&self, window: &Window) -> Result<(), String> {
        self.host.move_to(crate::appkit::gpui_view(window)?);
        Ok(())
    }

    pub(super) fn order_front(views: &[&Self]) {
        let hosts: Vec<_> = views.iter().map(|view| &view.host).collect();
        Host::order_front(&hosts);
    }

    pub(super) fn generation(&self) -> u64 {
        self.state().generation.get()
    }

    pub(super) fn install_script(&self, script: &str) {
        let controller = unsafe { self.shell.view.configuration().userContentController() };
        install_script(&controller, script, self.shell.view.mtm());
    }

    pub(super) fn evaluate(&self, script: &str) {
        unsafe {
            self.shell
                .view
                .evaluateJavaScript_completionHandler(&NSString::from_str(script), None);
        }
    }

    pub(super) fn reply(&self, id: u64, generation: u64, json: &str) {
        if self.generation() != generation {
            return;
        }
        let Some(reply) = self.state().replies.borrow_mut().remove(&id) else {
            return;
        };
        let data = NSData::with_bytes(json.as_bytes());
        match NSJSONSerialization::JSONObjectWithData_options_error(
            &data,
            NSJSONReadingOptions::FragmentsAllowed,
        ) {
            Ok(value) => reply.call((Retained::as_ptr(&value).cast_mut(), ptr::null_mut())),
            Err(_) => reject(&reply, rules::INVALID_RESPONSE),
        }
    }

    pub(super) fn complete_asset(&self, id: u64, result: AssetResult) {
        let state = self.state();
        let task = state.assets.borrow_mut().finish(id);
        state.read_assets();
        let Some(task) = task else {
            return;
        };
        let Ok((bytes, mime)) = result else {
            fail_asset(&task);
            return;
        };
        let Some(url) = (unsafe { task.request() }).URL() else {
            fail_asset(&task);
            return;
        };
        let Ok(length) = isize::try_from(bytes.len()) else {
            fail_asset(&task);
            return;
        };
        let Some(response) = asset_response(&url, mime, length) else {
            fail_asset(&task);
            return;
        };
        unsafe {
            task.didReceiveResponse(&response);
            task.didReceiveData(&NSData::with_bytes(&bytes));
            task.didFinish();
        }
    }

    pub(super) fn sync(
        &self,
        bounds: Bounds<Pixels>,
        clip: Bounds<Pixels>,
        background: Rgba,
        radius: f64,
        _scale: f32,
    ) {
        if self.background.replace(Some(background)) != Some(background) {
            unsafe {
                self.shell
                    .view
                    .setUnderPageBackgroundColor(Some(&background_color(background)));
            }
        }
        self.host.sync(bounds, clip, radius);
    }

    pub(super) fn square_top_corners(&self) {
        self.host.square_top_corners();
    }

    pub(super) fn occlude(&self, occlusions: &[super::Cover], window: &mut Window) {
        self.host.occlude(occlusions, window);
    }

    pub(super) fn occlude_also(&self, cover: super::Cover) {
        self.host.occlude_also(cover);
    }

    pub(super) fn set_visible(&self, visible: bool) {
        self.host.set_visible(visible);
    }

    pub(super) fn focus(&self) {
        self.host.focus();
    }

    pub(super) fn blur(&self) {
        self.host.blur();
    }

    pub(super) fn snapshot(&self) {
        let delegate = self.shell.delegate.clone();
        let state = delegate.ivars();
        let id = state.next();
        let generation = state.generation.get();
        state.snapshot_id.set(id);
        self.host.snapshot(move |image| {
            let state = delegate.ivars();
            if state.snapshot_id.get() == id && state.generation.get() == generation {
                state.send(Event::Snapshot {
                    id,
                    generation,
                    image,
                });
            }
        });
    }

    pub(super) fn accept_snapshot(&self, id: u64, generation: u64) -> bool {
        let state = self.state();
        state.snapshot_id.get() == id && state.generation.get() == generation
    }
    #[allow(clippy::unused_self)]
    pub(super) fn pointer(&self, _event: Pointer) {}
    #[allow(clippy::unused_self)]
    pub(super) fn key(
        &self,
        _key: &gpui::Keystroke,
        _pressed: bool,
        _clipboard: impl FnOnce() -> Option<String>,
    ) {
    }
    #[allow(clippy::unused_self)]
    pub(super) fn choose(&self, _option: Option<usize>) {}
}

fn disable_peer_connections(configuration: &WKWebViewConfiguration) {
    unsafe {
        let preferences: Retained<AnyObject> = msg_send![configuration, preferences];
        let setter = sel!(_setPeerConnectionEnabled:);
        let responds: bool = msg_send![&preferences, respondsToSelector: setter];
        if responds {
            let _: () = msg_send![&preferences, _setPeerConnectionEnabled: false];
        }
    }
}

fn install_script(controller: &WKUserContentController, source: &str, mtm: MainThreadMarker) {
    unsafe {
        controller.removeAllUserScripts();
        controller.addUserScript(
            &WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                WKUserScript::alloc(mtm),
                &NSString::from_str(source),
                WKUserScriptInjectionTime::AtDocumentStart,
                true,
            ),
        );
    }
}

impl Drop for NativeWebview {
    fn drop(&mut self) {
        self.host.blur();
    }
}

fn background_color(background: Rgba) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(
        f64::from(background.r),
        f64::from(background.g),
        f64::from(background.b),
        if background.a <= 0.0 { 0.0 } else { 1.0 },
    )
}

fn asset_response(
    url: &NSURL,
    content_type: &str,
    length: isize,
) -> Option<Retained<NSURLResponse>> {
    let headers = NSDictionary::from_slices(
        &[
            &*NSString::from_str("Content-Type"),
            &*NSString::from_str("Content-Length"),
            &*NSString::from_str("Cache-Control"),
            &*NSString::from_str("Content-Security-Policy"),
        ],
        &[
            &*NSString::from_str(content_type),
            &*NSString::from_str(&length.to_string()),
            &*NSString::from_str("no-store"),
            &*NSString::from_str(&rules::content_security_policy(rules::scheme())),
        ],
    );
    objc2_foundation::NSHTTPURLResponse::initWithURL_statusCode_HTTPVersion_headerFields(
        objc2_foundation::NSHTTPURLResponse::alloc(),
        url,
        200,
        Some(&NSString::from_str("HTTP/1.1")),
        Some(&headers),
    )
    .map(Retained::into_super)
}
