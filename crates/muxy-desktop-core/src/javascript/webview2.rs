use std::cell::Cell;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use muxy_core::capability::Capability;
use muxy_core::tr;
use serde_json::{Value, json};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PERMISSION_STATE_DENY, COREWEBVIEW2_PROCESS_FAILED_KIND,
    COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    CreateCoreWebView2EnvironmentWithOptions, GetAvailableCoreWebView2BrowserVersionString,
    ICoreWebView2, ICoreWebView2Controller, ICoreWebView2Environment, ICoreWebView2Environment10,
    ICoreWebView2EnvironmentOptions, ICoreWebView2WebResourceRequestedEventArgs,
};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, CoreWebView2EnvironmentOptions,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
    PermissionRequestedEventHandler, ProcessFailedEventHandler, WebResourceRequestedEventHandler,
    take_pwstr,
};
use windows::Win32::Foundation::{E_POINTER, HANDLE};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize, IStream,
};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, HWND_MESSAGE, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx,
    PM_REMOVE, PeekMessageW, QS_ALLINPUT, TranslateMessage,
};
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR, w};

use super::{Call, Event};

pub const CAPABILITY: Capability = Capability::Supported;

const RETRY: Duration = Duration::from_millis(16);
const MAX_DELAY_MS: f64 = 86_400_000.0;
const LOAD_LIMIT: Duration = Duration::from_secs(30);
const STOP_LIMIT: Duration = Duration::from_secs(2);
const MAX_REQUEST_BYTES: usize = 8 * 1024 * 1024;
const INACTIVE: &str = r#"{"ok":false,"error":"script is no longer active"}"#;

const OFFLINE: &str = "--host-resolver-rules=\"MAP * ~NOTFOUND\" \
    --proxy-server=http://127.0.0.1:1 --proxy-bypass-list=<-loopback> \
    --webrtc-ip-handling-policy=disable_non_proxied_udp";

const BRIDGE: &str = "(url => {
  const Request = XMLHttpRequest;
  Object.defineProperty(globalThis, '__muxyNative', {
    value: message => {
      const request = new Request();
      request.open('POST', url, false);
      request.send(message);
      return request.responseText;
    },
  });
})";

static DATA_DIRECTORY: Mutex<Option<PathBuf>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);

pub fn set_data_directory(directory: &Path) {
    *DATA_DIRECTORY
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(directory.to_owned());
}

fn data_directory() -> PathBuf {
    DATA_DIRECTORY
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("muxy-extension-scripts"))
}

pub fn probe() -> Capability {
    let mut version = PWSTR::null();
    let found =
        unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &raw mut version) };
    if found.is_ok() && !take_pwstr(version).is_empty() {
        Capability::Supported
    } else {
        Capability::Unavailable(
            tr!("Extension scripts need the Microsoft Edge WebView2 Runtime. Install it from https://developer.microsoft.com/microsoft-edge/webview2/ and restart Muxy.")
                .to_string(),
        )
    }
}

pub fn is_async_function_body(_body: &str) -> bool {
    false
}

#[derive(Debug)]
pub struct Script {
    input: mpsc::Sender<String>,
    signal: Arc<Signal>,
}

impl Script {
    pub fn start(source: String) -> std::io::Result<(Self, async_channel::Receiver<Event>)> {
        let (input, scripts) = mpsc::channel::<String>();
        let (events, receiver) = async_channel::bounded(64);
        let signal = Arc::new(Signal::new()?);
        let shared = signal.clone();
        std::thread::Builder::new()
            .name("extension-script".into())
            .spawn(move || {
                if let Err(error) = run(&source, &scripts, &events, &shared)
                    && !shared.stopped()
                {
                    let _ = events.try_send(Event::Error(error));
                }
            })?;
        Ok((Self { input, signal }, receiver))
    }

    pub fn evaluate(&self, source: String) {
        let _ = self.input.send(source);
        self.signal.wake();
    }
}

impl Drop for Script {
    fn drop(&mut self) {
        self.signal.stopped.store(true, Ordering::Release);
        self.signal.wake();
    }
}

#[derive(Debug)]
struct Signal {
    event: OwnedHandle,
    stopped: AtomicBool,
}

