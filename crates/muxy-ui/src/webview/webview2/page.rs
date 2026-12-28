use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU64, Ordering};

use async_channel::{Receiver, Sender};
use gpui::{Bounds, Keystroke, Pixels, Rgba};
use muxy_core::webview2::OFFLINE_BROWSER_ARGUMENTS;
use serde_json::{Value, json};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS, COREWEBVIEW2_COLOR, COREWEBVIEW2_KEY_EVENT_KIND,
    COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
    COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC, COREWEBVIEW2_PERMISSION_STATE_DENY,
    COREWEBVIEW2_PHYSICAL_KEY_STATUS, COREWEBVIEW2_PROCESS_FAILED_KIND,
    COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED, COREWEBVIEW2_WEB_ERROR_STATUS,
    COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL, CreateCoreWebView2EnvironmentWithOptions,
    ICoreWebView2, ICoreWebView2_4, ICoreWebView2_22, ICoreWebView2AcceleratorKeyPressedEventArgs,
    ICoreWebView2CompositionController, ICoreWebView2Controller, ICoreWebView2Controller2,
    ICoreWebView2Controller3, ICoreWebView2CustomSchemeRegistration, ICoreWebView2Deferral,
    ICoreWebView2Environment, ICoreWebView2Environment3, ICoreWebView2EnvironmentOptions,
    ICoreWebView2Settings3, ICoreWebView2Settings4, ICoreWebView2Settings5, ICoreWebView2Settings6,
    ICoreWebView2WebMessageReceivedEventArgs, ICoreWebView2WebResourceRequestedEventArgs,
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    ContentLoadingEventHandler, CoreWebView2CustomSchemeRegistration,
    CoreWebView2EnvironmentOptions, CreateCoreWebView2CompositionControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, CursorChangedEventHandler,
    DownloadStartingEventHandler, FocusChangedEventHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler, ProcessFailedEventHandler, WebMessageReceivedEventHandler,
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{E_POINTER, HWND, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, GetFocus, SetFocus};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{HSTRING, IUnknown, Interface, PCWSTR, PWSTR, w};

use super::capture::Capture;
use super::input::{self, Mouse};
use super::{AssetResult, Event, Failure, Pointer, Source, data_directory};
use crate::tr;
use crate::webview::queue::{AssetQueue, MAX_READS};
use crate::webview::rules;
use crate::worker::WorkerPool;

const BRIDGE: &str = include_str!("bridge.js");
const NO_PICKERS: &str = "for (const picker of ['showOpenFilePicker', 'showSaveFilePicker', \
    'showDirectoryPicker', 'EyeDropper']) delete window[picker];";
const PERMISSIONS_POLICY: &str = "display-capture=(), usb=(), hid=(), serial=(), bluetooth=()";
const SANDBOX: &str = "sandbox allow-scripts allow-same-origin allow-forms";

static NEXT: AtomicU64 = AtomicU64::new(1);

type Waiter = Box<dyn FnOnce(windows::core::Result<ICoreWebView2Environment3>)>;

enum Environment {
    Missing,
    Starting(Vec<Waiter>),
    Ready(ICoreWebView2Environment3),
}

thread_local! {
    static ENVIRONMENT: RefCell<Environment> = const { RefCell::new(Environment::Missing) };
    static PAGES: RefCell<HashMap<u64, Weak<Page>>> = RefCell::default();
}

fn with_environment(waiter: Waiter) {
    let ready = ENVIRONMENT.with_borrow_mut(|environment| match environment {
        Environment::Ready(environment) => Some((waiter, Some(environment.clone()))),
        Environment::Starting(waiting) => {
            waiting.push(waiter);
            None
        }
        Environment::Missing => {
            *environment = Environment::Starting(vec![waiter]);
            Some((Box::new(|_| {}) as Waiter, None))
        }
    });
    match ready {
        Some((waiter, Some(environment))) => waiter(Ok(environment)),
        Some((_, None)) => {
            if let Err(error) = start_environment() {
                environment_started(&Err(error));
            }
        }
        None => {}
    }
}

