use super::{
    Answer, Dialog, Effect, Effects, Extension, Prompt, ResultView, S, Value, Win, job, json, tr,
};
use crate::state::{Epoch, TimerKey, messages::change, window::DialogId};
use muxy_app_core::{
    PaneId, ProjectId,
    extensions::{self, Choice, Consent, Request, api},
};
use muxy_core::capability::Feature;
use muxy_desktop_core::{
    extensions::http,
    javascript::{Event, Script},
};
use muxy_ui_next::{ButtonKind, DialogButton};
use std::io::Read;

pub(super) struct Running {
    pub(super) owner: String,
    pub(super) background: bool,
    project: Option<ProjectId>,
    script: Script,
}

pub(in crate::state) type Reply = Box<dyn FnOnce(String) + Send>;
pub(super) struct Invocation {
    owner: String,
    page: Option<PaneId>,
    script: Option<u64>,
    project: Option<ProjectId>,
    epoch: Option<Epoch>,
    generation: u64,
    verb: String,
    args: Value,
    reply: Reply,
}
impl Invocation {
    fn respond(self, result: ResultView) {
        let response = match result {
            Ok(value) => json!({"ok":true,"value":value}),
            Err(error) => json!({"ok":false,"error":error}),
        };
        (self.reply)(response.to_string());
    }
    fn live(&self, s: &S) -> bool {
        s.extensions.enabled(&self.owner).is_some()
            && self.generation
                == s.host
                    .generations
                    .get(&self.owner)
                    .copied()
                    .unwrap_or_default()
            && self.epoch == project_epoch(s, self.project)
            && self
                .script
                .is_none_or(|id| s.host.scripts.contains_key(&id))
            && self.page.is_none_or(|id| {
                s.extension_descriptor(id)
                    .is_some_and(|w| w.owner == self.owner)
            })
            && self.project.is_none_or(|id| s.state.project(id).is_some())
    }
}
pub(super) fn runtime(owner: &str, surface: &str, source: &str) -> String {
    format!(
        "{}({}, {}, {});\n{}",
        include_str!("../../../../muxy-app/src/extensions/script.js"),
        json!(owner),
        include_str!("../../../../muxy-app/src/extensions/bridge.js"),
        json!({"surface": surface, "persistent": surface == "background"}),
        source
    )
}

pub(super) fn read_source(extension: &Extension, path: &str) -> Result<String, String> {
    let path = extension.resource(path)?;
    let mut source = String::new();
    std::fs::File::open(path)
        .map_err(|error| error.to_string())?
        .take(8 * 1024 * 1024 + 1)
        .read_to_string(&mut source)
        .map_err(|error| error.to_string())?;
    if source.len() > 8 * 1024 * 1024 {
        return Err(tr!("extension script is too large").into());
    }
    Ok(source)
}

impl S {
    pub(in crate::state) fn stop_scripts(&mut self, owner: &str) {
        *self.host.generations.entry(owner.to_owned()).or_default() += 1;
        self.host.originals.remove(owner);
        let prefix = format!("extension.{owner}.");
        self.host.keys.retain(|key, _| !key.starts_with(&prefix));
        self.host.icons.retain(|&id,_|!matches!(self.state.pane(id).map(|p|&p.content),Some(muxy_app_core::PaneContent::Webview(w)) if w.owner==owner));
        if self
            .host
            .picker
            .as_ref()
            .is_some_and(|p| p.target.owner == owner)
        {
            self.windows.entry(Win::Main).or_default().native = None;
            self.host.picker = None;
        }
        self.host.ready.retain(|&id|self.host.views.get(&id).is_none_or(|v|v.descriptor.owner!=owner)&& !matches!(self.state.pane(id).map(|p|&p.content),Some(muxy_app_core::PaneContent::Webview(w)) if w.owner==owner));
        self.host.modals.retain(|_, m| m.owner != owner);
        self.host.scripts.retain(|_, r| r.owner != owner);
        self.host.views.retain(|_, v| v.descriptor.owner != owner);
    }
    pub(super) fn sync_scripts(&mut self, out: &mut Effects) {
        self.host
            .scripts
            .retain(|_, r| self.extensions.enabled(&r.owner).is_some());
        if !self.capabilities.supports(Feature::ExtensionScripts) {
            return;
        }
        let scripts: Vec<_> = self
            .extensions
            .active()
            .filter_map(|e| Some((e.name.clone(), e.manifest.background.clone()?)))
            .collect();
        for (owner, path) in scripts {
            if !self
                .host
                .scripts
                .values()
                .any(|r| r.background && r.owner == owner)
                && let Err(e) = self.start_script(&owner, &path, true, out)
            {
                self.log(&owner, e);
            }
        }
    }
    pub(super) fn start_script(
        &mut self,
        owner: &str,
        path: &str,
        background: bool,
        out: &mut Effects,
    ) -> Result<(), String> {
        self.capabilities.check(Feature::ExtensionScripts)?;
        if !background && self.host.scripts.len() >= 16 {
            return Err(
                tr!("too many active extension scripts; reload extensions to stop them").into(),
            );
        }
        let ext = self.extensions.enabled(owner).ok_or("extension disabled")?;
        let source = runtime(
            owner,
            if background { "background" } else { "script" },
            &read_source(ext, path)?,
        );
        let (script, events) = Script::start(source).map_err(|e| e.to_string())?;
        self.host.next += 1;
        let id = self.host.next;
        let project = if background {
            None
        } else {
            self.state.current_project_id()
        };
        self.host.scripts.insert(
            id,
            Running {
                owner: owner.into(),
                background,
                script,
                project,
            },
        );
        out.push(Effect::Desktop(Box::new(move |d, _| {
            let Some(handle) = d.runner.handle.clone() else {
                return;
            };
            std::thread::spawn(move || {
                while let Ok(ev) = events.recv_blocking() {
                    crate::desktop::post(
                        &handle,
                        change(move |s, out| {
                            let Some(run) = s.host.scripts.get(&id) else {
                                return;
                            };
                            let owner = run.owner.clone();
                            match ev {
                                Event::Error(e) => s.log(&owner, format!("[err] {e}")),
                                Event::Call(req) => s.invoke(
                                    None,
                                    Some(id),
                                    &req.request,
                                    Box::new(move |json| {
                                        let _ = req.reply.try_send(json);
                                    }),
                                    out,
                                ),
                            }
                        }),
                    );
                }
            });
        })));
        Ok(())
    }
    fn log(&mut self, owner: &str, line: String) {
        let root = self
            .extensions
            .extensions
            .get(owner)
            .map(|e| e.directory.as_path());
        self.host.logs.append(owner, root, line);
    }

