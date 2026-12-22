use std::path::Path;

use muxy_protocol::{
    DeviceId, DeviceKind, ListenerStatus, PairedDevice, PairingInvite, PairingOffer,
    RemoteAccessSettings, RemoteAccessState,
};

use super::*;
use crate::extensions::marketplace::ExtensionDetails;
use crate::model::onboarding::{OfferState, Step};

fn open(cx: &mut TestAppContext) -> (Entity<AppModel>, &mut VisualTestContext) {
    let (mut boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    boot.show_onboarding = true;
    launch(boot, cx)
}

fn step(view: &Entity<AppModel>, cx: &VisualTestContext) -> Option<Step> {
    view.read_with(cx, |model, _| {
        model.onboarding.tour.as_ref().map(|tour| tour.step)
    })
}

fn tour_is_showing(view: &Entity<AppModel>, cx: &VisualTestContext) -> bool {
    view.read_with(cx, |model, _| {
        matches!(model.overlay, Some(Overlay::Onboarding))
    })
}

fn completion_is_saved(view: &Entity<AppModel>, cx: &VisualTestContext) -> bool {
    view.read_with(cx, |model, _| {
        muxy_app_core::settings::Appearance::load(&model.path.with_file_name("settings.toml"))
            .expect("settings")
            .onboarding_completed
    })
}

#[muxy_ui::test]
fn launch_stays_quiet_once_the_tour_is_completed(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    view.read_with(cx, |model, _| {
        assert!(model.overlay.is_none());
        assert!(model.onboarding.tour.is_none());
    });
}

#[muxy_ui::test]
fn skipping_closes_the_tour_and_remembers_it(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    click(cx, "onboarding-skip");
    assert!(!tour_is_showing(&view, cx));
    assert_eq!(step(&view, cx), None);
    assert!(completion_is_saved(&view, cx));
}

#[muxy_ui::test]
fn walking_through_every_step_finishes_the_tour_and_remembers_it(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    assert!(tour_is_showing(&view, cx));
    for expected in Step::ALL {
        assert_eq!(step(&view, cx), Some(expected));
        assert!(
            cx.debug_bounds("onboarding-title").is_some(),
            "{expected:?}"
        );
        assert!(!view.read_with(cx, |model, _| model.appearance.onboarding_completed));
        click(cx, "onboarding-next");
    }
    assert!(!tour_is_showing(&view, cx));
    assert_eq!(step(&view, cx), None);
    assert!(completion_is_saved(&view, cx));
}

#[muxy_ui::test]
fn the_command_opens_the_tour_and_reopens_it_after_finishing(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    cx.dispatch_action(crate::views::workspace::ShowWelcomeTour);
    cx.run_until_parked();
    assert!(tour_is_showing(&view, cx));
    view.update(cx, AppModel::finish_onboarding);
    cx.run_until_parked();
    assert_eq!(step(&view, cx), None);
    cx.dispatch_action(crate::views::workspace::ShowWelcomeTour);
    cx.run_until_parked();
    assert!(tour_is_showing(&view, cx));
    assert_eq!(step(&view, cx), Some(Step::Welcome));
}

#[muxy_ui::test]
fn the_tour_confirms_the_project_its_button_added(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    let directory = tempfile::tempdir().expect("directory");
    let path = directory.path().to_path_buf();
    view.update_in(cx, |model, window, cx| {
        model.add_project_from_onboarding(window, cx);
    });
    cx.run_until_parked();
    let name = view.update(cx, |model, cx| {
        let id = model.add_project(path, cx).expect("project");
        model.close_overlay(cx);
        model
            .state
            .projects()
            .iter()
            .find(|project| project.id == id)
            .expect("project")
            .name
            .clone()
    });
    cx.run_until_parked();
    assert!(tour_is_showing(&view, cx));
    view.read_with(cx, |model, _| {
        let tour = model.onboarding.tour.as_ref().expect("tour");
        assert_eq!(tour.added_project.as_deref(), Some(name.as_str()));
    });
}

#[allow(
    clippy::unnecessary_wraps,
    reason = "Stands in for the marketplace's fetch, which can fail"
)]
fn details(name: &str) -> Result<ExtensionDetails, String> {
    Ok(ExtensionDetails {
        name: name.to_owned(),
        description: String::new(),
        version: Some("2.0.0".into()),
        current_version: Some("2.0.0".into()),
        permissions: Some(["panels:write".to_owned()].into_iter().collect()),
        download_url: None,
        size: None,
        sha256: None,
        icon: None,
        screenshots: Vec::new(),
        source: muxy_app_core::extensions::Marketplace::official(),
        about: crate::extensions::marketplace::About::default(),
    })
}

