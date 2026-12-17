use super::super::rules;
use super::{
    assets, browser,
    engine::{self, WebKit},
    ffi::{self, Api, FALSE, TRUE, gpointer as Ptr},
};
use std::ffi::{CStr, CString, c_char, c_int};
use std::ptr;

pub(super) fn install(
    g: &Api,
    v: Ptr,
    manager: Ptr,
    id: usize,
    browser: bool,
    token: &str,
    bridge: &str,
) {
    unsafe {
        listen!(g, v, id, c"decide-policy", policy(Ptr, Ptr, c_int, Ptr) -> c_int);
        listen!(g, v, id, c"mouse-target-changed", cursor(Ptr, Ptr, u32, Ptr) -> ());
        listen!(g, v, id, c"permission-request", deny(Ptr, Ptr, Ptr) -> c_int);
        listen!(g, v, id, c"run-file-chooser", file(Ptr, Ptr, Ptr) -> c_int);
        listen!(g, v, id, c"run-color-chooser", color(Ptr, Ptr, Ptr) -> c_int);
        listen!(g, v, id, c"script-dialog", dialog(Ptr, Ptr, Ptr) -> c_int);
        listen!(g, v, id, c"print", decline(Ptr, Ptr, Ptr) -> c_int);
        listen!(g, v, id, c"show-notification", decline(Ptr, Ptr, Ptr) -> c_int);
        listen!(g, v, id, c"enter-fullscreen", fullscreen(Ptr, Ptr) -> c_int);
        listen!(g, v, id, c"context-menu", menu(Ptr, Ptr, Ptr, Ptr, Ptr) -> c_int);
        listen!(g, v, id, c"show-option-menu", options(Ptr, Ptr, Ptr, Ptr, Ptr) -> c_int);
        listen!(g, v, id, c"query-tooltip", tooltip(Ptr, c_int, c_int, c_int, Ptr, Ptr) -> c_int);
        listen!(g, v, id, c"web-process-terminated", terminated(Ptr, c_int, Ptr) -> ());
        if browser {
            g.webkit_settings_set_enable_developer_extras(g.webkit_web_view_get_settings(v), TRUE);
            for name in [
                c"notify::title",
                c"notify::uri",
                c"notify::estimated-load-progress",
            ] {
                listen!(g, v, id, name, changed(Ptr, Ptr, Ptr));
            }
            listen!(g, v, id, c"load-changed", load(Ptr, c_int, Ptr));
            listen!(
                g,
                v,
                id,
                c"load-failed",
                failed(Ptr, c_int, *const c_char, *const ffi::GError, Ptr) -> c_int
            );
            listen!(g, v, id, c"close", close(Ptr, Ptr));
        }
        let world = world(browser);
        g.webkit_user_content_manager_register_script_message_handler_with_reply(
            manager,
            c"muxy".as_ptr(),
            world,
        );
        listen!(g, manager, id, c"script-message-with-reply-received::muxy", copied(Ptr, Ptr, Ptr, Ptr) -> c_int);
        let js = cstring(&format!("{};{bridge}", guard(token)));
        let (top, start) = (ffi::INJECT_TOP_FRAME, ffi::INJECT_AT_DOCUMENT_START);
        let null = ptr::null();
        let script = if browser {
            g.webkit_user_script_new_for_world(js.as_ptr(), top, start, world, null, null)
        } else {
            g.webkit_user_script_new(js.as_ptr(), top, start, null, null)
        };
        g.webkit_user_content_manager_add_script(manager, script);
        g.webkit_user_script_unref(script);
        let sheet = g.webkit_user_style_sheet_new(
            c"*{-webkit-user-drag:none!important}".as_ptr(),
            ffi::INJECT_ALL_FRAMES,
            ffi::STYLE_LEVEL_USER,
            ptr::null(),
            ptr::null(),
        );
        g.webkit_user_content_manager_add_style_sheet(manager, sheet);
        g.webkit_user_style_sheet_unref(sheet);
    }
}

