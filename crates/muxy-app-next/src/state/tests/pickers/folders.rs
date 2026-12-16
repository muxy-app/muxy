use super::*;
use crate::state::{
    Effect, command_palette::FolderReply, messages::Picker, timers::TimerKey, update,
};
use muxy_desktop_core::picker::{path_service::TypedPathState, remote::RemoteFolders};
use std::path::{Path, PathBuf};

fn setup() -> (Harness, ProjectId, PathBuf) {
    let (mut h, _) = home();
    let root = directory();
    let saved = root.join(if cfg!(windows) {
        "Needle Saved"
    } else {
        "Needle Saved "
    });
    let folder = root.join("Needle Other");
    for path in [&saved, &folder] {
        std::fs::create_dir(path).expect("folder")
    }
    let project = h
        .desktop
        .model
        .state
        .add_project(LOCAL, saved)
        .expect("saved");
    h.desktop.model.settings.projects.search_root = Some(root);
    (h, project, folder)
}

fn query(h: &mut Headless, text: &str) {
    h.rt.paste(text);
    h.frame(Duration::ZERO);
}

fn search(h: &mut Headless) {
    h.post(Msg::Timer(TimerKey::Folders(Win::Main)));
    h.frame(Duration::ZERO);
}

fn submit(h: &mut Headless, mods: Mods) {
    tap(h, Key::Enter, mods);
    assert!(!h.rt.state.model.windows[&Win::Main].palette.is_open());
}

fn saved(h: &Headless) -> AppState {
    muxy_app_core::store::load(&h.rt.state.runner.state_path).expect("saved state")
}

#[test]
fn saved_targets_win_before_and_after_search_and_reopening_paths_reuses_the_project() {
    let (h, id, folder) = setup();
    let path = h.state().project(id).expect("project").directory.clone();
    let mut h = show(h);
    for wait in [false, true] {
        open(&mut h, Id::NewTabInProject);
        query(&mut h, "Needle");
        if wait {
            search(&mut h)
        }
        submit(&mut h, Mods::NONE);
        assert_eq!(saved(&h).current_project_id(), Some(id));
    }
    open(&mut h, Id::AddProject);
    query(&mut h, "Needle");
    search(&mut h);
    tap(&mut h, Key::Enter, Mods::ALT);
    assert!(h.rt.active_key_context().has_tag("Picker"));
    submit(&mut h, Mods::NONE);
    assert_eq!(
        saved(&h).current_project().expect("prioritized").directory,
        path
    );
    for command in [Id::NewTabInProject, Id::AddProject] {
        open(&mut h, command);
        query(&mut h, &format!("{}/", path.display()));
        submit(&mut h, Mods::NONE);
    }
    let state = saved(&h);
    assert_eq!(state.projects().len(), 2);
    assert_eq!(state.project(id).expect("saved").tabs.len(), 5);
    open(&mut h, Id::NewTabInProject);
    query(&mut h, "Needle");
    search(&mut h);
    tap(&mut h, Key::Down, Mods::NONE);
    tap(&mut h, Key::Down, Mods::NONE);
    tap(&mut h, Key::Tab, Mods::NONE);
    submit(&mut h, Mods::NONE);
    let mut state = saved(&h);
    let home = state.home_project(LOCAL).expect("home");
    assert_eq!(home.id, state.current_project_id().expect("current"));
    assert_eq!(
        state
            .prepare_creation(active(&state), Path::new("/"))
            .as_path(),
        folder
    );
}

#[test]
fn home_keeps_its_directory_and_overridden_secondary_adds_a_project_instead() {
    let (mut h, _, folder) = setup();
    let home = h
        .state()
        .home_project(LOCAL)
        .expect("home")
        .directory
        .clone();
    let keys = &mut h.desktop.model.settings.keymap;
    *keys = keys
        .with_binding(
            Id::PopoverSecondaryConfirm.name(),
            Some("ctrl-alt-enter".parse().expect("chord")),
        )
        .expect("keymap");
    let mut h = show(h);
    for text in ["Needle Other".to_owned(), folder.display().to_string()] {
        open(&mut h, Id::NewTabInProject);
        query(&mut h, &text);
        search(&mut h);
        submit(&mut h, Mods::NONE);
        let mut state = saved(&h);
        assert_eq!(state.current_project().expect("current").directory, home);
        assert_eq!(
            state.prepare_creation(active(&state), &home).as_path(),
            folder
        );
    }
    open(&mut h, Id::NewTabInProject);
    query(&mut h, &folder.display().to_string());
    tap(&mut h, Key::Enter, Mods::ALT);
    assert_eq!(saved(&h).projects().len(), 2);
    submit(
        &mut h,
        Mods {
            ctrl: true,
            alt: true,
            ..Mods::NONE
        },
    );
    let state = saved(&h);
    assert_eq!(state.current_project().expect("new").directory, folder);
    assert_eq!(state.home_project(LOCAL).expect("home").tabs.len(), 2);
}

