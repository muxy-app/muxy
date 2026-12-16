use super::*;
mod close_behavior;

fn released(h: &mut Harness) -> Vec<ChannelId> {
    let s = h.saved();
    assert_eq!(s.pending_discards(LOCAL), []);
    assert_eq!(s.pending_cancellations(LOCAL), []);
    let mut channels = vec![];
    let mut refreshed = false;
    for w in h.sent(LOCAL) {
        assert!(!matches!(
            w,
            Work::Discard(..) | Work::CancelCreation(_) | Work::CheckClose { .. } | Work::EndAll(_)
        ));
        match w {
            Work::Detach(channel) => channels.push(channel),
            Work::References(ids) => refreshed = ids == s.session_references(LOCAL),
            _ => {}
        }
    }
    assert!(refreshed);
    channels
}

fn late(mut h: Harness, p: PaneId, created: bool, success: bool) {
    h.take_work(LOCAL);
    if success {
        h.attached(LOCAL, p, session(42), created);
    } else {
        h.failed(p, created, Some(session(42)), ErrorCode::BadPath);
    }
    assert!(!h.desktop.model.pending.contains_key(&p));
    assert_eq!(h.current().tabs, []);
    assert_eq!(released(&mut h), success.then_some(ChannelId(1)).as_slice());
}

#[test]
fn late_attachment_replies_after_detach_never_discard_the_existing_session() {
    for success in [true, false] {
        let (s, p) = terminal();
        let mut h = ready(s, &[42]);
        h.session(SessionCmd::Attach(p, SIZE));
        h.session(SessionCmd::Detach(p));
        late(h, p, false, success);
    }
}