    pub(in crate::state) fn invoke(
        &mut self,
        page: Option<PaneId>,
        script: Option<u64>,
        json: &str,
        reply: Reply,
        out: &mut Effects,
    ) {
        let run = script.and_then(|id| self.host.scripts.get(&id));
        let owner = run.map(|r| &r.owner).or_else(|| {
            page.and_then(|id| self.extension_descriptor(id))
                .map(|d| &d.owner)
        });
        let body: Value = serde_json::from_str(json).unwrap_or_default();
        let mut call = Invocation {
            generation: owner
                .and_then(|id| self.host.generations.get(id))
                .copied()
                .unwrap_or_default(),
            epoch: None,
            owner: owner.cloned().unwrap_or_default(),
            page,
            script,
            project: run
                .and_then(|r| r.project)
                .or_else(|| page.and_then(|id| self.host.views.get(&id)?.project))
                .or_else(|| page.and_then(|id| self.state.pane_project(id).map(|p| p.id)))
                .or_else(|| self.state.current_project_id()),
            verb: body["verb"].as_str().unwrap_or_default().into(),
            args: body["args"].clone(),
            reply,
        };
        let Some(ext) = self.extensions.enabled(&call.owner) else {
            return call.respond(Err("extension disabled".into()));
        };
        if let Some(p) = extensions::required_permission(&call.verb, &call.args)
            && !ext.allows(p)
        {
            return call.respond(Err(format!("permission denied ({p})")));
        }
        if let Some(name) = call.args["project"].as_str() {
            call.project = self
                .state
                .projects()
                .iter()
                .find(|p| p.name == name || p.id.to_string() == name)
                .map(|p| p.id);
            if call.project.is_none() {
                return call.respond(Err("unknown project".into()));
            }
        }
        call.epoch = project_epoch(self, call.project);
        let location = call
            .project
            .and_then(|id| self.state.project(id))
            .map(|p| p.directory.display().to_string())
            .unwrap_or_default();
        if call.verb == "tabs.open"
            && let Err(error) = self.validate_extension_tab(&call.args)
        {
            return call.respond(Err(error));
        }
        if matches!(call.verb.as_str(), "exec" | "exec.start")
            && let Err(e) = exec_request(&call, self.host.next + 1)
        {
            return call.respond(Err(e));
        }
        if call.verb == "commands.run"
            && let Some(id) = call.args["id"]
                .as_str()
                .and_then(|s| s.strip_prefix("command."))
        {
            let Some(cmd) = self.settings.commands.iter().find(|c| c.id == id) else {
                let error = format!("command not found command.{id}");
                return call.respond(Err(error));
            };
            let request = Request::custom_command(&cmd.name, &cmd.command);
            call.args["command"] = json!(cmd.command);
            return self.gate(call, request, out);
        }
        if call.verb == "http.fetch" {
            let args = call.args.clone();
            out.push(job(
                move || {
                    http::validate(&args).and_then(|r| {
                        if http::blocked(&r.host) {
                            Err("private network address".into())
                        } else {
                            Ok(Request::http(&r.host, &r.method, r.url.as_str()))
                        }
                    })
                },
                move |s, result, out| match result {
                    Ok(r) => s.gate(call, r, out),
                    Err(e) => call.respond(Err(e)),
                },
            ));
        } else if let Some(request) =
            Request::for_call(&call.owner, &call.verb, &call.args, &location)
        {
            self.gate(call, request, out);
        } else {
            self.approved(call, out);
        }
    }

    fn gate(&mut self, call: Invocation, r: Request, out: &mut Effects) {
        if !call.live(self) {
            return call.respond(Err("extension call expired".into()));
        }
        match self.grants().map(|g| g.decision(&call.owner, &r)) {
            Ok(Consent::Allow) => {
                self.audit_extension(&call, &r, "allow", "rule");
                return self.approved(call, out);
            }
            Ok(Consent::Ask) if self.host.waiting.len() < 5 => {}
            _ => {
                self.audit_extension(&call, &r, "deny", "rule");
                return call.respond(Err("permission denied".into()));
            }
        }
        self.log(
            &call.owner,
            format!("[muxy] waiting for permission: {}", r.summary),
        );
        let mut dialog = Dialog::confirm(
            &call.owner,
            format!("{}\n{}", r.summary, r.details.join("\n")),
            tr!("Allow"),
            tr!("Cancel"),
        );
        for title in [
            tr!("Allow & Remember"),
            tr!("Deny & Remember"),
            tr!("Block"),
            tr!("Always Allow This Extension…"),
        ] {
            dialog
                .buttons
                .push(DialogButton::new(ButtonKind::Secondary, title));
        }
        let id = self.ask(Win::Main, Prompt::Consent(Box::new(dialog)));
        self.host.waiting.insert(id.0, (call, r));
        out.push(Effect::Timer(
            TimerKey::Consent(id.0),
            Some(std::time::Duration::from_secs(60)),
        ));
    }

    pub(in crate::state) fn consent(&mut self, id: DialogId, a: &Answer, out: &mut Effects) {
        let Some((call, r)) = self.host.waiting.remove(&id.0) else {
            return;
        };
        out.push(Effect::Timer(TimerKey::Consent(id.0), None));
        if !call.live(self) {
            return call.respond(Err("extension call expired".into()));
        }
        let choice = match a {
            Answer::Update(0, _) | Answer::Confirm => Choice::Allow,
            Answer::Update(2, _) => Choice::AllowAndRemember,
            Answer::Update(3, _) => Choice::DenyAndRemember,
            Answer::Update(4, _) => Choice::Block,
            Answer::Update(5, _) => {
                let dialog = Dialog::confirm(
                    tr!("Always Allow This Extension…"),
                    &call.owner,
                    tr!("Always Allow"),
                    tr!("Cancel"),
                )
                .danger();
                self.ask(
                    Win::Main,
                    Prompt::Extension(
                        Box::new(dialog),
                        Box::new(move |s, a, out| {
                            if matches!(a, Answer::Confirm) && call.live(s) {
                                s.decide(call, &r, Choice::Trust, out);
                            } else {
                                s.gate(call, r, out);
                            }
                        }),
                    ),
                );
                return;
            }
            _ => Choice::Cancel,
        };
        self.decide(call, &r, choice, out);
    }
    fn decide(&mut self, call: Invocation, r: &Request, choice: Choice, out: &mut Effects) {
        self.audit_extension(
            &call,
            r,
            if choice.allows() { "allow" } else { "deny" },
            "prompt",
        );
        if choice.remembers()
            && let Err(e) = self
                .grants()
                .and_then(|mut g| g.remember(&call.owner, r, choice))
        {
            return call.respond(Err(e));
        }
        if choice.allows() {
            self.approved(call, out);
        } else {
            call.respond(Err("permission denied".into()));
        }
    }
    pub(in crate::state) fn expire_consent(&mut self, id: u64, out: &mut Effects) {
        if let Some((call, _)) = self.host.waiting.remove(&id) {
            self.windows
                .entry(Win::Main)
                .or_default()
                .prompts
                .retain(|(key, _)| key.0 != id);
            self.log(
                &call.owner,
                "[muxy] permission denied: nobody answered".into(),
            );
            call.respond(Err("permission timed out".into()));
            self.sync_tab_dialog(out);
        }
    }
    pub(super) fn waiting_prompts(&self, name: &str) -> usize {
        self.host
            .waiting
            .values()
            .filter(|(c, _)| c.owner == name)
            .count()
    }

