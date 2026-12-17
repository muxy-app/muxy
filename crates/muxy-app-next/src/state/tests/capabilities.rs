use super::*;
use crate::{
    commands,
    state::{projects::Prompt, quick, remotes},
};
use muxy_core::{
    capability::{Capability, Feature},
    shortcuts::ShortcutId as Id,
};

fn command(id: Id) -> Msg {
    commands::all()
        .find(|c| c.shortcut == Some(id))
        .expect("command")
        .message(Win::Main)
}

#[test]
fn unavailable_commands_explain_the_missing_backend_without_starting_work() {
    let mut h = ready(terminal().0, &[42]);
    h.desktop.model.settings.quick_terminal.enabled = true;
    let tabs = h.current().tabs.len();
    h.take_work(LOCAL);
    for (feature, msg) in [
        (Feature::QuickTerminal, quick::action("toggle")),
        (Feature::BrowserPanes, command(Id::NewBrowserTab)),
        (
            Feature::CommandLineTool,
            command(Id::InstallCommandLineTool),
        ),
        (
            Feature::SshRemotes,
            Msg::Remote(remotes::Action::Edit(None)),
        ),
    ] {
        h.desktop
            .model
            .capabilities
            .set(feature, Capability::Unsupported);
        h.send(msg);
        assert_eq!(
            h.desktop.model.problems.error.as_deref(),
            Some(feature.unsupported_reason().as_ref())
        );
    }
    let s = &mut h.desktop.model;
    s.capabilities
        .set(Feature::ExtensionWebviews, Capability::Unsupported);
    let mut effects = vec![];
    let result = s.open_extension_tab("viewer", "page", serde_json::Value::Null, &mut effects);
    assert_eq!(
        result,
        Err(Feature::ExtensionWebviews.unsupported_reason().into_owned())
    );
    assert!(effects.is_empty() && s.editor().is_none() && !s.browser_enabled());
    assert!(h.state().quick_terminal().is_none());
    assert_eq!(h.current().tabs.len(), tabs);
    assert!(h.take_work(LOCAL).is_empty());
}

#[test]
fn missing_native_shortcuts_report_the_reason() {
    let mut h = input::focused();
    for id in [Id::HideApp, Id::HideOthers] {
        let s = &mut h.rt.state.model;
        s.capabilities
            .set(Feature::AppHiding, Capability::Unsupported);
        s.problems.set_error(None);
        input::tap(&mut h, rune::Key::Command('h'), input::shortcut(id));
        assert_eq!(
            h.rt.state.model.problems.error.as_deref(),
            Some(Feature::AppHiding.unsupported_reason().as_ref())
        );
    }
}

#[test]
fn about_and_menu_share_update_availability_and_failure() {
    for cap in [
        Capability::Unsupported,
        Capability::Supported,
        Capability::Unavailable("not installed".into()),
    ] {
        for menu in [true, false] {
            let mut h = Harness::new(stub_boot(empty()));
            h.desktop
                .model
                .capabilities
                .set(Feature::Updates, cap.clone());
            h.send(Msg::Command(Win::Main, commands::ABOUT));
            let mut h = h.into_headless((1200., 720.), rune::Env::default());
            h.frame(Duration::ZERO);
            assert_eq!(
                h.rt.find("about-update").is_some(),
                cap != Capability::Unsupported
            );
            if let Capability::Unavailable(reason) = &cap {
                if menu {
                    h.post(command(Id::CheckForUpdates));
                    h.frame(Duration::ZERO);
                } else {
                    h.click("about-update");
                }
                assert!(
                    matches!(h.rt.state.model.windows[&Win::Main].prompts.front(), Some((_,Prompt::Settings(d,_))) if &d.message==reason)
                );
            } else {
                h.click("settings-search");
                h.rt.paste("version");
                h.frame(Duration::ZERO);
                assert!(
                    h.rt.find("about-version").is_some() && h.rt.find("about-update").is_none()
                );
            }
        }
    }
}

#[test]
fn editing_composer_preserves_unsupported_image_and_panel_settings()
-> Result<(), Box<dyn std::error::Error>> {
    use muxy_app_core::{composer::submission::ImageSubmissionStrategy, settings::Settings};
    let mut h = Harness::new(stub_boot(empty()));
    let path = h.profile.path().join("settings.toml");
    let s = &mut h.desktop.model;
    s.settings.composer.clear_after_sending = false;
    s.settings.composer.image_strategy = ImageSubmissionStrategy::Clipboard;
    s.settings.quick_terminal.enabled = true;
    s.settings.quick_terminal.width = 901;
    s.settings.save_composer(&path)?;
    s.settings.quick_terminal.save(&path)?;
    let imported = Settings::load(&path)?;
    for feature in [Feature::ClipboardImages, Feature::QuickTerminal] {
        s.capabilities.set(feature, Capability::Unsupported);
    }
    h.send(quick::action("toggle"));
    h.send(Msg::Preference("composer-clear-after", "true".into()));
    let saved = Settings::load(&path)?;
    assert!(saved.composer.clear_after_sending);
    assert_eq!(
        saved.composer.image_strategy,
        imported.composer.image_strategy
    );
    assert_eq!(saved.quick_terminal, imported.quick_terminal);
    assert_eq!(
        h.desktop.model.settings.quick_terminal,
        imported.quick_terminal
    );
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_shortcuts_and_preferences_explain_missing_features() {
    let caps = commands::backends();
    for f in [
        Feature::ExtensionScripts,
        Feature::ExtensionWebviews,
        Feature::QuickTerminal,
        Feature::ClipboardImages,
        Feature::CommandLineTool,
        Feature::Updates,
        Feature::AppHiding,
        Feature::BrowserPanes,
        Feature::SshRemotes,
    ] {
        assert_eq!(caps.unsupported(f), Some(f.unsupported_reason()));
    }
}
