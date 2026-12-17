use super::{Desktop, Metrics, PaneId, S, Tx, Win, change, dispatch};
use crate::state::{Effect, Effects, socket::Call};
use muxy_app_core::browser::automation::{
    self, DEFAULT_WAIT, MAX_WAIT, POLL_INTERVAL, literal, string,
};
use muxy_desktop_core::javascript::is_async_function_body;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::mpsc,
    time::{Duration, Instant},
};

pub(super) type Sender = mpsc::Sender<Result<Value, String>>;
pub(in crate::state) struct Document {
    pub(super) owner: String,
    pub(super) generation: u64,
    ready: bool,
    pending: HashMap<String, Sender>,
    token: PaneId,
}
impl Document {
    pub(super) fn new(owner: &str, generation: u64) -> Self {
        Self {
            owner: owner.into(),
            generation,
            ready: false,
            pending: HashMap::new(),
            token: PaneId::new(),
        }
    }
}

pub(super) fn script(s: &S, id: PaneId) -> String {
    let Some(w) = s.extension_descriptor(id) else {
        return String::new();
    };
    let v = s.host.views.get(&id);
    let kind = v.map_or("tab", |v| {
        if v.kind == "modal" {
            "modalWebview"
        } else {
            v.kind
        }
    });
    let key = if kind == "modalWebview" {
        format!("webview:{id}")
    } else if matches!(kind, "panel" | "sidebar" | "popover") {
        w.kind.clone()
    } else {
        id.to_string()
    };
    let initial = json!({"owner":w.owner,"id":key,"instance":v.and_then(|v|v.instance.as_ref()),"surface":kind,"data":w.data,"theme":theme(s)});
    format!(
        "{}({}, {});(()=>{{const focus=focused=>{{window.__muxyApplyFocus?.(focused);window.webkit.messageHandlers.muxy.postMessage({{verb:'host.focus',args:{{focused}}}})}};addEventListener('focus',()=>focus(true));addEventListener('blur',()=>focus(false))}})();addEventListener('load',()=>window.webkit.messageHandlers.muxy.postMessage({{verb:'host.ready',args:{{}}}}),{{once:true}});",
        include_str!("../../../../muxy-app/src/views/webview/bridge.js"),
        initial,
        include_str!("../../../../muxy-app/src/extensions/bridge.js")
    )
}

pub(super) fn theme(s: &S) -> Value {
    let dark = s.system_dark.unwrap_or_default();
    let m = Metrics::new(s.settings.appearance.interface_size.multiplier());
    let kit = s.scheme(s.theme(Win::Main, dark), dark).kit(m);
    theme_snapshot(&kit, m)
}

#[allow(
    clippy::float_cmp,
    reason = "Identify which channel supplied the maximum"
)]
fn gpui_srgb(color: rune::Color) -> [f32; 3] {
    let [red, green, blue] =
        [color.r, color.g, color.b].map(|x| (rune::theme::srgb_encode(x) * 255.).round() / 255.);
    let max = red.max(green).max(blue);
    let min = red.min(green).min(blue);
    let delta = max - min;
    if delta == 0.0 {
        return [red, green, blue];
    }
    let lightness = f32::midpoint(max, min);
    let saturation = delta
        / if lightness < 0.5 {
            2.0 * lightness
        } else {
            2.0 - 2.0 * lightness
        };
    let hue = if max == red {
        ((green - blue) / delta).rem_euclid(6.0)
    } else if max == green {
        (blue - red) / delta + 2.0
    } else {
        (red - green) / delta + 4.0
    } / 6.0;
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let low = lightness - chroma / 2.0;
    let high = chroma + low;
    let mid = chroma * (1.0 - ((hue * 6.0) % 2.0 - 1.0).abs()) + low;
    match (hue * 6.0).floor() {
        0.0 | 6.0 => [high, mid, low],
        1.0 => [mid, high, low],
        2.0 => [low, high, mid],
        3.0 => [low, mid, high],
        4.0 => [mid, low, high],
        _ => [high, low, mid],
    }
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "GPUI truncates CSS color channels to bytes"
)]
fn theme_snapshot(kit: &super::Kit, m: Metrics) -> Value {
    let c = &kit.c;
    let colors = kit.ext::<super::Colors>();
    let css = |rgb: [f32; 3], alpha: f32| {
        let [red, green, blue] = rgb.map(|x| (x * 255.) as u8);
        if alpha >= 0.999 {
            format!("#{red:02x}{green:02x}{blue:02x}")
        } else {
            let alpha = (alpha * 255.) as u8;
            format!("#{red:02x}{green:02x}{blue:02x}{alpha:02x}")
        }
    };
    let color = |v: rune::Color| css(gpui_srgb(v), v.a);
    let blended = |v: rune::Color| css([v.r, v.g, v.b].map(rune::theme::srgb_encode), v.a);
    json!({
        "background": color(c.bg_base), "foreground": color(c.text_base),
        "foregroundMuted": color(c.text_muted), "surface": color(colors.surface),
        "surfaceSolid": blended(c.surface_raised), "border": blended(c.border_base),
        "hover": color(c.hover), "accent": color(c.bg_accent),
        "accentForeground": color(c.text_contrast), "accentSoft": color(colors.accent_soft),
        "diffAdd": color(c.success.icon), "diffRemove": color(c.danger.icon),
        "diffHunk": color(c.info.icon),
        "colorScheme": if gpui_srgb(c.bg_base).iter().sum::<f32>() < 1.5 { "dark" } else { "light" },
        "topbarHeight": format!("{}px", m.title_bar_height().round())
    })
}