    fn new_tab_request(&self, call: Invocation, out: &mut Effects) {
        let open = call.verb == "tabs.open";
        let call_project = call.project;
        let args = call.args.clone();
        let reply = Box::new(crate::state::socket::Request {
            request: muxy_app_core::browser::api::Request::new(
                "tabs.new",
                serde_json::Map::default(),
            ),
            reply: Box::new(move |result| call.respond(result)),
        });
        if open {
            if call_project != self.state.current_project_id() {
                return reply.reply(Err("active project changed".into()));
            }
            let edit = match self.extension_tab_edit(&args) {
                Ok(edit) => edit,
                Err(error) => return reply.reply(Err(error)),
            };
            out.push(Effect::edit(move |state| match edit(state) {
                Ok(id) => Ok(crate::state::Then::ExtensionTab(reply, id)),
                Err(e) => Err(crate::state::EditError::Show(reply, e.to_string())),
            }));
        } else {
            self.extension_new_tab(&args, reply, out);
        }
    }
    fn approved(&mut self, call: Invocation, out: &mut Effects) {
        if !call.live(self) {
            return call.respond(Err("extension call expired".into()));
        }
        let a = &call.args;
        match call.verb.as_str() {
            "dialog.alert" | "dialog.confirm" | "dialog.prompt" => {
                let text = |key: &str| a[key].as_str().unwrap_or_default().to_owned();
                let mut dialog = Dialog::confirm(
                    text("title"),
                    text("message"),
                    a["confirm"].as_str().unwrap_or(&tr!("OK")),
                    a["cancel"].as_str().unwrap_or(&tr!("Cancel")),
                );
                if call.verb == "dialog.prompt" {
                    dialog.input = Some((text("default"), text("placeholder")));
                }
                if call.verb == "dialog.alert" {
                    dialog.buttons.truncate(1);
                    dialog.cancel = None;
                }
                self.ask(
                    Win::Main,
                    Prompt::Extension(
                        Box::new(dialog),
                        Box::new(move |_, answer, _| {
                            let v = match answer {
                                Answer::Name(v) => json!(v),
                                _ if call.verb == "dialog.confirm" => {
                                    json!(matches!(answer, Answer::Confirm))
                                }
                                _ => Value::Null,
                            };
                            call.respond(Ok(v));
                        }),
                    ),
                );
            }
            #[cfg(not(windows))]
            v if v.starts_with("browser.") => {
                let args = crate::state::webview::automation::extension_args(v, &call.args);
                let request = muxy_app_core::browser::api::Request::new(v, args);
                self.browser_request(
                    Box::new(crate::state::socket::Request {
                        request,
                        reply: Box::new(move |r| call.respond(r)),
                    }),
                    out,
                );
            }
            "clipboard.readText" => out.push(Effect::Desktop(Box::new(move |_, tx| {
                tx.read_clipboard(
                    move |_: &mut crate::desktop::Desktop, clip, _: &mut rune::Tx| {
                        call.respond(Ok(json!(clip.text())));
                    },
                );
            }))),
            "tabs.new" | "tabs.open" => self.new_tab_request(call, out),
            "modal.await" => self.await_picker(call),
            "modal.awaitWebview" => self.await_modal(call),
            "exec" | "exec.start" | "exec.cancel" => self.execute_extension(call, out),
            "http.fetch" => {
                let args = call.args.clone();
                out.push(job(
                    move || http::validate(&args).and_then(http::fetch),
                    move |s, r, _| call.finish(s, r),
                ));
            }
            v if v.starts_with("files.") || v.starts_with("git.") => {
                let Some(p) = call.project.and_then(|p| self.state.project(p)) else {
                    return call.respond(Err("missing project".into()));
                };
                let project = p.id;
                out.push(Effect::Files(
                    self.servers[&p.server_id].epoch(p.server_id),
                    Box::new(move |client| {
                        let result = client.and_then(|c| {
                            if call.verb.starts_with("files.") {
                                let action = api::files_action(&call.verb, &call.args)?;
                                return c
                                    .files(muxy_protocol::FilesRequest { project, action })
                                    .map_err(|e| e.to_string())
                                    .and_then(api::files_reply);
                            }
                            let action = api::git_action(&call.verb, &call.args)?;
                            c.git(muxy_protocol::GitRequest { project, action })
                                .map_err(|e| e.to_string())
                                .and_then(|r| api::git_reply(&call.verb, r))
                        });
                        Some(change(move |s, _| call.finish(s, result)))
                    }),
                ));
            }
            _ => {
                let result = self.api(&call, out);
                call.respond(result);
            }
        }
    }

