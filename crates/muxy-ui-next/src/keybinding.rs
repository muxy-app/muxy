use rune::El;
use rune_kit::Kit;

pub fn keybinding(k: &Kit, chord: &str) -> El {
    crate::Text::Caption
        .truncated(k, shortcut(chord))
        .color(k.c.text_muted)
}

pub(crate) fn shortcut(chord: &str) -> String {
    chord
        .split_whitespace()
        .map(|key| key_caps(key, cfg!(target_os = "macos")).concat())
        .collect::<Vec<_>>()
        .join(" ")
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
            "cmd" | "super" | "win" => 2,
            "shift" => 3,
            "fn" => 4,
            _ => return vec![chord.to_owned()],
        };
        held[index] = true;
        key = tail;
    }
    held[3] |= key.len() == 1 && key.starts_with(|c: char| c.is_ascii_uppercase());
    let names = if mac {
        ["^", "⌥", "⌘", "⇧", "Fn"]
    } else {
        let platform = if cfg!(windows) { "⊞" } else { "❖" };
        ["ctrl-", "alt-", platform, "shift-", "fn-"]
    };
    names
        .into_iter()
        .zip(held)
        .filter(|(_, down)| *down)
        .map(|(name, _)| name.to_owned())
        .chain([key_glyph(key, mac)])
        .collect()
}

fn key_glyph(key: &str, mac: bool) -> String {
    if key.len() == 1 {
        return key.to_ascii_uppercase();
    }
    if !mac {
        return key.to_owned();
    }
    match key {
        "escape" => "⎋",
        "tab" => "⇥",
        "backspace" => "⌫",
        "up" => "↑",
        "down" => "↓",
        "left" => "←",
        "right" => "→",
        "shift" => "⇧",
        "control" => "⌃",
        "alt" => "⌥",
        "platform" => "⌘",
        _ => key,
    }
    .to_owned()
}

#[cfg(test)]
#[test]
fn chords_preserve_modifier_order_shift_and_a_literal_minus() {
    let chord = "cmd-shift-ctrl-alt-fn-left";
    assert_eq!(key_caps(chord, true), ["^", "⌥", "⌘", "⇧", "Fn", "←"]);
    assert_eq!(
        key_caps(chord, false),
        [
            "ctrl-",
            "alt-",
            if cfg!(windows) { "⊞" } else { "❖" },
            "shift-",
            "fn-",
            "left"
        ]
    );
    assert_eq!(key_caps("cmd--", true), ["⌘", "-"]);
    assert_eq!(key_caps("ctrl-P", false), ["ctrl-", "shift-", "P"]);
}