#[test]
fn switching_picker_shortcuts_does_not_send_keys_to_the_terminal() {
    let mut h = input::focused();
    open(&mut h, Id::ToggleCommandPalette);
    query(&mut h, "new tab in project");
    tap(&mut h, Key::Enter, Mods::NONE);
    assert!(h.rt.active_key_context().has_tag("Picker"));
    tap(&mut h, Key::Command('o'), input::shortcut(Id::AddProject));
    let out = update(
        &mut h.rt.state.model,
        Msg::Project(Win::Main, ProjectCmd::PickFolder),
    );
    assert!(out.iter().any(|e|matches!(e,Effect::Pick(_,Picker::Project,Some(root)) if Some(root.clone())==h.rt.state.model.state.server_home_directory(LOCAL))));
    h.post(Msg::Picked(Win::Main, Picker::Project, Ok(None)));
    h.frame(Duration::ZERO);
    let path = directory();
    h.post(Msg::Picked(
        Win::Main,
        Picker::Project,
        Ok(Some(path.clone())),
    ));
    h.frame(Duration::ZERO);
    assert_eq!(saved(&h).current_project().expect("picked").directory, path);
    assert!(
        !h.requests.borrow()[&LOCAL]
            .try_iter()
            .any(|(_, w)| matches!(
                w,
                Work::Input(..)
                    | Work::TerminalInput(
                        _,
                        muxy_protocol::TerminalInput::Key(_)
                            | muxy_protocol::TerminalInput::Paste(_)
                    )
            ))
    );
}

fn answer(h: &mut Headless, answer: Answer) {
    let id = h.rt.state.model.windows[&Win::Main]
        .prompts
        .front()
        .expect("approval")
        .0;
    h.post(Msg::Answer(Win::Main, id, answer));
    h.frame(Duration::ZERO);
}

#[test]
fn missing_paths_require_project_creation_and_explicit_consent() {
    let (h, _, folder) = setup();
    let mut h = show(h);
    let path = folder.join("missing");
    let file = folder.join("file");
    std::fs::write(&file, "untouched").expect("file");
    for invalid in [&file, &path] {
        open(&mut h, Id::NewTabInProject);
        query(&mut h, &invalid.display().to_string());
        tap(&mut h, Key::Enter, Mods::NONE);
        assert!(h.rt.state.model.windows[&Win::Main].prompts.is_empty());
        tap(&mut h, Key::Escape, Mods::NONE);
    }
    open(&mut h, Id::AddProject);
    query(&mut h, &path.display().to_string());
    tap(&mut h, Key::Enter, Mods::NONE);
    answer(&mut h, Answer::Cancel);
    assert!(!path.exists());
    assert_eq!(h.rt.state.model.state.projects().len(), 2);
    tap(&mut h, Key::Enter, Mods::NONE);
    answer(&mut h, Answer::Confirm);
    assert!(path.is_dir());
    assert_eq!(saved(&h).current_project().expect("added").directory, path);
}

#[test]
fn browsing_by_click_and_back_keeps_confirmation_separate_and_rolls_back_failed_saves() {
    let (h, _, folder) = setup();
    let child = folder.join("nested");
    std::fs::create_dir(&child).expect("folder");
    let mut h = show(h);
    open(&mut h, Id::NewTabInProject);
    query(&mut h, &format!("{}/", folder.display()));
    h.frame(Duration::from_millis(300));
    h.click("command-palette-option-path-1");
    h.frame(Duration::ZERO);
    let before = h.rt.state.model.state.clone();
    tap(&mut h, Key::Left, Mods::ALT);
    assert_eq!(h.rt.state.model.state, before);
    h.frame(Duration::from_millis(300));
    h.click(Id::PopoverSecondaryConfirm.name());
    h.frame(Duration::ZERO);
    assert_eq!(
        saved(&h).current_project().expect("folder").directory,
        folder
    );
    for cmd in [Id::NewTabInProject, Id::AddProject] {
        open(&mut h, cmd);
        query(&mut h, &child.display().to_string());
        let before = saved(&h);
        h.rt.state.runner.fail_next_save = true;
        submit(&mut h, Mods::NONE);
        assert_eq!(saved(&h), before);
        assert_eq!(h.rt.state.model.state, before);
        assert!(h.rt.state.model.problems.error.is_some());
    }
}

