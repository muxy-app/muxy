use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ptr;

use block2::{DynBlock, RcBlock};
use objc2_foundation::{NSJSONReadingOptions, NSJSONSerialization, NSJSONWritingOptions};
use objc2_web_kit::{
    WKContentWorld, WKScriptMessage, WKScriptMessageHandlerWithReply, WKUserContentController,
    WKUserScript, WKUserScriptInjectionTime,
};
type Reply = RcBlock<dyn Fn(*mut AnyObject, *mut NSString)>;
use muxy_app_core::webview::WebviewDescriptor;
use muxy_core::worker::WorkerPool;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{
    NSData, NSDictionary, NSError, NSObject, NSObjectProtocol, NSRect, NSString, NSURL,
    NSURLRequest, NSURLResponse,
};
use objc2_web_kit::{
    WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKURLSchemeHandler,
    WKURLSchemeTask, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
};
use rune::{AppHandle, NativeView, NativeViewId};

use super::{Desktop, Native, PaneId, assets, assets::Source, host, rules};

pub(super) struct State {
    source: Source,
    handle: AppHandle<Desktop>,
    pane: PaneId,
    slot: NativeViewId,
    worker: WorkerPool,
    sequence: Cell<u64>,
    replies: RefCell<HashMap<u64, Reply>>,
    assets: RefCell<HashMap<u64, Retained<ProtocolObject<dyn WKURLSchemeTask>>>>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebviewState")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

impl State {
    fn next(&self) -> u64 {
        let id = self.sequence.get() + 1;
        self.sequence.set(id);
        id
    }
}

fn own_url(url: &NSURL, owner: &str) -> bool {
    rules::owns(&part(url.scheme()), &part(url.host()), owner)
}

fn part(text: Option<Retained<NSString>>) -> String {
    text.map_or_else(String::new, |text| text.to_string())
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MuxyWebviewDelegate"]
    #[ivars = State]
    #[derive(Debug)]
    pub(super) struct Delegate;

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
                    .is_some_and(|url| own_url(&url, &state.source.owner))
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
            let (pane, slot) = (state.pane, state.slot);
            let handle = state.handle.clone();
            state.handle.update(move |d, tx| {
                if d.pages.slot(pane) != Some(slot) {
                    return;
                }
                let respond = Box::new(move |result: String| {
                    handle.update(move |d, _| {
                        if let Some(page) = d.pages.hosts.get(&pane)
                            && page.slot.id() == slot
                            && let Ok(Some(n)) = &page.native
                            && let Some(delegate) = &n.extension
                        {
                            delegate.reply(id, &result);
                        }
                    });
                });
                super::super::bridge::receive(d, tx, pane, json, respond);
            });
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
                    &part(url.scheme()),
                    &part(url.host()),
                    &self.ivars().source.owner,
                )
            });
            completion.call((if allowed {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            },));
        }
    }

    unsafe impl WKURLSchemeHandler for Delegate {
        #[unsafe(method(webView:startURLSchemeTask:))]
        fn start(&self, _: &WKWebView, task: &ProtocolObject<dyn WKURLSchemeTask>) {
            let state = self.ivars();
            let Some(url) = (unsafe { task.request() })
                .URL()
                .filter(|url| own_url(url, &state.source.owner))
            else {
                fail_asset(task);
                return;
            };
            let Some(path) = url.path() else {
                fail_asset(task);
                return;
            };
            if !rules::admits_asset(state.assets.borrow().len()) {
                fail_asset(task);
                return;
            }
            let id = state.next();
            state.assets.borrow_mut().insert(id, Retained::from(task));
            let root = state.source.directory.clone();
            let relative = path.to_string();
            let handle = state.handle.clone();
            let (pane, slot) = (state.pane, state.slot);
            if state
                .worker
                .try_spawn(move || {
                    let result = assets::read(&root, &relative);
                    handle.update_if(move |d, _| {
                        if let Some(page) = d.pages.hosts.get(&pane)
                            && page.slot.id() == slot
                            && let Ok(Some(native)) = &page.native
                            && let Some(delegate) = &native.extension
                        {
                            delegate.complete(id, result);
                        }
                        false
                    });
                })
                .is_err()
            {
                state.assets.borrow_mut().remove(&id);
                fail_asset(task);
            }
        }
        #[unsafe(method(webView:stopURLSchemeTask:))]
        fn stop(&self, _: &WKWebView, task: &ProtocolObject<dyn WKURLSchemeTask>) {
            self.ivars()
                .assets
                .borrow_mut()
                .retain(|_, current| !ptr::eq(&raw const **current, task));
        }
    }
);

fn reject(reply: &DynBlock<dyn Fn(*mut AnyObject, *mut NSString)>, error: &str) {
    let error = NSString::from_str(error);
    reply.call((ptr::null_mut(), Retained::as_ptr(&error).cast_mut()));
}

fn fail_asset(task: &ProtocolObject<dyn WKURLSchemeTask>) {
    let error = unsafe {
        NSError::errorWithDomain_code_userInfo(&NSString::from_str("MuxyWebviewAsset"), 1, None)
    };
    unsafe {
        task.didFailWithError(&error);
    }
}

