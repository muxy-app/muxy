use rune::{Env, Key, Runtime, col};
use rune_kit::{Select, SelectOption, SelectState};

use super::*;
use crate::{DEFAULT_WINDOW_SIZE, OverlayStack, motion, theme::ColorScheme};

#[derive(Default)]
struct Form {
    select: SelectState,
    value: String,
}

fn runtime() -> Runtime<Form> {
    let (w, h) = DEFAULT_WINDOW_SIZE;
    let mut rt = Runtime::new(
        Form::default(),
        |s, cx| {
            let k = ColorScheme::default().kit(Metrics::new(1.0));
            let root = motion::root(col(), cx, false).w_full().h_full();
            let mut stack = OverlayStack::new(&k, cx);
            let options = [
                SelectOption::new("one", "Local"),
                SelectOption::new("two", "Offline").disabled(true),
                SelectOption::new("three", "Remote"),
            ];
            let select = Select::options("server", options)
                .current(Some("one"))
                .open_state(&s.select, |s: &mut Form| &mut s.select)
                .on_choose(|s: &mut Form, id, _| s.value = id.into());
            let root = root.child(stack.select(Field::new("Server"), select));
            stack.mount(root)
        },
        (w.into(), h.into()),
        Env::default(),
    );
    rt.set_tab_visits_controls(true);
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<Form>, keys: &[Key]) {
    for key in keys {
        rt.key(key.clone().into());
        rt.frame(0.0);
    }
}

#[test]
fn select_skips_disabled_and_returns_focus_after_cancel() {
    let mut rt = runtime();
    press(&mut rt, &[Key::Tab, Key::Enter, Key::Down, Key::Escape]);
    assert_eq!(rt.state.value, "");
    assert!(!rt.state.select.is_open());
    press(&mut rt, &[Key::Enter, Key::Down, Key::Enter]);
    assert_eq!(rt.state.value, "three");
    assert!(!rt.state.select.is_open());
}
