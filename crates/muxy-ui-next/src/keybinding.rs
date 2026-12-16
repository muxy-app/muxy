use rune::El;
use rune_kit::{Keybind, Kit};

use crate::theme::Metrics;

pub fn keybinding(k: &Kit, chord: &str) -> El {
    let caps = key_caps(chord, cfg!(target_os = "macos"));
    Keybind::new(&caps)
        .keep_case()
        .build(k)
        .gap(k.ext::<Metrics>().space_2())
}

pub(crate) fn key_caps(chord: &str, mac: bool) -> Vec<String> {
    let mut held = [false; 5];
    let mut key = chord;
    while key != "-"
        && let Some((modifier, tail)) = key.split_once('-')
    {
        let index = match modifier.to_ascii_lowercase().as_str() {
            "ctrl" => 0,
            "alt" => 1,
            "shift" => 2,
            "cmd" | "super" | "win" => 3,
            "fn" => 4,
            _ => return vec![chord.to_owned()],
        };
        held[index] = true;
        key = tail;
    }
    held[2] |= key.len() == 1 && key.starts_with(|c: char| c.is_ascii_uppercase());
    let names = if mac {
        ["⌃", "⌥", "⇧", "⌘", "Fn"]
    } else {
        ["Ctrl", "Alt", "Shift", "Super", "Fn"]
    };
    names
        .into_iter()
        .zip(held)
        .filter(|(_, down)| *down)
        .map(|(name, _)| name.to_owned())
        .chain([key_glyph(key)])
        .collect()
}

fn key_glyph(key: &str) -> String {
    match key {
        "enter" => "↩",
        "escape" => "⎋",
        "tab" => "⇥",
        "space" => "␣",
        "backspace" => "⌫",
        "delete" => "⌦",
        "insert" => "Ins",
        "home" => "↖",
        "end" => "↘",
        "pageup" => "⇞",
        "pagedown" => "⇟",
        "up" => "↑",
        "down" => "↓",
        "left" => "←",
        "right" => "→",
        _ => return key.to_uppercase(),
    }
    .to_owned()
}

#[cfg(test)]
#[test]
fn chords_preserve_modifier_order_shift_and_a_literal_minus() {
    let chord = "cmd-shift-ctrl-alt-fn-left";
    assert_eq!(key_caps(chord, true), ["⌃", "⌥", "⇧", "⌘", "Fn", "←"]);
    assert_eq!(
        key_caps(chord, false),
        ["Ctrl", "Alt", "Shift", "Super", "Fn", "←"]
    );
    assert_eq!(key_caps("cmd--", true), ["⌘", "-"]);
    assert_eq!(key_caps("ctrl-P", false), ["Ctrl", "Shift", "P"]);
}
