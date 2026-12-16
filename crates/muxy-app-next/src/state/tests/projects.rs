use std::fs;

use super::*;
use crate::state::{Effect, messages::Picker, update};
use ProjectCmd::{Add, CreateFolder, Edit, OpenFolders, Recovery, Restore, Select};
use muxy_protocol::{ErrorCode, ErrorReply, ProjectMutation};

const LOGO: &[u8] = include_bytes!("../../../../muxy-protocol/tests/fixtures/project-logo.png");

#[test]
fn logo_picker_uses_the_target_project_directory_and_cancel_keeps_its_logo() {
    let (mut state, a, b, ..) = two_projects();
    state.set_project_logo(a, Some(LOGO.into())).expect("logo");
    let mut h = Harness::new(stub_boot(state.clone()));
    let msg = Msg::Project(Win::Main, ProjectCmd::PickLogo(a));
    let effects = update(&mut h.desktop.model, msg);
    assert!(
        matches!(effects.as_slice(), [Effect::Pick(Win::Main,Picker::Logo(id),Some(path))] if *id == a && path == &state.projects()[0].directory)
    );
    h.send(Msg::Picked(Win::Main, Picker::Logo(a), Ok(None)));
    assert_eq!(h.current().id, b);
    assert_eq!(h.state(), &state);
    assert!(h.desktop.model.windows[&Win::Main].logo.is_none());
}

fn refused(code: ErrorCode) -> Result<u64, ClientError> {
    Err(ClientError::Server(ErrorReply {
        code,
        message: "rejected".into(),
    }))
}