unsafe extern "C" fn policy(_: Ptr, decision: Ptr, kind: c_int, data: Ptr) -> c_int {
    let Some(p) = engine::get(data) else {
        return FALSE;
    };
    let g = p.g;
    unsafe {
        let allowed = match kind {
            ffi::POLICY_NAVIGATION_ACTION | 1 => {
                let action = g.webkit_navigation_policy_decision_get_navigation_action(decision);
                let request = g.webkit_navigation_action_get_request(action);
                let url = text(g.webkit_uri_request_get_uri(request));
                if let Some(s) = &p.source {
                    kind != 1
                        && rules::origin(&url).is_some_and(|(scheme, host)| {
                            rules::may_navigate(scheme, host, &s.owner)
                        })
                } else {
                    let allowed = browser::engine_loads(&url);
                    if kind == 1 && allowed {
                        p.emit(E::NewWindowRequested { url });
                    } else if !allowed
                        && g.webkit_navigation_action_is_user_gesture(action) != FALSE
                    {
                        p.emit(E::ExternalLinkRequested { url });
                    }
                    kind != 1 && allowed
                }
            }
            ffi::POLICY_RESPONSE => {
                g.webkit_response_policy_decision_is_mime_type_supported(decision) != FALSE
            }
            _ => false,
        };
        if allowed {
            g.webkit_policy_decision_use(decision);
        } else {
            g.webkit_policy_decision_ignore(decision);
        }
    }
    TRUE
}

unsafe extern "C" fn cursor(_: Ptr, hit: Ptr, _: u32, data: Ptr) {
    if let Some(p) = engine::get(data) {
        let flags = unsafe { p.g.webkit_hit_test_result_get_context(hit) };
        let cursor = if flags & ffi::HIT_EDITABLE != 0 {
            rune::Cursor::Text
        } else if flags & ffi::HIT_LINK != 0 {
            rune::Cursor::Pointer
        } else {
            rune::Cursor::Default
        };
        p.target.update(move |page, _| page.cursor = cursor);
    }
}

unsafe extern "C" fn terminated(_: Ptr, _: c_int, data: Ptr) {
    if let Some(p) = engine::get(data) {
        p.target.update(|page, _| {
            page.error = Some(muxy_core::tr!("Web content process terminated").to_string());
        });
    }
}

