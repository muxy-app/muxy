use std::time::Duration;

use muxy_app_core::{AppError, AppState, ServerId, WindowBounds};
use muxy_client::ClientEvent;
use muxy_desktop_core::boot::{Update, Work};
use muxy_protocol::{CatalogPage, ServerIdentity, ServerPath};

use crate::state::messages::{Msg, WindowCmd};
use crate::state::timers::{TimerKey, Timers};
use crate::state::window::Win;
use crate::test_support::{Harness, stub_boot};

#[test]
fn cancelled_and_replaced_tickets_cannot_fire_after_poll_collects_them() {
    let mut timers = Timers::default();
    let now = Duration::from_secs(2);
    timers.set(TimerKey::Diagnostics, Some(now));
    timers.set(TimerKey::Save, Some(now));
    let due = timers.due(now);
    let (first, second) = (due[0], due[1]);
    assert_eq!(first.0, TimerKey::Diagnostics);
    timers.set(first.0, None);
    timers.set(second.0, Some(now));
    assert!(!timers.take(first.0, first.1));
    assert!(!timers.take(second.0, second.1));
    let remaining = timers.due(now);
    assert_eq!(remaining.len(), 1);
    assert!(timers.take(TimerKey::Save, remaining[0].1));
    assert!(timers.due(now).is_empty());
}

fn resize(width: f64) -> Msg {
    let bounds = WindowBounds {
        x: 0.0,
        y: 0.0,
        width,
        height: 500.0,
    };
    Msg::Window(Win::Main, WindowCmd::Bounds(bounds))
}

#[test]
fn bounds_save_only_after_two_hundred_quiet_milliseconds() -> Result<(), AppError> {
    let mut h = Harness::new(stub_boot(AppState::bootstrap()?));
    h.send(resize(720.0));
    h.advance(Duration::from_millis(150));
    h.send(resize(960.0));
    h.advance(Duration::from_millis(199));
    assert!(h.reload()?.window().bounds.is_none());
    h.advance(Duration::from_millis(1));
    assert_eq!(h.reload()?.window().bounds.map(|b| b.width), Some(960.0));
    Ok(())
}

#[test]
fn failed_catalog_save_supersedes_debounce_without_adopting_the_candidate() -> Result<(), AppError>
{
    let mut h = Harness::new(stub_boot(AppState::bootstrap()?));
    let local = ServerId::local();
    h.reply(local, 1, Update::Connected(vec![]));
    assert!(matches!(
        h.take_work(local).as_slice(),
        [(1, Work::ReadActivity), (1, Work::References(references)), (1, Work::ReadCatalog)] if references.is_empty()
    ));
    let page = CatalogPage {
        server: ServerIdentity::from_u128(1),
        home_directory: ServerPath::from(h.profile.path()),
        revision: 1,
        projects: vec![],
        next: None,
    };
    h.send(resize(900.0));
    h.fail_next_save();
    h.reply(local, 1, Update::Catalog(Ok(page.clone())));
    h.advance(Duration::from_secs(1));
    assert!(h.desktop.model.problems.error.is_some());
    assert!(h.desktop.model.state.server_identity(local).is_none());
    assert!(!h.desktop.model.servers[&local].catalog.identified);
    assert!(h.reload()?.window().bounds.is_none());
    h.reply(
        local,
        1,
        Update::Event(ClientEvent::CatalogChanged { revision: 1 }),
    );
    assert!(matches!(
        h.take_work(local).as_slice(),
        [(1, Work::ReadCatalog)]
    ));
    h.reply(local, 1, Update::Catalog(Ok(page)));
    assert!(h.desktop.model.servers[&local].catalog.identified);
    assert_eq!(h.reload()?, h.desktop.model.state);
    Ok(())
}

#[test]
fn replacing_a_notice_restarts_only_its_deadline_and_dismissal_is_message_specific() {
    use muxy_ui_next::Status;
    let mut h = super::input::focused();
    let problems = &mut h.rt.state.model.problems;
    problems.configure(Some("bad settings".into()));
    problems.set_error(Some("could not save\ndisk full".into()));
    problems.notice = Some(("first".into(), None));
    h.frame(Duration::ZERO);
    let toast = |h: &crate::test_support::Headless, key| {
        h.rt.state
            .model
            .problems
            .toasts
            .get(key)
            .map(|t| (t.status, t.message.clone()))
    };
    assert_eq!(
        toast(&h, "problem"),
        Some((Status::Danger, "disk full".into()))
    );
    h.frame(Duration::from_secs(2));
    h.rt.state.model.problems.notice = Some(("second".into(), None));
    h.post(Msg::DismissProblem);
    h.frame(Duration::ZERO);
    h.frame(Duration::from_secs(2));
    assert!(matches!(toast(&h, "problem"), Some((Status::Warning, _))));
    assert!(toast(&h, "notice").is_some());
    h.post(Msg::DismissProblem);
    h.frame(Duration::from_secs(2));
    assert!(toast(&h, "notice").is_none());
    let p = &mut h.rt.state.model.problems;
    p.configure(Some("bad settings".into()));
    p.set_error(Some("could not save\ndisk full".into()));
    assert!(p.problem().is_none());
    p.configure(Some("invalid key".into()));
    assert!(p.problem().is_some());
}
