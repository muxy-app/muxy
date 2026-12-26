use std::collections::BTreeMap;

use super::{Import, Issue, modifier_step};

const DEFAULTS: &str = r#"
[keys]
prefix = "ctrl+b"
settings = "prefix+s"
reload_config = "prefix+shift+r"
workspace_picker = "prefix+w"
new_workspace = "prefix+shift+n"
new_worktree = "prefix+shift+g"
rename_workspace = "prefix+shift+w"
new_tab = "prefix+c"
rename_tab = "prefix+shift+t"
previous_tab = "prefix+p"
next_tab = "prefix+n"
switch_tab = "prefix+1..9"
close_tab = "prefix+shift+x"
focus_pane_left = "prefix+h"
focus_pane_down = "prefix+j"
focus_pane_up = "prefix+k"
focus_pane_right = "prefix+l"
cycle_pane_next = "prefix+tab"
cycle_pane_previous = "prefix+shift+tab"
split_vertical = "prefix+v"
split_horizontal = "prefix+minus"
close_pane = "prefix+x"
zoom = "prefix+z"
toggle_sidebar = "prefix+b"
"#;

fn action(name: &str) -> Option<&'static str> {
    Some(match name {
        "settings" => "open_settings",
        "reload_config" => "reload_configuration",
        "workspace_picker" => "switch_project",
        "new_workspace" => "new_workspace",
        "new_worktree" => "new_worktree",
        "rename_workspace" => "rename_project",
        "previous_workspace" => "previous_project",
        "next_workspace" => "next_project",
        "new_tab" => "new_tab",
        "rename_tab" => "rename_tab",
        "previous_tab" => "previous_tab",
        "next_tab" => "next_tab",
        "move_tab_previous" => "move_tab_left",
        "move_tab_next" => "move_tab_right",
        "close_tab" => "close_tab",
        "clear_pane" => "clear_screen",
        "focus_pane_left" => "focus_pane_left",
        "focus_pane_right" => "focus_pane_right",
        "focus_pane_up" => "focus_pane_up",
        "focus_pane_down" => "focus_pane_down",
        "cycle_pane_next" => "focus_next_pane",
        "cycle_pane_previous" => "focus_previous_pane",
        "split_vertical" => "split_right",
        "split_horizontal" => "split_down",
        "close_pane" => "close_pane",
        "zoom" | "fullscreen" => "toggle_zoom_pane",
        "resize_pane_left" => "resize_pane_left",
        "resize_pane_right" => "resize_pane_right",
        "resize_pane_up" => "resize_pane_up",
        "resize_pane_down" => "resize_pane_down",
        "toggle_sidebar" => "toggle_sidebar",
        _ => return None,
    })
}

fn indexed(name: &str, digit: u32) -> Option<&'static str> {
    const TABS: [&str; 9] = [
        "select_tab1",
        "select_tab2",
        "select_tab3",
        "select_tab4",
        "select_tab5",
        "select_tab6",
        "select_tab7",
        "select_tab8",
        "select_tab9",
    ];
    const PROJECTS: [&str; 9] = [
        "select_project1",
        "select_project2",
        "select_project3",
        "select_project4",
        "select_project5",
        "select_project6",
        "select_project7",
        "select_project8",
        "select_project9",
    ];
    let index = usize::try_from(digit.checked_sub(1)?).ok()?;
    match name {
        "switch_tab" => TABS.get(index).copied(),
        "switch_workspace" => PROJECTS.get(index).copied(),
        _ => None,
    }
}

fn values(value: &toml::Value) -> Option<Vec<String>> {
    match value {
        toml::Value::String(text) => Some(vec![text.clone()]),
        toml::Value::Array(items) => items
            .iter()
            .map(|item| item.as_str().map(ToOwned::to_owned))
            .collect(),
        _ => None,
    }
}

