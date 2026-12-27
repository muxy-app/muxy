#![allow(
    clippy::unwrap_used,
    reason = "Tests fail immediately on fixture errors"
)]

use std::net::{TcpListener, UdpSocket};
use std::time::{Duration, Instant};

use gpui::{Modifiers, MouseButton, point, px, size};
use windows::Win32::Foundation::{LPARAM, TRUE};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ActivateKeyboardLayout, GetKeyboardLayout, GetKeyboardLayoutList, HKL, KLF_ACTIVATE,
    KLF_REORDER, LoadKeyboardLayoutW, SetKeyboardState, UnloadKeyboardLayout, VK_CONTROL, VK_F5,
    VK_MENU, VK_OEM_6, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, EnumWindows, GW_OWNER, GetClassNameW, GetWindow,
    IsWindowVisible, MSG, PM_REMOVE, PeekMessageW, TranslateMessage, WINDOW_EX_STYLE,
    WS_OVERLAPPEDWINDOW,
};
use windows::core::{BOOL, w};

use super::*;

const LIMIT: Duration = Duration::from_secs(30);
const SCALE: f32 = 2.0;

struct Fixture {
    parent: HWND,
    view: NativeWebview,
    events: Receiver<Event>,
    messages: Vec<serde_json::Value>,
    picture: Option<super::super::Snapshot>,
    loaded: bool,
    _directory: tempfile::TempDir,
}

impl Fixture {
    fn open(files: &[(&str, &str)]) -> Self {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .unwrap();
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("extension");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(directory.path().join("secret"), "outside").unwrap();
        for (name, contents) in files {
            std::fs::write(root.join(name), contents).unwrap();
        }
        let parent = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!("page test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                800,
                600,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let source = Source {
            owner: "test.page".into(),
            directory: root,
            entry: "index.html".into(),
        };
        let background = Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        let (view, events) =
            NativeWebview::open(parent, source, "window.started = 'yes';", background).unwrap();
        let bounds = Bounds::new(point(px(20.), px(10.)), size(px(200.), px(100.)));
        view.sync(bounds, bounds, background, 0.0, SCALE);
        view.set_visible(true);
        Self {
            parent,
            view,
            events,
            messages: Vec::new(),
            picture: None,
            loaded: false,
            _directory: directory,
        }
    }

    fn step(&mut self) {
        let mut message = MSG::default();
        unsafe {
            while PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&raw const message);
                DispatchMessageW(&raw const message);
            }
        }
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Asset { id, result } => self.view.complete_asset(id, result),
                Event::Message {
                    id,
                    generation,
                    json,
                } => {
                    self.messages.push(serde_json::from_str(&json).unwrap());
                    self.view
                        .reply(id, generation, r#"{"ok":true,"value":"pong"}"#);
                }
                Event::Snapshot {
                    id,
                    generation,
                    image,
                } => {
                    if self.view.accept_snapshot(id, generation) {
                        self.picture = Some(image);
                    }
                }
                Event::Loaded => self.loaded = true,
                Event::Unavailable(failure) => panic!("{failure:?}"),
                Event::Failed(error) => panic!("{error}"),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }

    fn wait(&mut self, what: &str, mut done: impl FnMut(&Self) -> bool) {
        let until = Instant::now() + LIMIT;
        while !done(self) {
            assert!(Instant::now() < until, "{what}: {:?}", self.messages);
            self.step();
        }
    }

    fn message(&mut self, name: &str) -> serde_json::Value {
        self.wait(name, |page| {
            page.messages
                .iter()
                .any(|message| message.get(name).is_some())
        });
        self.messages
            .iter()
            .find_map(|message| message.get(name).cloned())
            .unwrap()
    }

    fn click(&self, x: f32, button: MouseButton) {
        let position = point(px(x), px(50.));
        let modifiers = Modifiers::default();
        self.view.pointer(Pointer::Pressed {
            position,
            button,
            modifiers,
        });
        self.view.pointer(Pointer::Released {
            position,
            button,
            modifiers,
        });
    }