fn stage(details: &ExtensionDetails, directory: &Path) -> Result<tempfile::TempDir, String> {
    std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let stage = tempfile::Builder::new()
        .prefix(".install-")
        .tempdir_in(directory)
        .map_err(|error| error.to_string())?;
    write_package(&stage.path().join("package"), &details.name);
    Ok(stage)
}

fn stage_all_but_files(
    details: &ExtensionDetails,
    directory: &Path,
) -> Result<tempfile::TempDir, String> {
    if details.name == "files" {
        return Err("no network".to_owned());
    }
    stage(details, directory)
}

fn write_package(root: &Path, name: &str) {
    std::fs::create_dir_all(root).expect("directory");
    std::fs::write(
        root.join("package.json"),
        serde_json::json!({
            "name": name,
            "version": "2.0.0",
            "muxy": {"permissions": ["panels:write"]},
        })
        .to_string(),
    )
    .expect("package");
}

fn at_extensions<'a>(
    cx: &'a mut TestAppContext,
    download: fn(&ExtensionDetails, &Path) -> Result<tempfile::TempDir, String>,
    installed: &[&str],
) -> (Entity<AppModel>, &'a mut VisualTestContext) {
    let (view, cx) = open(cx);
    let directory = view.read_with(cx, |model, _| model.extensions.registry.directory());
    for name in installed {
        write_package(&directory.join(name), name);
    }
    view.update(cx, |model, cx| {
        model.onboarding.fetch = details;
        model.onboarding.download = download;
        model.refresh_installed_extensions(cx);
    });
    let count = installed.len();
    pump_until(cx, |cx| {
        view.read_with(cx, |model, _| {
            model.extensions_loaded() && model.extensions.registry.extensions.len() == count
        })
    });
    view.update(cx, |model, cx| {
        model.show_onboarding_step(Step::Extensions, cx);
    });
    pump_until(cx, |cx| {
        view.read_with(cx, |model, _| {
            model
                .onboarding
                .offers
                .iter()
                .all(|offer| offer.state == OfferState::Ready)
        })
    });
    (view, cx)
}

fn offer_state(view: &Entity<AppModel>, name: &str, cx: &VisualTestContext) -> OfferState {
    view.read_with(cx, |model, _| {
        model
            .onboarding
            .offers
            .iter()
            .find(|offer| offer.name == name)
            .expect("offer")
            .state
            .clone()
    })
}

fn enabled(view: &Entity<AppModel>, name: &str, cx: &VisualTestContext) -> bool {
    view.read_with(cx, |model, _| {
        model.extensions.registry.enabled(name).is_some()
    })
}

fn settled(view: &Entity<AppModel>, cx: &VisualTestContext) -> bool {
    view.read_with(cx, |model, _| !model.onboarding.installing())
}

#[muxy_ui::test]
fn nothing_installs_until_asked(cx: &mut TestAppContext) {
    let (view, cx) = at_extensions(cx, stage, &[]);
    assert_eq!(offer_state(&view, "files", cx), OfferState::Ready);
    view.read_with(cx, |model, _| {
        assert!(model.extensions.registry.extensions.is_empty());
        assert_eq!(model.offers_to_install(), 2);
        let permissions = model.onboarding.offers[0]
            .details
            .as_ref()
            .and_then(|details| details.permissions.as_ref())
            .expect("permissions");
        assert!(permissions.contains("panels:write"));
    });
}

#[muxy_ui::test]
fn continue_installs_and_enables_the_ticked_offers(cx: &mut TestAppContext) {
    let (view, cx) = at_extensions(cx, stage, &[]);
    view.update(cx, |model, cx| model.toggle_offer("git", cx));
    click(cx, "onboarding-next");
    assert_eq!(step(&view, cx), Some(Step::Agents));
    pump_until(cx, |cx| settled(&view, cx));
    assert!(enabled(&view, "files", cx));
    assert!(!enabled(&view, "git", cx));
}

#[muxy_ui::test]
fn the_right_arrow_moves_on_without_installing(cx: &mut TestAppContext) {
    let (view, cx) = at_extensions(cx, stage, &[]);
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(step(&view, cx), Some(Step::Agents));
    assert_eq!(offer_state(&view, "files", cx), OfferState::Ready);
    assert_eq!(offer_state(&view, "git", cx), OfferState::Ready);
}

static RELEASE_FETCH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn held_details(name: &str) -> Result<ExtensionDetails, String> {
    while !RELEASE_FETCH.load(std::sync::atomic::Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(2));
    }
    details(name)
}

