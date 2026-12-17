use super::{Key, Msg, S};
use muxy_app_core::{
    opener::FileRule,
    settings::{CustomCommand, Settings, TerminalEdit, TerminalSettings},
};
use muxy_core::{
    quick_terminal::{QuickTerminalShortcut, keys},
    tr,
};
use std::path::Path;

pub(crate) enum Change {
    Terminal(TerminalEdit),
    Command(CustomCommand, bool),
    Shortcut(String, Option<String>),
    Rule(Option<String>, FileRule),
    Move(String, isize),
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

impl Change {
    pub(in crate::state) fn save(self, id: Key, path: &Path, model: &S) -> Msg {
        let result = self
            .write(path, model)
            .map_err(|e| e.to_string())
            .and_then(|()| super::super::socket::load(path));
        Msg::PreferenceSaved(id, result)
    }
    pub(super) fn write(self, path: &Path, model: &S) -> Result<()> {
        let app = path.with_file_name("settings.toml");
        let term = path.with_file_name("terminal.toml");
        let mut a = Settings::load(&app)?;
        match self {
            Self::Terminal(edit) => {
                TerminalSettings::edit_native(&term, |t| {
                    t.edit(edit)?;
                    a.validate_command_shortcuts(t)
                })?;
            }
            Self::Command(c, delete) => {
                if delete {
                    a.keymap = a.keymap.with_binding(&c.shortcut_id(), None)?;
                    a.commands.retain(|v| v.id != c.id);
                } else if let Some(old) = a.commands.iter_mut().find(|v| v.id == c.id) {
                    *old = c;
                } else {
                    a.commands.push(c);
                }
                a.validate_command_shortcuts(&TerminalSettings::load_native(&term)?)?;
                a.save_commands(&app)?;
            }
            Self::Shortcut(id, value) => {
                let quick = id == "quick-shortcut";
                if quick {
                    a.quick_terminal.shortcut = combo(value.as_deref())?;
                } else {
                    a.keymap = if value.as_deref() == Some("") {
                        a.keymap.with_unassigned(&id)?
                    } else {
                        a.keymap
                            .with_binding(&id, value.as_deref().map(str::parse).transpose()?)?
                    };
                }
                super::super::socket::validate_quick(&a)?;
                a.validate_command_shortcuts(&TerminalSettings::load_native(&term)?)?;
                if let Some(chord) = value.filter(|v| !v.is_empty())
                    && (model
                        .extension_keys()
                        .any(|(key, _, _, v)| key != id && v.as_deref() == Some(&chord))
                        || a.commands.iter().any(|c| {
                            c.shortcut_id() != id
                                && a.keymap
                                    .binding(&c.shortcut_id())
                                    .is_some_and(|k| k.as_str() == chord)
                        }))
                {
                    return Err(tr!("%@ is already assigned", chord).into_owned().into());
                }
                if quick {
                    model.save_quick_shortcut(&a.quick_terminal, &app)?;
                } else {
                    a.keymap.save(&app)?;
                }
            }
            Self::Rule(prev, rule) => {
                S::insert_rule(&mut a.openers.file_rules, prev.as_deref(), rule)?;
                a.save_openers(&app)?;
            }
            Self::Move(pattern, by) => {
                let rules = &mut a.openers.file_rules;
                if let Some(i) = rules.iter().position(|v| v.pattern == pattern) {
                    if by == 0 {
                        rules.remove(i);
                    } else if let Some(j) = i.checked_add_signed(by).filter(|j| *j < rules.len()) {
                        rules.swap(i, j);
                    }
                    a.save_openers(&app)?;
                }
            }
        }
        Ok(())
    }
}
fn combo(value: Option<&str>) -> Result<QuickTerminalShortcut> {
    let Some(mut key) = value else {
        return Ok(QuickTerminalShortcut::Unassigned);
    };
    let mut mask = 0;
    for (name, bit) in [
        ("cmd-", keys::COMMAND),
        ("ctrl-", keys::CONTROL),
        ("alt-", keys::OPTION),
        ("shift-", keys::SHIFT),
    ] {
        if let Some(rest) = key.strip_prefix(name) {
            key = rest;
            mask |= bit;
        }
    }
    let combo = keys::KeyCombo::new(key, mask).canonicalized();
    if !combo.is_supported_shortcut() || (cfg!(target_os = "linux") && mask & keys::COMMAND != 0) {
        return Err(tr!("Invalid Quick Terminal shortcut").into_owned().into());
    }
    Ok(QuickTerminalShortcut::KeyCombo {
        key_combo: combo,
        virtual_key_code: keys::legacy_virtual_key_code(key)
            .ok_or_else(|| tr!("Unsupported key"))?,
    })
}

#[test]
fn quick_terminal_recording_rejects_typing_and_unsupported_modifiers() {
    assert!(combo(Some("a")).is_err());
    assert!(combo(Some("shift-a")).is_err());
    #[cfg(target_os = "linux")]
    assert!(combo(Some("cmd-a")).is_err());
    assert!(combo(Some("ctrl-alt-space")).is_ok());
}