    fn settle(&mut self) {
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until {
            self.step();
        }
    }

    fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        let picture = self.picture.as_ref()?;
        let at = ((y * picture.width + x) * 4) as usize;
        picture.bgra.get(at..at + 4)?.try_into().ok()
    }
}

#[test]
fn a_page_loads_from_its_folder_talks_to_the_app_is_drawn_and_takes_clicks() {
    let mut page = Fixture::open(&[
        (
            "index.html",
            "<!doctype html><link rel=stylesheet href=style.css><div id=left></div>\
             <div id=right></div><script src=app.js></script>",
        ),
        (
            "style.css",
            "html,body{margin:0;height:100%;overflow:hidden}\
             div{position:fixed;top:0;bottom:0;width:50%}\
             #left{left:0;background:#f00}#right{right:0;background:#00f}",
        ),
        (
            "app.js",
            "const send = message => window.webkit.messageHandlers.app.postMessage(message);\n\
             const status = url => fetch(url).then(reply => reply.status, () => 'refused');\n\
             addEventListener('mousedown', event => send({click: [event.clientX, event.clientY]}));\n\
             (async () => {\n\
               const reply = await send({hello: [location.href, window.started, innerWidth]});\n\
               send({reply});\n\
               send({refused: [\n\
                 await status('app-ext://other.page/index.html'),\n\
                 await status('..%2fsecret'),\n\
                 await status('missing')\n\
               ]});\n\
             })();",
        ),
    ]);
    assert_eq!(
        page.message("hello"),
        serde_json::json!(["app-ext://test.page/index.html", "yes", 200])
    );
    assert_eq!(page.message("reply")["value"], "pong");
    let refused = page.message("refused");
    for status in refused.as_array().unwrap() {
        assert!(
            status == "refused" || status == 403 || status == 404,
            "{refused}"
        );
    }
    let red = [0, 0, 255, 255];
    let blue = [255, 0, 0, 255];
    page.wait("the page is drawn", |page| {
        page.pixel(20, 100) == Some(red) && page.pixel(380, 100) == Some(blue)
    });
    let picture = page.picture.as_ref().unwrap();
    assert_eq!((picture.width, picture.height), (400, 200));

    let position = point(px(150.), px(40.));
    let modifiers = Modifiers::default();
    page.view.pointer(Pointer::Pressed {
        position,
        button: MouseButton::Left,
        modifiers,
    });
    page.view.pointer(Pointer::Released {
        position,
        button: MouseButton::Left,
        modifiers,
    });
    assert_eq!(page.message("click"), serde_json::json!([150, 40]));
}

struct Owned {
    owner: HWND,
    classes: Vec<String>,
}

unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> BOOL {
    let found = unsafe { &mut *(data.0 as *mut Owned) };
    if unsafe { GetWindow(window, GW_OWNER) }.is_ok_and(|owner| owner == found.owner)
        && unsafe { IsWindowVisible(window) }.as_bool()
    {
        let mut class = [0; 256];
        let length = unsafe { GetClassNameW(window, &mut class) };
        let length = usize::try_from(length).unwrap_or(0);
        found
            .classes
            .push(String::from_utf16_lossy(&class[..length]));
    }
    TRUE
}

fn windows_over(owner: HWND) -> Vec<String> {
    let mut found = Owned {
        owner,
        classes: Vec::new(),
    };
    unsafe { EnumWindows(Some(collect), LPARAM(&raw mut found as isize)) }.unwrap();
    found.classes
}