#[muxy_ui::test]
fn continue_installs_an_offer_that_was_still_loading(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |model, cx| {
        model.onboarding.fetch = held_details;
        model.onboarding.download = stage;
        model.refresh_installed_extensions(cx);
    });
    pump_until(cx, |cx| {
        view.read_with(cx, |model, _| model.extensions_loaded())
    });
    view.update(cx, |model, cx| {
        model.show_onboarding_step(Step::Extensions, cx);
    });
    cx.run_until_parked();
    assert_eq!(offer_state(&view, "files", cx), OfferState::Loading);
    click(cx, "onboarding-next");
    assert_eq!(step(&view, cx), Some(Step::Agents));
    RELEASE_FETCH.store(true, std::sync::atomic::Ordering::SeqCst);
    pump_until(cx, |cx| {
        enabled(&view, "files", cx) && enabled(&view, "git", cx)
    });
}

static RELEASE_FAILING_FETCH: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn held_failing_details(_: &str) -> Result<ExtensionDetails, String> {
    while !RELEASE_FAILING_FETCH.load(std::sync::atomic::Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(2));
    }
    Err("marketplace offline".to_owned())
}

static RELEASE_REOPEN_FETCH: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn held_reopen_details(name: &str) -> Result<ExtensionDetails, String> {
    while !RELEASE_REOPEN_FETCH.load(std::sync::atomic::Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(2));
    }
    details(name)
}

static RELEASE_FLAKY_FETCH: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static FLAKY_FILES_FAILED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn flaky_details(name: &str) -> Result<ExtensionDetails, String> {
    while !RELEASE_FLAKY_FETCH.load(std::sync::atomic::Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(2));
    }
    if name == "files" && !FLAKY_FILES_FAILED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return Err("marketplace offline".to_owned());
    }
    details(name)
}

fn at_loading_extensions(
    cx: &mut TestAppContext,
    fetch: fn(&str) -> Result<ExtensionDetails, String>,
) -> (Entity<AppModel>, &mut VisualTestContext) {
    let (view, cx) = open(cx);
    view.update(cx, |model, cx| {
        model.onboarding.fetch = fetch;
        model.onboarding.download = stage;
        model.refresh_installed_extensions(cx);
    });
    pump_until(cx, |cx| {
        view.read_with(cx, |model, _| model.extensions_loaded())
    });
    view.update(cx, |model, cx| {
        model.show_onboarding_step(Step::Extensions, cx);
    });
    cx.run_until_parked();
    assert_eq!(offer_state(&view, "files", cx), OfferState::Loading);
    (view, cx)
}

#[muxy_ui::test]
fn failed_fetches_after_closing_are_reported_together(cx: &mut TestAppContext) {
    let (view, cx) = at_loading_extensions(cx, held_failing_details);
    view.update(cx, |model, cx| {
        model.continue_onboarding(cx);
        model.finish_onboarding(cx);
    });
    RELEASE_FAILING_FETCH.store(true, std::sync::atomic::Ordering::SeqCst);
    pump_until(cx, |cx| {
        ["files", "git"]
            .iter()
            .all(|name| matches!(offer_state(&view, name, cx), OfferState::Failed(_)))
    });
    view.read_with(cx, |model, _| {
        let error = model.error.as_deref().expect("reported");
        assert!(error.contains("files") && error.contains("git"), "{error}");
    });
}

#[muxy_ui::test]
fn reopening_the_tour_keeps_offers_that_are_still_loading(cx: &mut TestAppContext) {
    let (view, cx) = at_loading_extensions(cx, held_reopen_details);
    view.update(cx, |model, cx| {
        model.continue_onboarding(cx);
        model.finish_onboarding(cx);
        model.open_onboarding(cx);
    });
    RELEASE_REOPEN_FETCH.store(true, std::sync::atomic::Ordering::SeqCst);
    pump_until(cx, |cx| {
        enabled(&view, "files", cx) && enabled(&view, "git", cx)
    });
}

#[muxy_ui::test]
fn retry_install_fetches_an_offer_whose_fetch_failed(cx: &mut TestAppContext) {
    let (view, cx) = at_loading_extensions(cx, flaky_details);
    view.update(cx, |model, cx| model.toggle_offer("git", cx));
    click(cx, "onboarding-next");
    click(cx, "onboarding-back");
    RELEASE_FLAKY_FETCH.store(true, std::sync::atomic::Ordering::SeqCst);
    pump_until(cx, |cx| {
        matches!(offer_state(&view, "files", cx), OfferState::Failed(_))
    });
    click(cx, "onboarding-install");
    pump_until(cx, |cx| enabled(&view, "files", cx));
}

static RELEASE_SPLIT_FILES: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static RELEASE_SPLIT_GIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn split_details(name: &str) -> Result<ExtensionDetails, String> {
    let gate = if name == "files" {
        &RELEASE_SPLIT_FILES
    } else {
        &RELEASE_SPLIT_GIT
    };
    while !gate.load(std::sync::atomic::Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(2));
    }
    if name == "git" {
        return Err("marketplace offline".to_owned());
    }
    details(name)
}