pub(super) fn receive(
    d: &mut Desktop,
    tx: &mut Tx,
    pane: PaneId,
    json: String,
    reply: Box<dyn FnOnce(String) + Send>,
) {
    let Some(doc) = d.pages.documents.get_mut(&pane) else {
        return reply("null".into());
    };
    if doc.generation
        != d.model
            .host
            .generations
            .get(&doc.owner)
            .copied()
            .unwrap_or_default()
        || d.model
            .extension_descriptor(pane)
            .is_none_or(|w| w.owner != doc.owner)
    {
        return reply("null".into());
    }
    let body: Value = serde_json::from_str(&json).unwrap_or_default();
    match body["verb"].as_str() {
        Some("host.focus") => {
            if let Some(view) = d.model.host.views.get_mut(&pane) {
                view.focused = body["args"]["focused"] == true;
                if let Some(panel) = d.model.panel_state(pane)
                    && let Some(p) = d.pages.hosts.get(&pane)
                {
                    p.evaluate(&format!("globalThis.__muxyApplyPanel?.({panel})"));
                }
            }
        }
        Some("host.ready") => {
            doc.ready = true;
            d.model.host.ready.insert(pane);
            if let Some(panel) = d.model.panel_state(pane)
                && let Some(p) = d.pages.hosts.get(&pane)
            {
                p.evaluate(&format!("globalThis.__muxyApplyPanel?.({panel})"));
            }
        }
        Some(RESULT_VERB) => {
            let args = &body["args"];
            if let Some(send) = body["requestID"]
                .as_str()
                .and_then(|id| doc.pending.remove(id))
            {
                let result = if args["ok"] == true {
                    serde_json::from_str(args["json"].as_str().unwrap_or_default())
                        .map_err(|e| e.to_string())
                } else {
                    Err(args["error"].as_str().unwrap_or("script failed").into())
                };
                let _ = send.send(result);
            }
        }
        _ => {
            return dispatch(
                d,
                change(move |s, out| s.invoke(Some(pane), None, &json, reply, out)),
                tx,
            );
        }
    }
    reply(r#"{"ok":true}"#.into());
}

fn entry(d: &Desktop, id: PaneId, doc: &Document) -> Value {
    let s = &d.model;
    let v = s.host.views.get(&id);
    let visible = v.map_or_else(|| s.visible_panes().contains(&id), |v| v.visible(s));
    json!({"pageId":doc.token,"extension":doc.owner,"kind":v.map_or("tab",|v|v.kind),"id":v.map_or_else(||id.to_string(),|v|v.descriptor.kind.clone()),"instance":v.and_then(|v|v.instance.as_ref()),"title":v.map_or_else(||s.state.pane(id).map(|p|p.title.as_str()).unwrap_or_default(),|v|v.title.as_str()),"visible":visible,"loaded":doc.ready,"error":d.pages.hosts.get(&id).and_then(super::Page::error)})
}

pub(in crate::state) fn request(s: &mut S, call: Call, out: &mut Effects) {
    let args = &call.request.args;
    let name = string(args, "name").unwrap_or_default().to_owned();
    if call.request.verb == "extension.pages" {
        return out.push(Effect::Desktop(Box::new(move |d, _| {
            let pages = d
                .pages
                .documents
                .iter()
                .filter(|(_, doc)| doc.owner == name)
                .map(|(&id, doc)| entry(d, id, doc))
                .collect();
            call.reply(Ok(Value::Array(pages)));
        })));
    }
    if call.request.verb == "extension.open" {
        let kind = string(args, "surface").unwrap_or_default().to_owned();
        let kind_id = string(args, "id").unwrap_or_default().to_owned();
        let data = args.get("data").cloned().unwrap_or_default();
        let result = match kind.as_str() {
            "tab" => s.open_extension_tab(&name, &kind_id, data, out),
            "panel" => s
                .panel_call(
                    &name,
                    "panels.open",
                    &json!({"panelID":kind_id,"data":data}),
                    out,
                )
                .map(drop),
            "modal" => s
                .open_modal(&name, &kind_id, data, [None, None], true, out)
                .map(drop),
            _ => Err("invalid surface".into()),
        };
        if let Err(e) = result {
            return out.push(Effect::Reply(call, Err(e)));
        }
        out.push(Effect::Desktop(Box::new(move |d, _| {
            let Some(handle) = d.runner.handle.clone() else {
                return call.reply(Err("app closing".into()));
            };
            let deadline = Instant::now() + Duration::from_secs(15);
            std::thread::spawn(move || {
                loop {
                    let (send, recv) = mpsc::channel();
                    let (owner, surface, key) = (name.clone(), kind.clone(), kind_id.clone());
                    handle.update(move |d, _| {
                        for (&id, doc) in &d.pages.documents {
                            if doc.owner == owner
                                && d.model
                                    .extension_descriptor(id)
                                    .is_some_and(|w| w.kind == key)
                            {
                                let e = entry(d, id, doc);
                                if e["kind"] == surface && e["visible"] == true {
                                    if let Some(error) = e["error"].as_str() {
                                        let _ = send.send(Err(error.to_owned()));
                                    } else if doc.ready {
                                        let _ = send.send(Ok(e));
                                    }
                                    return;
                                }
                            }
                        }
                    });
                    if let Ok(result) =
                        recv.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    {
                        return call.reply(result);
                    }
                    if Instant::now() >= deadline {
                        return call.reply(Err(format!(
                            "page did not load; check muxy extension logs {name}"
                        )));
                    }
                    std::thread::sleep(POLL_INTERVAL);
                }
            });
        })));
        return;
    }
    page_action(call, out);
}
fn page_action(call: Call, out: &mut Effects) {
    let args = &call.request.args;
    let token = string(args, "pageId")
        .unwrap_or_default()
        .parse::<PaneId>()
        .ok();
    out.push(Effect::Desktop(Box::new(move |d, _| {
        let Some((&id, doc)) = d
            .pages
            .documents
            .iter()
            .find(|(_, doc)| Some(doc.token) == token)
        else {
            return call.reply(Err("no extension page".into()));
        };
        let Some(handle) = d.runner.handle.clone() else {
            return call.reply(Err("app closing".into()));
        };
        let token = doc.token;
        std::thread::spawn(move || {
            let op = call.request.verb.trim_start_matches("extension.page.");
            let args = &call.request.args;
            let run = || {
                let wait = matches!(op, "wait" | "waitFor");
                let script = if wait {
                    Some(automation::condition(op, args, is_async_function_body)?)
                } else if op == "screenshot" {
                    None
                } else {
                    Some(
                        automation::script(op, args, is_async_function_body)?
                            .ok_or("unknown page command")?,
                    )
                };
                let timeout = if wait {
                    automation::timeout(args, DEFAULT_WAIT)
                } else {
                    MAX_WAIT
                };
                let end = Instant::now() + timeout;
                loop {
                    let (send, recv) = mpsc::channel();
                    let key = PaneId::new().to_string();
                    let code = script.as_ref().map(|js| wrap(&key, js));
                    let job = key.clone();
                    handle.update(move |d, _| {
                        if let Some(doc) = d
                            .pages
                            .documents
                            .get_mut(&id)
                            .filter(|doc| doc.token == token)
                            && let Some(p) = d.pages.hosts.get(&id)
                        {
                            if let Some(code) = code {
                                doc.pending.insert(job, send);
                                p.evaluate(&code);
                            } else {
                                p.screenshot(send);
                            }
                        }
                    });
                    let Ok(result) =
                        recv.recv_timeout(end.saturating_duration_since(Instant::now()))
                    else {
                        handle.update(move |d, _| {
                            if let Some(doc) = d.pages.documents.get_mut(&id) {
                                doc.pending.remove(&key);
                            }
                        });
                        return Err("page did not answer in time".into());
                    };
                    if !wait || result == Ok(Value::Bool(true)) {
                        return result;
                    }
                    if Instant::now() >= end {
                        return Ok(Value::Bool(false));
                    }
                    std::thread::sleep(POLL_INTERVAL);
                }
            };
            let result = run();
            call.reply(result);
        });
    })));
}

const RESULT_VERB: &str = "automation.result";
const RESULT_LIMIT: usize = 900_000;
fn wrap(token: &str, body: &str) -> String {
    format!(
        "(() => {{\n\
         const handler = window.webkit?.messageHandlers?.muxy;\n\
         if (!handler) return;\n\
         const post = args => Promise.resolve().then(() => handler.postMessage({{ verb: {verb}, requestID: {token}, args }}));\n\
         const fail = error => post({{ ok: false, error: String((error && error.message) || error) }}).catch(() => {{}});\n\
         const tooLarge = 'the result is too large; ask for less of the page';\n\
         (async () => {{\n{body}\n}})().then(value => {{\n\
         const json = JSON.stringify(value === undefined ? null : value) ?? 'null';\n\
         const message = {{ ok: true, json }};\n\
         if (new TextEncoder().encode(JSON.stringify(message)).length > {RESULT_LIMIT}) return fail(tooLarge);\n\
         return post(message).catch(() => fail(tooLarge));\n\
         }}).catch(fail);\n\
         }})();",
        verb = literal(RESULT_VERB),
        token = literal(token),
    )
}

#[test]
fn extension_theme_keeps_keys_and_straight_alpha() -> Result<(), Box<dyn std::error::Error>> {
    for (name, mode) in [("Muxy", "dark"), ("Muxy Light", "light")] {
        let m = Metrics::new(1.1);
        let kit = muxy_ui_next::theme::ColorScheme::named(name, mode == "dark").kit(m);
        let theme = theme_snapshot(&kit, m);
        assert_eq!(theme["colorScheme"], mode);
        assert_eq!(
            theme["topbarHeight"],
            format!("{}px", m.title_bar_height().round())
        );
        for key in [
            "background",
            "foreground",
            "surfaceSolid",
            "border",
            "accent",
            "accentForeground",
            "diffAdd",
            "diffRemove",
            "diffHunk",
        ] {
            let hex = theme[key].as_str().ok_or(key)?;
            assert_eq!(hex.len(), 7, "{name} {key}");
            u32::from_str_radix(hex.strip_prefix('#').ok_or(key)?, 16)?;
        }
        let colors = kit.ext::<super::Colors>();
        for (key, base, token) in [
            ("foregroundMuted", "foreground", kit.c.text_muted),
            ("surface", "foreground", colors.surface),
            ("hover", "foreground", kit.c.hover),
            ("accentSoft", "accent", colors.accent_soft),
        ] {
            let hex = theme[key].as_str().ok_or(key)?;
            assert_eq!(hex.len(), 9, "{name} {key}");
            assert_eq!(&hex[..7], theme[base], "{name} {key}");
            let alpha = f32::from(u8::from_str_radix(&hex[7..], 16)?);
            assert!(
                (alpha..alpha + 1.0).contains(&(token.a * 255.0)),
                "{name} {key}"
            );
        }
    }
    Ok(())
}