#[test]
fn a_page_opens_no_menu_or_dialog_of_the_browser() {
    let mut page = Fixture::open(&[
        (
            "index.html",
            "<!doctype html><link rel=stylesheet href=style.css><input id=file type=file>\
             <button id=capture></button><button id=picker></button><script src=app.js></script>",
        ),
        (
            "style.css",
            "html,body{margin:0;height:100%}input,button{position:fixed;top:0;bottom:0;width:66px}\
             #file{left:0}#capture{left:66px}#picker{left:132px}",
        ),
        (
            "app.js",
            "const send = message => window.webkit.messageHandlers.app.postMessage(message);\n\
             const ended = name => [() => send({[name]: 'opened'}), error => send({[name]: error.name})];\n\
             file.onclick = () => send({file: 'clicked'});\n\
             capture.onclick = () => navigator.mediaDevices.getDisplayMedia().then(...ended('capture'));\n\
             picker.onclick = () => window.showOpenFilePicker\n\
               ? window.showOpenFilePicker().then(...ended('picker'))\n\
               : send({picker: 'missing'});\n\
             addEventListener('contextmenu', () => send({menu: true}));",
        ),
    ]);
    page.wait("the page loads", |page| {
        page.loaded && page.picture.is_some()
    });

    page.click(33., MouseButton::Left);
    page.message("file");
    page.settle();
    assert_eq!(windows_over(page.parent), Vec::<String>::new());
    page.click(99., MouseButton::Left);
    assert_eq!(page.message("capture"), "NotAllowedError");
    page.click(165., MouseButton::Left);
    assert_eq!(page.message("picker"), "missing");
    page.click(99., MouseButton::Right);
    page.message("menu");
    page.settle();
    assert_eq!(windows_over(page.parent), Vec::<String>::new());
}

#[test]
fn a_page_cannot_ask_the_browser_for_devices_or_freeze_in_a_print_dialog() {
    let mut page = Fixture::open(&[
        (
            "index.html",
            "<!doctype html><style>html,body{margin:0;height:100%}\
             button{position:fixed;top:0;bottom:0;width:100px}#paper{left:100px}</style>\
             <button id=devices></button><button id=paper></button><script src=app.js></script>",
        ),
        (
            "app.js",
            "const send = message => window.webkit.messageHandlers.app.postMessage(message);\n\
             const refusal = ask => ask().then(() => 'opened', error => error.name);\n\
             devices.onclick = async () => send({devices: [\n\
               await refusal(() => navigator.usb.requestDevice({filters: []})),\n\
               await refusal(() => navigator.hid.requestDevice({filters: []})),\n\
               await refusal(() => navigator.serial.requestPort()),\n\
               typeof window.EyeDropper\n\
             ]});\n\
             paper.onclick = () => {\n\
               window.print();\n\
               document.execCommand('print');\n\
               send({printed: true});\n\
             };",
        ),
    ]);
    page.wait("the page loads", |page| {
        page.loaded && page.picture.is_some()
    });

    page.click(50., MouseButton::Left);
    assert_eq!(
        page.message("devices"),
        serde_json::json!([
            "SecurityError",
            "SecurityError",
            "SecurityError",
            "undefined"
        ])
    );
    page.click(150., MouseButton::Left);
    page.message("printed");
}

#[test]
fn a_sandboxed_frame_loads_the_files_of_its_extension() {
    let mut page = Fixture::open(&[
        (
            "index.html",
            "<!doctype html><script src=app.js></script>\
             <iframe sandbox=allow-scripts src=frame.html></iframe>",
        ),
        (
            "app.js",
            "onmessage = event =>\n\
               window.webkit.messageHandlers.app.postMessage({frame: event.data});",
        ),
        (
            "frame.html",
            "<!doctype html><script src=frame.js></script>",
        ),
        ("frame.js", "parent.postMessage(origin, '*');"),
    ]);
    assert_eq!(page.message("frame"), "null");
}