#[muxy_ui::test]
fn a_failure_is_reported_when_the_last_wanted_offer_turns_out_enabled(cx: &mut TestAppContext) {
    let (view, cx) = at_loading_extensions(cx, split_details);
    view.update(cx, |model, cx| {
        model.continue_onboarding(cx);
        model.finish_onboarding(cx);
    });
    RELEASE_SPLIT_GIT.store(true, std::sync::atomic::Ordering::SeqCst);
    pump_until(cx, |cx| {
        matches!(offer_state(&view, "git", cx), OfferState::Failed(_))
    });
    view.read_with(cx, |model, _| assert_eq!(model.error, None));
    let directory = view.read_with(cx, |model, _| model.extensions.registry.directory());
    write_package(&directory.join("files"), "files");
    view.update(cx, AppModel::refresh_installed_extensions);
    pump_until(cx, |cx| {
        view.read_with(cx, |model, _| {
            model.extensions.registry.extensions.contains_key("files")
        })
    });
    let enabling = view.update(cx, |model, cx| {
        model.set_extension_enabled("files", true, cx)
    });
    enabling.detach();
    pump_until(cx, |cx| enabled(&view, "files", cx));
    RELEASE_SPLIT_FILES.store(true, std::sync::atomic::Ordering::SeqCst);
    pump_until(cx, |cx| {
        offer_state(&view, "files", cx) != OfferState::Loading
    });
    view.read_with(cx, |model, _| {
        assert!(
            model
                .error
                .as_deref()
                .is_some_and(|error| error.contains("git")),
            "{:?}",
            model.error
        );
    });
}

static STALE_FILES_LOOKUPS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static RELEASE_STALE_FIRST: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static RELEASE_STALE_SECOND: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn stale_details(name: &str) -> Result<ExtensionDetails, String> {
    if name != "files" {
        return details(name);
    }
    let first = STALE_FILES_LOOKUPS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0;
    let gate = if first {
        &RELEASE_STALE_FIRST
    } else {
        &RELEASE_STALE_SECOND
    };
    while !gate.load(std::sync::atomic::Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(2));
    }
    if first {
        return Err("marketplace offline".to_owned());
    }
    details(name)
}

#[muxy_ui::test]
fn a_lookup_from_a_closed_tour_does_not_settle_the_reopened_one(cx: &mut TestAppContext) {
    let (view, cx) = at_loading_extensions(cx, stale_details);
    pump_until(cx, |_| {
        STALE_FILES_LOOKUPS.load(std::sync::atomic::Ordering::SeqCst) == 1
    });
    view.update(cx, |model, cx| {
        model.finish_onboarding(cx);
        model.open_onboarding(cx);
        model.show_onboarding_step(Step::Extensions, cx);
    });
    pump_until(cx, |_| {
        STALE_FILES_LOOKUPS.load(std::sync::atomic::Ordering::SeqCst) == 2
    });
    view.update(cx, AppModel::continue_onboarding);
    RELEASE_STALE_FIRST.store(true, std::sync::atomic::Ordering::SeqCst);
    cx.run_until_parked();
    std::thread::sleep(Duration::from_millis(50));
    cx.run_until_parked();
    assert_eq!(offer_state(&view, "files", cx), OfferState::Loading);
    RELEASE_STALE_SECOND.store(true, std::sync::atomic::Ordering::SeqCst);
    pump_until(cx, |cx| enabled(&view, "files", cx));
}

static RELEASE_ENABLED_ELSEWHERE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn failing_files_details(name: &str) -> Result<ExtensionDetails, String> {
    while !RELEASE_ENABLED_ELSEWHERE.load(std::sync::atomic::Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(2));
    }
    if name == "files" {
        return Err("marketplace offline".to_owned());
    }
    details(name)
}

#[muxy_ui::test]
fn a_failed_offer_enabled_elsewhere_is_not_reported(cx: &mut TestAppContext) {
    let (view, cx) = at_loading_extensions(cx, failing_files_details);
    view.update(cx, |model, cx| {
        model.toggle_offer("git", cx);
        model.continue_onboarding(cx);
    });
    RELEASE_ENABLED_ELSEWHERE.store(true, std::sync::atomic::Ordering::SeqCst);
    pump_until(cx, |cx| {
        matches!(offer_state(&view, "files", cx), OfferState::Failed(_))
    });
    let directory = view.read_with(cx, |model, _| model.extensions.registry.directory());
    write_package(&directory.join("files"), "files");
    view.update(cx, AppModel::refresh_installed_extensions);
    pump_until(cx, |cx| {
        view.read_with(cx, |model, _| {
            model.extensions.registry.extensions.contains_key("files")
        })
    });
    let enabling = view.update(cx, |model, cx| {
        model.set_extension_enabled("files", true, cx)
    });
    enabling.detach();
    pump_until(cx, |cx| enabled(&view, "files", cx));
    click(cx, "onboarding-skip");
    view.read_with(cx, |model, _| assert_eq!(model.error, None));
    assert_eq!(offer_state(&view, "files", cx), OfferState::Done);
}

