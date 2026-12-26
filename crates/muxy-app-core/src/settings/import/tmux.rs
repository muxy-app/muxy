use std::collections::BTreeMap;

use super::{Import, Issue, modifier_step};
use crate::settings::keymap::SEND_KEY;

const DEFAULTS: &str = r#"
set -g prefix C-b
set -g base-index 0
bind C-b send-prefix
bind c new-window
bind '%' split-window -h
bind '"' split-window -v
bind x kill-pane
bind & kill-window
bind z resize-pane -Z
bind n next-window
bind p previous-window
bind o select-pane -t :.+
bind d detach-client
bind , command-prompt -I '#W' "rename-window -- '%%'"
bind '!' break-pane
bind : command-prompt
bind E select-layout -E
bind '(' switch-client -p
bind ')' switch-client -n
bind 0 select-window -t :0
bind 1 select-window -t :1
bind 2 select-window -t :2
bind 3 select-window -t :3
bind 4 select-window -t :4
bind 5 select-window -t :5
bind 6 select-window -t :6
bind 7 select-window -t :7
bind 8 select-window -t :8
bind 9 select-window -t :9
bind Up select-pane -U
bind Down select-pane -D
bind Left select-pane -L
bind Right select-pane -R
bind -r C-Up resize-pane -U
bind -r C-Down resize-pane -D
bind -r C-Left resize-pane -L
bind -r C-Right resize-pane -R
bind -r M-Up resize-pane -U 5
bind -r M-Down resize-pane -D 5
bind -r M-Left resize-pane -L 5
bind -r M-Right resize-pane -R 5
"#;

#[derive(Clone, Debug)]
struct Token {
    text: String,
    quoted: bool,
}

#[derive(Clone, Debug)]
struct Entry {
    commands: Vec<Vec<String>>,
    user: bool,
    origin: String,
}

#[derive(Default)]
struct State {
    tables: BTreeMap<String, BTreeMap<String, Entry>>,
    prefix: Option<String>,
    prefix2: Option<String>,
    base_index: i64,
    repeat: bool,
    import: Import,
}

pub(super) fn parse(text: &str, defaults: bool) -> Import {
    let mut state = State {
        prefix: Some("C-b".into()),
        ..State::default()
    };
    if defaults {
        state.read(DEFAULTS, false);
    }
    state.read(text, true);
    state.finish();
    state.import
}

fn tokenize(line: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(&first) = chars.peek() {
        if first.is_whitespace() {
            chars.next();
            continue;
        }
        if first == '#' {
            break;
        }
        let mut text = String::new();
        let mut quoted = false;
        while let Some(&next) = chars.peek() {
            if next.is_whitespace() {
                break;
            }
            chars.next();
            match next {
                '\'' => {
                    quoted = true;
                    for inner in chars.by_ref() {
                        if inner == '\'' {
                            break;
                        }
                        text.push(inner);
                    }
                }
                '"' => {
                    quoted = true;
                    while let Some(inner) = chars.next() {
                        match inner {
                            '"' => break,
                            '\\' => {
                                if let Some(escaped) = chars.next() {
                                    text.push(escaped);
                                }
                            }
                            _ => text.push(inner),
                        }
                    }
                }
                '\\' => {
                    if chars.peek() == Some(&';') {
                        chars.next();
                        text.push_str("\\;");
                    } else if let Some(escaped) = chars.next() {
                        text.push(escaped);
                    }
                }
                _ => text.push(next),
            }
        }
        tokens.push(Token { text, quoted });
    }
    tokens
}

fn is_bind(name: &str) -> bool {
    matches!(name, "bind" | "bind-key")
}

fn key_index(tokens: &[Token]) -> usize {
    let mut index = 1;
    while let Some(token) = tokens.get(index) {
        if !token.text.starts_with('-') || token.text.len() < 2 || token.quoted {
            break;
        }
        index += 1;
        if token.text.contains(['T', 'N']) {
            index += 1;
        }
    }
    index
}

fn split_commands(tokens: Vec<Token>) -> Vec<Vec<Token>> {
    if tokens.first().is_some_and(|token| is_bind(&token.text)) {
        return vec![tokens];
    }
    let mut commands = vec![Vec::new()];
    for token in tokens {
        let separator = !token.quoted && (token.text == ";" || token.text == "\\;");
        if separator {
            commands.push(Vec::new());
        } else if let Some(last) = commands.last_mut() {
            last.push(token);
        }
    }
    commands.retain(|command| !command.is_empty());
    commands
}

