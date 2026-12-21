pub const SHIFT: u64 = 1 << 17;
pub const CONTROL: u64 = 1 << 18;
pub const OPTION: u64 = 1 << 19;
pub const COMMAND: u64 = 1 << 20;
const SUPPORTED_MODIFIER_MASK: u64 = SHIFT | CONTROL | OPTION | COMMAND;
const CONVENTIONAL_MODIFIER_MASK: u64 = CONTROL | OPTION | COMMAND;

fn canonical_modifiers(modifiers: u64) -> u64 {
    modifiers & SUPPORTED_MODIFIER_MASK
}

pub(super) fn canonical_key(key: &str) -> String {
    let lower = key.to_lowercase();
    match lower.as_str() {
        " " => "space".to_owned(),
        "left" | "\u{f702}" => "leftarrow".to_owned(),
        "right" | "\u{f703}" => "rightarrow".to_owned(),
        "up" | "\u{f700}" => "uparrow".to_owned(),
        "down" | "\u{f701}" => "downarrow".to_owned(),
        "enter" => "return".to_owned(),
        _ => lower,
    }
}

fn supported_shortcut_key(key: &str) -> bool {
    matches!(
        key,
        "leftarrow" | "rightarrow" | "uparrow" | "downarrow" | "tab" | "return" | "space"
    ) || {
        let mut characters = key.chars();
        characters.next().is_some() && characters.next().is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyCombo {
    pub key: String,
    pub modifiers: u64,
}

impl KeyCombo {
    pub fn new(key: &str, modifiers: u64) -> Self {
        Self {
            key: key.to_owned(),
            modifiers,
        }
    }

    fn is_assigned(&self) -> bool {
        !self.key.is_empty()
    }

    #[must_use]
    pub fn canonicalized(&self) -> Self {
        Self {
            key: canonical_key(&self.key),
            modifiers: canonical_modifiers(self.modifiers),
        }
    }

    fn is_canonical(&self) -> bool {
        self.key == canonical_key(&self.key)
            && self.modifiers == canonical_modifiers(self.modifiers)
    }

    fn has_conventional_modifier(&self) -> bool {
        self.modifiers & CONVENTIONAL_MODIFIER_MASK != 0
    }

    pub(super) fn is_supported_shortcut(&self) -> bool {
        self.is_assigned()
            && self.is_canonical()
            && self.has_conventional_modifier()
            && supported_shortcut_key(&self.key)
    }

    pub(super) fn effective_modifiers(&self) -> u64 {
        let modifiers = canonical_modifiers(self.modifiers);
        if cfg!(target_os = "macos") || modifiers & COMMAND == 0 {
            return modifiers;
        }
        (modifiers & !COMMAND) | CONTROL
    }

    pub(super) fn keystroke(&self) -> Option<String> {
        if !self.is_assigned() {
            return None;
        }
        let modifiers = self.effective_modifiers();
        let mut parts = Vec::new();
        if modifiers & CONTROL != 0 {
            parts.push("ctrl");
        }
        if modifiers & OPTION != 0 {
            parts.push("alt");
        }
        if modifiers & SHIFT != 0 {
            parts.push("shift");
        }
        if modifiers & COMMAND != 0 {
            parts.push("cmd");
        }
        parts.push(match self.key.as_str() {
            "leftarrow" => "left",
            "rightarrow" => "right",
            "uparrow" => "up",
            "downarrow" => "down",
            "return" => "enter",
            key => key,
        });
        Some(parts.join("-"))
    }

    pub fn conflicts_with(&self, other: &Self) -> bool {
        self.canonicalized()
            .keystroke()
            .zip(other.canonicalized().keystroke())
            .is_some_and(|(left, right)| left == right)
    }
}