fn environment_started(created: &windows::core::Result<ICoreWebView2Environment3>) {
    let next = created
        .clone()
        .map_or(Environment::Missing, Environment::Ready);
    if let Environment::Starting(waiting) = ENVIRONMENT.replace(next) {
        for waiter in waiting {
            waiter(created.clone());
        }
    }
}

fn start_environment() -> windows::core::Result<()> {
    let scheme = CoreWebView2CustomSchemeRegistration::new(rules::scheme().to_owned());
    let options = CoreWebView2EnvironmentOptions::default();
    unsafe {
        scheme.set_treat_as_secure(true);
        scheme.set_has_authority_component(true);
        options.set_additional_browser_arguments(OFFLINE_BROWSER_ARGUMENTS.to_owned());
        options.set_scheme_registrations(vec![Some(ICoreWebView2CustomSchemeRegistration::from(
            scheme,
        ))]);
    }
    let options = ICoreWebView2EnvironmentOptions::from(options);
    let created = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
        |status, environment: Option<ICoreWebView2Environment>| {
            environment_started(&status.and_then(|()| {
                environment
                    .ok_or_else(|| windows::core::Error::from(E_POINTER))?
                    .cast()
            }));
            Ok(())
        },
    ));
    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &HSTRING::from(data_directory().as_path()),
            &options,
            &created,
        )
    }
}

struct View {
    environment: ICoreWebView2Environment3,
    controller: ICoreWebView2Controller,
    composition: ICoreWebView2CompositionController,
    webview: ICoreWebView2,
    capture: Capture,
}

struct Request {
    args: ICoreWebView2WebResourceRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
}

pub(super) struct Page {
    id: u64,
    parent: Cell<HWND>,
    source: Source,
    url: String,
    events: Sender<Event>,
    worker: WorkerPool,
    view: OnceCell<View>,
    closed: Cell<bool>,
    generation: Cell<u64>,
    sequence: Cell<u64>,
    replies: RefCell<HashMap<u64, Value>>,
    assets: RefCell<AssetQueue<Request>>,
    script: RefCell<String>,
    version: Cell<u64>,
    installed: RefCell<Option<String>>,
    navigated: Cell<bool>,
    modal: Cell<bool>,
    shortcuts: RefCell<Rc<Vec<Keystroke>>>,
    focused: Cell<bool>,
    clicked: Cell<bool>,
    holds_focus: Cell<bool>,
    placed: Cell<Option<(RECT, f32)>>,
    visible: Cell<bool>,
    background: Cell<Rgba>,
    mouse: Mouse,
    snapshot: Cell<u64>,
    in_flight: Cell<bool>,
    fresh: Cell<bool>,
    wanted: Cell<bool>,
}

impl std::fmt::Debug for Page {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Page")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

impl Page {
    pub(super) fn open(
        parent: HWND,
        source: Source,
        script: &str,
        background: Rgba,
    ) -> Result<(Rc<Self>, Receiver<Event>), String> {
        let url = source.entry_url().map_err(|error| error.to_string())?;
        let worker =
            WorkerPool::new("webview-assets", 2, MAX_READS).map_err(|error| error.to_string())?;
        let (events, receiver) = async_channel::bounded(256);
        let page = Rc::new(Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            parent: Cell::new(parent),
            source,
            url,
            events,
            worker,
            view: OnceCell::new(),
            closed: Cell::new(false),
            generation: Cell::new(0),
            sequence: Cell::new(0),
            replies: RefCell::default(),
            assets: RefCell::default(),
            script: RefCell::new(script.to_owned()),
            version: Cell::new(0),
            installed: RefCell::default(),
            navigated: Cell::new(false),
            modal: Cell::new(false),
            shortcuts: RefCell::default(),
            focused: Cell::new(false),
            clicked: Cell::new(false),
            holds_focus: Cell::new(false),
            placed: Cell::new(None),
            visible: Cell::new(false),
            background: Cell::new(background),
            mouse: Mouse::default(),
            snapshot: Cell::new(0),
            in_flight: Cell::new(false),
            fresh: Cell::new(false),
            wanted: Cell::new(false),
        });
        PAGES.with_borrow_mut(|pages| pages.insert(page.id, Rc::downgrade(&page)));
        let weak = Rc::downgrade(&page);
        with_environment(Box::new(move |environment| {
            if let Some(page) = weak.upgrade().filter(|page| !page.closed.get())
                && let Err(error) = environment.and_then(|environment| page.create(&environment))
            {
                page.unavailable(&error);
            }
        }));
        Ok((page, receiver))
    }