struct Flags {
    set: String,
    values: BTreeMap<char, String>,
    positional: Vec<String>,
}

fn flags(args: &[String], with_value: &str) -> Flags {
    let mut parsed = Flags {
        set: String::new(),
        values: BTreeMap::new(),
        positional: Vec::new(),
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg.len() > 1
            && arg.starts_with('-')
            && !arg[1..].starts_with(|c: char| c.is_ascii_digit())
        {
            let letters: Vec<char> = arg[1..].chars().collect();
            for (index, letter) in letters.iter().enumerate() {
                parsed.set.push(*letter);
                if with_value.contains(*letter) {
                    let attached: String = letters[index + 1..].iter().collect();
                    let value = if attached.is_empty() {
                        iter.next().cloned()
                    } else {
                        Some(attached)
                    };
                    if let Some(value) = value {
                        parsed.values.insert(*letter, value);
                    }
                    break;
                }
            }
        } else {
            parsed.positional.push(arg.clone());
        }
    }
    parsed
}

impl State {
    fn read(&mut self, text: &str, user: bool) {
        let text = text.replace("\\\n", " ");
        for (number, line) in text.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with('%') {
                if user {
                    self.import.unsupported_syntax.push(Issue::new(
                        format!("line {}", number + 1),
                        "conditional directives (%if) are not followed",
                    ));
                }
                continue;
            }
            let tokens = tokenize(line);
            if tokens.is_empty() {
                continue;
            }
            for command in split_commands(tokens) {
                let words: Vec<String> = command.iter().map(|token| token.text.clone()).collect();
                let origin = format!("line {}: {}", number + 1, words.join(" "));
                self.command(&words, user, &origin);
            }
        }
    }

    fn command(&mut self, words: &[String], user: bool, origin: &str) {
        let Some(name) = words.first() else {
            return;
        };
        match name.as_str() {
            "bind" | "bind-key" => self.bind(words, user, origin),
            "unbind" | "unbind-key" => self.unbind(words),
            "set" | "set-option" | "set-window-option" | "setw" => self.option(words),
            "source-file" | "source" | "if-shell" | "if" if user => {
                self.import.unsupported_syntax.push(Issue::new(
                    origin,
                    format!("{name} is not followed; import that file separately"),
                ));
            }
            _ => {}
        }
    }

    fn option(&mut self, words: &[String]) {
        let parsed = flags(&words[1..], "");
        let [option, rest @ ..] = parsed.positional.as_slice() else {
            return;
        };
        let value = rest.first().map(String::as_str);
        match option.as_str() {
            "prefix" => self.prefix = value.filter(|value| *value != "None").map(Into::into),
            "prefix2" => self.prefix2 = value.filter(|value| *value != "None").map(Into::into),
            "base-index" => {
                self.base_index = value.and_then(|value| value.parse().ok()).unwrap_or(0);
            }
            _ => {}
        }
    }

    fn bind(&mut self, words: &[String], user: bool, origin: &str) {
        let tokens: Vec<Token> = words
            .iter()
            .map(|text| Token {
                text: text.clone(),
                quoted: false,
            })
            .collect();
        let index = key_index(&tokens);
        let (Some(options), Some(key)) = (words.get(1..index), words.get(index)) else {
            if user {
                self.import
                    .unsupported_syntax
                    .push(Issue::new(origin, "the binding is incomplete"));
            }
            return;
        };
        let parsed = flags(options, "TN");
        let table = if let Some(table) = parsed.values.get(&'T') {
            table.clone()
        } else if parsed.set.contains('n') {
            "root".into()
        } else {
            "prefix".into()
        };
        if user && parsed.set.contains('r') {
            self.repeat = true;
        }
        let Some(step) = key_step(key) else {
            if user {
                self.import.unsupported_syntax.push(Issue::new(
                    origin,
                    format!("the key {key} is not recognised"),
                ));
            }
            return;
        };
        let rest: Vec<String> = words[index + 1..].to_vec();
        let mut commands = vec![Vec::new()];
        for word in rest {
            if word == ";" || word == "\\;" {
                commands.push(Vec::new());
            } else if let Some(last) = commands.last_mut() {
                last.push(word);
            }
        }
        commands.retain(|command| !command.is_empty());
        self.tables.entry(table).or_default().insert(
            step,
            Entry {
                commands,
                user,
                origin: origin.into(),
            },
        );
    }

    fn unbind(&mut self, words: &[String]) {
        let parsed = flags(&words[1..], "T");
        let table = if let Some(table) = parsed.values.get(&'T') {
            table.clone()
        } else if parsed.set.contains('n') {
            "root".into()
        } else {
            "prefix".into()
        };
        if parsed.set.contains('a') {
            if parsed.values.contains_key(&'T') || parsed.set.contains('n') {
                self.tables.remove(&table);
            } else {
                self.tables.remove("prefix");
            }
            return;
        }
        for key in &parsed.positional {
            if let Some(step) = key_step(key)
                && let Some(entries) = self.tables.get_mut(&table)
            {
                entries.remove(&step);
            }
        }
    }

    fn finish(&mut self) {
        if self.repeat {
            self.import.notes.push(Issue::new(
                "bind -r",
                "repeating keys are imported as single shortcuts; press the prefix again to repeat",
            ));
        }
        let mut leads: Vec<Vec<String>> = Vec::new();
        for prefix in [&self.prefix, &self.prefix2].into_iter().flatten() {
            match key_step(prefix) {
                Some(step) => leads.push(vec![step]),
                None => self.import.unsupported_syntax.push(Issue::new(
                    format!("prefix {prefix}"),
                    "the prefix key is not recognised",
                )),
            }
        }
        if leads.is_empty() && self.tables.contains_key("prefix") {
            self.import.notes.push(Issue::new(
                "prefix",
                "no prefix is set, so prefix bindings are not imported",
            ));
        }
        let mut visited = Vec::new();
        self.walk("prefix", &leads, 0, &mut visited);
        self.walk("root", &[Vec::new()], 0, &mut visited);
        let unreachable: Vec<(String, usize)> = self
            .tables
            .iter()
            .filter(|(table, _)| !visited.contains(*table))
            .map(|(table, entries)| {
                (
                    table.clone(),
                    entries.values().filter(|entry| entry.user).count(),
                )
            })
            .filter(|(_, count)| *count > 0)
            .collect();
        for (table, count) in unreachable {
            self.import.unsupported_actions.push(Issue::new(
                format!("key table {table}"),
                format!("{count} bindings are not imported; Muxy has no {table} key table"),
            ));
        }
    }

    fn walk(
        &mut self,
        table: &str,
        leads: &[Vec<String>],
        depth: usize,
        visited: &mut Vec<String>,
    ) {
        if depth > 3 || leads.is_empty() {
            return;
        }
        if !visited.iter().any(|seen| seen == table) {
            visited.push(table.into());
        }
        let Some(entries) = self.tables.get(table).cloned() else {
            return;
        };
        for (step, entry) in entries {
            let chords: Vec<Vec<String>> = leads
                .iter()
                .map(|lead| lead.iter().cloned().chain([step.clone()]).collect())
                .collect();
            if let [command] = entry.commands.as_slice()
                && matches!(
                    command.first().map(String::as_str),
                    Some("switch-client" | "switchc")
                )
            {
                let parsed = flags(&command[1..], "T");
                if let Some(target) = parsed.values.get(&'T') {
                    self.walk(target, &chords, depth + 1, visited);
                    continue;
                }
            }
            match self.translate(&entry.commands, &chords) {
                Ok(action) => {
                    if entry.user && full_size(&entry.commands) {
                        self.import.notes.push(Issue::new(
                            entry.origin.clone(),
                            "a full-size split (-f) splits only the current pane in Muxy",
                        ));
                    }
                    for chord in &chords {
                        self.import.bind(action, chord, &entry.origin);
                    }
                }
                Err(reason) if entry.user => self
                    .import
                    .unsupported_actions
                    .push(Issue::new(entry.origin.clone(), reason)),
                Err(_) => {}
            }
        }
    }

    #[allow(clippy::too_many_lines, reason = "One arm per tmux command")]
    fn translate(
        &self,
        commands: &[Vec<String>],
        chords: &[Vec<String>],
    ) -> Result<&'static str, String> {
        let [command] = commands else {
            return Err(if commands.is_empty() {
                "the binding has no command".into()
            } else {
                "chained commands cannot run as one Muxy action".into()
            });
        };
        let name = command[0].as_str();
        let args = &command[1..];
        let direction = |parsed: &Flags, ids: [&'static str; 4]| {
            ["L", "R", "U", "D"]
                .iter()
                .position(|flag| parsed.set.contains(flag))
                .map(|index| ids[index])
        };
        let unsupported = || Err(format!("{name} has no Muxy equivalent"));
        let launches = || Err(format!("{name} with a command has no Muxy equivalent"));
        match name {
            "kill-pane" | "killp" | "kill-window" | "killw" | "split-window" | "splitw"
            | "resize-pane" | "resizep" | "rename-window" | "renamew"
                if flags(args, "ceFlptxy").values.contains_key(&'t') =>
            {
                Err(format!(
                    "{name} -t aims at a given pane or window; Muxy acts on the current one"
                ))
            }
            "new-window" | "neww" => {
                if flags(args, "ceFnt").positional.is_empty() {
                    Ok("new_tab")
                } else {
                    launches()
                }
            }
            "split-window" | "splitw" => {
                let parsed = flags(args, SPLIT_VALUES);
                if !parsed.positional.is_empty() {
                    launches()
                } else if parsed.set.contains('b') {
                    Err("splitting before the current pane has no Muxy equivalent".into())
                } else if parsed.set.contains('h') {
                    Ok("split_right")
                } else {
                    Ok("split_down")
                }
            }
            "kill-pane" | "killp" => {
                if flags(args, "t").set.contains('a') {
                    Err("kill-pane -a has no Muxy equivalent".into())
                } else {
                    Ok("close_pane")
                }
            }
            "kill-window" | "killw" => {
                if flags(args, "t").set.contains('a') {
                    Err("kill-window -a has no Muxy equivalent".into())
                } else {
                    Ok("close_tab")
                }
            }
            "next-window" | "next" => Ok("next_tab"),
            "previous-window" | "prev" => Ok("previous_tab"),
            "select-window" | "selectw" => {
                let parsed = flags(args, "t");
                if parsed.set.contains('n') {
                    return Ok("next_tab");
                }
                if parsed.set.contains('p') {
                    return Ok("previous_tab");
                }
                let target = parsed.values.get(&'t').map_or("", String::as_str);
                let target = target.trim_start_matches(':').trim_start_matches('=');
                match target {
                    "+" | "+1" => return Ok("next_tab"),
                    "-" | "-1" => return Ok("previous_tab"),
                    _ => {}
                }
                let number: i64 = target
                    .parse()
                    .ok()
                    .filter(|_| !target.starts_with(['+', '-']))
                    .ok_or_else(|| format!("select-window -t {target} has no Muxy equivalent"))?;
                usize::try_from(number - self.base_index)
                    .ok()
                    .and_then(|index| TABS.get(index))
                    .copied()
                    .ok_or_else(|| format!("window {number} has no Muxy tab shortcut"))
            }
            "select-pane" | "selectp" => {
                let parsed = flags(args, "tPT");
                if let Some(id) = direction(
                    &parsed,
                    [
                        "focus_pane_left",
                        "focus_pane_right",
                        "focus_pane_up",
                        "focus_pane_down",
                    ],
                ) {
                    return Ok(id);
                }
                match parsed.values.get(&'t').map(String::as_str) {
                    Some(":.+" | "+" | ".+") => Ok("focus_next_pane"),
                    Some(":.-" | "-" | ".-") => Ok("focus_previous_pane"),
                    _ => Err("select-pane has no Muxy equivalent here".into()),
                }
            }
            "resize-pane" | "resizep" => {
                let parsed = flags(args, "txy");
                if parsed.set.contains('Z') {
                    return Ok("toggle_zoom_pane");
                }
                direction(
                    &parsed,
                    [
                        "resize_pane_left",
                        "resize_pane_right",
                        "resize_pane_up",
                        "resize_pane_down",
                    ],
                )
                .ok_or_else(|| "resize-pane has no Muxy equivalent here".into())
            }
            "detach-client" | "detach" => {
                if flags(args, "tPE").set.contains('a') {
                    Err("detach-client -a has no Muxy equivalent".into())
                } else {
                    Ok("detach_terminal")
                }
            }
            "rename-window" | "renamew" => Ok("rename_tab"),
            "command-prompt" => {
                let parsed = flags(args, "FIlNpt");
                match parsed.positional.last() {
                    None => Ok("toggle_command_palette"),
                    Some(command) if command.trim_start().starts_with("rename-window") => {
                        Ok("rename_tab")
                    }
                    Some(_) => Err("this command-prompt has no Muxy equivalent".into()),
                }
            }
            "swap-window" | "swapw" => {
                match flags(args, "st").values.get(&'t').map(String::as_str) {
                    Some("-1") => Ok("move_tab_left"),
                    Some("+1") => Ok("move_tab_right"),
                    _ => Err("swap-window has no Muxy equivalent here".into()),
                }
            }
            "break-pane" | "breakp" => Ok("move_pane_to_new_tab"),
            "select-layout" | "selectl" => {
                let parsed = flags(args, "t");
                let even = matches!(
                    parsed.positional.first().map(String::as_str),
                    Some("even-horizontal" | "even-vertical" | "tiled")
                );
                if parsed.set.contains('E') || even {
                    Ok("equalize_splits")
                } else {
                    Err("this layout has no Muxy equivalent".into())
                }
            }
            "switch-client" | "switchc" => {
                let parsed = flags(args, "clnpt");
                if parsed.set.contains('n') {
                    Ok("next_project")
                } else if parsed.set.contains('p') {
                    Ok("previous_project")
                } else {
                    Err("switch-client has no Muxy equivalent here".into())
                }
            }
            "paste-buffer" | "pasteb" => Ok("paste"),
            "send-prefix" => {
                let parsed = flags(args, "t");
                let wanted = if parsed.set.contains('2') {
                    self.prefix2.as_deref()
                } else {
                    self.prefix.as_deref()
                };
                let sent = wanted.and_then(key_step);
                if chords.iter().all(|chord| chord.last() == sent.as_ref()) && sent.is_some() {
                    Ok(SEND_KEY)
                } else {
                    Err("send-prefix works on the prefix key only".into())
                }
            }
            _ => unsupported(),
        }
    }
}

