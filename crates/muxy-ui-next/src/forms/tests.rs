use rune::{Env, Key, Runtime, col};
use rune_kit::{Combobox, ComboboxOption, ComboboxState, Select, SelectOption, SelectState};

use super::*;
use crate::{DEFAULT_WINDOW_SIZE, OverlayStack, motion, theme::ColorScheme};

#[derive(Default)]
struct Form {
    select: SelectState,
    combo: ComboboxState,
    value: String,
    steps: Vec<f64>,
    number: NumberFieldState,
    recorder: ShortcutRecorder,
}

fn runtime() -> Runtime<Form> {
    let (w, h) = DEFAULT_WINDOW_SIZE;
    let mut rt = Runtime::new(
        Form {
            number: NumberFieldState::new(Some(3.0)),
            ..Form::default()
        },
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
            let fonts = ["Mono", "Sans", "Mono Light"].map(|v| ComboboxOption::new(v, v));
            let combo = Combobox::new("font", &s.combo, &fonts, |s: &mut Form| &mut s.combo)
                .on_choose(|s, id, _| s.value = id.into());
            let root = root.child(stack.combobox(Field::new("Font"), combo));
            let range = NumberRange {
                min: 3.0,
                max: 26.0,
                step: 10.0,
            };
            let root = root.child(range.slider_field(
                &k,
                "width",
                "Width",
                &s.number,
                |s: &mut Form| &mut s.number,
                |s: &mut Form, v, done, _| {
                    if done {
                        s.steps.push(v);
                    }
                },
            ));
            let recorder = s.recorder.build(
                &k,
                "binding",
                Field::new("Shortcut"),
                Some(&s.value),
                |s: &mut Form| &mut s.recorder,
                |s, v, _| s.value = v,
            );
            stack.mount(root.child(recorder))
        },
        (w.into(), h.into()),
        Env::default(),
    );
    rt.set_full_keyboard_access(false);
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

#[test]
fn combobox_confirms_the_filtered_row() {
    let mut rt = runtime();
    press(&mut rt, &[Key::Tab, Key::Tab, Key::Text(" ".into())]);
    rt.paste("mono");
    rt.frame(0.0);
    press(&mut rt, &[Key::Down, Key::Enter]);
    assert_eq!(rt.state.value, "Mono Light");
    assert!(!rt.state.combo.is_open());
}

#[test]
fn slider_commits_steps_from_minimum_and_reaches_unaligned_maximum() -> Result<(), &'static str> {
    let mut rt = runtime();
    rt.update(|_, tx| tx.focus("width", true));
    rt.frame(0.0);
    press(&mut rt, &[Key::Right, Key::End, Key::Home]);
    let ([x, y, w, h], _) = rt.presented("width").ok_or("missing slider")?;
    rt.pointer_down(x + w * 0.4, y + h / 2.0);
    rt.frame(0.0);
    rt.pointer_move(x + w * 0.7, y + h / 2.0);
    rt.frame(0.0);
    assert_eq!(rt.state.number.value(), Some(23.0));
    rt.pointer_up(x + w * 0.7, y + h / 2.0);
    rt.frame(0.0);
    assert_eq!(rt.state.steps, [13.0, 26.0, 3.0, 23.0]);
    Ok(())
}

#[test]
fn number_field_clamps_steps_and_reverts_unparseable_input() {
    let mut rt = runtime();
    rt.focus_by_role("spinbutton", "Width");
    rt.frame(0.0);
    rt.paste("99");
    press(&mut rt, &[Key::Enter]);
    assert_eq!(rt.state.number.value(), Some(26.0));
    press(&mut rt, &[Key::Down]);
    assert_eq!(rt.state.number.value(), Some(16.0));
    rt.paste("abc");
    rt.frame(0.0);
    assert!(rt.state.number.is_invalid());
    press(&mut rt, &[Key::Enter]);
    assert_eq!(rt.state.number.value(), Some(16.0));
    assert!(!rt.state.number.is_invalid());
    assert_eq!(rt.state.steps, [26.0, 16.0]);
    for (text, expected) in [("-9", 3.0), ("17", 17.0)] {
        rt.focus_by_role("slider", "Width");
        rt.frame(0.0);
        press(&mut rt, &[Key::Tab]);
        rt.paste(text);
        rt.frame(0.0);
        press(&mut rt, &[Key::Enter]);
        assert_eq!(rt.state.number.value(), Some(expected));
        assert_eq!(rt.state.steps.last(), Some(&expected));
    }
}

#[test]
fn recorder_waits_for_a_key_and_escape_preserves_the_chord() {
    use rune::{Mods, PhysicalKeyCode as Code};
    let mut rt = runtime();
    let send = |rt: &mut Runtime<Form>, key, mods| {
        rt.physical_input(PhysicalInput::Key {
            key,
            mods,
            pressed: true,
            repeat: false,
            text: None,
            consumed_mods: Mods::default(),
        });
        rt.frame(0.0);
    };
    rt.click("binding");
    let mods = Mods {
        logo: true,
        ctrl: true,
        shift: true,
        ..Mods::default()
    };
    send(&mut rt, Code::ControlLeft, mods);
    assert_eq!(rt.state.value, "");
    assert!(rt.state.recorder.recording());
    send(&mut rt, Code::BracketLeft, mods);
    assert_eq!(rt.state.value, "cmd-ctrl-shift-[");
    assert!(!rt.state.recorder.recording());
    press(&mut rt, &[Key::Enter]);
    assert!(rt.state.recorder.recording());
    send(&mut rt, Code::Escape, Mods::default());
    assert_eq!(rt.state.value, "cmd-ctrl-shift-[");
    assert!(!rt.state.recorder.recording());
}
