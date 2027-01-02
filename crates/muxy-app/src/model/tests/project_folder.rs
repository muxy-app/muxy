use muxy_client::ClientError;
use muxy_protocol::{ErrorCode, ErrorReply, Feature, ServerPath};
use muxy_ui::runtime::{TestAppContext, VisualTestContext, point, px};

use super::worktrees::{announce, connected};
use super::*;
use crate::model::tests::support::local;
use crate::views::overlays::Overlay;
use crate::views::project_editor::Field;

fn folder_requests(sent: &mut worktrees::Sent) -> Vec<(ProjectId, ServerPath, u64)> {
    sent.take()
        .iter()
        .filter_map(|work| match work {
            Work::SetProjectDirectory {
                project,
                directory,
                token,
            } => Some((*project, directory.clone(), *token)),
            _ => None,
        })
        .collect()
}

fn answer(
    model: &mut AppModel,
    token: u64,
    result: Result<u64, ClientError>,
    cx: &mut Context<AppModel>,
) {
    let generation = model.generation(ServerId::local());
    model.receive(
        local(generation, Update::ProjectDirectory { token, result }),
        cx,
    );
}

fn refused() -> ClientError {
    ClientError::Server(ErrorReply {
        code: ErrorCode::BadPath,
        message: "project folder does not exist".into(),
    })
}

fn apply_catalog(
    model: &mut AppModel,
    cx: &mut Context<AppModel>,
    edit: impl Fn(&mut muxy_protocol::ProjectDescriptor),
) {
    announce(model, vec![], cx);
    let server = ServerId::local();
    while let Some(intent) = model.state.project_intents(server).first() {
        let operation = intent.operation;
        model
            .state
            .complete_project_intent(server, operation, true)
            .expect("acknowledged");
    }
    let projects = model
        .state
        .projects()
        .iter()
        .filter(|record| record.server_id.is_local())
        .map(|record| {
            let mut descriptor = record.descriptor();
            edit(&mut descriptor);
            descriptor
        })
        .collect();
    let catalog = muxy_protocol::CatalogPage {
        server: model
            .state
            .server_identity(server)
            .unwrap_or_else(|| muxy_protocol::ServerIdentity::from_u128(1)),
        home_directory: local_home_directory(),
        revision: model.state.catalog_revision(server) + 1,
        projects,
        next: None,
    };
    let generation = model.generation(server);
    model.receive(local(generation, Update::Catalog(Ok(catalog))), cx);
}

fn project_and_home() -> (AppState, ProjectId) {
    let mut state = AppState::bootstrap().expect("state");
    let project = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
    (state, project)
}

fn open_folder_editor(view: &Entity<AppModel>, project: ProjectId, cx: &mut VisualTestContext) {
    view.update_in(cx, |model, window, cx| {
        let at = point(px(0.0), px(0.0));
        model.open_project_editor(project, Field::Directory, at, window, cx);
    });
    cx.run_until_parked();
}

#[muxy_ui::test]
fn the_folder_editor_stays_open_until_the_server_accepts_the_folder(cx: &mut TestAppContext) {
    let (state, project) = project_and_home();
    let (view, cx, mut sent) = connected(state, cx);
    cx.update(|window, _| window.activate_window());
    view.update(cx, |model, cx| {
        announce(model, vec![Feature::PROJECT_DIRECTORY], cx);
    });
    open_folder_editor(&view, project, cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    view.update(cx, |model, cx| {
        let requests = folder_requests(&mut sent);
        assert_eq!(requests.len(), 1);
        let token = requests[0].2;
        assert!(matches!(model.overlay, Some(Overlay::ProjectEditor(_))));

        answer(model, token, Err(refused()), cx);
        let Some(Overlay::ProjectEditor(editor)) = &model.overlay else {
            panic!("the form closed on a refusal");
        };
        assert_eq!(
            editor.error.as_deref(),
            Some("project folder does not exist")
        );
        assert_eq!(model.problems().count(), 0);

        answer(model, token, Ok(2), cx);
        assert!(model.overlay.is_none());
    });
}

#[muxy_ui::test]
fn a_typed_folder_reaches_the_server_exactly_as_typed(cx: &mut TestAppContext) {
    let (state, project) = project_and_home();
    let (view, cx, mut sent) = connected(state, cx);
    cx.update(|window, _| window.activate_window());
    view.update(cx, |model, cx| {
        announce(model, vec![Feature::PROJECT_DIRECTORY], cx);
    });
    open_folder_editor(&view, project, cx);
    cx.simulate_keystrokes("/ t m p / a space enter");
    cx.run_until_parked();

    view.update(cx, |_, _| {
        let requests = folder_requests(&mut sent);
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].1, ServerPath::from("/tmp/a "));
    });
}