const SPLIT_VALUES: &str = "ceFlpt";

fn full_size(commands: &[Vec<String>]) -> bool {
    matches!(
        commands,
        [command] if matches!(command[0].as_str(), "split-window" | "splitw")
            && flags(&command[1..], SPLIT_VALUES).set.contains('f')
    )
}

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

fn key_step(text: &str) -> Option<String> {
    let mut rest = text;
    if rest == "\\;" {
        rest = ";";
    }
    let mut control = false;
    let mut alt = false;
    let mut shift = false;
    loop {
        if let Some(tail) = rest.strip_prefix("C-").filter(|tail| !tail.is_empty()) {
            control = true;
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix("M-").filter(|tail| !tail.is_empty()) {
            alt = true;
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix("S-").filter(|tail| !tail.is_empty()) {
            shift = true;
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix('^').filter(|tail| !tail.is_empty()) {
            control = true;
            rest = tail;
        } else {
            break;
        }
    }
    let named = match rest.to_ascii_lowercase().as_str() {
        "up" => Some("up"),
        "down" => Some("down"),
        "left" => Some("left"),
        "right" => Some("right"),
        "home" => Some("home"),
        "end" => Some("end"),
        "pageup" | "pgup" | "ppage" => Some("pageup"),
        "pagedown" | "pgdn" | "npage" => Some("pagedown"),
        "enter" | "return" => Some("enter"),
        "escape" | "esc" => Some("escape"),
        "space" => Some("space"),
        "tab" => Some("tab"),
        "btab" => {
            shift = true;
            Some("tab")
        }
        "bspace" | "backspace" => Some("backspace"),
        "dc" | "delete" => Some("delete"),
        "ic" | "insert" => Some("insert"),
        _ => None,
    };
    let key = match named {
        Some(name) => name.to_owned(),
        None if rest.chars().count() == 1 => {
            shift |= alt && !control && rest.chars().all(char::is_uppercase);
            if control || alt {
                rest.to_lowercase()
            } else {
                rest.to_owned()
            }
        }
        None => {
            let lower = rest.to_ascii_lowercase();
            let function = lower
                .strip_prefix('f')
                .and_then(|number| number.parse::<u8>().ok())
                .is_some_and(|number| (1..=12).contains(&number));
            if function { lower } else { return None }
        }
    };
    let mut modifiers = Vec::new();
    if control {
        modifiers.push("ctrl");
    }
    if alt {
        modifiers.push("alt");
    }
    if shift {
        modifiers.push("shift");
    }
    Some(modifier_step(&modifiers, &key))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord_of(import: &Import, action: &str) -> Vec<String> {
        import
            .bindings
            .iter()
            .filter(|binding| binding.action == action)
            .map(|binding| binding.chord.to_string())
            .collect()
    }

    #[test]
    fn only_the_users_repeating_bindings_are_noted() {
        assert_eq!(parse("", true).notes, []);
        assert_eq!(parse("bind r source-file x\n", true).notes, []);
        assert_eq!(parse("bind -r h select-pane -L\n", true).notes.len(), 1);
    }

    #[test]
    fn the_defaults_import_without_problems() {
        let import = parse("", true);
        assert!(import.unsupported_actions.is_empty(), "{import:?}");
        assert!(import.unsupported_syntax.is_empty(), "{import:?}");
        assert_eq!(chord_of(&import, "new_tab"), ["ctrl-b c"]);
        assert_eq!(chord_of(&import, "split_right"), ["ctrl-b %"]);
        assert_eq!(chord_of(&import, "split_down"), ["ctrl-b \""]);
        assert_eq!(chord_of(&import, "select_tab1"), ["ctrl-b 0"]);
        assert_eq!(chord_of(&import, SEND_KEY), ["ctrl-b ctrl-b"]);
        assert_eq!(import.resolve().conflicts, []);
    }

    #[test]
    fn a_changed_prefix_moves_every_prefix_binding_and_the_pass_through() {
        let import = parse(
            "set -g prefix C-a\nunbind C-b\nbind C-a send-prefix\nbind -n M-Left select-pane -L\n",
            true,
        );
        assert_eq!(chord_of(&import, "new_tab"), ["ctrl-a c"]);
        assert_eq!(chord_of(&import, SEND_KEY), ["ctrl-a ctrl-a"]);
        assert_eq!(
            chord_of(&import, "focus_pane_left"),
            ["ctrl-a left", "alt-left"]
        );
        assert!(import.unsupported_actions.is_empty(), "{import:?}");
    }

    #[test]
    fn root_bindings_stay_direct_and_prefix_bindings_stay_prefixed() {
        let import = parse("bind -n C-t new-window\nbind t new-window\n", false);
        assert_eq!(chord_of(&import, "new_tab"), ["ctrl-b t", "ctrl-t"]);
    }

    #[test]
    fn base_index_decides_which_window_a_number_selects() {
        let import = parse("set -g base-index 1\n", true);
        assert_eq!(chord_of(&import, "select_tab1"), ["ctrl-b 1"]);
        assert_eq!(chord_of(&import, "select_tab9"), ["ctrl-b 9"]);
        assert_eq!(chord_of(&import, "select_tab9").len(), 1);
    }

    #[test]
    fn custom_key_tables_become_longer_sequences() {
        let import = parse(
            "bind g switch-client -T goto\nbind -T goto c new-window\nbind -T goto v split-window -h\n",
            false,
        );
        assert_eq!(chord_of(&import, "new_tab"), ["ctrl-b g c"]);
        assert_eq!(chord_of(&import, "split_right"), ["ctrl-b g v"]);
    }

    #[test]
    fn unsupported_commands_and_syntax_are_reported_with_the_line() {
        let import = parse(
            "bind r source-file ~/.tmux.conf\nbind y run-shell 'x'\nbind C-z new-window \\; split-window\nbind -T copy-mode-vi v send -X begin-selection\nbind Foo new-window\nsource-file ~/more.conf\n",
            false,
        );
        let actions: Vec<_> = import
            .unsupported_actions
            .iter()
            .map(|issue| issue.origin.as_str())
            .collect();
        assert!(actions.iter().any(|origin| origin.contains("run-shell")));
        assert!(actions.iter().any(|origin| origin.contains("C-z")));
        assert!(
            actions
                .iter()
                .any(|origin| origin.starts_with("key table copy-mode-vi"))
        );
        assert!(
            import
                .unsupported_syntax
                .iter()
                .any(|issue| issue.origin.contains("Foo"))
        );
        assert!(
            import
                .unsupported_syntax
                .iter()
                .any(|issue| issue.origin.contains("source-file"))
        );
        assert_eq!(import.bindings, []);
    }

    #[test]
    fn a_later_binding_for_the_same_key_replaces_the_earlier_one() {
        let import = parse("bind c split-window -h\n", true);
        assert_eq!(chord_of(&import, "split_right"), ["ctrl-b %", "ctrl-b c"]);
        assert_eq!(chord_of(&import, "new_tab"), Vec::<String>::new());
    }

    #[test]
    fn a_standalone_key_that_is_also_the_prefix_is_a_conflict() {
        let import = parse("bind -n C-b new-window\n", true);
        let resolution = import.resolve();
        assert_ne!(resolution.conflicts, []);
        assert!(resolution.conflicts[0].reason.contains("sequence"));
        assert!(
            resolution.table.contains_key("new_tab")
                || resolution.table.contains_key("split_right")
        );
    }

    #[test]
    fn alt_bindings_that_differ_only_in_shift_both_survive() {
        let import = parse(
            "bind -n M-h select-pane -L\nbind -n M-H resize-pane -L\n",
            false,
        );
        assert_eq!(chord_of(&import, "focus_pane_left"), ["alt-h"]);
        assert_eq!(chord_of(&import, "resize_pane_left"), ["alt-shift-h"]);
    }

    #[test]
    fn a_prefix_that_text_fields_also_use_keeps_its_pass_through() {
        let resolution = parse("set -g prefix C-a\nbind C-a send-prefix\n", true).resolve();
        assert_eq!(resolution.conflicts, []);
        assert!(resolution.table.contains_key(SEND_KEY));
    }

    #[test]
    fn a_new_window_or_split_that_runs_a_command_is_reported() {
        let import = parse(
            "bind g new-window -n git lazygit\nbind h split-window -h 'htop'\nbind j new-window -c '#{pane_current_path}' -n shell\n",
            false,
        );
        assert_eq!(chord_of(&import, "new_tab"), ["ctrl-b j"]);
        assert_eq!(import.bindings.len(), 1);
        assert_eq!(import.unsupported_actions.len(), 2, "{import:?}");
    }

    #[test]
    fn a_full_size_split_keeps_its_direction_and_is_noted() {
        let import = parse(
            "bind a split-window -f -h\nbind b split-window -hf -c '#{pane_current_path}'\n",
            false,
        );
        assert_eq!(chord_of(&import, "split_right"), ["ctrl-b a", "ctrl-b b"]);
        assert_eq!(import.bindings.len(), 2);
        assert_eq!(import.notes.len(), 2, "{import:?}");
    }

    #[test]
    fn a_command_aimed_at_another_pane_or_window_is_reported() {
        let import = parse(
            "bind a kill-pane -t 2\nbind b kill-window -t:2\nbind c split-window -h -t 1\nbind d resize-pane -t 2 -L\nbind e rename-window -t 2 logs\n",
            false,
        );
        assert_eq!(import.bindings, []);
        assert_eq!(import.unsupported_actions.len(), 5, "{import:?}");
    }

    #[test]
    fn relative_window_targets_move_between_tabs() {
        let import = parse(
            "bind g select-window -t +1\nbind h select-window -t :-1\nbind i select-window -t:+\nbind j select-window -t +2\n",
            false,
        );
        assert_eq!(chord_of(&import, "next_tab"), ["ctrl-b g", "ctrl-b i"]);
        assert_eq!(chord_of(&import, "previous_tab"), ["ctrl-b h"]);
        assert_eq!(import.bindings.len(), 3);
        assert_eq!(import.unsupported_actions.len(), 1, "{import:?}");
    }

    #[test]
    fn an_unfinished_bind_line_is_reported() {
        let import = parse("bind -T\nbind -N\nbind\nbind -n C-t new-window\n", false);
        assert_eq!(chord_of(&import, "new_tab"), ["ctrl-t"]);
        assert_eq!(import.unsupported_syntax.len(), 3, "{import:?}");
    }

    #[test]
    fn shifted_symbols_and_named_keys_translate() {
        assert_eq!(key_step("C-M-Left").as_deref(), Some("ctrl-alt-left"));
        assert_eq!(key_step("^a").as_deref(), Some("ctrl-a"));
        assert_eq!(key_step("%").as_deref(), Some("%"));
        assert_eq!(key_step("BTab").as_deref(), Some("shift-tab"));
        assert_eq!(key_step("F5").as_deref(), Some("f5"));
        assert_eq!(key_step("Nonsense"), None);
    }
}