    pub(in crate::state) fn emit(
        &self,
        owner: &str,
        event: &str,
        payload: &Value,
        out: &mut Effects,
    ) -> Result<(), String> {
        #[cfg(windows)]
        let _ = out;
        let ext = self.extensions.enabled(owner).ok_or("extension disabled")?;
        if !ext.allows_event(event) && !extensions::local_event(event) {
            return Err("undeclared event".into());
        }
        if !(payload.is_null() || payload.is_object() || extensions::local_event(event)) {
            return Err("the payload must be a JSON object".into());
        }
        let js = format!("globalThis.__muxyEvent?.({}, {payload});", json!(event));
        for r in self.host.scripts.values().filter(|r| r.owner == owner) {
            r.script.evaluate(js.clone());
        }
        #[cfg(not(windows))]
        {
            let owner = owner.to_owned();
            out.push(Effect::Desktop(Box::new(move |d, _| {
                d.pages.broadcast(&d.model, &owner, &js);
            })));
        }
        Ok(())
    }
    #[allow(
        clippy::many_single_char_names,
        clippy::too_many_lines,
        reason = "Extension dispatch uses common validated arguments"
    )]
    fn api(&mut self, c: &Invocation, out: &mut Effects) -> ResultView {
        let (owner, v, a) = (&c.owner, c.verb.as_str(), &c.args);
        let e = self.extensions.enabled(owner).ok_or("disabled")?;
        let profile = self.settings_path.with_file_name(".");
        match v{
            "script.finished"=>{if let Some(id)=c.script&&self.host.scripts.get(&id).is_some_and(|r|!r.background){self.host.scripts.remove(&id);}}
            "console"=>self.log(owner,format!("[{}] {}",a["level"].as_str().unwrap_or("log"),a["message"].as_str().map_or_else(||a["lines"].to_string(),str::to_owned))),
            "toast"|"notifications.notify"=>{
                let title=a["title"].as_str().unwrap_or_default();
                let body=a["body"].as_str().or(a["message"].as_str()).unwrap_or_default();
                if title.trim().is_empty() && body.trim().is_empty(){return Err("notification requires title or body".into());}
                self.problems.notice=Some((title.into(),Some(body.into())));
                self.host.next+=1;
                self.alerts.show(&format!("extension:{owner}:{}",self.host.next),if title.is_empty(){owner}else{title},body,false);
                let pane=a["paneID"].as_str().and_then(|v|v.parse().ok()).or_else(||self.active(Win::Main));
                self.posted(pane,owner,title,body,out);
                out.push(Effect::RedrawShared);
            }
            "events.subscribe"|"events.unsubscribe"=>{
                let event=api::text(a,"event")?;
                if !e.allows_event(event)&&!extensions::local_event(event){return Err("undeclared event".into());}
                return Ok(json!(event));
            }
            "events.emit"=>{let event=api::text(a,"event")?;if !extensions::local_event(event){return Err("invalid local event".into());}self.emit(owner,event,&a["payload"],out)?;}
            "rail.set"|"topbar.set"|"statusbar.set"=>{
                let id=api::text(a,"id")?;
                let icon=a.get("icon").map(|i|extensions::Icon::parse(i).ok_or("invalid icon")).transpose()?;
                if let Some(extensions::Icon::Svg(file))=&icon{e.resource(file)?;}
                self.host.originals.entry(owner.clone()).or_insert_with(||e.manifest.clone());
                let manifest=&mut self.extensions.extensions.get_mut(owner).ok_or("missing extension")?.manifest;
                let (visible,glyph)=if v=="statusbar.set"{
                    let item=manifest.status_bar_items.iter_mut().find(|i|i.id==id).ok_or("unknown status item")?;
                    if let Some(text)=a.get("text"){item.text=text.as_str().map(str::to_owned);}
                    (&mut item.visible,&mut item.icon)
                }else{
                    let list=if v=="rail.set"{&mut manifest.rail_items}else{&mut manifest.topbar_items};
                    let item=list.iter_mut().find(|i|i.id==id).ok_or("unknown item")?;
                    (&mut item.visible,&mut item.icon)
                };
                if let Some(value)=a["visible"].as_bool(){*visible=value;}
                if let Some(icon)=icon{*glyph=icon;}
                self.items=crate::view::rail::items(&self.extensions);
                out.push(Effect::RedrawShared);
            }
            "shortcuts.register"|"shortcuts.unregister"=>{
                let command=e.manifest.command(api::text(a,"id")?).ok_or("unknown command")?;
                let id=format!("extension.{owner}.{}",command.id);
                if v=="shortcuts.register"{
                    let key=api::text(a,"combo")?.to_lowercase().replace('+',"-");
                    let chord=key.parse::<muxy_app_core::settings::KeyChord>().map_err(|_|"invalid shortcut")?;
                    self.host.keys.insert(id,String::from(chord));
                }else{self.host.keys.remove(&id);}
                out.push(Effect::RefreshBindings);
            }
            "shortcuts.list"=>return Ok(Value::Array(self.extension_keys().filter(|(_,name,_,_)|*name==owner).map(|(id,_,_,combo)|json!({"id":id,"combo":combo})).collect())),
            "panels.open"|"panels.toggle"|"panels.close"|"panels.update"|"panels.isOpen"=>return self.panel_call(owner,v,a,out),
            "panels.list"=>return Ok(Value::Array(self.host.views.iter().filter(|(_,p)|p.kind=="panel"&&p.descriptor.owner==*owner&&p.visible(self)).filter_map(|(&id,_)|self.panel_state(id)).collect())),
            "panel.get"|"panel.update"|"panel.raise"=>{
                let view=c.page.and_then(|id|self.host.views.get(&id)).filter(|p|p.kind=="panel").ok_or("not a panel")?;
                let mut args=json!({"panelID":view.descriptor.kind,"instance":view.instance});
                let id=c.page.ok_or("not a panel")?;
                if v=="panel.raise"{
                    self.host.next+=1;
                    self.host.views.get_mut(&id).ok_or("panel closed")?.order=self.host.next;
                    out.push(Effect::RedrawShared);
                    return Ok(Value::Null);
                }
                if v=="panel.update"{args["options"]=a["options"].clone();self.panel_call(owner,"panels.update",&args,out)?;}
                return self.panel_state(id).ok_or_else(||"panel closed".into());
            }
            "modal.open"|"modal.feed"|"modal.finish"=>return self.picker(c),
            "modal.openWebview"=>{
                let entry=api::text(a,"entry")?;
                let id=self.open_modal(owner,entry,a["data"].clone(),[a["width"].as_f64(),a["height"].as_f64()],a["dismissOnOutsideClick"].as_bool().unwrap_or(true),out)?;
                self.host.modals.insert(id,Modal{owner:owner.clone(),page:c.page,script:c.script,value:None,reply:None});
                return Ok(json!({"requestID":format!("webview:{id}")}));
            }
            "modal.submitWebview"=>{
                let id=modal_id(a).filter(|&id|Some(id)==c.page&&self.host.views.get(&id).is_some_and(|v|v.kind=="modal")).ok_or("not the active modal")?;
                self.close_surface(id,a["result"].clone(),out);
            }
            "modal.closeWebview"=>{
                let id=self.host.views.iter().find(|(_,v)|v.kind=="modal"&&v.descriptor.owner==*owner).map(|(&id,_)|id).ok_or("no modal")?;
                self.close_surface(id,Value::Null,out);
            }
            "lifecycle.ackBeforeClose"|"lifecycle.resolveBeforeClose"=>self.page_answer(c.page,v=="lifecycle.ackBeforeClose",a,out)?,
            "lifecycle.closeSelf"|"popover.close"=>{
                let id=c.page.ok_or("not a page")?;
                if let Some(tab)=self.state.pane_tab(id){
                    self.tab_command(Win::Main,crate::state::tabs::TabCmd::Close(tab),out);
                }else{self.close_surface(id,Value::Null,out);}
            }
            "surface.focus"=>{
                if let Some(id)=c.page.filter(|&id|self.state.pane(id).is_some()){
                    self.tab_command(Win::Main,crate::state::tabs::TabCmd::Focus(id),out);
                }
            }
            "app.info"=>return Ok(json!({"name":"Muxy","version":env!("CARGO_PKG_VERSION"),"platform":std::env::consts::OS,"arch":std::env::consts::ARCH,"language":self.settings.appearance.language})),
            "app.openExternal"=>{let link=url::Url::parse(api::text(a,"url")?).map_err(|e|e.to_string())?;if !matches!(link.scheme(),"https"|"http"){return Err("invalid URL".into());}out.push(Effect::Desktop(Box::new(move|_,tx|{let _=tx.open_url(link.as_str());})));}
            "agents.list"=>return Ok(self.agent_data()),
            "storage.get"|"storage.set"|"storage.keys"|"storage.delete"=>return extensions::Storage::new(&profile).call(e,v,a),
            "settings.get"|"settings.set"|"settings.reset"|"settings.all"=>{
                let value=setting(e,&profile,v,a)?;
                if matches!(v,"settings.set"|"settings.reset"){
                    let _=self.emit(owner,"settings.changed",&json!({"key":a["key"]}),out);
                    out.push(Effect::RedrawShared);
                }
                return Ok(value);
            }
            v if v.starts_with("composer.")=>return self.composer_api(v,a,out),
            "ui.quickTerminal"=>{let action=a["action"].as_str().unwrap_or("");
                if !matches!(action,"show"|"hide"|"toggle"|"pin"){return Err(format!("invalid action '{action}'"));}
                self.quick_action(action,Some(a["pinned"].as_bool().unwrap_or(true)),out)?;
            }
            "ui.state"=>return Ok(json!({"quickTerminal":self.quick.visible,"composer":self.composer.open(),"sidebar":self.settings.appearance.sidebar_expanded,"agentsPanel":self.settings.appearance.agents_panel_visible,"agentSessions":self.settings.appearance.agent_sessions_visible,"floatsHidden":self.state.floats_hidden()})),
            "tabs.setIcon"=>{
                let page=c.page.filter(|&id|self.state.pane_tab(id).is_some()).ok_or("not a tab")?;
                if a["icon"].is_null(){self.host.icons.remove(&page);}else{
                    let icon=extensions::Icon::parse(&a["icon"]).ok_or("invalid icon")?;
                    let symbol=match &icon{extensions::Icon::Symbol(s)=>muxy_ui_next::Icon::from_symbol(s),extensions::Icon::Svg(_)=>None}.unwrap_or(muxy_ui_next::Icon::Puzzle);
                    self.host.icons.insert(page,(symbol,crate::view::rail::image(e,&icon)));
                }
                out.push(Effect::RedrawShared);
            }
            "tabs.list"=>return Ok(self.extension_tabs(c.project)),
            "tabs.next"|"tabs.previous"|"tabs.switch"|"tabs.close"|"tabs.setColor"=>{
                use crate::state::tabs::TabCmd;
                let id=|| -> Result<muxy_app_core::TabId,String>{
                    let key=api::text(a,if v=="tabs.switch"{"identifier"}else{"tabId"})?;
                    self.state.current_project().and_then(|p|p.tabs.iter().find(|t|t.id.to_string()==key)).map(|t|t.id).ok_or_else(||"missing tab".into())
                };
                let cmd=match v{
                    "tabs.switch"=>TabCmd::Select(id()?),
                    "tabs.close"=>match a["scope"].as_str(){
                        None=>TabCmd::Close(id()?),
                        Some(scope)=>TabCmd::CloseAround(id()?,match scope{
                            "others"=>muxy_app_core::TabCloseScope::Other,
                            "left"=>muxy_app_core::TabCloseScope::Left,
                            "right"=>muxy_app_core::TabCloseScope::Right,
                            _=>return Err(format!("invalid scope '{scope}'")),
                        })
                    },
                    "tabs.setColor"=>TabCmd::Color(id()?,a["color"].as_str().map(str::parse).transpose().map_err(|_|"invalid color")?),
                    _=>TabCmd::Cycle(v=="tabs.previous")
                };
                self.tab_command(Win::Main,cmd,out);
            }
            "projects.list"|"worktrees.list"=>return Ok(Value::Array(self.state.projects().iter().filter(|p|p.parent_id.is_some()==(v=="worktrees.list")).map(|p|json!({"id":p.id,"projectID":p.parent_id.unwrap_or(p.id),"name":p.name,"path":p.directory,"color":p.color.as_str(),"icon":p.icon,"active":Some(p.id)==self.state.current_project_id()})).collect())),
            "projects.switch"|"projects.focus"|"worktrees.switch"|"projects.rename"|"projects.reveal"=>{
                let key=a["identifier"].as_str().unwrap_or_default();
                let p=self.state.projects().iter().find(|p|p.name==key||p.id.to_string()==key||key.is_empty()&&Some(p.id)==c.project).ok_or("unknown project")?;
                let project=p.id;
                match v{
                    "projects.reveal"=>out.push(Effect::Reveal(p.directory.clone())),
                    "projects.rename"=>{
                        let name=api::text(a,"name")?.to_owned();
                        super::super::transact(out,super::super::Then::Changed,move|s|s.rename_project(project,&name));
                    }
                    _=>self.project_command(Win::Main,crate::state::messages::ProjectCmd::Select(project),out)
                }
            }
            "panes.list"=>return Ok(Value::Array(self.state.projects().iter().filter(|p|Some(p.id)==c.project).flat_map(|p|p.tabs.iter().flat_map(|t|t.panes.iter().map(|p|json!({"id":p.id,"paneID":p.id,"tabID":t.id,"title":p.title})))).collect())),
            "agents.focus"=>return self.extension_pane("panes.focus",a,out),
            verb if verb.starts_with("panes.")=>return self.extension_pane(verb,a,out),
            "tabs.setTitle"|"tabs.rename"|"tabs.pin"=>{
                let tab=if v=="tabs.setTitle"{self.state.pane_tab(c.page.ok_or("missing page")?).ok_or("missing tab")?}else{api::text(a,"tabId")?.parse().map_err(|_|"invalid tab")?};
                let t=self.state.projects().iter().flat_map(|p|&p.tabs).find(|t|t.id==tab).ok_or("missing tab")?;
                if v=="tabs.pin"{
                    if t.pinned!=a["pinned"].as_bool().unwrap_or(true){super::super::transact(out,super::super::Then::Changed,move|s|s.toggle_tab_pin(tab));}
                }else{
                    let title=a["title"].as_str().map(str::to_owned);
                    super::super::transact(out,super::super::Then::Changed,move|s|s.set_tab_title(tab,title));
                }
            }
            _=>return self.app_control(v,a,out),
        }
        Ok(Value::Null)
    }
    fn agent_data(&self) -> Value {
        Value::Array(self.agent_rows().into_iter().map(|r|json!({"worktreeID":r.project.id,"projectID":r.project.parent_id.unwrap_or(r.project.id),"paneID":r.pane,"providerID":format!("{:?}",r.provider).to_ascii_lowercase(),"status":match r.status(){0=>"waiting",1=>"working",_=>"idle"}})).collect())
    }
}
impl Invocation {
    fn finish(self, s: &S, r: ResultView) {
        let result = if self.live(s) {
            r
        } else {
            Err("extension call expired".into())
        };
        self.respond(result);
    }
}
fn setting(e: &Extension, profile: &std::path::Path, v: &str, a: &Value) -> ResultView {
    use extensions::SettingKind;
    let store = extensions::Settings::new(profile);
    let saved = store.values(&e.name)?;
    let value =
        |item: &extensions::Setting| saved.get(&item.key).unwrap_or(&item.default_value).clone();
    if v == "settings.all" {
        return Ok(Value::Object(
            e.manifest
                .settings
                .iter()
                .map(|i| (i.key.clone(), value(i)))
                .collect(),
        ));
    }
    let key = api::text(a, "key")?;
    let item = e.manifest.setting(key).ok_or("undeclared setting")?;
    if v == "settings.get" {
        return Ok(value(item));
    }
    let val = &a["value"];
    if v == "settings.set"
        && !match item.kind {
            SettingKind::String => val.is_string(),
            SettingKind::Bool => val.is_boolean(),
            SettingKind::Number => val.is_number(),
        }
    {
        return Err("invalid setting type".into());
    }
    store.set(e, key, (v == "settings.set").then(|| val.clone()))?;
    Ok(Value::Null)
}
impl S {
    fn audit_extension(&self, c: &Invocation, r: &Request, decision: &str, source: &str) {
        let log = extensions::AuditLog::new(&self.settings_path.with_file_name("."));
        self.host.logs.audit(
            &log,
            extensions::AuditEntry {
                timestamp: extensions::timestamp(std::time::SystemTime::now()),
                extension_id: c.owner.clone(),
                verb: c.verb.clone(),
                payload_summary: r.summary.clone(),
                decision: decision.into(),
                rule_id: None,
                source: source.into(),
            },
        );
    }
    pub(in crate::state) fn close_surface(&mut self, id: PaneId, value: Value, out: &mut Effects) {
        self.host.views.remove(&id);
        self.host.ready.remove(&id);
        if let Some(mut pending) = self.host.modals.remove(&id) {
            if let Some(script) = pending.script.and_then(|key| self.host.scripts.get(&key)) {
                script.script.evaluate(format!(
                    "globalThis.__muxiDeliverModalResult({}, {value})",
                    json!(format!("webview:{id}"))
                ));
            } else if let Some(reply) = pending.reply.take() {
                reply.finish(self, Ok(value));
            } else if pending.page.is_some() {
                pending.value = Some(value);
                self.host.modals.insert(id, pending);
            }
        }
        out.push(Effect::RedrawShared);
    }
    fn await_modal(&mut self, c: Invocation) {
        let Some(id) = modal_id(&c.args) else {
            return c.respond(Err("invalid modal".into()));
        };
        let Some(p) = self.host.modals.get_mut(&id).filter(|p| {
            p.owner == c.owner && p.page == c.page && c.page.is_some() && p.reply.is_none()
        }) else {
            return c.respond(Err("modal unavailable".into()));
        };
        if let Some(value) = p.value.take() {
            self.host.modals.remove(&id);
            c.respond(Ok(value));
        } else {
            p.reply = Some(c);
        }
    }
    fn cancel_expired_jobs(&mut self, out: &mut Effects) {
        let expired: Vec<_> = self
            .host
            .jobs
            .iter()
            .filter(|(key, job)| {
                self.host
                    .generations
                    .get(&job.owner)
                    .copied()
                    .unwrap_or_default()
                    != job.generation
                    || key
                        .0
                        .is_some_and(|p| self.extension_descriptor(p).is_none())
                    || key.1.is_some_and(|id| !self.host.scripts.contains_key(&id))
                    || project_epoch(self, Some(job.project)) != Some(job.epoch)
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in expired {
            if let Some(mut job) = self.host.jobs.remove(&key) {
                job.cancel(out);
            }
        }
    }
    pub(in crate::state) fn extension_events(&mut self, out: &mut Effects) {
        self.cancel_expired_jobs(out);
        if self.host.waiting.is_empty()
            && self.host.modals.is_empty()
            && self.extensions.active().next().is_none()
        {
            return;
        }
        let expired: Vec<_> = self
            .host
            .waiting
            .iter()
            .filter(|(_, (c, _))| !c.live(self))
            .map(|(&id, _)| id)
            .collect();
        for id in expired {
            self.expire_consent(id, out);
        }
        self.host.modals.retain(|_, m| {
            m.page
                .is_none_or(|id| self.state.pane(id).is_some() || self.host.views.contains_key(&id))
        });
        let owners: Vec<_> = self
            .extensions
            .active()
            .filter(|e| !e.manifest.events.is_empty())
            .map(|e| e.name.clone())
            .collect();
        if owners.is_empty() {
            return;
        }
        let changes = self.collect_events();
        for owner in owners {
            for (event, payload) in &changes {
                let _ = self.emit(&owner, event, payload, out);
            }
        }
    }

    fn collect_events(&mut self) -> Vec<(&'static str, Value)> {
        let mut previous = std::mem::take(&mut self.host.last);
        let agents = self.agent_data();
        let mut next = std::collections::BTreeMap::new();
        let mut changes = Vec::new();
        let mut check = |id: String, event: &'static str, data: Value| {
            match previous.remove(&id) {
                Some(old) if old == data => {}
                None if event == "tab.updated" => changes.push(("tab.created", data.clone())),
                _ => changes.push((event, data.clone())),
            }
            next.insert(id, data);
        };
        if let Some(p) = self.state.current_project() {
            check(
                "project".into(),
                "project.switched",
                json!({"projectID":p.parent_id.unwrap_or(p.id),"areaID":p.id,"worktreeID":p.id}),
            );
        }
        for p in self.state.projects() {
            for t in &p.tabs {
                let data = json!({"projectID":p.parent_id.unwrap_or(p.id),"areaID":p.id,"worktreeID":p.id,"tabID":t.id,"title":t.title(None),"isPinned":t.pinned.to_string()});
                check(format!("tab:{}", t.id), "tab.updated", data.clone());
                if self.state.window().selected_tab.get(&p.id) == Some(&t.id) {
                    check(
                        format!("selected:{}", p.id),
                        "tab.focused",
                        json!({"areaID":p.id,"tabID":t.id}),
                    );
                }
            }
        }
        for (&page, v) in &self.host.views {
            if v.kind == "panel" && v.visible(self) {
                let mut payload =
                    json!({"extensionID":v.descriptor.owner,"panelID":v.descriptor.kind});
                if let Some(instance) = &v.instance {
                    payload["instance"] = json!(instance);
                }
                check(format!("panel:{page}"), "panel.opened", payload);
            }
        }
        if let Value::Array(agents) = agents {
            for a in agents {
                check(format!("agent:{}", a["paneID"]), "agent.status", a);
            }
        }
        self.host.last = next;
        for (key, mut value) in previous {
            if key.starts_with("tab:") {
                changes.push(("tab.closed", value));
            } else if key.starts_with("panel:") {
                changes.push(("panel.closed", value));
            } else if key.starts_with("agent:") {
                value["status"] = json!("idle");
                changes.push(("agent.status", value));
            }
        }
        changes
    }
    fn execute_extension(&mut self, call: Invocation, out: &mut Effects) {
        let Some(project) = call.project.and_then(|id| self.state.project(id)) else {
            return call.respond(Err("missing project".into()));
        };
        let Some(server) = self.servers.get(&project.server_id) else {
            return call.respond(Err("server disconnected".into()));
        };
        let epoch = server.epoch(project.server_id);
        let id = call.args["id"].as_str().unwrap_or_default().to_owned();
        let asynchronous = call.verb == "exec.start";
        let key = (
            call.page,
            call.script,
            if call.verb == "exec" {
                format!("sync:{}", self.host.next + 1)
            } else {
                id.clone()
            },
        );
        if call.verb == "exec.cancel" {
            if let Some(job) = self.host.jobs.get_mut(&key) {
                job.cancel(out);
            }
            return call.respond(Ok(Value::Null));
        }
        if self.host.jobs.contains_key(&key) {
            return call.respond(Err("command already running".into()));
        }
        self.host.next += 1;
        let request = match exec_request(&call, self.host.next) {
            Ok(r) => r,
            Err(e) => return call.respond(Err(e)),
        };
        let number = request.job;
        self.host.jobs.insert(
            key.clone(),
            Job {
                epoch,
                number,
                project: project.id,
                owner: call.owner.clone(),
                generation: call.generation,
                cancelled: false,
            },
        );
        let callback = if asynchronous {
            call.respond(Ok(Value::Null));
            None
        } else {
            Some(call)
        };
        out.push(Effect::Files(epoch,Box::new(move|client|{
            let result=client.and_then(|c|c.exec(request).map_err(|e|e.to_string())).map(|r|json!({"stdout":r.stdout,"stderr":r.stderr,"exitCode":r.exit_code,"timedOut":r.timed_out,"truncated":r.truncated}));
            Some(change(move|s,out|{
                let Some(job)=s.host.jobs.get(&key).filter(|job|job.number==number) else{return};
                let cancelled=job.cancelled;
                s.host.jobs.remove(&key);
                if let Some(c)=callback{c.finish(s,result);return;}
                let reply=if cancelled{json!({"ok":false,"cancelled":true,"error":"cancelled"})}else{match result{Ok(v)=>json!({"ok":true,"value":v}),Err(e)=>json!({"ok":false,"error":e})}};
                let js=format!("globalThis.__muxyResolveExec?.({}, {reply})",json!(id));
                if let Some(run)=key.1.and_then(|script|s.host.scripts.get(&script)){run.script.evaluate(js);}
                else if let Some(page)=key.0{evaluate(page,js,out);}
            }))
        })));
    }
}

fn project_epoch(s: &S, project: Option<ProjectId>) -> Option<Epoch> {
    let id = s.state.project(project?)?.server_id;
    Some(s.servers.get(&id)?.epoch(id))
}

pub(super) struct Job {
    epoch: Epoch,
    number: u64,
    owner: String,
    generation: u64,
    project: ProjectId,
    cancelled: bool,
}
impl Job {
    fn cancel(&mut self, out: &mut Effects) {
        if !self.cancelled {
            self.cancelled = true;
            let number = self.number;
            out.push(Effect::Files(
                self.epoch,
                Box::new(move |client| {
                    if let Ok(c) = client {
                        let _ = c.cancel_exec(number);
                    }
                    None
                }),
            ));
        }
    }
}

pub(super) struct Modal {
    owner: String,
    page: Option<PaneId>,
    script: Option<u64>,
    value: Option<Value>,
    reply: Option<Invocation>,
}
fn modal_id(args: &Value) -> Option<PaneId> {
    args["requestID"]
        .as_str()?
        .strip_prefix("webview:")?
        .parse()
        .ok()
}
pub(super) fn evaluate(page: PaneId, js: String, out: &mut Effects) {
    #[cfg(not(windows))]
    out.push(Effect::Desktop(Box::new(move |d, _| {
        d.pages.evaluate_extension(page, &js);
    })));
    #[cfg(windows)]
    let _ = (page, js, out);
}

use muxy_protocol::{ExecRequest, ServerPath};
fn exec_request(call: &Invocation, job: u64) -> Result<ExecRequest, String> {
    let options = &call.args;
    let argv = options["argv"].as_array();
    let shell = options["shell"].as_str();
    match (argv, shell) {
        (None, None) => return Err("exec: exec requires argv or shell".into()),
        (Some(_), Some(_)) => {
            return Err("exec: exec accepts either argv or shell, not both".into());
        }
        (Some(argv), None) if argv.is_empty() => {
            return Err("exec: exec argv must be non-empty".into());
        }
        _ => (),
    }
    let arguments = argv
        .into_iter()
        .flatten()
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .ok_or_else(|| "argv must contain strings".to_owned())
        })
        .collect::<Result<Vec<_>, String>>()?;
    let timeout = options["timeoutMs"]
        .as_u64()
        .unwrap_or(30_000)
        .clamp(1, 300_000);
    let mut request = ExecRequest {
        job,
        env: options["env"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
            .collect(),
        project: call.project.ok_or("no project")?,
        argv: arguments,
        shell: shell.map(str::to_owned),
        cwd: options["cwd"].as_str().map(ServerPath::from),
        stdin: options["stdin"].as_str().unwrap_or("").as_bytes().into(),
        timeout_ms: u32::try_from(timeout).map_err(|e| e.to_string())?,
    };
    request
        .env
        .insert("MUXY_EXTENSION_ID".into(), call.owner.clone());
    if options["cwd"]
        .as_str()
        .is_some_and(|cwd| cwd.contains('\0'))
    {
        return Err("exec: cwd cannot contain null bytes".into());
    }
    if request
        .argv
        .iter()
        .chain(&request.shell)
        .chain(request.env.iter().flat_map(|(key, value)| [key, value]))
        .any(|text| text.contains('\0'))
    {
        return Err(
            "exec failed to launch: arguments and environment cannot contain null bytes".into(),
        );
    }
    request
        .validate()
        .map_err(|error| format!("invalid command: {error:?}"))?;
    Ok(request)
}

