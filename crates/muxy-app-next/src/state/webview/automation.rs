use super::{Desktop, Id, Page, PaneId, current};
use crate::state::socket::Call;
use muxy_app_core::browser::{
    automation::{
        self, Args, DEFAULT_NAVIGATION_WAIT, DEFAULT_WAIT, MAX_WAIT, POLL_INTERVAL, flag,
        optional_string, string,
    },
    url_host,
};
use muxy_desktop_core::javascript::is_async_function_body;
use polybrowser::{Cookie, Image, Timestamp};
use serde_json::{Value, json};
use std::{
    sync::mpsc::{self, Sender},
    time::{Duration, Instant},
};

type Outcome = Result<Value, String>;

pub(in crate::state) fn call(d: &mut Desktop, id: PaneId, call: Call) {
    super::mount(d, id, rune::Color::default());
    #[cfg(target_os = "macos")]
    if let Err(error) = super::macos::prepare(d, id) {
        return call.reply(Err(error));
    }
    let (Some(handle), Some(c)) = (d.runner.handle.clone(), d.pages.controls.get(&id)) else {
        return call.reply(Err("browser tab closed".into()));
    };
    let (token, loads) = (c.token, c.loads);
    std::thread::spawn(move || {
        let verb = call.request.verb.trim_start_matches("browser.").to_owned();
        let args = call.request.args.clone();
        let run = || -> Outcome {
            let until = match verb.as_str() {
                "wait" | "waitFor" => Some(DEFAULT_WAIT),
                "waitForNavigation" => Some(DEFAULT_NAVIGATION_WAIT),
                _ => None,
            };
            let condition = matches!(verb.as_str(), "wait" | "waitFor")
                .then(|| automation::condition(&verb, &args, is_async_function_body))
                .transpose()?;
            let start = Instant::now();
            let timeout = until.map_or(MAX_WAIT, |t| automation::timeout(&args, t));
            loop {
                let (send, recv) = mpsc::channel();
                let (op, params, script) = (verb.clone(), args.clone(), condition.clone());
                handle.update(move |d, _| {
                    if !current(d, id, token) || !d.model.browser_enabled() {
                        return;
                    }
                    let c = &d.pages.controls[&id];
                    let p = &d.pages.hosts[&id];
                    let reply = if let Some(error) = p.error() {
                        Err(error.to_owned())
                    } else if op == "waitForNavigation" {
                        if !c.loading
                            && (c.loads != loads || start.elapsed() >= Duration::from_millis(500))
                        {
                            Ok(super::url_for(&d.model, id).into())
                        } else {
                            Ok(Value::Null)
                        }
                    } else {
                        match request(p, &op, &params, script, send.clone()) {
                            Ok(()) => return,
                            Err(e) => Err(e),
                        }
                    };
                    let _ = send.send(reply);
                });
                let result = match recv
                    .recv_timeout(timeout.saturating_sub(start.elapsed()).max(POLL_INTERVAL))
                {
                    Ok(result) => result,
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        return Err("browser tab closed".into());
                    }
                    Err(_) => Err("the page did not answer in time".into()),
                };
                if until.is_none()
                    || result == Ok(Value::Bool(true))
                    || verb == "waitForNavigation" && result != Ok(Value::Null)
                {
                    return result;
                }
                if start.elapsed() >= timeout {
                    return Ok(if verb == "waitForNavigation" {
                        Value::Null
                    } else {
                        false.into()
                    });
                }
                std::thread::sleep(POLL_INTERVAL);
            }
        };
        call.reply(run());
    });
}

fn answer<T: 'static>(
    send: Sender<Outcome>,
    map: fn(T) -> Outcome,
) -> Box<dyn FnOnce(polybrowser::Result<T>) + Send> {
    Box::new(move |result| {
        let _ = send.send(result.map_err(|e| e.to_string()).and_then(map));
    })
}