#[test]
fn a_character_typed_with_altgr_stays_with_the_page() {
    let previous = unsafe { GetKeyboardLayout(0) };
    let mut installed = [HKL::default(); 64];
    let count = unsafe { GetKeyboardLayoutList(Some(&mut installed)) };
    let installed = &installed[..usize::try_from(count).unwrap()];
    let german = unsafe { LoadKeyboardLayoutW(w!("00000407"), KLF_ACTIVATE) }.unwrap();
    let mut state = [0; 256];
    state[usize::from(VK_CONTROL.0)] = 0x80;
    state[usize::from(VK_MENU.0)] = 0x80;
    unsafe { SetKeyboardState(&state) }.unwrap();
    let held = Modifiers {
        control: true,
        alt: true,
        ..Modifiers::default()
    };

    let euro = input::keystroke(u32::from(b'E'), 0, held);
    let plain = input::keystroke(u32::from(b'J'), 0, held);
    unsafe { ActivateKeyboardLayout(previous, KLF_REORDER) }.unwrap();
    if !installed.contains(&german) {
        unsafe { UnloadKeyboardLayout(german) }.unwrap();
    }

    assert_eq!(euro, None);
    assert!(plain.is_some());
}

#[test]
fn a_page_cannot_reach_the_network_or_leave_its_folder() {
    let http = TcpListener::bind("127.0.0.1:0").unwrap();
    http.set_nonblocking(true).unwrap();
    let stun = UdpSocket::bind("127.0.0.1:0").unwrap();
    stun.set_nonblocking(true).unwrap();
    let remote = format!("http://{}", http.local_addr().unwrap());
    let script = format!(
        "const attempt = run => {{ try {{ Promise.resolve(run()).catch(() => {{}}); }} catch {{}} }};\n\
         attempt(() => fetch('{remote}/fetch'));\n\
         attempt(() => new Image().src = '{remote}/image');\n\
         attempt(() => new WebSocket('ws://{socket}/socket'));\n\
         attempt(() => window.open('{remote}/popup'));\n\
         attempt(() => Notification.requestPermission().then(permission => window.webkit.messageHandlers.app.postMessage({{permission}})));\n\
         attempt(async () => {{\n\
           const peer = new RTCPeerConnection({{iceServers: [{{urls: 'stun:{stun}'}}]}});\n\
           peer.createDataChannel('x');\n\
           await peer.setLocalDescription();\n\
         }});\n\
         attempt(() => {{ const frame = document.createElement('iframe'); frame.src = '{remote}/frame'; document.body.append(frame); }});\n\
         setTimeout(() => {{ location.href = '{remote}/navigation'; }}, 100);\n\
         setTimeout(() => window.webkit.messageHandlers.app.postMessage({{done: location.protocol}}), 1500);",
        socket = http.local_addr().unwrap(),
        stun = stun.local_addr().unwrap(),
    );
    let mut page = Fixture::open(&[
        (
            "index.html",
            "<!doctype html><body><script src=app.js></script>",
        ),
        ("app.js", &script),
    ]);
    assert_eq!(page.message("done"), "app-ext:");
    assert_eq!(page.message("permission"), "denied");
    assert!(http.accept().is_err(), "the page opened a connection");
    assert!(
        stun.recv_from(&mut [0; 64]).is_err(),
        "the page sent a datagram"
    );
}

#[test]
fn page_keys_are_read_as_the_app_binds_them() {
    let held = |control, shift| Modifiers {
        control,
        shift,
        ..Modifiers::default()
    };
    let shortcuts: Vec<_> = ["ctrl-shift-t", "ctrl-}", "ctrl-tab", "ctrl-1", "f5"]
        .iter()
        .map(|key| Keystroke::parse(key).unwrap())
        .collect();
    for (key, modifiers) in [
        (u32::from(b'T'), held(true, true)),
        (u32::from(VK_OEM_6.0), held(true, true)),
        (u32::from(VK_TAB.0), held(true, false)),
        (u32::from(b'1'), held(true, false)),
        (u32::from(VK_F5.0), held(false, false)),
    ] {
        let keystroke = input::keystroke(key, 0, modifiers).unwrap();
        assert!(
            shortcuts
                .iter()
                .any(|bound| bound.key == keystroke.key && bound.modifiers == keystroke.modifiers),
            "{keystroke:?}"
        );
    }
}
