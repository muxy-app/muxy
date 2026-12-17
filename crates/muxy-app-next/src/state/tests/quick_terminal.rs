use super::*;
use crate::state::{messages::change, quick::action};
use muxy_core::capability::{Capability, Feature};

fn open() -> (Harness, PaneId) {
    let (state, main) = terminal();
    let mut h = ready(state, &[42]);
    h.desktop
        .model
        .capabilities
        .set(Feature::QuickTerminal, Capability::Supported);
    h.send(action("show"));
    assert_eq!(h.active(), main);
    let id = h.state().quick_terminal().expect("quick").id;
    assert!(h.desktop.model.visible_panes().contains(&id));
    h.send(Msg::Session(Win::Quick, viewport(id)));
    let home = h.state().pane_home(id).expect("home");
    assert!(
        sent!(h,Work::Attach{pane,session:None,directory,colors:Some(_),..} if pane==id && directory==home)
    );
    h.attached(LOCAL, id, session(701), true);
    (h, id)
}

#[test]
fn quick_terminal_pin_and_blur_reattach_the_original_session() {
    let (mut h, id) = open();
    let main = h.active();
    h.send(action("pin"));
    h.send(Msg::Window(Win::Quick, WindowCmd::Activate(false)));
    assert!(h.desktop.model.quick.visible);
    h.send(action("pin"));
    h.send(Msg::Window(Win::Quick, WindowCmd::Activate(false)));
    assert!(!h.desktop.model.quick.visible);
    assert!(!h.desktop.model.visible_panes().contains(&id));
    let work = h.take_work(LOCAL);
    assert!(work.iter().any(|(_, w)| matches!(w, Work::Detach(_))));
    assert!(!work.iter().any(|(_, w)| matches!(w, Work::Discard(..))));
    h.send(action("toggle"));
    assert!(sent!(h,Work::Attach{pane,session:Some(s),..} if pane==id && s==session(701)));
    assert_eq!(h.active(), main);
    h.send(change(|s, out| s.ended(LOCAL, session(701), out)));
    assert!(h.saved().quick_terminal().is_none());
    assert!(!h.desktop.model.quick.visible);
    assert!(!sent!(h, Work::Discard(..)));
}

#[test]
fn quick_terminal_close_checks_only_the_last_reference() {
    for shared in [true, false] {
        let (mut h, id) = open();
        h.desktop.model.settings.window.confirm_running_process = true;
        if shared {
            let active = h.active();
            bind(&mut h.desktop.model.state, active, 701);
        }
        h.send(action("close"));
        if shared {
            assert!(h.saved().quick_terminal().is_none());
            assert!(!sent!(h, Work::Discard(..) | Work::CheckClose { .. }));
        } else {
            let (check, s) = h.close_check();
            assert_eq!(s, session(701));
            h.local(Update::CloseChecked {
                check,
                session: s,
                result: Ok(Some(program())),
            });
            assert!(!h.desktop.model.windows[&Win::Quick].prompts.is_empty());
            assert_eq!(h.state().pane_session(id), Some((LOCAL, s)));
        }
    }
}

#[test]
fn quick_terminal_accessible_hide_keeps_the_live_session() {
    let (h, id) = open();
    let mut h = h.into_headless((800., 480.), rune::Env::new(true, 1.));
    h.rt.set_window_key(Some("quick"));
    h.rt.window_focus(true);
    for _ in 0..3 {
        h.frame(Duration::ZERO);
    }
    let tree = h.rt.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.author_id() == Some(format!("grid-{id}").as_str()))
    );
    h.click("quick-terminal-close");
    h.frame(Duration::ZERO);
    assert!(!h.rt.state.model.quick.visible);
    assert_eq!(
        h.rt.state.model.state.pane_session(id),
        Some((LOCAL, session(701)))
    );
}

#[test]
fn quick_terminal_progress_marks_hidden_completions_only() {
    let (mut h, id) = open();
    let progress = |completed| ClientEvent::Progress {
        session: session(701),
        progress: muxy_protocol::SessionProgress {
            completed,
            progress: None,
        },
    };
    h.event(LOCAL, progress(1));
    assert!(!h.runtime(id).completed);
    h.send(action("hide"));
    h.event(LOCAL, progress(2));
    h.send(Msg::Window(Win::Main, WindowCmd::Activate(true)));
    assert!(h.runtime(id).completed);
    h.send(action("show"));
    assert!(!h.runtime(id).completed);
}

#[cfg(target_os = "macos")]
#[test]
fn main_menu_close_targets_the_active_quick_panel_even_with_detach() {
    use muxy_core::shortcuts::ShortcutId;

    for shortcut in [ShortcutId::ClosePane, ShortcutId::CloseTab] {
        let (mut h, _) = open();
        let main = h.active();
        h.desktop.model.settings.window.close_behavior =
            muxy_app_core::settings::CloseBehavior::Detach;
        h.desktop.model.settings.window.confirm_running_process = true;
        h.send(Msg::Window(Win::Quick, WindowCmd::Activate(true)));
        let close = crate::commands::all()
            .find(|c| c.shortcut == Some(shortcut))
            .expect("close command");
        h.send(close.message(Win::Main));
        let (check, s) = h.close_check();
        assert_eq!(s, session(701));
        h.local(Update::CloseChecked {
            check,
            session: s,
            result: Ok(None),
        });
        assert!(h.saved().quick_terminal().is_none());
        assert_eq!(h.active(), main);
        assert!(sent!(h, Work::Discard(ended, _) if ended == session(701)));
    }
}