unsafe extern "C" fn copied(_: Ptr, value: Ptr, reply: Ptr, data: Ptr) -> c_int {
    let Some(p) = engine::get(data) else {
        return FALSE;
    };
    let g = p.g;
    unsafe {
        let field = |key: &CStr| {
            let obj = g.jsc_value_object_get_property(value, key.as_ptr());
            let mut s = None;
            if g.jsc_value_is_string(obj) != FALSE {
                let raw = g.jsc_value_to_string(obj);
                s = Some(text(raw));
                g.g_free(raw.cast());
            }
            g.g_object_unref(obj);
            s
        };
        if p.source.is_some()
            && !p.token.is_empty()
            && g.jsc_value_is_object(value) != FALSE
            && field(c"document").as_ref() == Some(&p.token)
            && p.owns(&text(g.webkit_web_view_get_uri(p.view)))
            && field(c"copied").is_none()
        {
            let body = g.jsc_value_object_get_property(value, c"body".as_ptr());
            let raw = g.jsc_value_to_json(body, 0);
            let json = text(raw);
            g.g_free(raw.cast());
            g.g_object_unref(body);
            if !rules::admits_message(json.len(), p.replies.get()) {
                g.webkit_script_message_reply_return_error_message(
                    reply,
                    c"request limit".as_ptr(),
                );
                return TRUE;
            }
            p.replies.set(p.replies.get() + 1);
            let (pane, id) = (p.target.pane, p.target.id);
            let retained = g.webkit_script_message_reply_ref(reply) as usize;
            let context = g.g_object_ref(g.jsc_value_get_context(value)) as usize;
            p.target.handle.update(move |d, tx| {
                let respond = Box::new(move |result: String| {
                    engine::post(move || {
                        if let Some(p) = engine::get(id as Ptr) {
                            p.replies.set(p.replies.get().saturating_sub(1));
                        }
                        let obj =
                            g.jsc_value_new_from_json(context as Ptr, cstring(&result).as_ptr());
                        g.webkit_script_message_reply_return_value(retained as Ptr, obj);
                        g.g_object_unref(obj);
                        g.g_object_unref(context as Ptr);
                        g.webkit_script_message_reply_unref(retained as Ptr);
                    })
                });
                if d.pages.hosts.get(&pane).is_some_and(|p| p.id == id) {
                    super::super::bridge::receive(d, tx, pane, json, respond);
                } else {
                    respond("null".into());
                }
            });
            return TRUE;
        }
        if !p.token.is_empty()
            && g.jsc_value_is_object(value) != FALSE
            && field(c"document").as_ref() == Some(&p.token)
            && p.owns(&text(g.webkit_web_view_get_uri(p.view)))
            && let Some(s) = field(c"copied")
            && rules::admits_message(s.len(), 0)
        {
            p.target.update(move |page, tx| {
                if page.owner.is_some() {
                    tx.copy(s);
                }
            });
            let done = g.jsc_value_new_from_json(g.jsc_value_get_context(value), c"null".as_ptr());
            g.webkit_script_message_reply_return_value(reply, done);
            g.g_object_unref(done);
        } else {
            g.webkit_script_message_reply_return_error_message(reply, c"invalid request".as_ptr());
        }
    }
    TRUE
}

pub(super) fn world(browser: bool) -> *const c_char {
    if browser {
        c"muxy-browser".as_ptr()
    } else {
        ptr::null()
    }
}

impl WebKit {
    fn owns(&self, url: &str) -> bool {
        self.source.as_ref().is_none_or(|s| {
            rules::origin(url).is_some_and(|(scheme, host)| rules::owns(scheme, host, &s.owner))
        })
    }
}

pub(super) unsafe extern "C" fn asset(request: Ptr, _: Ptr) {
    let Some(g) = ffi::loaded() else { return };
    unsafe {
        let view = g.webkit_uri_scheme_request_get_web_view(request);
        let url = text(g.webkit_uri_scheme_request_get_uri(request));
        let p = engine::for_view(view);
        if let Some(p) = p
            && p.owns(&url)
            && rules::admits_asset(p.pending.borrow().len())
            && let Some(path) = rules::path(&url)
            && let (Some(source), Some(worker)) = (&p.source, &p.worker)
        {
            let root = source.directory.clone();
            let id = p.target.id;
            let key = request as usize;
            let read = move || {
                let result = assets::read(&root, &path);
                engine::send(id, move |p| {
                    if let Some(req) = p.pending.borrow_mut().remove(&key) {
                        finish(p.g, req, result);
                    }
                });
            };
            if worker.try_spawn(read).is_ok() {
                p.pending.borrow_mut().insert(key, g.g_object_ref(request));
                return;
            }
        }
        fail(g, request);
    }
}