#[muxy_ui::test]
fn an_unticked_failure_neither_blocks_continue_nor_is_reported(cx: &mut TestAppContext) {
    let (view, cx) = at_extensions(cx, stage_all_but_files, &[]);
    view.update(cx, |model, cx| {
        model.toggle_offer("git", cx);
        model.install_offers(cx);
    });
    pump_until(cx, |cx| settled(&view, cx));
    assert!(matches!(
        offer_state(&view, "files", cx),
        OfferState::Failed(_)
    ));
    view.update(cx, |model, cx| {
        model.toggle_offer("files", cx);
        model.toggle_offer("git", cx);
    });
    click(cx, "onboarding-next");
    pump_until(cx, |cx| settled(&view, cx));
    assert!(enabled(&view, "git", cx));
    click(cx, "onboarding-skip");
    view.read_with(cx, |model, _| assert_eq!(model.error, None));
}

#[muxy_ui::test]
fn a_failure_after_leaving_the_step_is_reported_when_the_tour_closes(cx: &mut TestAppContext) {
    let (view, cx) = at_extensions(cx, stage_all_but_files, &[]);
    view.update(cx, |model, cx| model.toggle_offer("git", cx));
    click(cx, "onboarding-next");
    pump_until(cx, |cx| settled(&view, cx));
    assert_eq!(step(&view, cx), Some(Step::Agents));
    view.read_with(cx, |model, _| assert_eq!(model.error, None));
    click(cx, "onboarding-skip");
    view.read_with(cx, |model, _| {
        assert!(
            model
                .error
                .as_deref()
                .is_some_and(|error| error.contains("no network"))
        );
    });
}

fn no_download(_: &ExtensionDetails, _: &Path) -> Result<tempfile::TempDir, String> {
    Err("no network".to_owned())
}

#[muxy_ui::test]
fn every_failure_is_reported_together(cx: &mut TestAppContext) {
    let (view, cx) = at_extensions(cx, no_download, &[]);
    view.update(cx, |model, cx| {
        model.continue_onboarding(cx);
        model.finish_onboarding(cx);
    });
    pump_until(cx, |cx| settled(&view, cx));
    view.read_with(cx, |model, _| {
        let error = model.error.as_deref().expect("reported");
        assert!(error.contains("files") && error.contains("git"), "{error}");
    });
}

#[muxy_ui::test]
fn an_unticked_offer_stays_uninstalled(cx: &mut TestAppContext) {
    let (view, cx) = at_extensions(cx, stage, &[]);
    view.update(cx, |model, cx| {
        model.toggle_offer("git", cx);
        model.install_offers(cx);
    });
    pump_until(cx, |cx| settled(&view, cx));
    assert!(enabled(&view, "files", cx));
    assert!(!enabled(&view, "git", cx));
    assert_eq!(offer_state(&view, "git", cx), OfferState::Ready);
}

#[muxy_ui::test]
fn an_installed_extension_is_only_enabled(cx: &mut TestAppContext) {
    let (view, cx) = at_extensions(cx, |_, _| Err("must not download".to_owned()), &["files"]);
    view.update(cx, |model, cx| {
        model.toggle_offer("git", cx);
        model.install_offers(cx);
    });
    pump_until(cx, |cx| settled(&view, cx));
    assert_eq!(offer_state(&view, "files", cx), OfferState::Done);
    assert!(enabled(&view, "files", cx));
}

#[muxy_ui::test]
fn installs_finish_after_the_tour_has_closed(cx: &mut TestAppContext) {
    let (view, cx) = at_extensions(cx, stage, &[]);
    view.update(cx, |model, cx| {
        model.install_offers(cx);
        model.finish_onboarding(cx);
    });
    pump_until(cx, |cx| settled(&view, cx));
    assert!(enabled(&view, "files", cx));
    assert!(enabled(&view, "git", cx));
    view.read_with(cx, |model, _| assert!(model.onboarding.tour.is_none()));
}

fn access(enabled: bool, devices: Vec<PairedDevice>) -> RemoteAccessState {
    RemoteAccessState {
        revision: 1,
        settings: RemoteAccessSettings {
            enabled,
            port: 7419,
        },
        status: if enabled {
            ListenerStatus::Listening
        } else {
            ListenerStatus::Disabled
        },
        pairing_expires_at: None,
        devices,
        push_notifications: true,
        push_kept_until: None,
    }
}

fn phone(id: DeviceId) -> PairedDevice {
    PairedDevice {
        id,
        name: "Saeed's iPhone".into(),
        paired_at: 1,
        last_seen: None,
        connected: true,
        kind: DeviceKind::Phone,
        push: None,
    }
}