fn request(
    p: &Page,
    verb: &str,
    args: &Args,
    condition: Option<String>,
    send: Sender<Outcome>,
) -> Result<(), String> {
    let done = |()| Ok(Value::Null);
    match verb {
        "reload" | "back" | "forward" => {
            let key = match verb {
                "reload" => Id::BrowserReload,
                "back" => Id::BrowserBack,
                _ => Id::BrowserForward,
            };
            p.action(Some(key), 1.)?;
            let _ = send.send(Ok(Value::Null));
            Ok(())
        }
        "cookies.get" => {
            let url = optional_string(args, "url").map(str::to_owned);
            p.with_browser(move |b| {
                b.cookies(
                    url.as_deref(),
                    answer(send, |cookies: Vec<Cookie>| {
                        Ok(cookies.iter().map(cookie_json).collect())
                    }),
                )
            })
        }
        "cookies.set" => {
            let value = cookie(args)?;
            p.with_browser(move |b| b.set_cookie(value, answer(send, done)))
        }
        "cookies.clear" => p.with_browser(move |b| b.clear_cookies(answer(send, done))),
        "cookies.delete" => {
            let name = string(args, "name")?.to_owned();
            let domain = optional_string(args, "domain").map(str::to_owned);
            p.with_browser(move |b| {
                b.delete_cookies(&name, domain.as_deref(), answer(send, |_| Ok(Value::Null)))
            })
        }
        "screenshot" => p.with_browser(move |b| b.snapshot(capture(send))),
        _ => {
            let script = if let Some(script) = condition {
                script
            } else {
                automation::script(verb, args, is_async_function_body)?
                    .ok_or_else(|| format!("unknown command browser.{verb}"))?
            };
            p.with_browser(move |b| b.run_script(&script, answer(send, |s: String| decode(&s))))
        }
    }
}

fn decode(s: &str) -> Outcome {
    serde_json::from_str(s).map_err(|e| e.to_string())
}
fn capture(send: Sender<Outcome>) -> Box<dyn FnOnce(polybrowser::Result<Image>) + Send> {
    Box::new(move |result| {
        std::thread::spawn(move || answer(send, png)(result));
    })
}

pub(super) fn png(image: Image) -> Outcome {
    let pixels = image::RgbaImage::from_raw(image.width, image.height, image.rgba)
        .ok_or("the screenshot has the wrong size")?;
    let mut png = std::io::Cursor::new(Vec::new());
    pixels
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(json!({"png":muxy_core::base64::encode(png.get_ref())}))
}
fn cookie(args: &Args) -> Result<Cookie, String> {
    let domain = string(args, "domain")?.to_owned();
    if domain.is_empty() || url_host(&format!("https://{domain}")).is_none() {
        return Err("invalid cookie domain".into());
    }
    Ok(Cookie {
        name: string(args, "name")?.to_owned(),
        value: string(args, "value")?.to_owned(),
        domain,
        path: optional_string(args, "path").unwrap_or("/").to_owned(),
        secure: flag(args, "secure"),
        http_only: flag(args, "httpOnly"),
        expires: args
            .get("expires")
            .and_then(Value::as_u64)
            .and_then(|seconds| std::time::UNIX_EPOCH.checked_add(Duration::from_secs(seconds)))
            .map(Timestamp::from),
    })
}

fn cookie_json(cookie: &Cookie) -> Value {
    let expires = cookie.expires.and_then(|expires| {
        std::time::SystemTime::from(expires)
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|since| since.as_secs())
    });
    json!({
        "name": cookie.name,
        "value": cookie.value,
        "domain": cookie.domain,
        "path": cookie.path,
        "secure": cookie.secure,
        "httpOnly": cookie.http_only,
        "expires": expires,
    })
}

