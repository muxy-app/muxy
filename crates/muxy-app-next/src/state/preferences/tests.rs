#![allow(clippy::expect_used, reason = "Test fixtures")]

use super::bindings::{Control, Kind, binding, write};
use super::*;
use crate::test_support::{Harness, stub_boot};
use muxy_app_core::settings::{Settings, TerminalSettings};
use rune::{Env, Runtime};

fn server_doc() -> muxy_protocol::ServerSettingsDoc {
    muxy_protocol::ServerSettingsDoc {
        default_shell: None,
        history_budget_bytes: 0,
        shell_integration: true,
        resume_programs: Some(false),
        resume_allowlist: Some(vec![]),
    }
}

#[test]
fn catalog_controls_render_and_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    let mut h = Harness::new(stub_boot(AppState::bootstrap()?));
    h.desktop.model.local_settings.doc = Some(server_doc());
    let path = h.desktop.runner.state_path.clone();
    let mut rt = Runtime::new(
        h.desktop,
        |d: &Desktop, _| {
            let k = muxy_ui_next::theme::ColorScheme::default().kit(Metrics::new(1.));
            let id = d.model.preferences.search.text.as_str();
            d.model
                .field(catalog::setting(id).unwrap_or(&SETTINGS[0]), &k, &k)
                .key(format!("field-{id}"))
        },
        (950., 550.),
        Env::default(),
    );
    for s in SETTINGS {
        let id = s.id;
        rt.update(move |d, _| d.model.preferences.search = TextEdit::new(id));
        rt.frame(0.);
        let model = &rt.state.model;
        let server = model.server_control(id);
        let Control(kind, old, _) =
            server.unwrap_or_else(|| binding(id, &model.settings, &model.terminal));
        assert!(rt.find(id).is_some(), "missing control for {id}");
        if matches!(
            kind,
            Kind::Text | Kind::Slider(..) | Kind::Color | Kind::Font
        ) {
            assert!(
                rt.accessibility_tree()
                    .nodes
                    .iter()
                    .any(|(_, n)| { n.label().is_some_and(|label| label == translate(s.label)) }),
                "unnamed field {id}"
            );
        }
        let v = match kind {
            Kind::Toggle => (old != "true").to_string(),
            Kind::Select(opts) => opts
                .iter()
                .find(|p| p.0 != old && !p.0.is_empty())
                .expect("alternative")
                .0
                .to_string(),
            Kind::Picker => match id {
                "app-language" => "example:de",
                "extension-sidebar" => "example",
                _ if id.ends_with("-provider") => "codex",
                _ => "Custom",
            }
            .to_owned(),
            Kind::Font => "Mono Test".into(),
            Kind::Color => format!("#{:06x}", 12345),
            Kind::Slider(range, _) => {
                (((range.min + range.step) * 100.).round() / 100.).to_string()
            }
            Kind::Text => match id {
                "default-shell" if cfg!(windows) => r"C:\Windows\cmd.exe",
                "default-shell" => "/bin/sh",
                "font-feature" => "-liga",
                "browser-home-page" => "https://example.com/",
                "worktree-template" => "../{branch}",
                _ => "sample",
            }
            .into(),
            Kind::Custom | Kind::List => continue,
        };
        let model = &mut rt.state.model;
        if s.category == Category::LocalServer {
            let muxy_desktop_core::boot::Work::WriteServerSettings(doc) =
                model.local_settings.work(id, &v)?
            else {
                return Err(id.into());
            };
            model.local_settings.doc = Some(doc);
            assert_eq!(model.server_control(id).ok_or(id)?.1, v, "{id}");
            continue;
        }
        write(model, &path, id, &v)?;
        let (a, t) = *super::super::socket::load(&path)?;
        assert_eq!(binding(id, &a, &t).1, v, "{id}");
        rt.state.model.settings = a;
        rt.state.model.terminal = t;
    }
    Ok(())
}

#[test]
fn gpui_and_rune_read_each_others_files() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("settings.toml");
    let term = dir.path().join("terminal.toml");
    std::fs::write(&path, "[unknown]\nfield = true\n")?;
    let mut a = Settings::load(&path)?;
    a.window.default_size[0] = 910.;
    a.save_window(&path)?;
    let mut t = TerminalSettings::edit_native(&term, |t| t.set_preference("font-size", "17"))?;
    assert_eq!(*super::super::socket::load(&path)?, (a.clone(), t.clone()));
    let h = Harness::new(stub_boot(AppState::bootstrap()?));
    write(&h.desktop.model, &path, "height", "720")?;
    write(&h.desktop.model, &path, "copy-on-select", "true")?;
    a.window.default_size[1] = 720.;
    t.options.copy_on_select = Some(true);
    assert_eq!(a, Settings::load(&path)?);
    assert_eq!(t, TerminalSettings::load_native(&term)?);
    assert!(std::fs::read_to_string(path)?.contains("field = true"));
    Ok(())
}

