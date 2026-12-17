mod closing;
mod controls;
mod runtime;
mod store;
pub(crate) mod surfaces;
use super::{
    Effect, Effects, S, Win,
    messages::{Answer, job},
    projects::Prompt,
    socket::Call,
};
use muxy_app_core::extensions::{Extension, Grants};
use muxy_core::tr;
use muxy_desktop_core::extensions::{
    authoring::LocalTools,
    logs::Logs,
    publish::{self, GitHub},
};
use muxy_ui_next::Dialog;
use serde_json::{Value, json};
use std::path::Path;

pub(super) type Response = Box<dyn FnOnce(&mut S, Answer, &mut Effects)>;
type JobKey = (Option<muxy_app_core::PaneId>, Option<u64>, String);
type ResultView = Result<Value, String>;

#[derive(Default)]
pub(crate) struct Host {
    pub(super) store: store::Store,
    logs: Logs,
    pub(crate) views: std::collections::BTreeMap<muxy_app_core::PaneId, surfaces::Surface>,
    scripts: std::collections::HashMap<u64, runtime::Running>,
    originals: std::collections::HashMap<String, muxy_app_core::extensions::Manifest>,
    next: u64,
    #[cfg(not(windows))]
    dock_size: Option<[f32; 2]>,
    closing: Option<closing::Pending>,
    pub(super) ready: std::collections::HashSet<muxy_app_core::PaneId>,
    picker: Option<runtime::Picker>,
    pub(super) keys: std::collections::HashMap<String, String>,
    pub(crate) icons: std::collections::HashMap<
        muxy_app_core::PaneId,
        (muxy_ui_next::Icon, Option<rune::Pixels>),
    >,
    pub(crate) generations: std::collections::HashMap<String, u64>,
    jobs: std::collections::HashMap<JobKey, runtime::Job>,
    last: std::collections::BTreeMap<String, Value>,
    modals: std::collections::HashMap<muxy_app_core::PaneId, runtime::Modal>,
    waiting:
        std::collections::HashMap<u64, (runtime::Invocation, muxy_app_core::extensions::Request)>,

    pub(super) agent: Option<muxy_desktop_core::extensions::authoring::AgentTask>,
}

impl S {
    pub(super) fn refresh_extensions(&mut self, out: &mut Effects) {
        self.host
            .views
            .retain(|_, v| self.extensions.enabled(&v.descriptor.owner).is_some());
        self.host.store.pictures(
            self.extensions
                .extensions
                .values()
                .filter_map(|e| {
                    e.resource(e.manifest.marketplace.icon.as_deref()?)
                        .ok()
                        .map(muxy_desktop_core::extensions::pictures::Source::File)
                })
                .collect(),
            muxy_desktop_core::extensions::pictures::Size::Icon,
            out,
        );
        for (name, e) in &self.extensions.extensions {
            if let Some(lines) = self.host.logs.read_earlier(name, &e.directory) {
                let owner = name.clone();
                out.push(job(
                    move || lines.recv_blocking().unwrap_or_default(),
                    move |s, earlier, out| {
                        s.host.logs.prepend(&owner, earlier);
                        out.push(Effect::RedrawShared);
                    },
                ));
            }
        }
        self.sync_sidebar_view();
        self.sync_scripts(out);
        self.items = crate::view::rail::items(&self.extensions);
        self.apply_language();
        self.refresh_palettes();
        out.extend([Effect::RefreshBindings, Effect::RedrawShared]);
    }

    fn entry(&self, name: &str) -> ResultView {
        let r = &self.extensions;
        let e = r.extensions.get(name);
        let source = r.source_folder(name);
        let path = source
            .or_else(|| e.map(|e| e.directory.as_path()))
            .ok_or_else(|| tr!("%@ isn't loaded. Run muxy extension list.", name).to_string())?;
        Ok(json!({"name":name,"version":e.map_or("",|e|&e.version),
            "description":e.map_or("",|e|&e.manifest.description),
            "enabled":r.enabled(name).is_some(),"unpacked":source.is_some(),
            "path":path,"permissions":e.map(|e|&e.manifest.permissions)}))
    }

    pub(super) fn tail(&self, name: &str, lines: usize) -> Value {
        let log: Vec<_> = self.host.logs.tail(name).collect();
        json!(log[log.len().saturating_sub(lines)..])
    }

