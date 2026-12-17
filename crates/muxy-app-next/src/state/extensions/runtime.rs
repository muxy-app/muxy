use super::{
    Answer, Dialog, Effect, Effects, Extension, Prompt, ResultView, S, Value, Win, job, json, tr,
};
use crate::state::{TimerKey, messages::change, window::DialogId};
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
            owner: owner.cloned().unwrap_or_default(),
            page,
            script,
            project: run
                .and_then(|r| r.project)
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
        let location = call
            .project
            .and_then(|id| self.state.project(id))
            .map(|p| p.directory.display().to_string())
            .unwrap_or_default();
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
            Ok(Consent::Allow) => return self.approved(call, out),
            Ok(Consent::Ask) if self.host.waiting.len() < 5 => {}
            _ => return call.respond(Err("permission denied".into())),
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

    pub(in crate::state) fn consent(&mut self, id: DialogId, a: Answer, out: &mut Effects) {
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
                d.pages.broadcast(&d.model, &owner, &js)
            })));
        }
        Ok(())
    }
    fn api(&mut self, c: &Invocation, out: &mut Effects) -> ResultView {
        let (owner, v, a) = (&c.owner, c.verb.as_str(), &c.args);
        let e = self.extensions.enabled(owner).ok_or("disabled")?;
        let profile = self.settings_path.with_file_name(".");
        match v{
            "script.finished"=>{if let Some(id)=c.script&&self.host.scripts.get(&id).is_some_and(|r|!r.background){self.host.scripts.remove(&id);}}
            "console"=>self.log(owner,format!("[{}] {}",a["level"].as_str().unwrap_or("log"),a["message"].as_str().map_or_else(||a["lines"].to_string(),str::to_owned))),
            "toast"|"notifications.notify"=>{self.problems.notice=Some((a["title"].as_str().unwrap_or_default().into(),a["body"].as_str().or(a["message"].as_str()).map(str::to_owned)));out.push(Effect::RedrawShared);}
            "events.subscribe"|"events.unsubscribe"=>{
                let event=api::text(a,"event")?;
                if !e.allows_event(event)&&!extensions::local_event(event){return Err("undeclared event".into());}
                return Ok(json!(event));
            }
            "events.emit"=>{let event=api::text(a,"event")?;if !extensions::local_event(event){return Err("invalid local event".into());}self.emit(owner,event,&a["payload"],out)?;}
            "panels.open"|"panels.toggle"|"panels.close"|"panels.update"=>return self.panel_call(owner,v,a,out),
            "panels.list"=>return Ok(Value::Array(self.host.views.values().filter(|p|p.kind=="panel"&&p.descriptor.owner==*owner&&p.visible(self)).map(|p|json!({"panelID":p.descriptor.kind,"instance":p.instance})).collect())),
            "panel.get"|"panel.update"|"panel.raise"=>{
                let view=c.page.and_then(|id|self.host.views.get(&id)).filter(|p|p.kind=="panel").ok_or("not a panel")?;
                let mut args=json!({"panelID":view.descriptor.kind,"instance":view.instance});
                if v=="panel.update"{args["options"]=a["options"].clone();return self.panel_call(owner,"panels.update",&args,out);}
                return Ok(args);
            }
            "lifecycle.closeSelf"|"popover.close"|"modal.closeWebview"=>{
                let id=c.page.ok_or("not a page")?;
                self.host.views.remove(&id);
                out.push(Effect::RedrawShared);
            }
            "surface.focus"=>{}
            "app.info"=>return Ok(json!({"name":"Muxy","version":env!("CARGO_PKG_VERSION"),"platform":std::env::consts::OS,"arch":std::env::consts::ARCH,"language":self.settings.appearance.language})),
            "app.openExternal"=>{let link=url::Url::parse(api::text(a,"url")?).map_err(|e|e.to_string())?;if !matches!(link.scheme(),"https"|"http"){return Err("invalid URL".into());}out.push(Effect::Desktop(Box::new(move|_,tx|{let _=tx.open_url(link.as_str());})));}
            "agents.list"=>return Ok(self.agent_data()),
            "storage.get"|"storage.set"|"storage.keys"|"storage.delete"=>return extensions::Storage::new(&profile).call(e,v,a),
            "settings.get"|"settings.set"|"settings.reset"|"settings.all"=>return setting(e,&profile,v,a),
            "ui.state"=>return Ok(json!({"sidebar":self.settings.appearance.sidebar_expanded,"agentsPanel":self.settings.appearance.agents_panel_visible,"agentSessions":self.settings.appearance.agent_sessions_visible,"floatsHidden":self.state.floats_hidden()})),
            "tabs.list"=>return Ok(Value::Array(self.state.projects().iter().flat_map(|p|p.tabs.iter().map(|t|json!({"id":t.id,"tabID":t.id,"projectID":p.id,"title":t.title(None),"pinned":t.pinned}))).collect())),
            "tabs.setTitle"|"tabs.rename"|"tabs.pin"=>{
                let tab=if v=="tabs.setTitle"{self.state.pane_tab(c.page.ok_or("missing page")?).ok_or("missing tab")?}else{api::text(a,"tabId")?.parse().map_err(|_|"invalid tab")?};
                if v=="tabs.pin"{
                    let t=self.state.projects().iter().flat_map(|p|&p.tabs).find(|t|t.id==tab).ok_or("missing tab")?;
                    if t.pinned!=a["pinned"].as_bool().unwrap_or(true){super::super::transact(out,super::super::Then::Changed,move|s|s.toggle_tab_pin(tab));}
                }else{
                    let title=a["title"].as_str().map(str::to_owned);
                    super::super::transact(out,super::super::Then::Changed,move|s|s.set_tab_title(tab,title));
                }
            }
            _=>return Err(format!("unsupported extension API: {v}")),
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