impl Signal {
    fn new() -> std::io::Result<Self> {
        let event = unsafe {
            let event = CreateEventW(None, false, false, PCWSTR::null())?;
            OwnedHandle::from_raw_handle(event.0)
        };
        Ok(Self {
            event,
            stopped: AtomicBool::new(false),
        })
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.event.as_raw_handle())
    }

    fn wake(&self) {
        let _ = unsafe { SetEvent(self.handle()) };
    }

    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn pump(&self, until: Option<Instant>) {
        let timeout = until.map_or(INFINITE, |until| {
            let left = until.saturating_duration_since(Instant::now());
            u32::try_from(left.as_micros().div_ceil(1000)).unwrap_or(INFINITE - 1)
        });
        unsafe {
            MsgWaitForMultipleObjectsEx(
                Some(&[self.handle()]),
                timeout,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            let mut message = MSG::default();
            while PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&raw const message);
                DispatchMessageW(&raw const message);
            }
        }
    }
}

struct Apartment;

impl Apartment {
    fn enter() -> Result<Self, String> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .map_err(|error| error.to_string())?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn run(
    source: &str,
    scripts: &mpsc::Receiver<String>,
    events: &async_channel::Sender<Event>,
    signal: &Arc<Signal>,
) -> Result<(), String> {
    let _apartment = Apartment::enter()?;
    let host = Host::open(events, signal)?;
    let evaluate = |source: &str| {
        if let Err(error) = host.evaluate(source)
            && !signal.stopped()
            && !host.failed.get()
        {
            let _ = events.try_send(Event::Error(error));
        }
    };
    evaluate(source);
    let mut due = host.tick();
    while !signal.stopped() {
        if host.failed.get() {
            return Err(stopped_process());
        }
        match scripts.try_recv() {
            Ok(script) => {
                evaluate(&script);
                due = host.tick();
            }
            Err(mpsc::TryRecvError::Disconnected) => break,
            Err(mpsc::TryRecvError::Empty) if due.is_some_and(|due| due <= Instant::now()) => {
                due = host.tick();
            }
            Err(mpsc::TryRecvError::Empty) => signal.pump(due),
        }
    }
    Ok(())
}

fn unstarted() -> String {
    tr!("The extension script could not start in WebView2.").to_string()
}

fn stopped_process() -> String {
    tr!("The WebView2 process running this extension script stopped.").to_string()
}

struct Host {
    signal: Arc<Signal>,
    controller: ICoreWebView2Controller,
    view: ICoreWebView2,
    failed: Rc<Cell<bool>>,
}

impl Host {
    fn open(events: &async_channel::Sender<Event>, signal: &Arc<Signal>) -> Result<Self, String> {
        let environment = environment(&data_directory())?;
        let controller = controller(&environment)?;
        let view = unsafe { controller.CoreWebView2() }.map_err(|error| error.to_string())?;
        let host = Self {
            signal: signal.clone(),
            controller,
            view,
            failed: Rc::default(),
        };
        let origin = format!(
            "https://script{}.invalid/",
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let bridge = format!("{origin}muxy");
        host.load(environment, events, &origin, &bridge)
            .map_err(|error| error.to_string())??;
        host.evaluate(&format!("{BRIDGE}({})", json!(bridge)))?;
        Ok(host)
    }

    fn load(
        &self,
        environment: ICoreWebView2Environment,
        events: &async_channel::Sender<Event>,
        origin: &str,
        bridge: &str,
    ) -> windows::core::Result<Result<(), String>> {
        let view = &self.view;
        let mut token = 0;
        unsafe {
            self.controller.SetIsVisible(false)?;
            let settings = view.Settings()?;
            settings.SetAreDefaultScriptDialogsEnabled(false)?;
            settings.SetAreDevToolsEnabled(false)?;
            settings.SetIsWebMessageEnabled(false)?;
        }

        let (own, bridge) = (origin.to_owned(), bridge.to_owned());
        let (events, signal) = (events.clone(), self.signal.clone());
        let requested = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                serve(&environment, &args, &own, &bridge, &events, &signal)?;
            }
            Ok(())
        }));
        let own = origin.to_owned();
        let navigating = NavigationStartingEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let mut uri = PWSTR::null();
                unsafe {
                    args.Uri(&raw mut uri)?;
                    if take_pwstr(uri) != own {
                        args.SetCancel(true)?;
                    }
                }
            }
            Ok(())
        }));
        let permission = PermissionRequestedEventHandler::create(Box::new(|_, args| {
            if let Some(args) = args {
                unsafe { args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)? };
            }
            Ok(())
        }));
        let failed = self.failed.clone();
        let process = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                unsafe { args.ProcessFailedKind(&raw mut kind)? };
                if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                    || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                {
                    failed.set(true);
                }
            }
            Ok(())
        }));
        let (sender, loaded) = mpsc::channel();
        let completed = NavigationCompletedEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let mut success = windows::core::BOOL::default();
                unsafe { args.IsSuccess(&raw mut success)? };
                let _ = sender.send(success.as_bool());
            }
            Ok(())
        }));
        unsafe {
            view.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
            view.add_WebResourceRequested(&requested, &raw mut token)?;
            view.add_NavigationStarting(&navigating, &raw mut token)?;
            view.add_PermissionRequested(&permission, &raw mut token)?;
            view.add_ProcessFailed(&process, &raw mut token)?;
            view.add_NavigationCompleted(&completed, &raw mut token)?;
            view.Navigate(&HSTRING::from(origin))?;
        }
        Ok(self
            .wait(&loaded, Some(Instant::now() + LOAD_LIMIT))
            .and_then(|success| success.then_some(()).ok_or_else(unstarted)))
    }

    fn call(
        &self,
        method: &str,
        parameters: &Value,
    ) -> Result<mpsc::Receiver<Result<String, String>>, String> {
        let (sender, result) = mpsc::channel();
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
            move |status: windows::core::Result<()>, json| {
                let _ = sender.send(status.map(|()| json).map_err(|error| error.to_string()));
                Ok(())
            },
        ));
        unsafe {
            self.view.CallDevToolsProtocolMethod(
                &HSTRING::from(method),
                &HSTRING::from(parameters.to_string()),
                &done,
            )
        }
        .map_err(|error| error.to_string())?;
        Ok(result)
    }

    fn wait<T>(&self, result: &mpsc::Receiver<T>, until: Option<Instant>) -> Result<T, String> {
        loop {
            if let Ok(value) = result.try_recv() {
                return Ok(value);
            }
            if self.failed.get() {
                return Err(stopped_process());
            }
            if self.signal.stopped() || until.is_some_and(|until| until <= Instant::now()) {
                return Err(unstarted());
            }
            self.signal.pump(until);
        }
    }

    fn value(&self, expression: &str) -> Result<Value, String> {
        let result = self.call(
            "Runtime.evaluate",
            &json!({"expression": expression, "returnByValue": true}),
        )?;
        let reply = self.wait(&result, None).inspect_err(|_| {
            if self.signal.stopped() && self.call("Runtime.terminateExecution", &json!({})).is_ok()
            {
                let until = Instant::now() + STOP_LIMIT;
                while result.try_recv().is_err() && Instant::now() < until {
                    self.signal.pump(Some(until));
                }
            }
        })??;
        let mut reply: Value = serde_json::from_str(&reply).map_err(|error| error.to_string())?;
        if let Some(details) = reply.get("exceptionDetails") {
            return Err(exception(details));
        }
        Ok(reply["result"]["value"].take())
    }

    fn evaluate(&self, source: &str) -> Result<(), String> {
        self.value(&format!("{source}\n;void 0")).map(|_| ())
    }

    fn tick(&self) -> Option<Instant> {
        let wait = match self.value("globalThis.__muxyTick?.()") {
            Ok(value) => {
                let milliseconds = value.as_f64().filter(|milliseconds| *milliseconds >= 0.0)?;
                Duration::from_secs_f64(milliseconds.min(MAX_DELAY_MS) / 1000.0)
            }
            Err(_) => RETRY,
        };
        Some(Instant::now() + wait)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = unsafe { self.controller.Close() };
    }
}