#[test]
fn invalid_local_updates_do_not_stall_the_queue() -> Result<(), Box<dyn std::error::Error>> {
    use muxy_desktop_core::boot::{Update, Work};
    let mut h = Harness::new(stub_boot(AppState::bootstrap()?));
    let local = muxy_app_core::ServerId::local();
    h.reply(local, 1, Update::Connected(vec![]));
    for (id, v) in [
        ("server", ""),
        ("history-budget", "invalid"),
        ("shell-integration", "false"),
    ] {
        h.send(Msg::Preference(id, v.into()));
    }
    let doc = server_doc();
    h.reply(local, 1, Update::ServerSettings(Ok(doc)));
    let m = &h.desktop.model;
    assert!(m.preferences.errors.contains_key("history-budget"));
    assert!(m.local_settings.busy.is_some());
    assert!(
        h.take_work(local)
            .into_iter()
            .any(|(_, w)| matches!(w,Work::WriteServerSettings(v) if !v.shell_integration))
    );
    Ok(())
}

#[test]
fn about_only_changes_the_existing_search_and_recording_after_save()
-> Result<(), Box<dyn std::error::Error>> {
    let mut h = Harness::new(stub_boot(AppState::bootstrap()?));
    let open = || Msg::Command(Win::Main, crate::commands::ABOUT);
    h.send(open());
    let tab = h.desktop.model.state.settings_tab().ok_or("no tab")?;
    let f = &mut h.desktop.model.preferences;
    f.recording = "open_settings".into();
    f.search = TextEdit::new("width");
    h.fail_next_save();
    h.send(open());
    assert_eq!(h.desktop.model.preferences.search.text, "width");
    h.send(open());
    let m = &h.desktop.model;
    assert_eq!(m.state.settings_tab(), Some(tab));
    assert!(m.preferences.recording.is_empty() && m.preferences.search.text.is_empty());
    let mut h = h.into_headless((1200., 720.), Env::default());
    h.frame(std::time::Duration::ZERO);
    h.click(SEARCH);
    h.rt.paste("channel");
    h.frame(std::time::Duration::ZERO);
    assert!(
        h.rt.find("about-channel").is_some() && h.rt.find("settings-open-configuration").is_none()
    );
    Ok(())
}

#[test]
#[cfg(unix)]
fn the_installer_job_requires_explicit_confirmation() -> Result<(), Box<dyn std::error::Error>> {
    use crate::state::{messages::Answer, update};
    let mut h = Harness::new(stub_boot(AppState::bootstrap()?));
    let model = &mut h.desktop.model;
    let cmd = crate::commands::all()
        .find(|c| c.shortcut == Some(Id::InstallCommandLineTool))
        .ok_or("installer")?;
    let submitted = |effects: Effects| effects.iter().any(|e| matches!(e, Effect::Background(_)));
    for (answer, expected) in [(Answer::Cancel, false), (Answer::Confirm, true)] {
        assert!(!submitted(update(model, cmd.message(Win::Main))));
        assert!(model.windows[&Win::Main].tab_dialog.is_open());
        let id = model.windows[&Win::Main]
            .prompts
            .front()
            .ok_or("no confirmation")?
            .0;
        assert_eq!(
            submitted(update(model, Msg::Answer(Win::Main, id, answer))),
            expected
        );
        assert!(model.windows[&Win::Main].prompts.is_empty());
    }
    Ok(())
}

#[test]
fn enhance_flushes_the_unsaved_prompt_model() -> Result<(), Box<dyn std::error::Error>> {
    let mut h = Harness::new(stub_boot(AppState::bootstrap()?));
    let s = &mut h.desktop.model;
    s.windows.entry(Win::Main).or_default();
    s.preferences.dirty.insert("prompt-model");
    s.preferences
        .edits
        .insert("prompt-model", TextEdit::new("edited-model"));
    let command = crate::commands::all()
        .find(|c| c.shortcut == Some(Id::EnhancePrompt))
        .ok_or("command")?;
    s.composer_api(
        "composer.setDraft",
        &serde_json::json!({"text":"rewrite me"}),
        &mut Vec::new(),
    )?;
    s.installed_ai = vec![muxy_desktop_core::ai::provider("codex").ok_or("codex")?];
    h.send(command.message(Win::Main));
    let s = &h.desktop.model;
    let args = s.composer.submitted.as_ref().ok_or("provider request")?;
    assert!(args.iter().any(|a| a == "edited-model"));
    assert!(args.iter().any(|a| a.contains("rewrite me")));
    assert!(!s.preferences.dirty.contains("prompt-model"));
    Ok(())
}