fn cstring(text: &str) -> CString {
    CString::new(text).unwrap_or_default()
}
unsafe fn text(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

const PASTE_PATIENCE_MS: u32 = 5000;
fn guard(token: &str) -> String {
    format!(
        "(()=>{{const handler=window.webkit&&window.webkit.messageHandlers&&\
         window.webkit.messageHandlers.{name};if(!handler)return;\
         const post=handler.postMessage.bind(handler);const stamp='{token}';\
         Object.defineProperty(handler,'postMessage',{{value:body=>post({{document:stamp,body}})}});\
         Object.defineProperty(window,'__muxyHandler',{{value:handler}});\
         const copy=text=>{{if(text)post({{document:stamp,copied:String(text)}}).catch(()=>{{}})}};\
         const copied=event=>{{if(!event.isTrusted)return;const field=document.activeElement;\
         const chosen=event.clipboardData&&event.clipboardData.getData('text/plain');\
         if(chosen)copy(chosen);\
         else if(!field||field.type!=='password')copy(String(getSelection())||\
         (field&&typeof field.selectionStart==='number'?\
         field.value.slice(field.selectionStart,field.selectionEnd):''))}};\
         addEventListener('copy',copied);addEventListener('cut',copied);\
         if(navigator.clipboard)navigator.clipboard.writeText=text=>\
         navigator.userActivation&&navigator.userActivation.isActive?\
         (copy(text),Promise.resolve()):\
         Promise.reject(new DOMException('The request is not allowed','NotAllowedError'));\
         let offered=null;\
         Object.defineProperty(window,'__muxyPaste',\
         {{value:text=>{{offered=[String(text),performance.now()]}}}});\
         addEventListener('keydown',event=>{{\
         if(event.defaultPrevented||event.altKey||event.metaKey)return;\
         const key=event.key.toLowerCase();const control=event.ctrlKey,shift=event.shiftKey;\
         const edit=!control?null:key==='z'?(shift?'redo':'undo'):key==='y'&&!shift?'redo':null;\
         if(edit){{event.preventDefault();document.execCommand(edit);return}}\
         const pastes=control&&!shift&&key==='v'||shift&&!control&&key==='insert';\
         if(!pastes||!offered)return;const [text,since]=offered;offered=null;\
         if(performance.now()-since>{patience})return;\
         event.preventDefault();const target=document.activeElement||document.body;\
         const data=new DataTransfer();data.setData('text/plain',text);\
         if(target.dispatchEvent(new ClipboardEvent('paste',\
         {{clipboardData:data,bubbles:true,cancelable:true}})))\
         document.execCommand('insertText',false,text)}});}})();",
        name = rules::HANDLER,
        patience = PASTE_PATIENCE_MS,
    )
}

pub(super) fn token() -> String {
    use std::io::Read;
    let mut bytes = [0_u8; 16];
    let random =
        std::fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes));
    if random.is_err() {
        return String::new();
    }
    muxy_core::hex::encode(&bytes)
}

unsafe extern "C" fn free_bytes(data: Ptr) {
    drop(unsafe { Box::from_raw(data.cast::<Vec<u8>>()) });
}

pub(super) unsafe fn fail(g: &Api, request: Ptr) {
    unsafe {
        let message = cstring(&muxy_core::tr!("The extension's page could not be loaded."));
        let error = g.g_error_new_literal(
            g.g_io_error_quark(),
            ffi::IO_ERROR_NOT_FOUND,
            message.as_ptr(),
        );
        g.webkit_uri_scheme_request_finish_error(request, error);
        g.g_error_free(error);
    }
}