use muxy_app_core::extensions::panels::Rect;
use objc2_foundation::NSPoint;

#[derive(Default)]
struct Regions {
    hits: Option<Vec<Rect>>,
    drags: Vec<Rect>,
    edges: [f64; 2],
}

define_class!(
    #[unsafe(super(WKWebView))]
    #[thread_kind = MainThreadOnly]
    #[name = "MuxyExtensionPage"]
    #[ivars = RefCell<Regions>]
    struct ExtensionPage;

    impl ExtensionPage {
        #[unsafe(method(hitTest:))]
        fn hit(&self, point: NSPoint) -> *mut AnyObject {
            let frame = self.frame();
            let x = point.x - frame.origin.x;
            let y = point.y - frame.origin.y;
            let inside = |r: &Rect| x >= f64::from(r.x) && x < f64::from(r.x + r.width)
                && y >= f64::from(r.y) && y < f64::from(r.y + r.height);
            let regions = self.ivars().borrow();
            let [edge, corner] = regions.edges;
            let dx = x.min(frame.size.width - x);
            let dy = y.min(frame.size.height - y);
            if dx.min(dy) < edge || dx.max(dy) < corner || regions.drags.iter().any(inside)
                || regions.hits.as_ref().is_some_and(|rs| !rs.iter().any(inside)) {
                return ptr::null_mut();
            }
            drop(regions);
            unsafe { msg_send![super(self), hitTest:point] }
        }
    }
);

pub(super) fn regions(view: &WKWebView, hits: Option<&[Rect]>, drags: &[Rect], edges: [f64; 2]) {
    if let Some(page) = view.downcast_ref::<ExtensionPage>() {
        page.ivars().replace(Regions {
            hits: hits.map(<[_]>::to_vec),
            drags: drags.to_vec(),
            edges,
        });
    }
}

pub(super) fn open(
    d: &Desktop,
    pane: PaneId,
    descriptor: &WebviewDescriptor,
    slot: &NativeView,
) -> Result<Native, String> {
    let source = super::super::source(d, pane, descriptor)?;
    let url = source.entry_url().map_err(|error| error.to_string())?;
    let url = NSURL::URLWithString(&NSString::from_str(&url)).ok_or("Invalid entry URL")?;
    let parent = host(slot)?;
    let mtm = parent.mtm();
    let delegate = Delegate::alloc(mtm).set_ivars(State {
        source,
        pane,
        slot: slot.id(),
        handle: d
            .runner
            .handle
            .clone()
            .ok_or("Missing application handle")?,
        worker: WorkerPool::new("webview-assets", 2, 32).map_err(|e| e.to_string())?,
        sequence: Cell::new(0),
        replies: RefCell::default(),
        assets: RefCell::default(),
    });
    let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
    let configuration = unsafe { WKWebViewConfiguration::new(mtm) };
    disable_peer_connections(&configuration);
    let script = super::super::bridge::script(&d.model, pane);
    unsafe {
        let controller = configuration.userContentController();
        controller.addScriptMessageHandlerWithReply_contentWorld_name(
            ProtocolObject::from_ref(&*delegate),
            &WKContentWorld::pageWorld(mtm),
            &NSString::from_str(rules::HANDLER),
        );
        controller.addUserScript(
            &WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                WKUserScript::alloc(mtm),
                &NSString::from_str(&script),
                WKUserScriptInjectionTime::AtDocumentStart,
                true,
            ),
        );
    }
    let view = unsafe {
        configuration.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
        configuration.setURLSchemeHandler_forURLScheme(
            Some(ProtocolObject::from_ref(&*delegate)),
            &NSString::from_str(rules::SCHEME),
        );
        let child = ExtensionPage::alloc(mtm).set_ivars(RefCell::default());
        let child: Retained<ExtensionPage> =
            msg_send![super(child),initWithFrame:NSRect::ZERO,configuration:&*configuration];
        let view = child.into_super();
        view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        let _: () = msg_send![&*view,setValue:&*objc2_foundation::NSNumber::new_bool(false),forKey:&*NSString::from_str("drawsBackground")];
        if d.model
            .host
            .views
            .get(&pane)
            .is_some_and(|v| v.kind == "modal")
        {
            let metrics = muxy_ui_next::theme::Metrics::new(
                d.model.settings.appearance.interface_size.multiplier(),
            );
            parent.setWantsLayer(true);
            if let Some(layer) = parent.layer() {
                layer.setCornerRadius(f64::from(metrics.space_10() - metrics.stroke()));
                layer.setMasksToBounds(true);
            }
        }
        parent.addSubview(&view);
        view.loadRequest(&NSURLRequest::requestWithURL(&url));
        view
    };
    Ok(Native {
        view,
        browser: None,
        extension: Some(delegate),
    })
}

impl Delegate {
    fn reply(&self, id: u64, json: &str) {
        let Some(reply) = self.ivars().replies.borrow_mut().remove(&id) else {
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

    fn complete(&self, id: u64, result: std::io::Result<(Vec<u8>, &'static str)>) {
        let Some(task) = self.ivars().assets.borrow_mut().remove(&id) else {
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
            &*NSString::from_str(rules::CONTENT_SECURITY_POLICY),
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
