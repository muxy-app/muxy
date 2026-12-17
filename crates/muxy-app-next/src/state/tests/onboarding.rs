use super::{
    input::{shortcut, tap},
    *,
};
use crate::{
    state::onboarding::Step::{self, *},
    test_support::Headless,
};
use muxy_core::shortcuts::ShortcutId as Id;
use rune::{Env, Key, Mods};

fn window(show: bool) -> Headless {
    let mut fake = stub_boot(terminal().0);
    fake.boot.show_onboarding = show;
    fake.boot.settings.appearance.onboarding_completed = !show;
    let mut h = Harness::new(fake).into_headless((1000., 620.), Env::default());
    h.rt.window_focus(true);
    h.frame(Duration::ZERO);
    h
}
fn step(h: &Headless) -> Option<Step> {
    h.rt.state.model.tour.as_ref().map(|t| t.step)
}
fn click(h: &mut Headless, key: &str) {
    h.frame(Duration::from_secs(1));
    h.click(key);
    h.frame(Duration::ZERO);
}
#[test]
fn launch_skip_and_replay_preserve_the_active_terminal() {
    let mut h = window(true);
    let pane = active(&h.rt.state.model.state);
    assert_eq!(step(&h), Some(Welcome));
    h.rt.pointer_down(5., 40.);
    h.rt.pointer_up(5., 40.);
    tap(&mut h, Key::Command('t'), shortcut(Id::NewTab));
    assert_eq!(pane, active(&h.rt.state.model.state));
    click(&mut h, "onboarding-next");
    assert_eq!(step(&h), Some(Server));
    let path = h.rt.state.runner.state_path.with_file_name("settings.toml");
    let completed = || {
        muxy_app_core::settings::Appearance::load(&path)
            .expect("profile")
            .onboarding_completed
    };
    assert!(!completed());
    click(&mut h, "onboarding-skip");
    assert!(completed() && step(&h).is_none());
    assert_eq!(
        h.rt.state.model.windows[&Win::Main].focused_pane(),
        Some(pane)
    );
    let mut h = window(false);
    assert_eq!(step(&h), None);
    command_palette::run(&mut h, "onboarding");
    assert_eq!(step(&h), Some(Welcome));
    tap(&mut h, Key::Escape, Mods::NONE);
    tap(&mut h, Key::Command(','), shortcut(Id::OpenSettings));
    click(&mut h, "settings-welcome-tour");
    assert_eq!(step(&h), Some(Welcome));
    click(&mut h, "onboarding-dot-8");
    tap(&mut h, Key::Right, Mods::NONE);
    assert_eq!(step(&h), Some(Shortcuts));
    tap(&mut h, Key::Enter, Mods::NONE);
    assert_eq!(step(&h), None);
}
#[test]
fn closing_the_project_picker_restores_tour_keys() {
    let mut h = window(true);
    for key in [Key::Right, Key::Right, Key::Left, Key::Enter] {
        tap(&mut h, key, Mods::NONE);
    }
    assert_eq!(step(&h), Some(Projects));
    click(&mut h, "onboarding-add-project");
    assert!(h.rt.active_key_context().has_tag("Picker"));
    tap(&mut h, Key::Escape, Mods::NONE);
    assert!(h.rt.active_key_context().has_tag("Onboarding"));
    tap(&mut h, Key::Left, Mods::NONE);
    assert_eq!(step(&h), Some(Server));
}

#[test]
fn setup_only_enables_consented_offers_and_continues_after_failure() {
    use crate::state::{
        onboarding::{Action::*, offers::Reply},
        update,
    };
    let mut h = Harness::new(stub_boot(empty()));
    let registry = &mut h.desktop.model.extensions;
    for name in ["files", "git"] {
        let dir = registry.directory().join(name);
        std::fs::create_dir_all(&dir).expect("folder");
        let manifest = serde_json::json!({"name":name,"version":"2.0.0","muxy":{"permissions":["panels:write"]}});
        std::fs::write(dir.join("package.json"), manifest.to_string()).expect("fixture");
    }
    registry.reload();
    h.send(Msg::Tour(Open));
    h.send(Msg::Tour(Go(Extensions)));
    let s = &mut h.desktop.model;
    assert_eq!(s.extensions.active().count(), 0);
    update(s, Msg::Tour(Install));
    h.send(Msg::Tour(Finish));
    h.send(Msg::Offer(Reply::Installed(1, Ok(()))));
    assert_eq!(h.desktop.model.extensions.active().count(), 0);
    h.send(Msg::Offer(Reply::Installed(0, Err("failed".into()))));
    assert!(h.desktop.model.extensions.enabled("git").is_some());
    assert!(h.desktop.model.problems.error.is_some() && h.desktop.model.problems.notice.is_none());
    h.desktop
        .model
        .extensions
        .set_enabled("git", false)
        .expect("disable");
    h.send(Msg::Tour(Open));
    h.send(Msg::Tour(Go(Extensions)));
    h.send(Msg::Tour(Toggle(1)));
    h.send(Msg::Tour(Install));
    assert!(h.desktop.model.extensions.enabled("files").is_some());
    assert!(h.desktop.model.extensions.enabled("git").is_none());
}