#[allow(dead_code, reason = "Extension host calls this adapter in P12b")]
pub(crate) fn extension_args(verb: &str, args: &Value) -> Args {
    let Some(list) = args.get("args").and_then(Value::as_array) else {
        return args.as_object().cloned().unwrap_or_default();
    };
    let mut named = Args::new();
    if let Some(tab) = args.get("tabId") {
        named.insert("tabId".into(), tab.clone());
    }
    let positions: &[&str] = match verb.strip_prefix("browser.").unwrap_or(verb) {
        "eval" => &["script"],
        "click" | "hover" | "scrollIntoView" | "getText" | "getValue" | "getCount" | "getHTML"
        | "snapshot" => &["selector"],
        "type" | "fill" => &["selector", "text", "options"],
        "press" => &["key", "selector"],
        "select" => &["selector", "value"],
        "setChecked" => &["selector", "checked"],
        "is" => &["property", "selector"],
        "waitFor" => &["selector", "options"],
        "wait" | "waitForNavigation" | "cookies.set" => &["options"],
        "getAttribute" => &["selector", "attribute"],
        "find" => &["kind", "value"],
        "storage.get" => &["key", "kind"],
        "storage.set" => &["key", "value", "kind"],
        "storage.clear" => &["kind"],
        "cookies.get" => &["url"],
        "cookies.delete" => &["name", "domain"],
        _ => &[],
    };
    for (name, value) in positions.iter().zip(list) {
        match (*name, value) {
            ("options", Value::Object(options)) => {
                named.extend(options.clone());
            }
            ("options", _) => {}
            (name, value) if !value.is_null() => {
                named.insert(name.into(), value.clone());
            }
            _ => {}
        }
    }
    named
}

#[cfg(test)]
#[allow(clippy::expect_used, reason = "Test fixtures and assertions")]
mod tests {
    use super::*;
    #[test]
    fn browser_callbacks_keep_replies_separate_and_propagate_errors() {
        let (one, first) = mpsc::channel();
        let (two, second) = mpsc::channel();
        let a = answer(one, |s: String| decode(&s));
        let b = answer(two, |s: String| decode(&s));
        b(Ok("invalid".into()));
        a(Ok("[42]".into()));
        assert_eq!(first.try_recv(), Ok(Ok(json!([42]))));
        assert!(second.try_recv().expect("second reply").is_err());
    }

    #[test]
    fn browser_snapshot_requires_a_complete_frame() {
        let frame = |rgba| Image {
            width: 1,
            height: 1,
            rgba,
        };
        assert!(png(frame(vec![])).is_err());
        let (send, recv) = mpsc::channel();
        let deliver = capture(send);
        assert_eq!(recv.try_recv(), Err(mpsc::TryRecvError::Empty));
        deliver(Ok(frame(vec![0, 0, 0, 255])));
        let reply = recv
            .recv_timeout(Duration::from_secs(2))
            .expect("frame")
            .expect("capture");
        let bytes = muxy_core::base64::decode(reply["png"].as_str().expect("png")).expect("bytes");
        let decoded = image::load_from_memory(&bytes).expect("image");
        assert_eq!(decoded.to_rgba8().into_raw(), [0, 0, 0, 255]);
    }
    #[test]
    fn extension_arguments_are_named_like_the_cli_names_them() {
        let named =
            |verb, args| Value::Object(extension_args(verb, &json!({"tabId":"t","args":args})));
        let typed = named("browser.type", json!(["#q", "muxy", {"submit":true}]));
        assert_eq!(
            typed,
            json!({"tabId":"t","selector":"#q","text":"muxy","submit":true})
        );
        let wait = named("browser.wait", json!([{"text":"Done","timeoutMs":50}]));
        assert_eq!(wait, json!({"tabId":"t","text":"Done","timeoutMs":50}));
        let press = named("browser.press", json!(["Enter", null]));
        assert_eq!(press, json!({"tabId":"t","key":"Enter"}));
        let page = extension_args("browser.open", &json!({"url": "a.dev", "split": true}));
        assert_eq!(Value::Object(page), json!({"url": "a.dev", "split": true}));
    }
}