    fn status_entry(&self, name: &str) -> ResultView {
        let mut v = self.entry(name)?;
        let path = v["path"].as_str().unwrap_or_default();
        let errors: Vec<_> = self
            .extensions
            .errors
            .iter()
            .filter(|e| e.starts_with(&format!("{path}:")) || e.starts_with(&format!("{name}:")))
            .collect();
        v["load_errors"] = json!(errors);
        v["waiting_prompts"] = json!(self.waiting_prompts(name));
        if self
            .extensions
            .extensions
            .get(name)
            .is_some_and(|e| e.manifest.background.is_some())
        {
            v["background_running"] = json!(
                self.host
                    .scripts
                    .values()
                    .any(|r| r.owner == name && r.background)
            );
        }
        v["log"] = self.tail(name, 20);
        Ok(v)
    }

    pub(super) fn extension_request(&mut self, call: Call, out: &mut Effects) {
        let verb = call.request.verb.as_str();
        #[cfg(not(windows))]
        if matches!(verb, "extension.open" | "extension.pages")
            || verb.starts_with("extension.page.")
        {
            return super::webview::bridge::request(self, call, out);
        }
        let args = &call.request.args;
        let name = args.get("name").and_then(Value::as_str).unwrap_or_default();
        let path = args.get("path").and_then(Value::as_str).map(Path::new);
        if verb == "extension.emit" && args.get("payload").is_some_and(|v| !v.is_object()) {
            return out.push(Effect::Reply(
                call,
                Err("the payload must be a JSON object".into()),
            ));
        }
        let result = match verb {
            "extension.list" => {
                let entries: Vec<_> = self
                    .extensions
                    .extensions
                    .keys()
                    .filter_map(|n| self.entry(n).ok())
                    .collect();
                Ok(json!({"extensions":entries,"load_errors":self.extensions.errors}))
            }
            "extension.run" => self.run_extension(
                name,
                args.get("command")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
                None,
                out,
            ),
            "extension.emit" => self
                .emit(
                    name,
                    args.get("event")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                    args.get("payload").unwrap_or(&Value::Null),
                    out,
                )
                .map(|()| Value::Null),
            "extension.status" => self.status_entry(name),
            "extension.logs" => self.entry(name).map(|_| {
                let lines = args.get("lines").and_then(Value::as_u64).unwrap_or(100);
                json!({"lines":self.tail(name,usize::try_from(lines).unwrap_or(usize::MAX))})
            }),
            "extension.load" => path
                .ok_or_else(|| "expected a folder".to_string())
                .and_then(|p| self.load_folder(p, out)),
            "extension.validate" | "extension.publish" => {
                let validate = verb == "extension.validate";
                let folder = self.extensions.source_folder(name);
                if let Some(source) = if validate { path.or(folder) } else { folder } {
                    let source = source.to_owned();
                    if validate {
                        out.push(job(
                            move || validate_source(&source),
                            move |_, result, out| out.push(Effect::Reply(call, result)),
                        ));
                    } else {
                        Self::publish(source, Some(call), out);
                    }
                    return;
                }
                Err(format!("{name} isn't an unpacked extension"))
            }
            "extension.enable" | "extension.disable" | "extension.unload" | "extension.reload" => {
                self.manage(verb, name, out)
            }
            _ => Err(format!("unknown command {verb}")),
        };
        out.push(Effect::Reply(call, result));
    }

    pub(super) fn manage(&mut self, verb: &str, name: &str, out: &mut Effects) -> ResultView {
        self.entry(name)?;
        match verb {
            "extension.enable"|"extension.disable"=>self.extensions.set_enabled(name,verb=="extension.enable")?,
            "extension.reload"=>self.extensions.reload_one(name)?,
            "extension.unload" if !self.extensions.is_unpacked(name)=>return Err(tr!("%@ isn't an unpacked extension. Remove marketplace extensions in Settings → Extensions.",name).to_string()),
            "extension.unload"|"remove" => {
                self.grants()?.clear(name)?;
                self.extensions.remove(name)?;self.host.store.updates.remove(name);self.extension_updates=self.host.store.updates.len();
            }
            _=>return Err(format!("unknown command {verb}")),
        }
        if verb == "extension.disable"
            && let Some(manifest) = self.host.originals.remove(name)
            && let Some(e) = self.extensions.extensions.get_mut(name)
        {
            e.manifest = manifest;
        }
        if verb != "extension.enable" {
            self.stop_scripts(name);
        }
        self.refresh_extensions(out);
        Ok(Value::Null)
    }