    fn unavailable(&self, error: &windows::core::Error) {
        let _ = self
            .events
            .try_send(Event::Unavailable(Failure::Native(error.to_string())));
    }

    fn create(
        self: &Rc<Self>,
        environment: &ICoreWebView2Environment3,
    ) -> windows::core::Result<()> {
        let weak = Rc::downgrade(self);
        let parent = self.parent.get();
        let created = environment.clone();
        let handler = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(
            move |status, composition: Option<ICoreWebView2CompositionController>| {
                let Some(page) = weak.upgrade().filter(|page| !page.closed.get()) else {
                    if let Some(composition) = composition {
                        unsafe { composition.cast::<ICoreWebView2Controller>()?.Close()? };
                    }
                    return Ok(());
                };
                if let Err(error) = status
                    .and_then(|()| composition.ok_or_else(|| windows::core::Error::from(E_POINTER)))
                    .and_then(|composition| page.attach(created, composition))
                {
                    page.unavailable(&error);
                }
                Ok(())
            },
        ));
        unsafe { environment.CreateCoreWebView2CompositionController(parent, &handler) }
    }

    fn attach(
        self: &Rc<Self>,
        environment: ICoreWebView2Environment3,
        composition: ICoreWebView2CompositionController,
    ) -> windows::core::Result<()> {
        let controller: ICoreWebView2Controller = composition.cast()?;
        let webview = unsafe { controller.CoreWebView2() }?;
        let id = self.id;
        let (width, height) = self.placed.get().map_or((1, 1), |(rect, _)| extent(rect));
        let capture = Capture::new(width, height, move || {
            if let Some(page) = PAGES.with_borrow(|pages| pages.get(&id).and_then(Weak::upgrade)) {
                page.frame_arrived();
            }
        })?;
        unsafe {
            controller.SetIsVisible(self.visible.get())?;
            controller.SetParentWindow(self.parent.get())?;
            composition.SetRootVisualTarget(&capture.visual.cast::<IUnknown>()?)?;
            let scaled: ICoreWebView2Controller3 = controller.cast()?;
            scaled.SetShouldDetectMonitorScaleChanges(false)?;
            scaled.SetBoundsMode(COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS)?;
        }
        restrict(&webview)?;
        self.watch_controller(&controller, &composition)?;
        self.watch_navigation(&webview)?;
        self.watch_requests(&webview)?;
        let _ = self.view.set(View {
            environment,
            controller,
            composition,
            webview,
            capture,
        });
        self.apply_background();
        self.apply_placement();
        self.install();
        Ok(())
    }

    fn watch_controller(
        self: &Rc<Self>,
        controller: &ICoreWebView2Controller,
        composition: &ICoreWebView2CompositionController,
    ) -> windows::core::Result<()> {
        let mut token = 0;
        let page = Rc::downgrade(self);
        let accelerator = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            if let (Some(page), Some(args)) = (page.upgrade(), args) {
                page.accelerator(&args)?;
            }
            Ok(())
        }));
        let page = Rc::downgrade(self);
        let gained = FocusChangedEventHandler::create(Box::new(move |_, _| {
            if let Some(page) = page.upgrade() {
                page.holds_focus.set(true);
                if !page.focused.get() && !page.clicked.get() {
                    page.return_focus();
                }
            }
            Ok(())
        }));
        let page = Rc::downgrade(self);
        let lost = FocusChangedEventHandler::create(Box::new(move |_, _| {
            if let Some(page) = page.upgrade() {
                page.holds_focus.set(false);
                if !page.visible.get() {
                    page.show(false);
                }
            }
            Ok(())
        }));
        let page = Rc::downgrade(self);
        let cursor = CursorChangedEventHandler::create(Box::new(move |composition, _| {
            if let (Some(page), Some(composition)) = (page.upgrade(), composition) {
                let mut id = 0;
                unsafe { composition.SystemCursorId(&raw mut id)? };
                let _ = page.events.try_send(Event::Cursor(input::cursor(id)));
            }
            Ok(())
        }));
        unsafe {
            controller.add_AcceleratorKeyPressed(&accelerator, &raw mut token)?;
            controller.add_GotFocus(&gained, &raw mut token)?;
            controller.add_LostFocus(&lost, &raw mut token)?;
            composition.add_CursorChanged(&cursor, &raw mut token)
        }
    }

    fn watch_navigation(self: &Rc<Self>, webview: &ICoreWebView2) -> windows::core::Result<()> {
        let mut token = 0;
        let owner = self.source.owner.clone();
        let starting = NavigationStartingEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let mut uri = PWSTR::null();
                unsafe { args.Uri(&raw mut uri)? };
                let allowed = rules::origin(&take_pwstr(uri)).is_some_and(|(scheme, host)| {
                    rules::may_navigate(rules::scheme(), scheme, host, Some(&owner))
                });
                if !allowed {
                    unsafe { args.SetCancel(true)? };
                }
            }
            Ok(())
        }));
        let page = Rc::downgrade(self);
        let loading = ContentLoadingEventHandler::create(Box::new(move |_, args| {
            if let (Some(page), Some(args)) = (page.upgrade(), args) {
                let mut error_page = windows::core::BOOL::default();
                unsafe { args.IsErrorPage(&raw mut error_page)? };
                page.replies.borrow_mut().clear();
                page.generation.set(page.generation.get() + 1);
                if !error_page.as_bool() {
                    let _ = page.events.try_send(Event::Navigated);
                }
            }
            Ok(())
        }));
        let page = Rc::downgrade(self);
        let completed = NavigationCompletedEventHandler::create(Box::new(move |_, args| {
            if let (Some(page), Some(args)) = (page.upgrade(), args) {
                let mut success = windows::core::BOOL::default();
                let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                unsafe {
                    args.IsSuccess(&raw mut success)?;
                    args.WebErrorStatus(&raw mut status)?;
                }
                if success.as_bool() {
                    let _ = page.events.try_send(Event::Loaded);
                } else if status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                    let _ = page.events.try_send(Event::Failed(
                        tr!("This extension page could not be loaded.").to_string(),
                    ));
                }
            }
            Ok(())
        }));
        let window = NewWindowRequestedEventHandler::create(Box::new(|_, args| {
            if let Some(args) = args {
                unsafe { args.SetHandled(true)? };
            }
            Ok(())
        }));
        let permission = PermissionRequestedEventHandler::create(Box::new(|_, args| {
            if let Some(args) = args {
                unsafe { args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)? };
            }
            Ok(())
        }));
        let download = DownloadStartingEventHandler::create(Box::new(|_, args| {
            if let Some(args) = args {
                unsafe { args.SetCancel(true)? };
            }
            Ok(())
        }));
        let page = Rc::downgrade(self);
        let process = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            if let (Some(page), Some(args)) = (page.upgrade(), args) {
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                unsafe { args.ProcessFailedKind(&raw mut kind)? };
                let browser = kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED;
                if browser {
                    ENVIRONMENT.with_borrow_mut(|environment| {
                        if matches!(environment, Environment::Ready(_)) {
                            *environment = Environment::Missing;
                        }
                    });
                }
                if browser || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                    page.replies.borrow_mut().clear();
                    let _ = page.events.try_send(Event::Failed(
                        tr!("The WebView2 process showing this page stopped.").to_string(),
                    ));
                }
            }
            Ok(())
        }));
        unsafe {
            webview.add_NavigationStarting(&starting, &raw mut token)?;
            webview.add_FrameNavigationStarting(&starting, &raw mut token)?;
            webview.add_ContentLoading(&loading, &raw mut token)?;
            webview.add_NavigationCompleted(&completed, &raw mut token)?;
            webview.add_NewWindowRequested(&window, &raw mut token)?;
            webview.add_PermissionRequested(&permission, &raw mut token)?;
            webview
                .cast::<ICoreWebView2_4>()?
                .add_DownloadStarting(&download, &raw mut token)?;
            webview.add_ProcessFailed(&process, &raw mut token)
        }
    }

    fn watch_requests(self: &Rc<Self>, webview: &ICoreWebView2) -> windows::core::Result<()> {
        let mut token = 0;
        let page = Rc::downgrade(self);
        let requested = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            if let (Some(page), Some(args)) = (page.upgrade(), args) {
                page.request(args)?;
            }
            Ok(())
        }));
        let page = Rc::downgrade(self);
        let message = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
            if let (Some(page), Some(args)) = (page.upgrade(), args) {
                page.message(&args)?;
            }
            Ok(())
        }));
        unsafe {
            match webview.cast::<ICoreWebView2_22>() {
                Ok(webview) => webview.AddWebResourceRequestedFilterWithRequestSourceKinds(
                    w!("*"),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                )?,
                Err(_) => webview.AddWebResourceRequestedFilter(
                    w!("*"),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                )?,
            }
            webview.add_WebResourceRequested(&requested, &raw mut token)?;
            webview.add_WebMessageReceived(&message, &raw mut token)
        }
    }

    fn owns(&self, url: &str) -> bool {
        rules::origin(url).is_some_and(|(scheme, host)| {
            rules::owns(rules::scheme(), scheme, host, &self.source.owner)
        })
    }

    fn next(&self) -> u64 {
        let id = self.sequence.get() + 1;
        self.sequence.set(id);
        id
    }

    fn request(
        &self,
        args: ICoreWebView2WebResourceRequestedEventArgs,
    ) -> windows::core::Result<()> {
        let (mut uri, mut method) = (PWSTR::null(), PWSTR::null());
        unsafe {
            let request = args.Request()?;
            request.Uri(&raw mut uri)?;
            request.Method(&raw mut method)?;
        }
        let (uri, method) = (take_pwstr(uri), take_pwstr(method));
        let path = (method == "GET" && self.owns(&uri))
            .then(|| rules::path(&uri))
            .flatten();
        let Some(path) = path else {
            return self.respond(&args, 403, "", &[]);
        };
        let deferral = unsafe { args.GetDeferral() }?;
        let pushed = self
            .assets
            .borrow_mut()
            .push(self.next(), Request { args, deferral }, path);
        match pushed {
            Ok(()) => self.read_assets(),
            Err(request) => self.answer(&request, Err(String::new())),
        }
        Ok(())
    }

    fn read_assets(&self) {
        loop {
            let Some((id, path)) = self.assets.borrow_mut().start_next() else {
                return;
            };
            let root = self.source.directory.clone();
            let events = self.events.clone();
            let spawned = self.worker.try_spawn(move || {
                let result =
                    crate::webview::assets::read(&root, &path).map_err(|error| error.to_string());
                let _ = events.send_blocking(Event::Asset { id, result });
            });
            if spawned.is_err() {
                let request = self.assets.borrow_mut().finish(id);
                if let Some(request) = request {
                    self.answer(&request, Err(String::new()));
                }
            }
        }
    }

    pub(super) fn complete_asset(&self, id: u64, result: AssetResult) {
        let request = self.assets.borrow_mut().finish(id);
        self.read_assets();
        if let Some(request) = request {
            self.answer(&request, result);
        }
    }

    fn answer(&self, request: &Request, result: AssetResult) {
        let answered = match result {
            Ok((bytes, kind)) => {
                let headers = format!(
                    "Content-Type: {kind}\r\nCache-Control: no-store\r\n\
                     Permissions-Policy: {PERMISSIONS_POLICY}\r\n\
                     Content-Security-Policy: {SANDBOX}; {}",
                    rules::content_security_policy(rules::scheme())
                );
                self.respond(&request.args, 200, &headers, &bytes)
            }
            Err(_) => self.respond(&request.args, 404, "", &[]),
        };
        if answered.is_err() {
            let _ = self.events.try_send(Event::Failed(
                tr!("This extension page could not be loaded.").to_string(),
            ));
        }
        let _ = unsafe { request.deferral.Complete() };
    }

    fn respond(
        &self,
        args: &ICoreWebView2WebResourceRequestedEventArgs,
        status: i32,
        headers: &str,
        body: &[u8],
    ) -> windows::core::Result<()> {
        let Some(view) = self.view.get() else {
            return Ok(());
        };
        unsafe {
            let content = SHCreateMemStream(Some(body));
            let response = view.environment.CreateWebResourceResponse(
                content.as_ref(),
                status,
                w!("OK"),
                &HSTRING::from(headers),
            )?;
            args.SetResponse(&response)
        }
    }

    fn message(
        &self,
        args: &ICoreWebView2WebMessageReceivedEventArgs,
    ) -> windows::core::Result<()> {
        let (mut source, mut text) = (PWSTR::null(), PWSTR::null());
        unsafe { args.Source(&raw mut source)? };
        if !self.owns(&take_pwstr(source)) {
            return Ok(());
        }
        unsafe { args.TryGetWebMessageAsString(&raw mut text)? };
        let text = take_pwstr(text);
        let Ok((request, body)) = serde_json::from_str::<(Value, Value)>(&text) else {
            return Ok(());
        };
        if !rules::admits_message(text.len(), self.replies.borrow().len()) {
            self.post(&json!({"id": request, "error": rules::REQUEST_LIMIT}));
            return Ok(());
        }
        let id = self.next();
        self.replies.borrow_mut().insert(id, request);
        let sent = self.events.try_send(Event::Message {
            id,
            generation: self.generation.get(),
            json: body.to_string(),
        });
        if sent.is_err() {
            let request = self.replies.borrow_mut().remove(&id);
            self.post(&json!({"id": request, "error": rules::QUEUE_FULL}));
        }
        Ok(())
    }

    fn post(&self, message: &Value) {
        if let Some(view) = self.view.get() {
            let _ = unsafe {
                view.webview
                    .PostWebMessageAsJson(&HSTRING::from(message.to_string()))
            };
        }
    }

    pub(super) fn reply(&self, id: u64, generation: u64, json: &str) {
        if generation != self.generation.get() {
            return;
        }
        let request = self.replies.borrow_mut().remove(&id);
        let Some(request) = request else {
            return;
        };
        self.post(&match serde_json::from_str::<Value>(json) {
            Ok(value) => json!({"id": request, "value": value}),
            Err(_) => json!({"id": request, "error": rules::INVALID_RESPONSE}),
        });
    }

    pub(super) fn generation(&self) -> u64 {
        self.generation.get()
    }

    pub(super) fn install_script(&self, script: &str) {
        script.clone_into(&mut self.script.borrow_mut());
        self.install();
    }

    fn install(&self) {
        let Some(view) = self.view.get() else {
            return;
        };
        let source = format!(
            "{NO_PICKERS}\nif (window === window.top) {{\n{BRIDGE}({});\n{}\n}}",
            json!(rules::handler()),
            self.script.borrow()
        );
        let version = self.version.get() + 1;
        self.version.set(version);
        let id = self.id;
        let webview = view.webview.clone();
        let added = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
            move |status, script: String| {
                status?;
                let Some(page) = PAGES.with_borrow(|pages| pages.get(&id).and_then(Weak::upgrade))
                else {
                    return Ok(());
                };
                let stale = if version == page.version.get() {
                    page.installed.replace(Some(script))
                } else {
                    Some(script)
                };
                unsafe {
                    if let Some(stale) = stale {
                        webview.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(stale))?;
                    }
                    if version == page.version.get() && !page.navigated.replace(true) {
                        webview.Navigate(&HSTRING::from(&page.url))?;
                    }
                }
                Ok(())
            },
        ));
        if let Err(error) = unsafe {
            view.webview
                .AddScriptToExecuteOnDocumentCreated(&HSTRING::from(source), &added)
        } {
            self.unavailable(&error);
        }
    }

    pub(super) fn evaluate(&self, script: &str) {
        if let Some(view) = self.view.get() {
            let _ = unsafe { view.webview.ExecuteScript(&HSTRING::from(script), None) };
        }
    }

    pub(super) fn set_background(&self, background: Rgba) {
        if self.background.replace(background) != background {
            self.apply_background();
        }
    }

    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Colour channels are clamped to a byte"
    )]
    fn apply_background(&self) {
        let Some(view) = self.view.get() else {
            return;
        };
        let background = self.background.get();
        let byte = |channel: f32| (channel * 255.0).round().clamp(0.0, 255.0) as u8;
        let color = COREWEBVIEW2_COLOR {
            A: if background.a <= 0.0 { 0 } else { 255 },
            R: byte(background.r),
            G: byte(background.g),
            B: byte(background.b),
        };
        if let Ok(controller) = view.controller.cast::<ICoreWebView2Controller2>() {
            let _ = unsafe { controller.SetDefaultBackgroundColor(color) };
        }
    }

    #[allow(
        clippy::cast_possible_truncation,
        reason = "Window coordinates fit in 32 bits"
    )]
    pub(super) fn place(&self, bounds: Bounds<Pixels>, scale: f32) {
        let pixels = |points: Pixels| (f32::from(points) * scale).round().min(16384.0) as i32;
        let (left, top) = (pixels(bounds.origin.x), pixels(bounds.origin.y));
        let rect = RECT {
            left,
            top,
            right: left + pixels(bounds.size.width),
            bottom: top + pixels(bounds.size.height),
        };
        let (width, height) = extent(rect);
        if width > 0
            && height > 0
            && self.placed.replace(Some((rect, scale))) != Some((rect, scale))
        {
            self.apply_placement();
        }
    }

    fn apply_placement(&self) {
        let (Some(view), Some((rect, scale))) = (self.view.get(), self.placed.get()) else {
            return;
        };
        let (width, height) = extent(rect);
        let applied = view.capture.resize(width, height).and_then(|()| unsafe {
            view.controller
                .cast::<ICoreWebView2Controller3>()?
                .SetRasterizationScale(f64::from(scale))?;
            view.controller.SetBounds(rect)?;
            view.controller.NotifyParentWindowPositionChanged()
        });
        if let Err(error) = applied {
            self.unavailable(&error);
        }
    }

    pub(super) fn move_to(&self, parent: HWND) -> Result<(), String> {
        if self.parent.get() == parent {
            return Ok(());
        }
        self.blur();
        if let Some(view) = self.view.get() {
            unsafe { view.controller.SetParentWindow(parent) }
                .map_err(|error| error.to_string())?;
        }
        self.parent.set(parent);
        Ok(())
    }

    pub(super) fn set_visible(&self, visible: bool) {
        if self.visible.replace(visible) == visible {
            return;
        }
        if !visible {
            self.blur();
        }
        if visible || !self.holds_focus.get() {
            self.show(visible);
        }
    }

    fn show(&self, visible: bool) {
        if let Some(view) = self.view.get() {
            let _ = unsafe { view.controller.SetIsVisible(visible) };
        }
    }

    pub(super) fn set_shortcuts(&self, modal: bool, shortcuts: Rc<Vec<Keystroke>>) {
        self.modal.set(modal);
        *self.shortcuts.borrow_mut() = shortcuts;
    }

    fn accelerator(
        &self,
        args: &ICoreWebView2AcceleratorKeyPressedEventArgs,
    ) -> windows::core::Result<()> {
        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
        let mut key = 0;
        let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
        unsafe {
            args.KeyEventKind(&raw mut kind)?;
            args.VirtualKey(&raw mut key)?;
            args.PhysicalKeyStatus(&raw mut status)?;
        }
        if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
            && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
        {
            return Ok(());
        }
        let routed = input::keystroke(key, status.ScanCode, input::modifiers())
            .and_then(|keystroke| route(keystroke, self.modal.get(), &self.shortcuts.borrow()));
        if let Some(event) = routed
            && self.events.try_send(event).is_ok()
        {
            unsafe { args.SetHandled(true)? };
        }
        Ok(())
    }

    pub(super) fn set_focused(&self, focused: bool) {
        self.focused.set(focused);
        if focused {
            self.clicked.set(false);
            if unsafe { GetFocus() } == self.parent.get() {
                self.focus();
            }
        }
    }

    pub(super) fn focus(&self) {
        if self.focused.get()
            && self.visible.get()
            && self.parent_active()
            && let Some(view) = self.view.get()
        {
            let _ = unsafe {
                view.controller
                    .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
            };
        }
    }

    pub(super) fn release_keyboard(&self) {
        if !self.focused.get() {
            self.blur();
        }
    }

    pub(super) fn blur(&self) {
        self.clicked.set(false);
        if self.holds_focus.get() && self.parent_active() {
            self.return_focus();
        }
    }

    fn parent_active(&self) -> bool {
        unsafe { GetActiveWindow() == self.parent.get() }
    }

    fn return_focus(&self) {
        let _ = unsafe { SetFocus(Some(self.parent.get())) };
    }

    pub(super) fn pointer(&self, event: Pointer) {
        let (Some(view), Some((_, scale))) = (self.view.get(), self.placed.get()) else {
            return;
        };
        if matches!(event, Pointer::Pressed { .. }) {
            self.clicked.set(true);
            let _ = unsafe { view.controller.NotifyParentWindowPositionChanged() };
        }
        let _ = self
            .mouse
            .send(&view.composition, &view.webview, event, scale);
    }

    fn frame_arrived(&self) {
        if self.view.get().is_some_and(|view| view.capture.receive()) {
            self.fresh.set(true);
            self.publish();
        }
    }

    fn publish(&self) {
        let damaged = self.fresh.get() && !self.in_flight.get() && self.visible.get();
        if !damaged && !self.wanted.get() {
            return;
        }
        let Some(image) = self.view.get().and_then(|view| view.capture.read()) else {
            return;
        };
        let id = self.next();
        self.snapshot.set(id);
        self.fresh.set(false);
        self.wanted.set(false);
        let sent = self.events.try_send(Event::Snapshot {
            id,
            generation: self.generation.get(),
            image,
        });
        self.in_flight.set(sent.is_ok());
    }

    pub(super) fn snapshot(&self) {
        self.wanted.set(true);
        self.publish();
    }

    pub(super) fn accept_snapshot(&self, id: u64, generation: u64) -> bool {
        let accepted = self.snapshot.get() == id && self.generation.get() == generation;
        self.in_flight.set(false);
        self.publish();
        accepted
    }

    pub(super) fn close(&self) {
        self.closed.set(true);
        self.blur();
        self.events.close();
        PAGES.with_borrow_mut(|pages| pages.remove(&self.id));
        let requests = self.assets.borrow_mut().drain();
        for request in requests {
            let _ = unsafe { request.deferral.Complete() };
        }
        if let Some(view) = self.view.get() {
            let _ = unsafe { view.controller.Close() };
        }
    }
}

