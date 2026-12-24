use super::*;
use crate::model::tests::{launch, stub_boot};
use muxy_app_core::AppState;
use muxy_ui::runtime::TestAppContext;

#[muxy_ui::test]
fn newer_release_replaces_downloaded_update_and_preserves_schedule(cx: &mut TestAppContext) {
    let (boot, requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.servers.local.connection = ConnectionState::Ready;
        model.updates.server = Some(muxy_protocol::ServerInfo::current());
        model.updates.ready = Some(PreparedUpdate::fixture());
        model.updates.scheduled = true;
        model.updates.retry_preparation = Some(model.servers.local.generation);
        model.updates.mode = Some(UpdateMode::EndSessions);
        model.updates.download = AppUpdatePhase::Checking;
        let release = model
            .receive_update_release(Ok(Some(Release::fixture("2.0.0-beta.1236"))), cx)
            .expect("newer release");
        assert_eq!(release.version, "2.0.0-beta.1236");
        assert!(model.updates.download == AppUpdatePhase::Downloading);
        model.begin_update(cx);
        assert_eq!(model.quitting, Quitting::Idle);
        model.receive_server_update(
            Ok(ServerUpdate {
                server: muxy_protocol::ServerInfo::current(),
                sessions: 0,
                replaced: false,
                app_deleted: false,
            }),
            cx,
        );
        assert_eq!(model.quitting, Quitting::Idle);
        let mut latest = PreparedUpdate::fixture();
        latest.version = release.version;
        model.finish_update_check(Ok(Some(latest)), cx);
        assert!(!model.updates.checking());
        assert!(model.updates.scheduled);
        assert!(model.updates.retry_preparation.is_none());
        assert!(model.updates.mode.is_none());
        assert_eq!(
            model.updates.ready.as_ref().expect("update").version,
            "2.0.0-beta.1236"
        );
        let record: serde_json::Value = serde_json::from_slice(
            &std::fs::read(model.path.with_file_name("pending-update.json")).expect("record"),
        )
        .expect("json");
        assert_eq!(record["version"], "2.0.0-beta.1236");
        assert_eq!(record["scheduled"], true);
    });
    assert!(
        !requests
            .try_iter()
            .any(|(_, work)| matches!(work, Work::Flush | Work::PrepareUpdate { .. }))
    );
}