#[test]
fn rejected_project_intent_advances_fifo_but_storage_failure_preserves_it() {
    let (state, ..) = two_projects();
    let pending = state.project_intents(local()).to_vec();
    let mut h = Harness::new(stub_boot(state));
    h.identify(vec![]);
    let edits = |h: &mut Harness| {
        h.take_work(local())
            .into_iter()
            .filter_map(|(_, work)| {
                if let Work::MutateProject(intent) = work {
                    Some(intent)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(edits(&mut h), pending[..1]);
    h.mutation(local(), refused(ErrorCode::PersistenceFailed));
    assert_eq!(h.saved().project_intents(local()), pending);
    h.fail_next_save();
    h.mutation(local(), Ok(2));
    assert_eq!(h.state().project_intents(local()), pending);
    assert_eq!(edits(&mut h), []);
    h.mutation(local(), refused(ErrorCode::BadPath));
    assert_eq!(h.saved().project_intents(local()), &pending[1..]);
    assert_eq!(edits(&mut h), pending[1..]);
    assert!(h.desktop.model.problems.error.is_some());
}

#[test]
fn rejected_remote_restoration_keeps_recovery_until_a_retry_is_accepted() {
    let (mut h, id, project) = remote_project();
    for patch in [
        ProjectPatch::Name("Custom".into()),
        ProjectPatch::Icon(Some("sf:star".into())),
        ProjectPatch::Logo(Some(LOGO.into())),
        ProjectPatch::Color("#3e63dd".into()),
    ] {
        h.project(Edit(project, patch));
    }
    h.remove(project);
    h.ack_all(id);
    h.emit(id, Update::Catalog(Ok(page(2, 2))));
    let removed = h.saved().removed_projects().to_vec();
    assert_eq!(removed.len(), 1);
    h.project(Restore(0));
    let failed = h.current().id;
    h.mutation(id, refused(ErrorCode::BadPath));
    h.emit(id, Update::Catalog(Ok(page(2, 2))));
    assert!(h.state().project(failed).is_none());
    assert_eq!(h.saved().removed_projects(), removed);
    h.desktop.model.state = h.saved();
    h.project(Restore(0));
    assert_eq!(muxy_app_core::RemovedProject::from(h.current()), removed[0]);
    assert_eq!(h.current().tabs.len(), 1);
    assert_eq!(h.state().removed_projects(), removed);
    h.mutation(id, Ok(3));
    assert_eq!(h.saved().removed_projects(), []);
}

#[test]
fn one_x_projects_join_the_running_app_and_keep_what_is_there() {
    let (legacy, first, second) = (directory(), directory(), directory());
    let a = "01000000-0000-0000-0000-000000000001";
    let b = "01000000-0000-0000-0000-000000000002";
    fs::write(
        legacy.join("projects.json"),
        format!(
            r#"[
        {{"id":"{a}","name":"First","path":{first:?},"sortOrder":0,"pullRequestPrompt":"From 1.x"}},
        {{"id":"{b}","name":"Second","path":{second:?},"sortOrder":1}}]"#
        ),
    )
    .expect("projects");
    fs::write(legacy.join("project-groups.json"),format!(r#"[{{"id":"02000000-0000-0000-0000-000000000001","name":"Work","sortOrder":0,"projectIDs":["{a}","{b}"],"type":"local"}}]"#)).expect("groups");
    let mut state = empty();
    let existing = state.add_project(local(), first).expect("project");
    state
        .rename_project(existing, "Hand added")
        .expect("rename");
    state.open_terminal_tab(existing).expect("tab");
    acknowledge(&mut state);
    let mut h = Harness::new(stub_boot(state.clone()));
    h.identify(vec![]);
    h.take_work(local());
    let import = muxy_desktop_core::backup::projects_from(&legacy).expect("import");
    h.project(ProjectCmd::Import(Box::new(import)));
    let added = b.parse::<ProjectId>().expect("id");
    let saved = h.saved();
    assert_eq!(saved.project(existing), state.project(existing));
    assert_eq!(saved.projects().len(), 2);
    assert_eq!(saved.workspaces()[0].projects, [existing, added].into());
    assert_eq!(
        h.desktop.model.settings.ai.project_pr_prompts[&existing.to_string()],
        "From 1.x"
    );
    assert!(h.take_work(local()).iter().any(|(_,w)|matches!(w,Work::MutateProject(i) if matches!(&i.mutation,ProjectMutation::Create(p) if p.id == added))));
}

#[test]
fn deleting_home_manually_leaves_no_projects() {
    let mut state = empty();
    let home = state.ensure_home_project(local()).expect("home");
    acknowledge(&mut state);
    let mut h = Harness::new(stub_boot(state));
    h.remove(home);
    assert_eq!(h.saved().projects(), []);
    assert_eq!(h.state().current_project_id(), None);
    assert!(h.state().home_project(local()).is_none());
}

fn discarded(h: &mut Harness, id: SessionId) -> bool {
    let op = h.saved().close_operation(local(), id);
    h.take_work(local())
        .iter()
        .any(|(_, w)| matches!(w, Work::Discard(s,operation) if *s == id && Some(*operation) == op))
}

#[test]
fn project_removal_requires_confirmation_and_persists_offline_cleanup() {
    let (mut state, a, b, pa, _) = two_projects();
    state
        .set_pane_session(pa, Some(session(71)))
        .expect("session");
    let mut h = Harness::new(stub_boot(state));
    h.project(ProjectCmd::Remove(a));
    h.answer(Answer::Cancel);
    assert!(h.state().project(a).is_some());
    h.remove(a);
    assert_eq!(h.current().id, b);
    assert!(h.saved().project(a).is_none());
    assert_eq!(h.saved().pending_discards(local()), [session(71)]);
    assert!(
        !h.take_work(local())
            .iter()
            .any(|(_, w)| matches!(w, Work::Discard(..)))
    );
    h.identify(vec![]);
    assert!(discarded(&mut h, session(71)));
}

#[test]
fn missing_folder_hides_its_terminal_until_refresh_finds_it_again() {
    let (state, _, b, _, pb) = two_projects();
    let path = state.projects()[1].directory.clone();
    let mut h = Harness::new(stub_boot(state));
    h.send(Msg::Window(
        Win::Main,
        super::super::messages::WindowCmd::Activate(true),
    ));
    let focused = |h: &Harness| h.desktop.model.windows[&Win::Main].focused_pane();
    assert_eq!(focused(&h), Some(pb));
    fs::remove_dir(&path).expect("remove");
    h.project(ProjectCmd::Refresh);
    assert_eq!(focused(&h), None);
    h.project(OpenFolders(vec![path.clone()]));
    assert_eq!(h.state().project(b).expect("kept").tabs.len(), 1);
    fs::create_dir(&path).expect("restore");
    h.project(ProjectCmd::Refresh);
    assert_eq!(focused(&h), Some(pb));
}

#[test]
fn removal_save_failure_keeps_projects_and_never_discards() {
    let (mut state, a, _, pa, _) = two_projects();
    state
        .set_pane_session(pa, Some(session(91)))
        .expect("session");
    let mut h = Harness::new(stub_boot(state));
    h.identify(vec![info(a, 91)]);
    h.take_work(local());
    let previous = h.state().clone();
    h.fail_next_save();
    h.remove(a);
    assert_eq!(h.state(), &previous);
    assert_eq!(h.saved(), previous);
    assert!(h.desktop.model.problems.error.is_some());
    assert!(
        !h.take_work(local())
            .iter()
            .any(|(_, w)| matches!(w, Work::Discard(..) | Work::MutateProject(_)))
    );
}

#[test]
fn command_o_opens_the_picker_and_existing_paths_select_the_project() {
    let (state, a, ..) = two_projects();
    let path = state.projects()[0].directory.clone();
    let mut h = Harness::new(stub_boot(state));
    let effects = update(
        &mut h.desktop.model,
        Msg::Project(Win::Main, ProjectCmd::PickFolder),
    );
    assert!(matches!(
        effects.as_slice(),
        [Effect::Pick(_, Picker::Folder, _)]
    ));
    h.send(Msg::Picked(Win::Main, Picker::Folder, Ok(Some(path))));
    assert_eq!(h.saved().current_project_id(), Some(a));
    assert_eq!(h.state().projects().len(), 2);
    assert_eq!(h.current().tabs.len(), 1);
    assert!(
        !h.take_work(local())
            .iter()
            .any(|(_, w)| matches!(w, Work::Attach { .. }))
    );
}

#[cfg(unix)]
#[test]
fn command_o_on_another_spelling_of_a_saved_folder_opens_a_tab_there() {
    let (state, a, ..) = two_projects();
    let alias = directory().join("link");
    std::os::unix::fs::symlink(&state.projects()[0].directory, &alias).expect("symlink");
    let mut h = Harness::new(stub_boot(state));
    h.project(Add(local(), alias));
    assert_eq!(h.current().id, a);
    assert_eq!(h.current().tabs.len(), 2);
    assert_eq!(h.saved().projects().len(), 2);
}

#[test]
fn opened_folders_get_a_terminal_in_their_project_or_a_new_one() {
    let (state, a, b, ..) = two_projects();
    let alpha = state.projects()[0].directory.clone();
    let root = directory();
    let beta = root.join("Beta Gamma");
    let file = root.join("notes.txt");
    fs::create_dir(&beta).expect("beta");
    fs::write(&file, "").expect("file");
    let mut h = Harness::new(stub_boot(state));
    h.project(OpenFolders(vec![alpha.clone()]));
    assert_eq!(h.current().id, b);
    h.identify(vec![]);
    assert_eq!(h.current().id, a);
    assert_eq!(h.current().tabs.len(), 2);
    h.project(OpenFolders(vec![
        file,
        root.join("missing"),
        beta.clone(),
        alpha.clone(),
        beta.clone(),
    ]));
    assert_eq!(h.current().directory, beta);
    assert_eq!(h.current().tabs.len(), 2);
    h.project(OpenFolders(vec![alpha]));
    assert_eq!(h.current().tabs.len(), 4);
    assert_eq!(h.saved().projects().len(), 3);
    assert_eq!(h.desktop.model.problems.error, None);
}

#[test]
#[cfg(unix)]
fn a_project_whose_folder_name_is_not_text_opens_like_any_other() {
    use std::os::unix::ffi::OsStringExt;
    let odd = std::path::PathBuf::from(std::ffi::OsString::from_vec(b"/srv/caf\xe9 \xff".to_vec()));
    let (mut h, id, api) = remote_project();
    h.project(Add(id, odd.clone()));
    let target = h.current().id;
    h.project(Select(api));
    h.project(Select(target));
    assert_eq!(h.saved().current_project().expect("odd").directory, odd);
}

#[test]
fn folders_opened_at_launch_find_projects_added_while_the_app_was_closed() {
    let mut h = Harness::new(stub_boot(empty()));
    let path = directory();
    h.project(OpenFolders(vec![path.clone()]));
    assert_eq!(h.state().projects(), []);
    let mut catalog = page(1, 1);
    let project = ProjectDescriptor::new(path.into(), []);
    let id = project.id;
    catalog.projects.push(project);
    h.emit(local(), Update::Connected(vec![]));
    h.emit(local(), Update::Catalog(Ok(catalog)));
    assert_eq!(h.current().id, id);
    assert_eq!(h.current().tabs.len(), 1);
    assert_eq!(h.saved().project_intents(local()), []);
}

#[test]
fn folders_arriving_after_connection_failure_open_with_saved_projects() {
    let (state, a, ..) = two_projects();
    let path = state.projects()[0].directory.clone();
    let mut h = Harness::new(stub_boot(state));
    let failed = || Update::ConnectFailed("offline".into(), None);
    h.emit(local(), failed());
    h.project(OpenFolders(vec![path]));
    assert_eq!(h.current().id, a);
    assert_eq!(h.current().tabs.len(), 2);
    assert!(
        h.take_work(local())
            .iter()
            .any(|(generation, w)| *generation == 2 && matches!(w, Work::Connect))
    );
    let new = directory();
    h.project(OpenFolders(vec![new.clone()]));
    assert_eq!(h.current().id, a);
    assert_eq!(h.desktop.model.pending_folders, std::slice::from_ref(&new));
    h.emit(local(), failed());
    assert_eq!(h.current().directory, new);
    assert_eq!(h.current().tabs.len(), 1);
    assert_eq!(h.saved().projects().len(), 3);
}

#[test]
fn creating_a_project_folder_requires_the_explicit_create_confirmation() {
    let path = directory().join("New");
    let mut h = Harness::new(stub_boot(empty()));
    h.project(CreateFolder(path.clone()));
    let old_prompt = h.prompt();
    h.answer(Answer::Cancel);
    h.project(CreateFolder(path.clone()));
    h.send(Msg::Answer(Win::Main, old_prompt, Answer::Confirm));
    assert!(!path.exists());
    assert_eq!(h.state().projects(), []);
    h.answer(Answer::Confirm);
    assert!(path.is_dir());
    assert_eq!(h.current().directory, path);
    assert_eq!(h.current().tabs.len(), 1);
    assert_eq!(h.saved(), *h.state());
}

#[test]
fn add_project_restores_a_recently_removed_project_with_a_terminal() {
    let (mut state, a, ..) = two_projects();
    state.rename_project(a, "Removed").expect("rename");
    let mut h = Harness::new(stub_boot(state));
    h.remove(a);
    let recovery = h.saved().removed_projects()[0].clone();
    h.project(Recovery);
    h.answer(Answer::Restore(0));
    assert_eq!(muxy_app_core::RemovedProject::from(h.current()), recovery);
    assert_eq!(h.current().tabs.len(), 1);
    assert_eq!(h.saved().removed_projects().len(), 1);
    h.ack_all(local());
    assert_eq!(h.saved().removed_projects(), []);
}

#[test]
fn restoration_acknowledgements_dismiss_stale_recovery_menus() {
    let mut state = empty();
    for name in ["C", "B", "A"] {
        let path = directory().join(name);
        fs::create_dir(&path).expect("project");
        let project = state.add_project(local(), path).expect("add");
        state.remove_project(project).expect("remove");
    }
    acknowledge(&mut state);
    let mut h = Harness::new(stub_boot(state));
    h.identify(vec![]);
    h.project(Restore(0));
    h.project(Recovery);
    let old_prompt = h.prompt();
    h.mutation(local(), Ok(2));
    assert_eq!(h.saved().removed_projects()[0].name, "B");
    h.send(Msg::Answer(Win::Main, old_prompt, Answer::Restore(1)));
    assert_eq!(h.current().name, "A");
    assert_eq!(h.state().projects().len(), 1);
    h.project(Recovery);
    h.answer(Answer::Restore(0));
    assert_eq!(h.current().name, "B");
}