fn offer() -> PairingOffer {
    PairingOffer {
        invite: PairingInvite {
            hosts: vec!["192.168.1.5".into()],
            port: 7419,
            fingerprint: [1; 32],
            secret: [2; 16],
        },
        expires_at: u64::MAX / 2,
    }
}

fn at_mobile(
    cx: &mut TestAppContext,
    state: RemoteAccessState,
) -> (
    Entity<AppModel>,
    &mut VisualTestContext,
    std::sync::mpsc::Receiver<(u64, Work)>,
) {
    let (mut boot, requests) = stub_boot(AppState::bootstrap().expect("state"));
    boot.show_onboarding = true;
    let (view, cx) = launch(boot, cx);
    view.update(cx, connect_local);
    drain_work(&requests);
    view.update(cx, |model, cx| model.show_onboarding_step(Step::Mobile, cx));
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::ReadRemoteAccess)),
        "the mobile step reads device access"
    );
    view.update(cx, |model, cx| model.receive_remote_access(Ok(state), cx));
    cx.run_until_parked();
    (view, cx, requests)
}

fn wrote_access(requests: &std::sync::mpsc::Receiver<(u64, Work)>, enabled: bool) -> bool {
    drain_work(requests).iter().any(
        |work| matches!(work, Work::WriteRemoteAccess(settings) if settings.enabled == enabled),
    )
}

#[muxy_ui::test]
fn opening_the_mobile_step_changes_nothing_on_the_server(cx: &mut TestAppContext) {
    let (view, cx, requests) = at_mobile(cx, access(false, Vec::new()));
    assert!(drain_work(&requests).is_empty());
    view.read_with(cx, |model, _| {
        assert!(model.client_access.pairing.is_none());
    });
}

#[muxy_ui::test]
fn pairing_turns_access_on_then_shows_a_code(cx: &mut TestAppContext) {
    let (view, cx, requests) = at_mobile(cx, access(false, Vec::new()));
    view.update(cx, AppModel::pair_phone_in_onboarding);
    assert!(wrote_access(&requests, true));
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, Vec::new())), cx);
    });
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::StartPairing))
    );
    view.update(cx, |model, cx| model.receive_pairing(Ok(offer()), cx));
    view.read_with(cx, |model, _| {
        assert!(model.client_access.pairing.is_some());
    });
}

#[muxy_ui::test]
fn leaving_unpaired_withdraws_the_code_and_turns_access_back_off(cx: &mut TestAppContext) {
    let (view, cx, requests) = at_mobile(cx, access(false, Vec::new()));
    view.update(cx, AppModel::pair_phone_in_onboarding);
    drain_work(&requests);
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, Vec::new())), cx);
        model.receive_pairing(Ok(offer()), cx);
    });
    drain_work(&requests);
    view.update(cx, |model, cx| model.step_onboarding(true, cx));
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::CancelPairing))
    );
    view.read_with(cx, |model, _| {
        assert!(model.client_access.pairing.is_none());
    });
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, Vec::new())), cx);
    });
    assert!(wrote_access(&requests, false));
}

#[muxy_ui::test]
fn access_that_was_already_on_stays_on_after_leaving_or_quitting(cx: &mut TestAppContext) {
    for quitting in [false, true] {
        let (view, cx, requests) = at_mobile(cx, access(true, Vec::new()));
        view.update(cx, AppModel::pair_phone_in_onboarding);
        view.update(cx, |model, cx| model.receive_pairing(Ok(offer()), cx));
        drain_work(&requests);
        if quitting {
            view.update(cx, AppModel::quit);
        } else {
            view.update(cx, |model, cx| model.step_onboarding(true, cx));
            assert!(!wrote_access(&requests, false));
            view.update(cx, |model, cx| {
                model.receive_remote_access(Ok(access(true, Vec::new())), cx);
            });
        }
        assert!(!wrote_access(&requests, false), "quitting: {quitting}");
    }
}

#[muxy_ui::test]
fn the_phone_that_pairs_is_named_and_keeps_access_on(cx: &mut TestAppContext) {
    let (view, cx, requests) = at_mobile(cx, access(false, Vec::new()));
    view.update(cx, AppModel::pair_phone_in_onboarding);
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, Vec::new())), cx);
        model.receive_pairing(Ok(offer()), cx);
    });
    drain_work(&requests);
    let device = DeviceId::from_u128(7);
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, vec![phone(device)])), cx);
    });
    view.read_with(cx, |model, _| {
        let tour = model.onboarding.tour.as_ref().expect("tour");
        assert_eq!(tour.pair.paired.as_deref(), Some("Saeed's iPhone"));
        assert!(model.client_access.pairing.is_none());
    });
    view.update(cx, |model, cx| model.step_onboarding(true, cx));
    assert!(!wrote_access(&requests, false));
}