fn key_name(name: &str) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    let mapped = match lower.as_str() {
        "esc" | "escape" => "escape",
        "enter" | "return" => "enter",
        "tab" | "space" | "left" | "right" | "up" | "down" | "home" | "end" | "backspace"
        | "delete" | "insert" | "pageup" | "pagedown" => lower.as_str(),
        "minus" => "-",
        "plus" => "+",
        "comma" => ",",
        "period" | "dot" => ".",
        "slash" => "/",
        "backslash" => "\\",
        "semicolon" => ";",
        "quote" | "apostrophe" => "'",
        "equal" | "equals" => "=",
        "ampersand" => "&",
        "backtick" | "grave" => "`",
        "question" => "?",
        "bracketleft" => "[",
        "bracketright" => "]",
        _ if lower.chars().count() == 1 => return Some(lower),
        _ => {
            let function = lower
                .strip_prefix('f')
                .and_then(|number| number.parse::<u8>().ok())
                .is_some_and(|number| (1..=12).contains(&number));
            return function.then_some(lower);
        }
    };
    Some(mapped.to_owned())
}

struct Parsed {
    prefixed: bool,
    steps: Vec<String>,
    digits: Option<(u32, u32)>,
}

fn parse_binding(text: &str) -> Option<Parsed> {
    let mut tokens: Vec<&str> = text.split('+').collect();
    let prefixed = tokens
        .first()
        .is_some_and(|token| token.eq_ignore_ascii_case("prefix"));
    if prefixed {
        tokens.remove(0);
    }
    let key = tokens.pop()?;
    let mut modifiers = Vec::new();
    for token in tokens {
        modifiers.push(match token.to_ascii_lowercase().as_str() {
            "ctrl" => "ctrl",
            "alt" => "alt",
            "shift" => "shift",
            "cmd" | "super" => "cmd",
            _ => return None,
        });
    }
    if let Some((from, to)) = key.split_once("..") {
        let (from, to): (u32, u32) = (from.parse().ok()?, to.parse().ok()?);
        if from > to || to > 9 {
            return None;
        }
        return Some(Parsed {
            prefixed,
            steps: vec![modifier_step(&modifiers, "")],
            digits: Some((from, to)),
        });
    }
    let key = key_name(key)?;
    Some(Parsed {
        prefixed,
        steps: vec![modifier_step(&modifiers, &key)],
        digits: None,
    })
}