fn extent(rect: RECT) -> (i32, i32) {
    (rect.right - rect.left, rect.bottom - rect.top)
}

fn restrict(webview: &ICoreWebView2) -> windows::core::Result<()> {
    unsafe {
        for (method, parameters) in [
            (w!("Page.enable"), w!("{}")),
            (
                w!("Page.setInterceptFileChooserDialog"),
                w!("{\"enabled\":true}"),
            ),
        ] {
            webview.CallDevToolsProtocolMethod(method, parameters, None)?;
        }
        let settings = webview.Settings()?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetIsZoomControlEnabled(false)?;
        settings
            .cast::<ICoreWebView2Settings3>()?
            .SetAreBrowserAcceleratorKeysEnabled(false)?;
        let autofill: ICoreWebView2Settings4 = settings.cast()?;
        autofill.SetIsPasswordAutosaveEnabled(false)?;
        autofill.SetIsGeneralAutofillEnabled(false)?;
        settings
            .cast::<ICoreWebView2Settings5>()?
            .SetIsPinchZoomEnabled(false)?;
        settings
            .cast::<ICoreWebView2Settings6>()?
            .SetIsSwipeNavigationEnabled(false)
    }
}

fn route(keystroke: Keystroke, modal: bool, shortcuts: &[Keystroke]) -> Option<Event> {
    if modal && keystroke.key == "escape" && !keystroke.modifiers.modified() {
        return Some(Event::Escape);
    }
    shortcuts
        .iter()
        .any(|key| key.key == keystroke.key && key.modifiers == keystroke.modifiers)
        .then_some(Event::Shortcut(keystroke))
}
