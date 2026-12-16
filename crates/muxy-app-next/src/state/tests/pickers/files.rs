use super::*;
use crate::state::Effect;
use muxy_app_core::{
    PaneContent,
    opener::{FileLocation, FileRule, OpenContext, OpenRequest, Target},
    settings::Settings,
};

fn install() -> (Headless, OpenRequest) {
    let (state, project, _, pane, _) = two_projects();
    let mut h = ready(state, &[]);
    for name in ["files", "preview"] {
        let dir = h.profile.path().join(name);
        std::fs::create_dir(&dir).expect("package");
        std::fs::write(dir.join("index.html"), "Viewer").expect("entry");
        std::fs::write(dir.join("package.json"),serde_json::json!({"name":name,"version":"1.0.0","muxy":{
            "tabTypes":[{"id":"viewer","title":"Viewer","entry":"index.html"}],
            "fileOpeners":[{"id":"open","tabType":"viewer","patterns":["*"],"fileTypes":["*.md"]}]
        }}).to_string()).expect("manifest");
        let registry = &mut h.desktop.model.extensions;
        registry.load_unpacked(&dir).expect("install");
        registry.set_enabled(name, true).expect("enable");
    }
    let directory = h
        .state()
        .project(project)
        .expect("source")
        .directory
        .clone();
    let path = directory.join("README.md");
    std::fs::write(&path, "content").expect("fixture");
    (
        show(h),
        OpenRequest {
            context: OpenContext {
                server: LOCAL,
                pane,
                project,
                project_directory: directory.clone(),
                directory,
            },
            target: Target::File(FileLocation {
                path,
                line: Some(12),
                column: Some(3),
            }),
        },
    )
}

fn choose(h: &mut Headless, request: &OpenRequest) {
    let mut out = vec![];
    h.rt.state
        .model
        .open_link(request.clone(), [0.; 2], &mut out);
    let Some(Effect::Background(job)) = out.pop() else {
        panic!("resolve project file")
    };
    h.post(job());
    h.frame(Duration::ZERO);
    h.frame(Duration::from_millis(300));
}

#[test]
fn cancel_or_remember_and_reuse_a_handler_in_the_source_project() {
    let (mut h, r) = install();
    let project = r.context.project;
    choose(&mut h, &r);
    tap(&mut h, Key::Escape, Mods::NONE);
    assert_eq!(
        h.rt.state
            .model
            .state
            .project(project)
            .expect("project")
            .tabs
            .len(),
        1
    );
    assert!(h.rt.state.model.settings.openers.file_rules.is_empty());
    choose(&mut h, &r);
    h.click("remember-file");
    h.frame(Duration::ZERO);
    h.rt.paste("preview");
    tap(&mut h, Key::Enter, Mods::NONE);
    let saved = Settings::load(&h.rt.state.runner.state_path.with_file_name("settings.toml"))
        .expect("reload");
    assert_eq!(saved.openers.file_rules[0].opener, "preview:open");
    choose(&mut h, &r);
    let tabs = &h
        .rt
        .state
        .model
        .state
        .project(project)
        .expect("source")
        .tabs;
    assert!(!h.rt.state.model.windows[&Win::Main].palette.is_open());
    assert_eq!(tabs.len(), 2);
    for tab in &tabs[1..] {
        let PaneContent::Webview(view) = &tab.panes[0].content else {
            panic!("extension")
        };
        assert_eq!(view.owner, "preview");
        assert_eq!(view.data["filePath"], "README.md");
        assert_eq!(view.data["line"], 12);
        assert_eq!(view.data["column"], 3);
    }
    h.rt.state.model.settings.openers.always_ask = true;
    choose(&mut h, &r);
    assert!(h.rt.state.model.windows[&Win::Main].palette.is_open());
}

#[test]
fn confirmation_rechecks_extensions_and_closed_source_panes() {
    let (mut h, r) = install();
    choose(&mut h, &r);
    h.rt.paste("preview");
    h.post(Msg::Remember(Win::Main));
    h.frame(Duration::ZERO);
    h.rt.state
        .model
        .extensions
        .set_enabled("preview", false)
        .expect("disable");
    tap(&mut h, Key::Enter, Mods::NONE);
    let s = &h.rt.state.model;
    assert!(
        matches!(&s.state.pane(active(&s.state)).expect("viewer").content,PaneContent::Webview(v) if v.owner=="files")
    );
    assert!(s.settings.openers.file_rules.is_empty());
    h.rt.state
        .model
        .extensions
        .set_enabled("preview", true)
        .expect("enable");
    choose(&mut h, &r);
    h.post(Msg::Remember(Win::Main));
    h.frame(Duration::ZERO);
    let state = &mut h.rt.state.model.state;
    let project = r.context.project;
    let tab = state.project(project).expect("source").tabs[0].id;
    state.close_tab(project, tab).expect("close");
    tap(&mut h, Key::Enter, Mods::NONE);
    assert_eq!(
        h.rt.state
            .model
            .state
            .project(project)
            .expect("source")
            .tabs
            .len(),
        1
    );
    assert!(h.rt.state.model.settings.openers.file_rules.is_empty());
}

#[test]
fn custom_file_rules_preserve_priority_after_renaming_and_replacing_a_pattern() {
    let (mut h, _) = home();
    let change = |h: &mut Harness, previous: Option<&str>, pattern: &str| {
        h.send(Msg::FileRule(
            previous.map(str::to_owned),
            FileRule {
                pattern: pattern.into(),
                opener: "files:open".into(),
            },
        ))
    };
    for pattern in ["*", "*.custom", "*.md", "Dockerfile"] {
        change(&mut h, None, pattern)
    }
    change(&mut h, Some("*.custom"), " *.MD ");
    change(&mut h, Some("Dockerfile"), "Makefile");
    let saved = Settings::load(&h.profile.path().join("settings.toml")).expect("reload");
    assert_eq!(
        saved
            .openers
            .file_rules
            .iter()
            .map(|r| r.pattern.as_str())
            .collect::<Vec<_>>(),
        ["Makefile", "*.MD", "*"]
    );
}