#[allow(clippy::too_many_lines, reason = "One pass over the keys table")]
pub(super) fn parse(text: &str, defaults: bool) -> Import {
    let mut import = Import::default();
    let mut actions: BTreeMap<String, (Vec<String>, bool)> = BTreeMap::new();
    let mut prefixes = vec!["ctrl+b".to_owned()];
    let mut sources = Vec::new();
    if defaults {
        sources.push((DEFAULTS, false));
    }
    sources.push((text, true));
    for (source, user) in sources {
        if source.trim().is_empty() {
            continue;
        }
        let document: toml::Table = match source.parse() {
            Ok(document) => document,
            Err(error) => {
                import
                    .unsupported_syntax
                    .push(Issue::new("TOML", error.message().to_owned()));
                continue;
            }
        };
        let Some(keys) = document.get("keys").and_then(toml::Value::as_table) else {
            continue;
        };
        for (name, value) in keys {
            let origin = format!("keys.{name}");
            match (name.as_str(), value) {
                ("prefix", value) => match values(value) {
                    Some(list) if !list.is_empty() => prefixes = list,
                    _ => import
                        .unsupported_syntax
                        .push(Issue::new(origin, "expected a key or a list of keys")),
                },
                ("command", _) if user => import.unsupported_actions.push(Issue::new(
                    "keys.command",
                    "custom commands are not imported",
                )),
                ("indexed", _) if user => import.unsupported_syntax.push(Issue::new(
                    "keys.indexed",
                    "the deprecated indexed table is not read",
                )),
                ("command" | "indexed", _) => {}
                (_, value) => match values(value) {
                    Some(list) => {
                        actions.insert(name.clone(), (list, user));
                    }
                    None if user => import
                        .unsupported_syntax
                        .push(Issue::new(origin, "expected a key or a list of keys")),
                    None => {}
                },
            }
        }
    }
    let mut leads = Vec::new();
    for prefix in &prefixes {
        match parse_binding(prefix).filter(|parsed| !parsed.prefixed && parsed.digits.is_none()) {
            Some(parsed) => leads.push(parsed.steps),
            None => import.unsupported_syntax.push(Issue::new(
                "keys.prefix",
                format!("the prefix {prefix:?} is not recognised"),
            )),
        }
    }
    for (name, (list, user)) in actions {
        let origin_of = |binding: &str| format!("keys.{name} = \"{binding}\"");
        let ranged = matches!(name.as_str(), "switch_tab" | "switch_workspace");
        let fixed = action(&name);
        if fixed.is_none() && !ranged {
            if user {
                import.unsupported_actions.push(Issue::new(
                    format!("keys.{name}"),
                    "this action has no Muxy equivalent",
                ));
            }
            continue;
        }
        for binding in list
            .into_iter()
            .filter(|binding| !binding.trim().is_empty())
        {
            let origin = origin_of(&binding);
            let Some(parsed) = parse_binding(&binding) else {
                if user {
                    import
                        .unsupported_syntax
                        .push(Issue::new(origin, "the key combination is not recognised"));
                }
                continue;
            };
            let bases: Vec<Vec<String>> = if parsed.prefixed {
                if leads.is_empty() {
                    continue;
                }
                leads.clone()
            } else {
                vec![Vec::new()]
            };
            match (parsed.digits, fixed) {
                (Some((from, to)), _) if ranged => {
                    let modifiers = parsed.steps[0].clone();
                    for digit in from..=to {
                        let Some(target) = indexed(&name, digit) else {
                            continue;
                        };
                        for base in &bases {
                            let mut steps = base.clone();
                            steps.push(format!("{modifiers}{digit}"));
                            import.bind(target, &steps, &origin);
                        }
                    }
                }
                (None, Some(target)) => {
                    for base in &bases {
                        let mut steps = base.clone();
                        steps.extend(parsed.steps.clone());
                        import.bind(target, &steps, &origin);
                    }
                }
                _ => {
                    if user {
                        import.unsupported_syntax.push(Issue::new(
                            origin,
                            "a key range only works for switch_tab and switch_workspace",
                        ));
                    }
                }
            }
        }
    }
    import
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chords(import: &Import, action: &str) -> Vec<String> {
        import
            .bindings
            .iter()
            .filter(|binding| binding.action == action)
            .map(|binding| binding.chord.to_string())
            .collect()
    }

    #[test]
    fn the_defaults_import_prefix_bindings_and_ranges() {
        let import = parse("", true);
        assert!(import.unsupported_actions.is_empty(), "{import:?}");
        assert!(import.unsupported_syntax.is_empty(), "{import:?}");
        assert_eq!(chords(&import, "new_tab"), ["ctrl-b c"]);
        assert_eq!(chords(&import, "split_down"), ["ctrl-b -"]);
        assert_eq!(chords(&import, "select_tab7"), ["ctrl-b 7"]);
        assert_eq!(chords(&import, "close_tab"), ["ctrl-b shift-x"]);
        assert_eq!(import.resolve().conflicts, []);
    }

    #[test]
    fn a_new_prefix_and_several_bindings_per_action_are_kept() {
        let user = r#"
[keys]
prefix = ["ctrl+space", "ctrl+s"]
next_tab = ["prefix+n", "ctrl+alt+]"]
close_pane = ""
"#;
        let import = parse(user, true);
        let next = chords(&import, "next_tab");
        assert!(next.contains(&"ctrl-space n".to_owned()));
        assert!(next.contains(&"ctrl-s n".to_owned()));
        assert_eq!(import.unsupported_syntax, []);
        assert_eq!(chords(&import, "close_pane"), Vec::<String>::new());
        assert!(chords(&import, "new_tab").contains(&"ctrl-space c".to_owned()));
    }

    #[test]
    fn unsupported_actions_commands_and_bad_toml_are_reported() {
        let user = r#"
[keys]
help = "prefix+?"
navigate_pane_left = "h"
focus_agent = "prefix+alt+1..9"

[[keys.command]]
key = "prefix+g"
type = "popup"
command = "lazygit"
"#;
        let import = parse(user, false);
        assert_eq!(
            import.unsupported_actions.len(),
            4,
            "{:?}",
            import.unsupported_actions
        );
        assert_eq!(import.bindings, []);
        let broken = parse("[keys", false);
        assert_eq!(broken.unsupported_syntax.len(), 1);
    }

    #[test]
    fn standalone_bindings_keep_their_modifiers() {
        let import = parse(
            "[keys]\nresize_pane_left = \"ctrl+shift+alt+left\"\n",
            false,
        );
        assert_eq!(chords(&import, "resize_pane_left"), ["ctrl-alt-shift-left"]);
    }
}