#[muxy_ui::test]
fn a_phone_paired_earlier_does_not_keep_access_on(cx: &mut TestAppContext) {
    let earlier = vec![phone(DeviceId::from_u128(7))];
    let (view, cx, requests) = at_mobile(cx, access(false, earlier.clone()));
    view.update(cx, AppModel::pair_phone_in_onboarding);
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, earlier.clone())), cx);
        model.receive_pairing(Ok(offer()), cx);
    });
    view.read_with(cx, |model, _| {
        let tour = model.onboarding.tour.as_ref().expect("tour");
        assert_eq!(tour.pair.paired, None);
    });
    drain_work(&requests);
    view.update(cx, |model, cx| {
        model.step_onboarding(true, cx);
        model.receive_remote_access(Ok(access(true, earlier)), cx);
    });
    assert!(wrote_access(&requests, false));
}

#[muxy_ui::test]
fn a_code_answered_after_leaving_the_step_is_thrown_away(cx: &mut TestAppContext) {
    let (view, cx, requests) = at_mobile(cx, access(true, Vec::new()));
    view.update(cx, AppModel::pair_phone_in_onboarding);
    drain_work(&requests);
    view.update(cx, |model, cx| model.step_onboarding(true, cx));
    view.update(cx, |model, cx| model.receive_pairing(Ok(offer()), cx));
    view.read_with(cx, |model, _| {
        assert!(model.client_access.pairing.is_none());
    });
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::CancelPairing))
    );
}

fn keyboard_in_tour(view: &Entity<AppModel>, cx: &mut VisualTestContext) -> bool {
    view.update_in(cx, |model, window, cx| {
        model.overlay_focus.contains_focused(window, cx)
    })
}

fn default_key(id: muxy_core::shortcuts::ShortcutId) -> &'static str {
    id.definition().keys[0]
}

#[muxy_ui::test]
fn the_keyboard_stays_in_the_tour_when_focus_is_lost_or_taken(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    click(cx, "onboarding-next");
    click(cx, "onboarding-back");
    assert!(keyboard_in_tour(&view, cx), "the focused button is gone");
    for id in [
        muxy_core::shortcuts::ShortcutId::ToggleSidebar,
        muxy_core::shortcuts::ShortcutId::OpenSettings,
    ] {
        cx.simulate_keystrokes(default_key(id));
        cx.run_until_parked();
        assert!(tour_is_showing(&view, cx), "{id:?}");
        assert!(keyboard_in_tour(&view, cx), "{id:?}");
    }
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(step(&view, cx), Some(Step::Server));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(step(&view, cx), None);
}

#[muxy_ui::test]
fn quitting_turns_access_back_off_even_before_the_server_confirms_it(cx: &mut TestAppContext) {
    for confirmed in [false, true] {
        let (view, cx, requests) = at_mobile(cx, access(false, Vec::new()));
        view.update(cx, AppModel::pair_phone_in_onboarding);
        assert!(wrote_access(&requests, true));
        if confirmed {
            view.update(cx, |model, cx| {
                model.receive_remote_access(Ok(access(true, Vec::new())), cx);
                model.receive_pairing(Ok(offer()), cx);
            });
            drain_work(&requests);
        }
        view.update(cx, AppModel::quit);
        assert!(wrote_access(&requests, false), "confirmed: {confirmed}");
    }
}

#[muxy_ui::test]
fn a_refused_access_change_stops_and_shows_its_error(cx: &mut TestAppContext) {
    let (view, cx, requests) = at_mobile(cx, access(false, Vec::new()));
    view.update(cx, AppModel::pair_phone_in_onboarding);
    assert!(wrote_access(&requests, true));
    view.update(cx, |model, cx| {
        model.receive_remote_access(
            Err(muxy_client::ClientError::Protocol("could not save".into())),
            cx,
        );
    });
    assert!(!wrote_access(&requests, true));
    view.read_with(cx, |model, _| {
        assert!(model.client_access.error.is_some());
        assert!(!model.client_access.busy);
        let tour = model.onboarding.tour.as_ref().expect("tour");
        assert!(!tour.pair.wanted);
    });
}

#[muxy_ui::test]
fn leaving_withdraws_the_code_even_with_the_clients_page_open(cx: &mut TestAppContext) {
    let (view, cx, requests) = at_mobile(cx, access(true, Vec::new()));
    view.update_in(cx, AppModel::show_clients_settings);
    cx.run_until_parked();
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, Vec::new())), cx);
    });
    drain_work(&requests);
    view.update(cx, AppModel::pair_phone_in_onboarding);
    view.update(cx, |model, cx| model.receive_pairing(Ok(offer()), cx));
    drain_work(&requests);
    view.update(cx, |model, cx| model.step_onboarding(true, cx));
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::CancelPairing))
    );
    view.read_with(cx, |model, _| {
        assert!(model.client_access.pairing.is_none());
    });
}

