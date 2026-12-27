use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use muxy_core::capability::Feature;
use muxy_protocol::wire::{Decoder, Encoder};
use muxy_protocol::{
    CONTROL, ErrorCode, ErrorReply, Message, ProjectDescriptor, ReplyBody, RequestBody,
    ServerIdentity, ServerInfo, WireCatalogPage,
};
use muxy_ui::runtime::{Entity, VisualTestContext};
use serde_json::{Value, json};

use super::pages::{call, sent_events};
use super::*;
use crate::model::tests::worktrees::pruning_fixture;

const SCRIPT_LIMIT: Duration = Duration::from_secs(45);

fn finish_script(view: &Entity<AppModel>, cx: &mut VisualTestContext) -> String {
    let until = Instant::now() + SCRIPT_LIMIT;
    loop {
        cx.run_until_parked();
        let log = view.read_with(cx, |model, _| {
            let extensions = &model.extensions;
            (extensions.loading_scripts == 0 && extensions.scripts.is_empty())
                .then(|| extensions.logs.tail("hider").collect::<Vec<_>>().join("\n"))
        });
        if let Some(log) = log {
            return log;
        }
        assert!(Instant::now() < until, "the script is still running");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn catalog_client(
    mut projects: Vec<ProjectDescriptor>,
    home: ProjectId,
    refuses_catalog: Arc<AtomicBool>,
) -> muxy_client::Client {
    let (client, server) = muxy_protocol::transport::socket_pair().expect("socket pair");
    projects.sort_by_key(|project| project.id);
    for project in &mut projects {
        project.home = project.id == home;
    }
    std::thread::spawn(move || {
        let mut decoder = Decoder::new(server.try_clone().expect("clone"));
        let mut encoder = Encoder::new(server);
        let mut revision = 2;
        decoder.next().expect("hello");
        let mut reply = Message::HelloReply {
            versions: muxy_protocol::SUPPORTED.to_vec(),
            server: ServerInfo::current(),
            features: Vec::new(),
        };
        while encoder.send(CONTROL, &reply).is_ok() {
            let Ok((_, Message::Request { id, body })) = decoder.next() else {
                return;
            };
            let body = match body {
                RequestBody::SetWorktreeHidden { project, hidden } => {
                    let project = projects.iter_mut().find(|known| known.id == project);
                    project.expect("known project").hidden = hidden;
                    revision += 1;
                    ReplyBody::ProjectMutated { revision }
                }
                RequestBody::ReadCatalog { .. } if refuses_catalog.load(Ordering::Acquire) => {
                    ReplyBody::Error(ErrorReply {
                        code: ErrorCode::PersistenceFailed,
                        message: "no catalog".into(),
                    })
                }
                RequestBody::ReadCatalog { .. } => ReplyBody::Catalog(WireCatalogPage {
                    server: ServerIdentity::from_u128(1),
                    home,
                    legacy_home: None,
                    home_placeholder: Some(false),
                    home_children: None,
                    home_directory: None,
                    revision,
                    projects: projects.clone(),
                    next: None,
                }),
                other => panic!("unexpected request {other:?}"),
            };
            reply = Message::Reply { id, body };
        }
    });
    muxy_client::Client::from_stream(Box::new(client)).expect("client")
}

#[muxy_ui::test]
fn an_extension_hides_the_open_worktree_and_shows_it_again(cx: &mut TestAppContext) {
    let scripts = muxy_desktop_core::javascript::probe();
    if !scripts.is_supported() {
        return;
    }
    let (mut state, root, [open, ..], _directory) = pruning_fixture();
    state.select_project(open).expect("worktree");
    let projects = state
        .projects()
        .iter()
        .map(muxy_app_core::Project::descriptor);
    let refuses_catalog = Arc::new(AtomicBool::new(false));
    let client = catalog_client(projects.collect(), root, refuses_catalog.clone());
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);

    let source = tempfile::tempdir().expect("extension");
    let command = |id: &str| json!({"id": id, "title": id, "action": {"kind": "runScript", "script": format!("{id}.js")}});
    let manifest = json!({"name": "hider", "version": "1.0.0", "muxy": {
        "permissions": ["commands:run-script", "worktrees:write"],
        "commands": [command("hide"), command("unhide")],
    }});
    std::fs::write(source.path().join("package.json"), manifest.to_string()).expect("manifest");
    for verb in ["hide", "unhide"] {
        let script = format!("muxy.worktrees.{verb}({});", json!(open.to_string()));
        std::fs::write(source.path().join(format!("{verb}.js")), script).expect("script");
    }
    let path = source.path().display().to_string();
    call(&view, cx, "extension.load", json!({"path": path})).expect("load");
    call(&view, cx, "extension.enable", json!({"name": "hider"})).expect("enable");
    view.update(cx, |model, cx| {
        model.capabilities.set(Feature::ExtensionScripts, scripts);
        model.extensions.clients.insert(ServerId::local(), client);
        model.sync_extension_events(cx);
    });
    sent_events(&view, cx);

    for (verb, hidden) in [("hide", true), ("unhide", false)] {
        let run = json!({"name": "hider", "command": verb});
        call(&view, cx, "extension.run", run).expect("run");
        let log = finish_script(&view, cx);
        let listed = view.update(cx, |model, cx| {
            let project = model.state.project(open).expect("worktree");
            assert_eq!(project.hidden, hidden, "{verb}: {log}");
            model.sync_extension_events(cx);
            assert_eq!(model.state.current_project_id(), Some(root));
            model.worktree_list(root)
        });
        let listed: Vec<&Value> = listed
            .as_array()
            .expect("list")
            .iter()
            .filter(|worktree| worktree["isHidden"] == true)
            .map(|worktree| &worktree["id"])
            .collect();
        let expected = json!(open.to_string());
        assert_eq!(listed, if hidden { vec![&expected] } else { vec![] });
        let changes = sent_events(&view, cx)
            .iter()
            .filter(|event| *event == "worktree.hiddenChanged")
            .count();
        assert_eq!(changes, 1, "{verb}");
    }

    refuses_catalog.store(true, Ordering::Release);
    view.update(cx, |model, cx| model.select_project(open, cx));
    let run = json!({"name": "hider", "command": "hide"});
    call(&view, cx, "extension.run", run).expect("run");
    let log = finish_script(&view, cx);
    view.read_with(cx, |model, _| {
        assert_eq!(model.state.current_project_id(), Some(root), "{log}");
    });
}