use muxy_app_core::modal::{ModalItem, ModalOptions, ModalQuery, ModalToken};

pub(super) struct Picker {
    target: Modal,
    token: ModalToken,
    result: async_channel::Receiver<Option<ModalItem>>,
    queries: async_channel::Receiver<ModalQuery>,
}

impl S {
    fn picker(&mut self, c: &Invocation) -> ResultView {
        let args = &c.args;
        if c.verb == "modal.open" {
            if self.host.picker.is_some() {
                return Err("another picker is open".into());
            }
            let mut options = ModalOptions::default();
            if let Some(t) = args["placeholder"].as_str() {
                t.clone_into(&mut options.placeholder);
            }
            if let Some(t) = args["emptyLabel"].as_str() {
                t.clone_into(&mut options.empty_label);
            }
            if let Some(t) = args["noMatchLabel"].as_str() {
                t.clone_into(&mut options.no_match_label);
            }
            options.search_toolbar = args["searchToolbar"] == true;
            options.dynamic = args["dynamic"] == true;
            let (send, result) = async_channel::bounded(1);
            let (query, queries) = async_channel::bounded(1);
            let token = self
                .windows
                .entry(Win::Main)
                .or_default()
                .open_native(options, send, query);
            self.host.picker = Some(Picker {
                target: Modal {
                    owner: c.owner.clone(),
                    page: c.page,
                    script: c.script,
                    value: None,
                    reply: None,
                },
                token,
                result,
                queries,
            });
            return Ok(json!({"requestID":token.id.to_string()}));
        }
        let picker = self
            .host
            .picker
            .as_ref()
            .filter(|p| p.target.page == c.page && p.target.script == c.script)
            .ok_or("not the active picker")?;
        let mut token = picker.token;
        token.revision = args["queryID"].as_u64().unwrap_or_default();
        let items = if c.verb == "modal.finish" {
            None
        } else {
            Some(
                args["items"]
                    .as_array()
                    .ok_or("expected items")?
                    .iter()
                    .filter_map(|v| {
                        Some(ModalItem {
                            id: v["id"].as_str()?.into(),
                            title: v["title"].as_str()?.into(),
                            subtitle: v["subtitle"].as_str().map(str::to_owned),
                        })
                    })
                    .collect(),
            )
        };
        self.windows
            .entry(Win::Main)
            .or_default()
            .feed_native(token, items);
        Ok(Value::Null)
    }
    fn await_picker(&mut self, c: Invocation) {
        let Some(p) = self.host.picker.as_mut().filter(|p| {
            p.target.page == c.page
                && c.page.is_some()
                && p.target.reply.is_none()
                && c.args["requestID"]
                    .as_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    == Some(p.token.id)
        }) else {
            return c.respond(Err("invalid picker".into()));
        };
        p.target.reply = Some(c);
    }
    pub(in crate::state) fn poll_picker(&mut self, out: &mut Effects) {
        let Some(p) = self.host.picker.as_ref() else {
            return;
        };
        let eval = |js: String, out: &mut Effects| {
            if let Some(page) = p.target.page {
                evaluate(page, js, out);
            } else if let Some(r) = p.target.script.and_then(|id| self.host.scripts.get(&id)) {
                r.script.evaluate(js);
            }
        };
        let request = json!(p.token.id.to_string());
        if let Ok(q) = p.queries.try_recv() {
            let options = json!({"caseSensitive":q.options.case_sensitive,"regex":q.options.regex,"wholeWord":q.options.whole_word});
            eval(
                format!(
                    "globalThis.__muxyDeliverModalQuery({request},{},{},{options})",
                    q.token.revision,
                    json!(q.query)
                ),
                out,
            );
        }
        if p.target.page.is_some() && p.target.reply.is_none() {
            return;
        }
        if let Ok(item) = p.result.try_recv() {
            let choice = item.map_or(
                Value::Null,
                |i| json!({"id":i.id,"title":i.title,"subtitle":i.subtitle}),
            );
            eval(
                format!("globalThis.__muxiDeliverModalResult?.({request},{choice})"),
                out,
            );
            if let Some(reply) = self.host.picker.take().and_then(|p| p.target.reply) {
                reply.finish(self, Ok(choice));
            }
        }
    }
}