#[muxy_ui::test]
fn turning_access_back_off_waits_for_a_lost_server_to_return(cx: &mut TestAppContext) {
    let (view, cx, requests) = at_mobile(cx, access(false, Vec::new()));
    view.update(cx, AppModel::pair_phone_in_onboarding);
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, Vec::new())), cx);
        model.receive_pairing(Ok(offer()), cx);
    });
    drain_work(&requests);
    view.update(cx, |model, cx| {
        model.receive(
            (
                ServerId::local(),
                1,
                Update::Event(ClientEvent::Disconnected),
            ),
            cx,
        );
    });
    cx.run_until_parked();
    view.update(cx, |model, cx| model.step_onboarding(true, cx));
    view.read_with(cx, |model, _| assert!(model.client_access.restore_off));
    drain_work(&requests);
    view.update(cx, |model, cx| {
        model.connect_server(ServerId::local(), cx);
        connect_local(model, cx);
    });
    cx.run_until_parked();
    assert!(
        drain_work(&requests)
            .iter()
            .any(|work| matches!(work, Work::ReadRemoteAccess))
    );
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, Vec::new())), cx);
    });
    assert!(wrote_access(&requests, false));
    view.read_with(cx, |model, _| assert!(model.client_access.restore_off));
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(false, Vec::new())), cx);
    });
    view.read_with(cx, |model, _| assert!(!model.client_access.restore_off));
}

#[muxy_ui::test]
fn a_refused_turn_off_is_kept_and_retried_on_the_next_good_answer(cx: &mut TestAppContext) {
    let (view, cx, requests) = at_mobile(cx, access(false, Vec::new()));
    view.update(cx, AppModel::pair_phone_in_onboarding);
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, Vec::new())), cx);
        model.receive_pairing(Ok(offer()), cx);
    });
    drain_work(&requests);
    view.update(cx, |model, cx| model.step_onboarding(true, cx));
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, Vec::new())), cx);
    });
    assert!(wrote_access(&requests, false));
    view.update(cx, |model, cx| {
        model.receive_remote_access(
            Err(muxy_client::ClientError::Protocol("could not save".into())),
            cx,
        );
    });
    assert!(!wrote_access(&requests, false));
    view.read_with(cx, |model, _| assert!(model.client_access.restore_off));
    view.update(cx, |model, cx| {
        model.receive_remote_access(Ok(access(true, Vec::new())), cx);
    });
    assert!(wrote_access(&requests, false));
}

fn details_of_another_extension(name: &str) -> Result<ExtensionDetails, String> {
    details(&format!("not-{name}"))
}

#[muxy_ui::test]
fn an_answer_about_another_extension_is_not_installed(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    view.update(cx, |model, cx| {
        model.onboarding.fetch = details_of_another_extension;
        model.onboarding.download = stage;
        model.show_onboarding_step(Step::Extensions, cx);
    });
    pump_until(cx, |cx| {
        view.read_with(cx, |model, _| {
            model
                .onboarding
                .offers
                .iter()
                .all(|offer| matches!(offer.state, OfferState::Unavailable(_)))
        })
    });
    view.read_with(cx, |model, _| assert_eq!(model.offers_to_install(), 0));
}

#[muxy_ui::test]
fn a_failed_install_is_reported_after_closing_and_does_not_stop_the_next(cx: &mut TestAppContext) {
    let (view, cx) = at_extensions(cx, stage_all_but_files, &[]);
    view.update(cx, |model, cx| {
        model.install_offers(cx);
        model.finish_onboarding(cx);
    });
    pump_until(cx, |cx| settled(&view, cx));
    assert!(!enabled(&view, "files", cx));
    assert!(enabled(&view, "git", cx));
    view.read_with(cx, |model, _| {
        assert!(
            model
                .error
                .as_deref()
                .is_some_and(|error| error.contains("no network"))
        );
        assert!(model.notice.is_none());
    });
}

#[muxy_ui::test]
fn another_jobs_result_is_told_before_the_next_offer_starts(cx: &mut TestAppContext) {
    let (view, cx) = at_extensions(cx, stage, &["reader"]);
    view.update(cx, |model, cx| {
        assert!(model.update_all_extensions_with(
            |_| Err("offline".to_owned()),
            |_, _| Err("unused".to_owned()),
            cx,
        ));
        model.install_offers(cx);
    });
    pump_until(cx, |cx| settled(&view, cx));
    assert!(enabled(&view, "files", cx));
    view.read_with(cx, |model, _| {
        assert_eq!(model.error.as_deref(), Some("offline"));
    });
}