#[muxy_ui::test]
fn a_late_reply_never_touches_another_folder_editor(cx: &mut TestAppContext) {
    let (mut state, first) = project_and_home();
    let second = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("second project");
    let (view, cx, mut sent) = connected(state, cx);
    cx.update(|window, _| window.activate_window());
    view.update(cx, |model, cx| {
        announce(model, vec![Feature::PROJECT_DIRECTORY], cx);
    });
    open_folder_editor(&view, first, cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let token = view.update(cx, |_, _| folder_requests(&mut sent)[0].2);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    open_folder_editor(&view, second, cx);

    view.update(cx, |model, cx| {
        answer(model, token, Err(refused()), cx);
        let Some(Overlay::ProjectEditor(editor)) = &model.overlay else {
            panic!("the other form was closed");
        };
        assert_eq!(editor.error, None);

        answer(model, token, Ok(3), cx);
        assert!(matches!(model.overlay, Some(Overlay::ProjectEditor(_))));
    });
}

#[muxy_ui::test]
fn a_folder_name_is_never_sent_unless_it_is_absolute(cx: &mut TestAppContext) {
    let (state, project) = project_and_home();
    let (view, cx, mut sent) = connected(state, cx);
    view.update(cx, |model, cx| {
        announce(model, vec![Feature::PROJECT_DIRECTORY], cx);
        assert!(
            model
                .change_project_folder(project, "relative/folder", cx)
                .is_err()
        );
        assert_eq!(folder_requests(&mut sent), []);
    });
}

#[muxy_ui::test]
fn the_home_project_is_never_offered_a_new_folder(cx: &mut TestAppContext) {
    let (state, project) = project_and_home();
    let (view, cx, _sent) = connected(state, cx);
    view.update(cx, |model, cx| {
        apply_catalog(model, cx, |_| {});
        announce(model, vec![Feature::PROJECT_DIRECTORY], cx);
        assert!(model.can_change_folder(model.state.project(project).expect("project")));
        apply_catalog(model, cx, |descriptor| {
            descriptor.home = descriptor.id == project;
        });
        announce(model, vec![Feature::PROJECT_DIRECTORY], cx);
        assert!(!model.can_change_folder(model.state.project(project).expect("home")));
    });
}

#[muxy_ui::test]
fn open_terminals_follow_their_project_to_the_new_folder_for_file_links(cx: &mut TestAppContext) {
    let moved = tempfile::tempdir().expect("folder");
    let (mut state, project) = project_and_home();
    state.open_terminal_tab(project).expect("tab");
    let pane = state.project(project).expect("project").tabs[0].panes[0].id;
    let (view, cx, _sent) = connected(state, cx);
    cx.run_until_parked();

    view.update(cx, |model, cx| {
        let terminal = model.terminal(&pane).expect("terminal").view.clone();
        let old = terminal.read(cx).open_context.clone().expect("context");
        assert_eq!(
            old.project_directory,
            crate::test_support::project_directory()
        );

        apply_catalog(model, cx, |descriptor| {
            if descriptor.id == project {
                descriptor.directory = moved.path().into();
            }
        });

        assert_eq!(
            model.state.project(project).expect("project").directory,
            moved.path()
        );
        let now = terminal.read(cx).open_context.clone().expect("context");
        assert_eq!(now.project_directory, moved.path());
    });
}

#[muxy_ui::test]
fn the_open_project_reloads_its_git_state_when_its_folder_changes(cx: &mut TestAppContext) {
    let moved = tempfile::tempdir().expect("folder");
    let (mut state, project) = project_and_home();
    state.select_project(project).expect("project");
    let (view, cx, mut sent) = connected(state, cx);
    cx.run_until_parked();

    view.update(cx, |model, cx| {
        apply_catalog(model, cx, |_| {});
        model.git.projects.remove(&project);
        sent.take();
        apply_catalog(model, cx, |descriptor| {
            if descriptor.id == project {
                descriptor.directory = moved.path().into();
            }
        });
        let reloaded: Vec<_> = sent
            .take()
            .iter()
            .filter_map(|work| match work {
                Work::Git(request) if request.project == project => Some(request.action.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(reloaded, [muxy_protocol::GitAction::Watch]);
    });
}