unsafe fn finish(g: &Api, request: Ptr, result: std::io::Result<(Vec<u8>, &'static str)>) {
    unsafe {
        match result {
            Ok((bytes, kind)) => {
                let length = i64::try_from(bytes.len()).unwrap_or(i64::MAX);
                let bytes = Box::new(bytes);
                let shared = g.g_bytes_new_with_free_func(
                    bytes.as_ptr().cast(),
                    bytes.len(),
                    Some(free_bytes),
                    Box::into_raw(bytes).cast(),
                );
                let stream = g.g_memory_input_stream_new_from_bytes(shared);
                g.g_bytes_unref(shared);
                let response = g.webkit_uri_scheme_response_new(stream, length);
                let kind = cstring(kind);
                g.webkit_uri_scheme_response_set_content_type(response, kind.as_ptr());
                let headers = g.soup_message_headers_new(ffi::SOUP_HEADERS_RESPONSE);
                g.soup_message_headers_append(
                    headers,
                    c"Cache-Control".as_ptr(),
                    c"no-store".as_ptr(),
                );
                let policy = cstring(rules::CONTENT_SECURITY_POLICY);
                g.soup_message_headers_append(
                    headers,
                    c"Content-Security-Policy".as_ptr(),
                    policy.as_ptr(),
                );
                g.webkit_uri_scheme_response_set_http_headers(response, headers);
                g.webkit_uri_scheme_request_finish_with_response(request, response);
                g.g_object_unref(response);
                g.g_object_unref(stream);
            }
            Err(_) => fail(g, request),
        }
        g.g_object_unref(request);
    }
}
unsafe extern "C" fn decline(_view: Ptr, _request: Ptr, _data: Ptr) -> c_int {
    TRUE
}

unsafe extern "C" fn dialog(_view: Ptr, dialog: Ptr, _data: Ptr) -> c_int {
    if let Some(g) = ffi::loaded() {
        unsafe {
            if g.webkit_script_dialog_get_dialog_type(dialog) == ffi::DIALOG_BEFORE_UNLOAD {
                g.webkit_script_dialog_confirm_set_confirmed(dialog, TRUE);
            }
        }
    }
    TRUE
}

unsafe extern "C" fn fullscreen(_view: Ptr, _data: Ptr) -> c_int {
    TRUE
}

unsafe extern "C" fn tooltip(
    view: Ptr,
    _x: c_int,
    _y: c_int,
    _keyboard: c_int,
    _tooltip: Ptr,
    _data: Ptr,
) -> c_int {
    if let Some(g) = ffi::loaded() {
        unsafe { g.g_signal_stop_emission_by_name(view, c"query-tooltip".as_ptr()) };
    }
    FALSE
}

macro_rules! cancel {
    ($handler:ident, $cancel:ident) => {
        unsafe extern "C" fn $handler(_: Ptr, request: Ptr, _: Ptr) -> c_int {
            if let Some(g) = ffi::loaded() {
                unsafe { g.$cancel(request) };
            }
            TRUE
        }
    };
}

cancel!(deny, webkit_permission_request_deny);
cancel!(file, webkit_file_chooser_request_cancel);
cancel!(color, webkit_color_chooser_request_cancel);

use super::super::{Action, Id, perform};
use polybrowser::BrowserEvent as E;
use rune::{PopupItem, PopupMenu};
impl WebKit {
    fn emit(&self, e: E) {
        let (pane, id) = (self.target.pane, self.target.id);
        self.target.handle.update(move |d, tx| {
            if d.pages.hosts.get(&pane).is_some_and(|p| p.id == id)
                && let Some(c) = d.pages.controls.get(&pane)
            {
                if let E::LoadFinished { url } = &e
                    && let Some(h) = c.profile.as_ref().and_then(|p| p.history().ok())
                {
                    let _ = h.record_visit(url, d.model.browser_title(pane));
                }
                super::super::event(d, pane, c.token, e, tx);
            }
        });
    }
}
unsafe extern "C" fn changed(v: Ptr, _: Ptr, data: Ptr) {
    if let Some(p) = engine::get(data) {
        let g = p.g;
        unsafe {
            let url = text(g.webkit_web_view_get_uri(v));
            if !url.is_empty() {
                p.emit(E::UrlChanged { url });
            }
            p.emit(E::TitleChanged {
                title: text(g.webkit_web_view_get_title(v)),
            });
            p.emit(E::ProgressChanged {
                progress: g.webkit_web_view_get_estimated_load_progress(v),
            });
            p.emit(E::NavigationStateChanged {
                can_go_back: g.webkit_web_view_can_go_back(v) != FALSE,
                can_go_forward: g.webkit_web_view_can_go_forward(v) != FALSE,
            });
        }
    }
}

unsafe extern "C" fn load(v: Ptr, kind: c_int, data: Ptr) {
    let Some(p) = engine::get(data) else { return };
    let url = unsafe { text(p.g.webkit_web_view_get_uri(v)) };
    if kind == ffi::LOAD_STARTED {
        p.emit(E::LoadStarted { url });
    } else if kind == ffi::LOAD_FINISHED {
        unsafe { changed(v, ptr::null_mut(), data) };
        p.emit(E::LoadFinished { url });
        if let Some(b) = &p.native {
            let weak = std::rc::Rc::downgrade(&p);
            let _=b.run_script("return [...document.querySelectorAll('link[rel~=icon]')].at(-1)?.href || new URL('/favicon.ico',location.href).href;", Box::new(move|result|{
                if let Ok(s)=result && let Ok(url)=serde_json::from_str(&s) && let Some(p)=weak.upgrade(){p.emit(E::FaviconChanged{url});}
            }));
        }
    }
}
unsafe extern "C" fn close(_: Ptr, data: Ptr) {
    if let Some(p) = engine::get(data) {
        p.emit(E::CloseRequested);
    }
}
unsafe extern "C" fn failed(
    _: Ptr,
    _: c_int,
    url: *const c_char,
    err: *const ffi::GError,
    data: Ptr,
) -> c_int {
    if let Some(p) = engine::get(data) {
        unsafe {
            let e = &*err;
            if !(e.domain == p.g.webkit_network_error_quark()
                && e.code == ffi::NETWORK_ERROR_CANCELLED
                || e.domain == p.g.webkit_policy_error_quark()
                    && e.code == ffi::POLICY_ERROR_INTERRUPTED)
            {
                p.emit(E::LoadFailed {
                    url: text(url),
                    error: text(e.message),
                });
            }
        }
    }
    TRUE
}

unsafe extern "C" fn menu(_: Ptr, m: Ptr, _: Ptr, _: Ptr, data: Ptr) -> c_int {
    if let Some(p) = engine::get(data)
        && p.native.is_some()
        && unsafe { p.g.webkit_context_menu_get_n_items(m) } > 0
    {
        let id = p.target.pane;
        p.target.update(move |_, tx| {
            let menu =
                PopupMenu::new().item(PopupItem::new("inspect", muxy_core::tr!("Web Inspector")));
            tx.popup_menu(
                menu,
                format!("pane-{id}"),
                move |d: &mut super::Desktop, key, tx| {
                    if key.is_some() {
                        perform(d, id, Action::Key(Id::BrowserInspect), tx);
                    }
                },
            );
        });
    }
    TRUE
}

unsafe extern "C" fn options(_: Ptr, m: Ptr, _: Ptr, _: Ptr, data: Ptr) -> c_int {
    let Some(p) = engine::get(data) else {
        return TRUE;
    };
    let g = p.g;
    unsafe {
        let items: Vec<_> = (0..g.webkit_option_menu_get_n_items(m))
            .map(|i| {
                let item = g.webkit_option_menu_get_item(m, i);
                PopupItem::new(
                    i.to_string(),
                    text(g.webkit_option_menu_item_get_label(item)),
                )
                .enabled(
                    g.webkit_option_menu_item_is_enabled(item) != FALSE
                        && g.webkit_option_menu_item_is_group_label(item) == FALSE,
                )
                .checked(g.webkit_option_menu_item_is_selected(item) != FALSE)
            })
            .collect();
        let id = p.target.pane;
        let address = g.g_object_ref(m) as usize;
        p.target.handle.update(move |_, tx| {
            tx.popup_menu(
                PopupMenu::new().items(items),
                format!("pane-{id}"),
                move |_: &mut super::Desktop, key, _| {
                    let index = key.and_then(|i| i.parse().ok());
                    engine::post(move || {
                        let m = address as Ptr;
                        if let Some(i) = index {
                            g.webkit_option_menu_activate_item(m, i);
                        }
                        g.webkit_option_menu_close(m);
                        g.g_object_unref(m);
                    });
                },
            );
        });
    }
    TRUE
}