#[test]
fn remote_paths_use_server_checks_and_create_only_after_approval() {
    use std::sync::{Arc, Mutex};
    let (mut h, server, project) = remote_project();
    let (mut catalog, _) = remote_catalog();
    catalog.projects[0].id = project;
    catalog.home_directory = ServerPath::from("/home/dev");
    catalog.revision += 1;
    h.emit(server, Update::Catalog(Ok(catalog)));
    h.project(ProjectCmd::Select(project));
    let created = Arc::new(Mutex::new(Vec::new()));
    let changes = created.clone();
    let remote = RemoteFolders::new(
        "box".into(),
        "/home/dev",
        |_| Ok(vec![]),
        |p, _| {
            Ok(if p.ends_with("/missing") {
                TypedPathState::Missing
            } else {
                TypedPathState::Directory
            })
        },
        move |p, _| {
            changes.lock().expect("lock").push(p.to_owned());
            Ok(())
        },
    );
    let cmd = commands::all()
        .find(|c| c.shortcut == Some(Id::NewTabInProject))
        .expect("command");
    let mut h = show(h);
    let browse = |h: &mut Headless| {
        let effects = update(&mut h.rt.state.model, cmd.message(Win::Main));
        let token = effects
            .into_iter()
            .find_map(|e| {
                if let Effect::Files(epoch, job) = e
                    && epoch.server == server
                    && let Some(Msg::Folders(_, key, _)) = job(Err(String::new()))
                {
                    Some(key)
                } else {
                    None
                }
            })
            .expect("requested remote client");
        h.post(Msg::Folders(
            Win::Main,
            token,
            Box::new(FolderReply::Connected(Ok(remote.clone()))),
        ));
        h.frame(Duration::from_millis(300));
        h.click("command-palette-query");
        h.frame(Duration::ZERO);
    };
    browse(&mut h);
    query(&mut h, "~/existing");
    submit(&mut h, Mods::NONE);
    let mut state = saved(&h);
    let home = state.home_project(server).expect("remote home");
    assert_eq!(state.current_project_id(), Some(home.id));
    assert_eq!(
        state
            .prepare_creation(active(&state), Path::new("/"))
            .as_path(),
        Path::new("/home/dev/existing")
    );
    browse(&mut h);
    query(&mut h, "~/missing");
    tap(&mut h, Key::Enter, Mods::NONE);
    assert!(h.rt.state.model.windows[&Win::Main].prompts.is_empty());
    tap(&mut h, Key::Escape, Mods::NONE);
    browse(&mut h);
    query(&mut h, "~/missing");
    tap(&mut h, Key::Enter, Mods::ALT);
    assert!(created.lock().expect("lock").is_empty());
    answer(&mut h, Answer::Confirm);
    assert_eq!(*created.lock().expect("lock"), ["/home/dev/missing"]);
    let state = saved(&h);
    assert_eq!(state.current_project().expect("new").server_id, server);
    assert_eq!(
        state.current_project().expect("new").directory,
        Path::new("/home/dev/missing")
    );
}

#[test]
fn replacing_a_search_rejects_late_results_and_escape_restores_the_terminal() {
    let mut h = input::focused();
    let root = directory();
    let old = root.join("stale");
    std::fs::create_dir(&old).expect("folder");
    h.rt.state.model.settings.projects.search_root = Some(root);
    open(&mut h, Id::AddProject);
    query(&mut h, "stale");
    let effects = update(
        &mut h.rt.state.model,
        Msg::Timer(TimerKey::Folders(Win::Main)),
    );
    let late = effects
        .into_iter()
        .find_map(|e| {
            if let Effect::Background(job) = e {
                Some(job())
            } else {
                None
            }
        })
        .expect("search");
    query(&mut h, "-replaced");
    h.post(late);
    h.frame(Duration::ZERO);
    tap(&mut h, Key::Enter, Mods::NONE);
    assert!(h.rt.active_key_context().has_tag("Picker"));
    assert!(
        !h.rt
            .state
            .model
            .state
            .projects()
            .iter()
            .any(|p| p.directory == old)
    );
    tap(&mut h, Key::Escape, Mods::NONE);
    assert!(h.rt.active_key_context().has_tag("TerminalPane"));
}

#[test]
fn disconnected_project_browses_locally_and_remote_host_actions_keep_their_server() {
    let (mut h, id, project) = remote_project();
    h.project(ProjectCmd::Select(project));
    h.desktop.model.disconnect(id, &mut vec![]);
    let path = directory();
    let mut h = show(h);
    open(&mut h, Id::NewTabInProject);
    query(&mut h, &path.display().to_string());
    submit(&mut h, Mods::NONE);
    assert_eq!(saved(&h).current_project().expect("local").server_id, LOCAL);
    open(&mut h, Id::NewTabInProject);
    query(&mut h, "dev@box");
    submit(&mut h, Mods::NONE);
    assert!(
        matches!(h.rt.state.model.pending_remote,Some(crate::state::RemoteIntent::NewTab(owner)) if owner==id)
    );
    open(&mut h, Id::NewTabInProject);
    query(&mut h, "dev@box");
    submit(&mut h, Mods::ALT);
    assert_eq!(saved(&h).current_project().expect("remote").server_id, id);
}
