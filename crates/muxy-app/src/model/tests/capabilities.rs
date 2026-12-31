use super::*;
use crate::model::preferences::{Change, ComposerToggle};
use muxy_app_core::composer::submission::ImageSubmissionStrategy;
use muxy_app_core::settings::Settings;
use muxy_app_core::webview::WebviewDescriptor;
use muxy_core::capability::{Capability, Feature};
use muxy_core::shortcuts::ShortcutId;

fn without(model: &mut AppModel, features: &[Feature]) {
    for feature in features {
        model.capabilities.set(*feature, Capability::Unsupported);
    }
}

fn reason(feature: Feature) -> String {
    feature.unsupported_reason().into_owned()
}

#[test]
fn a_cached_webkit_failure_is_translated_when_the_app_receives_it() {
    use std::collections::HashMap;
    use std::sync::Arc;

    use crate::model::capabilities::{from_ui, service_error};
    use muxy_core::l10n::{Language, PluralCategory, set_language};
    use muxy_ui::ServiceError;
    use muxy_ui::webview::Failure;

    let detail = "libwebkit2gtk-4.1.so: missing symbol";
    let failure = ServiceError::Unavailable(Failure::MissingWebKit(detail.into()));
    let english = service_error(Feature::BrowserPanes, failure.clone());
    let key = english.replace(detail, "%@");
    set_language(Some(Arc::new(Language::new(
        HashMap::from([(key, "WebKit indisponible (%@)".into())]),
        HashMap::new(),
        |_| PluralCategory::Other,
    ))));
    let probe = from_ui(Err(failure.clone()));
    let browser = service_error(Feature::BrowserPanes, failure);
    set_language(None);

    assert_ne!(browser, english);
    assert!(browser.contains(detail));
    assert_eq!(probe, Capability::Unavailable(browser));
}

#[muxy_ui::test]
fn about_shows_build_details_and_only_offers_updates_with_a_backend(cx: &mut TestAppContext) {
    use crate::views::settings::Category;

    assert_eq!(Category::ALL.last(), Some(&Category::About));
    for capability in [
        Capability::Supported,
        Capability::Unsupported,
        Capability::Unavailable("Updates need an installed release".into()),
    ] {
        let (boot, _requests) = stub_boot(state_with_project());
        let (model, cx) = preferences::settings_tab(boot, cx);
        let has_backend = capability != Capability::Unsupported;
        model.update(cx, |model, cx| {
            model.capabilities.set(Feature::Updates, capability);
            model.sync_preferences(cx);
        });
        click(cx, "settings-category-About");
        for selector in [
            "settings-about-name",
            "settings-about-version",
            "settings-about-channel",
        ] {
            assert!(cx.debug_bounds(selector).is_some(), "{selector}");
        }
        assert_eq!(
            cx.debug_bounds("settings-about-check-for-updates")
                .is_some(),
            has_backend,
        );
    }
}

#[muxy_ui::test]
fn about_version_is_searchable(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (_model, cx) = preferences::settings_tab(boot, cx);
    click(cx, "settings-search");
    cx.simulate_input("version");
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-about-version").is_some());
    assert!(cx.debug_bounds("settings-about-name").is_none());
    assert!(
        cx.debug_bounds("settings-about-check-for-updates")
            .is_none()
    );
}

#[muxy_ui::test]
fn about_checks_for_updates_like_the_menu_action(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (model, cx) = preferences::settings_tab(boot, cx);
    model.update(cx, |model, cx| {
        model.capabilities.set(
            Feature::Updates,
            Capability::Unavailable("Updates need an installed release".into()),
        );
        model.sync_preferences(cx);
    });
    click(cx, "settings-category-About");
    click(cx, "settings-about-check-for-updates");
    let prompt = cx.pending_prompt().expect("manual update result");
    assert_eq!(prompt.1, "Updates need an installed release");
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();
    cx.dispatch_action(crate::views::workspace::CheckForUpdates);
    cx.run_until_parked();
    assert_eq!(cx.pending_prompt(), Some(prompt));
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();
}

