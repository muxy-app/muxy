use super::*;
use crate::state::messages::change;
use muxy_core::shortcuts::ShortcutId as Id;
use rune::Key;
use serde_json::{Value, json};
fn api(h: &mut Harness, verb: &'static str, data: Value) {
    h.send(change(move |s, out| {
        s.composer_api(verb, &data, out).expect("composer command");
    }));
}
fn draft(h: &mut Harness) -> Value {
    h.desktop
        .model
        .composer_api("composer.getDraft", &Value::Null, &mut vec![])
        .expect("draft")
}
fn delivery(
    h: &mut Harness,
) -> (
    ChannelId,
    Vec<u8>,
    async_channel::Sender<Result<(), String>>,
) {
    h.sent(LOCAL)
        .find_map(|work| {
            if let Work::WriteInput {
                channel,
                bytes,
                completion,
            } = work
            {
                Some((channel, bytes, completion))
            } else {
                None
            }
        })
        .expect("delivery")
}
#[test]
fn composer_broadcast_waits_for_confirmations_and_preserves_partial_failure_and_edits() {
    let (mut h, _, _) = attached_split();
    h.desktop.model.settings.composer.broadcast = true;
    h.desktop.model.settings.composer.clear_after_sending = true;
    api(&mut h, "composer.setDraft", json!({"text":"first"}));
    api(&mut h, "composer.submit", Value::Null);
    let (one, _, ack) = delivery(&mut h);
    ack.try_send(Ok(())).expect("first");
    h.advance(Duration::from_secs(1));
    let (two, _, ack) = delivery(&mut h);
    assert_ne!(one, two);
    ack.try_send(Err("closed".into())).expect("second");
    h.advance(Duration::from_secs(1));
    assert_eq!(draft(&mut h), "first");
    h.desktop.model.settings.composer.broadcast = false;
    for edit in [true, false] {
        api(&mut h, "composer.insert", Value::Null);
        let (channel, bytes, ack) = delivery(&mut h);
        assert_eq!(channel, ChannelId(2));
        assert!(!bytes.ends_with(b"\r"));
        if edit {
            api(&mut h, "composer.setDraft", json!({"text":"second"}));
        }
        ack.try_send(Ok(())).expect("sent");
        h.advance(Duration::from_secs(1));
        assert_eq!(draft(&mut h), if edit { "second" } else { "" });
    }
}
#[test]
fn composer_keyboard_owns_the_draft_until_escape() {
    let (h, _, right) = attached_split();
    let mut h = splits::window(h);
    splits::key(&mut h, Id::ToggleComposer, Key::Command('i'));
    h.rt.paste("echo composed");
    h.frame(Duration::ZERO);
    splits::key(&mut h, Id::ComposerSubmit, Key::Enter);
    let sent = h.requests.borrow()[&LOCAL]
        .try_iter()
        .find_map(|(_, work)| match work {
            Work::WriteInput { channel, bytes, .. } => Some((channel, bytes)),
            _ => None,
        });
    let (channel, bytes) = sent.expect("sent");
    assert_eq!(channel, ChannelId(2));
    assert!(bytes.windows(13).any(|w| w == b"echo composed") && bytes.ends_with(b"\r"));
    splits::key(&mut h, Id::ComposerClose, Key::Escape);
    assert!(!h.rt.state.model.composer.open());
    h.rt.update(move |_, tx| assert_eq!(tx.focused(), Some(format!("pane-{right}").as_str())));
}

#[test]
fn composer_zoom_leaves_the_active_terminal_unchanged() {
    let (h, _, right) = attached_split();
    let mut h = splits::window(h);
    let terminal = h.rt.state.model.font_size(right);
    let composer = h.rt.state.model.settings.composer.font_size;
    splits::key(&mut h, Id::ToggleComposer, Key::Command('i'));
    splits::key(&mut h, Id::DecreaseFontSize, Key::Command('-'));
    assert!(h.rt.state.model.settings.composer.font_size < composer);
    assert_eq!(
        h.rt.state.model.font_size(right).to_bits(),
        terminal.to_bits()
    );
}

#[test]
fn composer_preview_survives_reopen_but_does_not_replace_later_edits() {
    let (mut h, _, _) = attached_split();
    h.desktop.model.exercise_rewrites(&mut vec![]);
}

#[test]
fn composer_checks_every_broadcast_target_before_writing_and_deduplicates_sessions() {
    let (mut h, left, right) = attached_split();
    h.desktop.model.settings.composer.broadcast = true;
    api(&mut h, "composer.setDraft", json!({"text":"once"}));
    let detached = h.desktop.model.pane_runtime.remove(&right).expect("right");
    let result = h
        .desktop
        .model
        .composer_api("composer.submit", &Value::Null, &mut vec![]);
    assert!(result.is_err());
    assert!(!sent!(h, Work::WriteInput { .. }));
    assert_eq!(draft(&mut h), "once");
    h.desktop.model.pane_runtime.insert(right, detached);
    bind(&mut h.desktop.model.state, right, 42);
    assert_eq!(h.state().pane_session(left), h.state().pane_session(right));
    api(&mut h, "composer.submit", Value::Null);
    let (_, _, ack) = delivery(&mut h);
    ack.try_send(Ok(())).expect("sent");
    h.advance(Duration::from_secs(1));
    assert!(!sent!(h, Work::WriteInput { .. }));
}

#[test]
fn composer_float_preserves_the_draft_and_blocks_workspace_clicks_until_dismissed() {
    let (h, _, right) = attached_split();
    let mut h = splits::window(h);
    splits::key(&mut h, Id::ToggleComposer, Key::Command('i'));
    h.rt.paste("echo draft");
    h.frame(Duration::ZERO);
    h.click("composer-broadcast");
    h.frame(Duration::ZERO);
    assert!(h.rt.state.model.settings.composer.broadcast);
    h.click("composer-floating");
    h.frame(Duration::from_millis(350));
    h.rt.pointer_down(110., 110.);
    h.rt.pointer_up(110., 110.);
    h.frame(Duration::ZERO);
    assert!(!h.rt.state.model.composer.open());
    assert_eq!(h.rt.state.model.active(Win::Main), Some(right));
    splits::key(&mut h, Id::ToggleComposer, Key::Command('i'));
    let draft =
        h.rt.state
            .model
            .composer_api("composer.getDraft", &Value::Null, &mut vec![])
            .expect("draft");
    assert_eq!(draft, "echo draft");
}
