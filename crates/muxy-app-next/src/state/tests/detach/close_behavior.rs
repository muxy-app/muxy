use super::*;
use muxy_app_core::settings::CloseBehavior::Detach;

#[test]
fn configured_close_detaches_a_whole_split_tab_or_only_the_shortcut_pane() {
    for whole in [true, false] {
        let (s, left, right) = split();
        let mut h = ready(s, &[42, 43]);
        h.desktop.model.settings.window.close_behavior = Detach;
        for (pane, channel, id) in [(left, 1, 42), (right, 2, 43)] {
            h.session(SessionCmd::Attach(pane, SIZE));
            h.local(attached(pane, session(id), channel, false));
        }
        h.take_work(LOCAL);
        if whole {
            h.tab(TabCmd::Close(h.current().tabs[0].id));
        } else {
            h.session(Close(right));
        }
        assert_eq!(h.saved().window().active_pane, (!whole).then_some(left));
        assert_eq!(h.current().tabs.is_empty(), whole);
        assert!(h.desktop.model.close_request.is_none());
        let channels = released(&mut h);
        assert!(channels.contains(&ChannelId(2)));
        assert_eq!(channels.contains(&ChannelId(1)), whole);
    }
}

#[test]
fn configured_detach_during_creation_preserves_late_sessions_and_releases_ownership() {
    for success in [true, false] {
        let (mut h, p) = new_tab();
        h.desktop.model.settings.window.close_behavior = Detach;
        h.tab(TabCmd::Close(h.current().tabs[0].id));
        assert!(h.desktop.model.pending[&p].detached);
        late(h, p, true, success);
    }
}
