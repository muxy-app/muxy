use muxy_client::ClientError;
use muxy_protocol::{ErrorCode, ErrorReply, Feature, ServerPath};
use muxy_ui::runtime::{TestAppContext, point, px};

use super::worktrees::{announce, connected};
use super::*;
use crate::model::tests::support::local;
use crate::views::overlays::Overlay;
use crate::views::project_editor::Field;

fn folder_requests(sent: &mut worktrees::Sent) -> Vec<(ProjectId, ServerPath)> {
    sent.take()
        .iter()
        .filter_map(|work| match work {
            Work::SetProjectDirectory { project, directory } => Some((*project, directory.clone())),
            _ => None,
        })
        .collect()
}

fn answer(model: &mut AppModel, result: Result<u64, ClientError>, cx: &mut Context<AppModel>) {
    let generation = model.generation(ServerId::local());
    model.receive(local(generation, Update::ProjectDirectory(result)), cx);
}

#[muxy_ui::test]
fn the_folder_editor_stays_open_until_the_server_accepts_the_folder(cx: &mut TestAppContext) {
    let mut state = AppState::bootstrap().expect("state");
    let project = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
    let (view, cx, mut sent) = connected(state, cx);
    cx.update(|window, _| window.activate_window());
    view.update_in(cx, |model, window, cx| {
        announce(model, vec![Feature::PROJECT_DIRECTORY], cx);
        let at = point(px(0.0), px(0.0));
        model.open_project_editor(project, Field::Directory, at, window, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    view.update(cx, |model, cx| {
        assert_eq!(folder_requests(&mut sent).len(), 1);
        assert!(matches!(model.overlay, Some(Overlay::ProjectEditor(_))));

        let refused = ErrorReply {
            code: ErrorCode::BadPath,
            message: "project folder does not exist".into(),
        };
        answer(model, Err(ClientError::Server(refused)), cx);
        let Some(Overlay::ProjectEditor(editor)) = &model.overlay else {
            panic!("the form closed on a refusal");
        };
        assert_eq!(
            editor.error.as_deref(),
            Some("project folder does not exist")
        );
        assert_eq!(model.problems().count(), 0);

        answer(model, Ok(2), cx);
        assert!(model.overlay.is_none());
    });
}

#[muxy_ui::test]
fn a_folder_name_keeps_its_spaces_and_a_relative_one_is_never_sent(cx: &mut TestAppContext) {
    let mut state = AppState::bootstrap().expect("state");
    let project = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
    let (view, cx, mut sent) = connected(state, cx);
    view.update(cx, |model, cx| {
        announce(model, vec![Feature::PROJECT_DIRECTORY], cx);
        assert!(
            model
                .change_project_folder(project, "relative/folder", cx)
                .is_err()
        );
        assert_eq!(folder_requests(&mut sent), []);

        model
            .change_project_folder(project, "/tmp/with space ", cx)
            .expect("absolute");
        assert_eq!(
            folder_requests(&mut sent),
            [(project, ServerPath::from("/tmp/with space "))]
        );
    });
}

#[muxy_ui::test]
fn open_terminals_follow_their_project_to_the_new_folder_for_file_links(cx: &mut TestAppContext) {
    let moved = tempfile::tempdir().expect("folder");
    let mut state = AppState::bootstrap().expect("state");
    let project = state
        .add_project(ServerId::local(), crate::test_support::project_directory())
        .expect("project");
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
                if record.id == project {
                    descriptor.directory = moved.path().into();
                }
                descriptor
            })
            .collect();
        let revision = model.state.catalog_revision(ServerId::local()) + 1;
        let catalog = muxy_protocol::CatalogPage {
            server: model
                .state
                .server_identity(ServerId::local())
                .unwrap_or_else(|| muxy_protocol::ServerIdentity::from_u128(1)),
            home_directory: local_home_directory(),
            revision,
            projects,
            next: None,
        };
        let generation = model.generation(ServerId::local());
        model.receive(local(generation, Update::Catalog(Ok(catalog))), cx);

        assert_eq!(
            model.state.project(project).expect("project").directory,
            moved.path()
        );
        let now = terminal.read(cx).open_context.clone().expect("context");
        assert_eq!(now.project_directory, moved.path());
    });
}