#[muxy_ui::test]
fn commands_without_a_backend_report_why_and_start_nothing(cx: &mut TestAppContext) {
    let (mut boot, requests) = stub_boot(state_with_project());
    boot.settings.quick_terminal.enabled = true;
    let (view, cx) = launch(boot, cx);
    view.update_in(cx, |model, _, cx| {
        model.new_tab(cx);
        without(
            model,
            &[
                Feature::QuickTerminal,
                Feature::CommandLineTool,
                Feature::ExtensionWebviews,
            ],
        );
        let tabs = first_project(&model.state).tabs.len();
        let _ = requests.try_iter().count();

        model.toggle_quick_terminal(cx);
        assert!(model.quick.panel.is_none());
        assert!(!model.quick.visible);
        assert!(model.state.quick_terminal().is_none());
        assert_eq!(model.error, Some(reason(Feature::QuickTerminal)));

        model.install_command_line(cx);
        assert_eq!(model.error, Some(reason(Feature::CommandLineTool)));

        assert_eq!(
            model
                .open_webview_tab(
                    WebviewDescriptor {
                        owner: "viewer".into(),
                        kind: "page".into(),
                        data: serde_json::Value::Null,
                    },
                    false,
                    cx,
                )
                .err(),
            Some(reason(Feature::ExtensionWebviews))
        );
        assert_eq!(first_project(&model.state).tabs.len(), tabs);
        assert_eq!(requests.try_iter().count(), 0);
    });
}

#[muxy_ui::test]
fn browser_tabs_and_remote_servers_without_a_backend_report_why(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        without(model, &[Feature::BrowserPanes, Feature::SshRemotes]);
        let tabs = first_project(&model.state).tabs.len();
        model.new_browser_tab(cx);
        assert_eq!(model.error, Some(reason(Feature::BrowserPanes)));
        assert_eq!(first_project(&model.state).tabs.len(), tabs);
        assert!(!model.browser_enabled(), "browser commands are hidden");
        let form = ServerFields {
            name: "box".into(),
            host: "box.local".into(),
            ..Default::default()
        };
        assert_eq!(
            model.save_remote_server(None, &form, cx),
            Err(reason(Feature::SshRemotes).into())
        );
        assert_eq!(model.settings.servers, []);
    });
}

#[cfg(windows)]
#[test]
fn windows_reports_why_each_missing_feature_is_unavailable() {
    let backends = crate::model::capabilities::backends();
    for feature in [
        Feature::QuickTerminal,
        Feature::ClipboardImages,
        Feature::CommandLineTool,
        Feature::Updates,
        Feature::AppHiding,
        Feature::BrowserPanes,
        Feature::SshRemotes,
    ] {
        assert_eq!(
            backends.unsupported(feature),
            Some(feature.unsupported_reason())
        );
    }
    assert!(backends.has_backend(Feature::Notifications));
}

#[muxy_ui::test]
fn shortcuts_for_features_without_a_backend_report_why(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        model.new_tab(cx);
        without(model, &[Feature::AppHiding]);
    });
    for (shortcut, feature) in [
        (ShortcutId::HideApp, Feature::AppHiding),
        (ShortcutId::HideOthers, Feature::AppHiding),
    ] {
        view.update(cx, |model, _| model.error = None);
        cx.simulate_keystrokes(shortcut.definition().keys[0]);
        view.update(cx, |model, _| {
            assert_eq!(model.error, Some(reason(feature)));
        });
    }
    view.update(cx, |model, _| {
        without(model, &[Feature::SshRemotes]);
        model.error = None;
    });
    cx.dispatch_action(crate::views::workspace::ShowServersPopover);
    view.read_with(cx, |model, _| {
        assert_eq!(model.error, Some(reason(Feature::SshRemotes)));
        assert!(model.overlay.is_none());
    });
}

#[muxy_ui::test]
fn preferences_for_features_without_a_backend_survive_use_and_edits(cx: &mut TestAppContext) {
    let (mut boot, _requests) = stub_boot(state_with_project());
    let path = boot.state_path.with_file_name("settings.toml");
    boot.settings.composer.image_strategy = ImageSubmissionStrategy::Clipboard;
    boot.settings.quick_terminal.enabled = true;
    boot.settings.quick_terminal.width = 901;
    std::fs::create_dir_all(path.parent().expect("profile")).expect("profile");
    boot.settings.save_composer(&path).expect("composer");
    boot.settings
        .quick_terminal
        .save(&path)
        .expect("quick terminal");
    let imported = Settings::load(&path).expect("imported settings");
    let (view, cx) = launch(boot, cx);
    view.update_in(cx, |model, _, cx| {
        without(model, &[Feature::ClipboardImages, Feature::QuickTerminal]);
        model.toggle_quick_terminal(cx);
        model.change_preference(Change::Composer(ComposerToggle::ClearAfter, true), cx);

        let saved = Settings::load(&path).expect("saved settings");
        assert!(saved.composer.clear_after_sending);
        assert_eq!(
            saved.composer.image_strategy,
            ImageSubmissionStrategy::Clipboard
        );
        assert_eq!(saved.quick_terminal, imported.quick_terminal);
        assert_eq!(model.settings.quick_terminal, imported.quick_terminal);
    });
}