fn exception(details: &Value) -> String {
    let thrown = &details["exception"];
    if let Some(description) = thrown["description"].as_str() {
        let message = description.split("\n    at ").next();
        return message.unwrap_or(description).to_owned();
    }
    match &thrown["value"] {
        Value::String(text) => text.clone(),
        Value::Null => details["text"].as_str().unwrap_or_default().to_owned(),
        value => value.to_string(),
    }
}

fn environment(directory: &Path) -> Result<ICoreWebView2Environment, String> {
    let options = CoreWebView2EnvironmentOptions::default();
    unsafe { options.set_additional_browser_arguments(OFFLINE.to_owned()) };
    let options: ICoreWebView2EnvironmentOptions = options.into();
    let directory = HSTRING::from(directory);
    let (sender, created) = mpsc::channel();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &directory, &options, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |status, environment| {
            let _ = sender.send(status.and_then(|()| environment.ok_or_else(|| E_POINTER.into())));
            Ok(())
        }),
    )
    .map_err(|error| error.to_string())?;
    created
        .recv()
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

fn controller(environment: &ICoreWebView2Environment) -> Result<ICoreWebView2Controller, String> {
    let (environment, options) = environment
        .cast::<ICoreWebView2Environment10>()
        .and_then(|environment| unsafe {
            let options = environment.CreateCoreWebView2ControllerOptions()?;
            options.SetIsInPrivateModeEnabled(true)?;
            Ok((environment, options))
        })
        .map_err(|error| error.to_string())?;
    let (sender, created) = mpsc::channel();
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            environment
                .CreateCoreWebView2ControllerWithOptions(HWND_MESSAGE, &options, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |status, controller| {
            let _ = sender.send(status.and_then(|()| controller.ok_or_else(|| E_POINTER.into())));
            Ok(())
        }),
    )
    .map_err(|error| error.to_string())?;
    created
        .recv()
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