    pub(super) fn grants(&self) -> Result<Grants, String> {
        Grants::load(&self.settings_path.with_file_name("."))
    }

    pub(super) fn load_folder(&mut self, path: &Path, out: &mut Effects) -> ResultView {
        let path = path.canonicalize().map_err(|e| e.to_string())?;
        let name = Extension::load(&path)?.name;
        if let Some(old) = self.extensions.source_folder(&name) {
            if old != path {
                return Err(tr!(
                    "An extension named %@ is already loaded from %@. Unload it first.",
                    &name,
                    old.display().to_string()
                )
                .to_string());
            }
            self.extensions.reload_one(&name)?;
            self.stop_scripts(&name);
        } else {
            if self.extensions.unpacked_target(&path)?.new_source {
                self.grants()?.clear(&name)?;
            }
            self.extensions.load_unpacked(&path)?;
        }
        self.refresh_extensions(out);
        Ok(json!({"name":name}))
    }

    pub(super) fn publish(source: std::path::PathBuf, call: Option<Call>, out: &mut Effects) {
        let interactive = call.is_none();
        let finish = move |s: &mut Self, r: ResultView, out: &mut Effects| {
            if let Some(c) = call {
                out.push(Effect::Reply(c, r));
            } else {
                match r {
                    Err(e) => s.fail(e, out),
                    Ok(v) => {
                        s.problems.notice =
                            Some((v["url"].as_str().unwrap_or_default().into(), None));
                        out.push(Effect::RedrawShared);
                    }
                }
            }
        };
        let folder = source.clone();
        out.push(job(move||publish::plan(&LocalTools,&source),move|s,result,out|{
            let plan=match result {Ok(p)=>p,Err(e) if interactive && matches!(e,publish::PublishFailure::NeedsGitHub(_)|publish::PublishFailure::NotReady(_))=>{
                if let Some(name)=s.extensions.extensions.keys().find(|name|s.extensions.source_folder(name)==Some(folder.as_path())).cloned(){
                    let (title,action)=if matches!(e,publish::PublishFailure::NotReady(_)){
                        (tr!("%@ Isn't Ready to Publish",&name),tr!("Fix with Agent…"))
                    }else{(tr!("Publishing %@ Needs the GitHub CLI",&name),tr!("Continue with Agent…"))};
                    let dialog=Dialog::confirm(title,e.describe(),action,tr!("Cancel"));
                    s.ask(Win::Main,Prompt::Extension(Box::new(dialog),Box::new(move|s,a,out|{
                        if matches!(a,Answer::Confirm)&&s.extensions.source_folder(&name)==Some(folder.as_path()){
                            s.extension_agents(Win::Main,muxy_desktop_core::extensions::authoring::AgentTask::Publish{name,folder},out);
                        }
                    })));
                    return;
                }
                return finish(s,Err(e.describe()),out);
            },Err(e)=>return finish(s,Err(e.describe()),out)};
            let dialog=Dialog::confirm(tr!("Publish %@ %@?",&plan.readiness.name,&plan.readiness.version),plan.confirmation(),tr!("Publish"),tr!("Cancel"));
            s.ask(Win::Main,Prompt::Extension(Box::new(dialog),Box::new(move|s,a,out|{
                if !matches!(a,Answer::Confirm){return finish(s,Err(publish::PublishFailure::Declined.describe()),out);}
                out.push(job(move||publish::publish(&LocalTools,plan.staged.path(),&plan.readiness,&plan.login,plan.update)
                    .map(|r|json!({"url":r.url,"branch":r.branch,"updated":r.updated})),finish));
            })));
        }));
    }
}
fn validate_source(source: &Path) -> ResultView {
    let mut readiness = publish::check(source);
    let github = publish::github_account(&LocalTools);
    if matches!(github, GitHub::User(_)) && readiness.problems.is_empty() {
        let published = publish::published_version(&LocalTools, &readiness.name)?;
        publish::check_against_store(&mut readiness, published.as_ref());
    }
    Ok(json!({
        "name": readiness.name,
        "version": readiness.version,
        "problems": readiness.problems,
        "files": readiness.files,
        "github": match github {
            GitHub::Missing => "missing".to_owned(),
            GitHub::SignedOut => "signed-out".to_owned(),
            GitHub::Unreachable(_) => "unreachable".to_owned(),
            GitHub::User(login) => login,
        },
    }))
}
