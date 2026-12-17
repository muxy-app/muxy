use super::super::{alerts::Event, messages::change};
use super::*;
use muxy_core::capability::Capability;
use muxy_protocol::{ActivityEvent, ActivityKind, ActivitySnapshot, AgentProvider};

#[test]
fn alerts_require_permission_and_live_unfocused_sessions_and_ignore_stale_clicks() {
    let (mut h, left, right) = attached_split();
    h.send(Msg::Window(Win::Main, WindowCmd::Activate(true)));
    let project = h.current().id;
    let snapshot = |id| {
        Update::Activity(Ok(ActivitySnapshot {
            revision: id,
            events: [42, 43, 99]
                .into_iter()
                .enumerate()
                .map(|(i, n)| ActivityEvent {
                    id: id + i as u64,
                    session: session(n),
                    project,
                    provider: AgentProvider::Codex,
                    kind: ActivityKind::Completed,
                    timestamp: 0,
                    read: false,
                })
                .collect(),
            ..ActivitySnapshot::default()
        }))
    };
    let event = |value| change(move |s, out| s.alert_event(value, out));
    h.local(snapshot(1));
    h.send(event(Event::Capability(Capability::Unavailable(
        "denied".into(),
    ))));
    h.local(snapshot(4));
    assert!(!sent!(h, Work::ClaimActivity(_)));
    h.send(event(Event::Capability(Capability::Supported)));
    h.local(snapshot(7));
    assert!(sent!(h,Work::ClaimActivity(ids) if ids==[7]));
    h.local(Update::ActivityClaimed(Ok(vec![4, 7, 8, 9])));
    assert_eq!(
        h.desktop.model.alerts.shown,
        std::collections::HashSet::from([(LOCAL, 7)])
    );
    for id in ["4", "9", "extension:x:1"] {
        h.send(event(Event::Opened(id.into())));
        assert_eq!(h.active(), right);
    }
    h.send(event(Event::Opened("7".into())));
    assert_eq!(h.active(), left);
    h.local(Update::ActivityAcknowledged {
        ids: vec![7],
        result: Ok(()),
    });
    assert!(h.desktop.model.alerts.shown.is_empty());
}

#[cfg(not(windows))]
#[test]
fn notification_permission_recovers_after_denial() {
    use rune_notify::Permission;
    let (send, recv) = async_channel::unbounded();
    for p in [
        Permission::Denied,
        Permission::Unavailable,
        Permission::Allowed,
    ] {
        super::super::alerts::permission(&send, p);
        let Event::Capability(cap) = recv.try_recv().expect("availability") else {
            panic!("permission event")
        };
        assert_eq!(cap.is_supported(), p == Permission::Allowed);
    }
}
