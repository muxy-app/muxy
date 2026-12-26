use super::*;
use std::cell::Cell;
use std::time::Duration;

muxy_ui::actions!(sequence_tests, [Probe]);

type Typed = Rc<RefCell<Vec<Vec<u8>>>>;

fn sequence_pane(
    cx: &mut TestAppContext,
) -> (Rc<Cell<usize>>, &mut runtime::VisualTestContext, Typed) {
    let (pane, cx) = cx.add_window_view(|window, cx| {
        let pane = live_pane(cx);
        pane.focus.focus(window, cx);
        pane
    });
    let input = record(&pane, cx, input_bytes);
    let probes = Rc::new(Cell::new(0));
    let ran = probes.clone();
    cx.update(|_, cx| {
        muxy_ui::shortcuts::install(cx);
        cx.on_action(move |_: &Probe, _| ran.set(ran.get() + 1));
        let context = Some(crate::shortcuts::TERMINAL_PANE);
        muxy_ui::shortcuts::register(
            [
                muxy_ui::shortcuts::Binding::new("ctrl-b c", &Probe, context),
                muxy_ui::shortcuts::Binding::new("ctrl-b g c", &Probe, context),
                muxy_ui::shortcuts::Binding::new(
                    "ctrl-b ctrl-b",
                    &SendKey {
                        key: "ctrl-b".into(),
                    },
                    context,
                ),
            ],
            cx,
        );
    });
    (probes, cx, input)
}

#[muxy_ui::test]
fn a_prefix_sequence_runs_its_action_without_typing_into_the_terminal(cx: &mut TestAppContext) {
    let (probes, cx, input) = sequence_pane(cx);
    cx.simulate_keystrokes("ctrl-b c");
    assert_eq!(probes.get(), 1);
    assert_eq!(input.borrow().concat(), b"");
}

#[muxy_ui::test]
fn an_unmatched_second_key_sends_both_keys_to_the_terminal(cx: &mut TestAppContext) {
    let (probes, cx, input) = sequence_pane(cx);
    cx.simulate_keystrokes("ctrl-b x");
    assert_eq!(probes.get(), 0);
    assert_eq!(input.borrow().concat(), b"\x02x");
}

#[muxy_ui::test]
fn the_prefix_twice_passes_one_prefix_through(cx: &mut TestAppContext) {
    let (probes, cx, input) = sequence_pane(cx);
    cx.simulate_keystrokes("ctrl-b ctrl-b");
    assert_eq!(probes.get(), 0);
    assert_eq!(input.borrow().concat(), b"\x02");
}

#[muxy_ui::test]
fn escape_cancels_a_pending_sequence_without_reaching_the_terminal(cx: &mut TestAppContext) {
    let (probes, cx, input) = sequence_pane(cx);
    cx.simulate_keystrokes("ctrl-b escape");
    cx.simulate_keystrokes("c");
    assert_eq!(probes.get(), 0);
    assert_eq!(input.borrow().concat(), b"c");
}

#[muxy_ui::test]
fn an_unfinished_sequence_passes_the_prefix_through_after_the_pause(cx: &mut TestAppContext) {
    let (probes, cx, input) = sequence_pane(cx);
    cx.simulate_keystrokes("ctrl-b");
    assert_eq!(input.borrow().concat(), b"");
    cx.executor().advance_clock(Duration::from_millis(1100));
    cx.run_until_parked();
    assert_eq!(input.borrow().concat(), b"\x02");
    cx.simulate_keystrokes("c");
    assert_eq!(probes.get(), 0);
}

#[muxy_ui::test]
fn a_longer_unfinished_sequence_passes_every_typed_key_through(cx: &mut TestAppContext) {
    let (probes, cx, input) = sequence_pane(cx);
    cx.simulate_keystrokes("ctrl-b g");
    cx.executor().advance_clock(Duration::from_millis(1100));
    cx.run_until_parked();
    assert_eq!(input.borrow().concat(), b"\x02g");
    assert_eq!(probes.get(), 0);
}