fn serve(
    environment: &ICoreWebView2Environment,
    args: &ICoreWebView2WebResourceRequestedEventArgs,
    origin: &str,
    bridge: &str,
    events: &async_channel::Sender<Event>,
    signal: &Signal,
) -> windows::core::Result<()> {
    let (mut uri, mut method) = (PWSTR::null(), PWSTR::null());
    let request = unsafe {
        let request = args.Request()?;
        request.Uri(&raw mut uri)?;
        request.Method(&raw mut method)?;
        request
    };
    let (uri, method) = (take_pwstr(uri), take_pwstr(method));
    let (status, headers, body) = if method == "GET" && uri == origin {
        let headers = format!(
            "Content-Type: text/html; charset=utf-8\r\n\
             Content-Security-Policy: default-src 'none'; script-src 'unsafe-eval'; \
             connect-src {bridge}; sandbox allow-scripts allow-same-origin"
        );
        (200, headers, "<!doctype html>".to_owned())
    } else if method == "POST" && uri == bridge {
        let message = unsafe { request.Content() }
            .ok()
            .and_then(|body| read(&body));
        let headers = "Content-Type: application/json; charset=utf-8".to_owned();
        (200, headers, answer(message, events, signal))
    } else {
        (403, String::new(), String::new())
    };
    unsafe {
        let content = SHCreateMemStream(Some(body.as_bytes()));
        let response = environment.CreateWebResourceResponse(
            content.as_ref(),
            status,
            w!("OK"),
            &HSTRING::from(headers),
        )?;
        args.SetResponse(&response)
    }
}

fn read(stream: &IStream) -> Option<String> {
    let mut bytes = Vec::new();
    let mut chunk = vec![0_u8; 64 * 1024];
    loop {
        let mut count = 0;
        unsafe {
            stream.Read(
                chunk.as_mut_ptr().cast(),
                u32::try_from(chunk.len()).ok()?,
                Some(&raw mut count),
            )
        }
        .ok()
        .ok()?;
        if count == 0 {
            return String::from_utf8(bytes).ok();
        }
        bytes.extend_from_slice(chunk.get(..usize::try_from(count).ok()?)?);
        if bytes.len() > MAX_REQUEST_BYTES {
            return None;
        }
    }
}

fn answer(
    request: Option<String>,
    events: &async_channel::Sender<Event>,
    signal: &Signal,
) -> String {
    let response = request.filter(|_| !signal.stopped()).and_then(|request| {
        let (reply, result) = mpsc::sync_channel(1);
        events.try_send(Event::Call(Call { request, reply })).ok()?;
        loop {
            match result.recv_timeout(Duration::from_millis(50)) {
                Ok(response) => return Some(response),
                Err(mpsc::RecvTimeoutError::Disconnected) => return None,
                Err(mpsc::RecvTimeoutError::Timeout) if signal.stopped() => return None,
                Err(mpsc::RecvTimeoutError::Timeout) => (),
            }
        }
    });
    response.unwrap_or_else(|| INACTIVE.to_owned())
}

#[cfg(test)]
mod tests;
