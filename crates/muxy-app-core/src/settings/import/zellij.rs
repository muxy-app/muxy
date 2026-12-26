use std::collections::{BTreeMap, VecDeque};

use super::{Import, Issue, modifier_step};

const DEFAULTS: &str = r#"
keybinds {
    normal {
        bind "Ctrl p" { SwitchToMode "pane"; }
        bind "Ctrl t" { SwitchToMode "tab"; }
        bind "Ctrl n" { SwitchToMode "resize"; }
        bind "Ctrl g" { SwitchToMode "locked"; }
        bind "Ctrl q" { Quit; }
        bind "Alt n" { NewPane; }
        bind "Alt f" { ToggleFloatingPanes; }
        bind "Alt i" { MoveTab "Left"; }
        bind "Alt o" { MoveTab "Right"; }
        bind "Alt h" "Alt Left" { MoveFocusOrTab "Left"; }
        bind "Alt l" "Alt Right" { MoveFocusOrTab "Right"; }
        bind "Alt j" "Alt Down" { MoveFocus "Down"; }
        bind "Alt k" "Alt Up" { MoveFocus "Up"; }
    }
    pane {
        bind "h" "Left" { MoveFocus "Left"; }
        bind "l" "Right" { MoveFocus "Right"; }
        bind "j" "Down" { MoveFocus "Down"; }
        bind "k" "Up" { MoveFocus "Up"; }
        bind "p" { SwitchFocus; }
        bind "n" { NewPane; SwitchToMode "Normal"; }
        bind "d" { NewPane "Down"; SwitchToMode "Normal"; }
        bind "r" { NewPane "Right"; SwitchToMode "Normal"; }
        bind "x" { CloseFocus; SwitchToMode "Normal"; }
        bind "f" { ToggleFocusFullscreen; SwitchToMode "Normal"; }
        bind "w" { ToggleFloatingPanes; SwitchToMode "Normal"; }
        bind "e" { TogglePaneEmbedOrFloating; SwitchToMode "Normal"; }
    }
    tab {
        bind "h" "Left" "Up" "k" { GoToPreviousTab; }
        bind "l" "Right" "Down" "j" { GoToNextTab; }
        bind "n" { NewTab; SwitchToMode "Normal"; }
        bind "x" { CloseTab; SwitchToMode "Normal"; }
        bind "r" { SwitchToMode "RenameTab"; TabNameInput 0; }
        bind "1" { GoToTab 1; SwitchToMode "Normal"; }
        bind "2" { GoToTab 2; SwitchToMode "Normal"; }
        bind "3" { GoToTab 3; SwitchToMode "Normal"; }
        bind "4" { GoToTab 4; SwitchToMode "Normal"; }
        bind "5" { GoToTab 5; SwitchToMode "Normal"; }
        bind "6" { GoToTab 6; SwitchToMode "Normal"; }
        bind "7" { GoToTab 7; SwitchToMode "Normal"; }
        bind "8" { GoToTab 8; SwitchToMode "Normal"; }
        bind "9" { GoToTab 9; SwitchToMode "Normal"; }
    }
    locked {
        bind "Ctrl g" { SwitchToMode "normal"; }
    }
    resize {
        bind "h" "Left" { Resize "Left"; }
        bind "j" "Down" { Resize "Down"; }
        bind "k" "Up" { Resize "Up"; }
        bind "l" "Right" { Resize "Right"; }
    }
}
"#;

const MODES: [&str; 14] = [
    "normal",
    "locked",
    "resize",
    "pane",
    "move",
    "tab",
    "scroll",
    "search",
    "entersearch",
    "renametab",
    "renamepane",
    "renamesession",
    "session",
    "tmux",
];

#[derive(Debug)]
struct Node {
    name: String,
    args: Vec<String>,
    props: BTreeMap<String, String>,
    children: Vec<Node>,
    line: usize,
}

struct Reader<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
    line: usize,
}

impl Reader<'_> {
    fn bump(&mut self) -> Option<char> {
        let next = self.chars.next();
        if next == Some('\n') {
            self.line += 1;
        }
        next
    }

    fn skip_inline(&mut self) {
        loop {
            match self.chars.peek() {
                Some(' ' | '\t' | '\u{feff}') => {
                    self.bump();
                }
                Some('\\') => {
                    self.bump();
                    while matches!(self.chars.peek(), Some(' ' | '\t')) {
                        self.bump();
                    }
                    if self.chars.peek() == Some(&'\r') {
                        self.bump();
                    }
                    if self.chars.peek() == Some(&'\n') {
                        self.bump();
                    }
                }
                _ => break,
            }
        }
    }

    fn comment(&mut self) -> Result<bool, String> {
        let mut lookahead = self.chars.clone();
        if lookahead.next() != Some('/') {
            return Ok(false);
        }
        match lookahead.next() {
            Some('/') => {
                self.bump();
                self.bump();
                while let Some(&next) = self.chars.peek() {
                    if next == '\n' {
                        break;
                    }
                    self.bump();
                }
                Ok(true)
            }
            Some('*') => {
                self.bump();
                self.bump();
                let mut depth = 1;
                while depth > 0 {
                    match (self.bump(), self.chars.peek()) {
                        (Some('*'), Some('/')) => {
                            self.bump();
                            depth -= 1;
                        }
                        (Some('/'), Some('*')) => {
                            self.bump();
                            depth += 1;
                        }
                        (None, _) => return Err("unterminated comment".into()),
                        _ => {}
                    }
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.bump();
        let mut text = String::new();
        loop {
            match self.bump() {
                Some('"') => return Ok(text),
                Some('\\') => match self.bump() {
                    Some('n') => text.push('\n'),
                    Some('t') => text.push('\t'),
                    Some('r') => text.push('\r'),
                    Some(other) => text.push(other),
                    None => return Err("unterminated string".into()),
                },
                Some(other) => text.push(other),
                None => return Err("unterminated string".into()),
            }
        }
    }

    fn bare(&mut self) -> String {
        let mut text = String::new();
        while let Some(&next) = self.chars.peek() {
            if next.is_whitespace() || matches!(next, '{' | '}' | ';' | '"' | '=' | '(' | ')') {
                break;
            }
            text.push(next);
            self.bump();
        }
        text
    }

    fn value(&mut self) -> Result<String, String> {
        if self.chars.peek() == Some(&'(') {
            while let Some(next) = self.bump() {
                if next == ')' {
                    break;
                }
            }
        }
        match self.chars.peek() {
            Some('"') => self.string(),
            Some(_) => {
                let text = self.bare();
                if text.is_empty() {
                    return Err(format!("unexpected character on line {}", self.line));
                }
                Ok(text)
            }
            None => Err("unexpected end of file".into()),
        }
    }

    fn nodes(&mut self, nested: bool, depth: usize) -> Result<Vec<Node>, String> {
        if depth > 16 {
            return Err("blocks are nested too deeply".into());
        }
        let mut nodes = Vec::new();
        let mut skip_next = false;
        loop {
            while matches!(self.chars.peek(), Some(c) if c.is_whitespace() || *c == ';') {
                self.bump();
            }
            if self.comment()? {
                continue;
            }
            match self.chars.peek() {
                None if nested => return Err("a block is not closed".into()),
                None => return Ok(nodes),
                Some('}') => {
                    if !nested {
                        return Err(format!("unexpected }} on line {}", self.line));
                    }
                    self.bump();
                    return Ok(nodes);
                }
                Some('/') => {
                    let mut lookahead = self.chars.clone();
                    lookahead.next();
                    if lookahead.next() == Some('-') {
                        self.bump();
                        self.bump();
                        skip_next = true;
                        continue;
                    }
                    return Err(format!("unexpected / on line {}", self.line));
                }
                _ => {}
            }
            let line = self.line;
            let name = self.value()?;
            let mut node = Node {
                name,
                args: Vec::new(),
                props: BTreeMap::new(),
                children: Vec::new(),
                line,
            };
            loop {
                self.skip_inline();
                if self.comment()? {
                    continue;
                }
                match self.chars.peek() {
                    None | Some('\n' | '\r' | ';' | '}') => break,
                    Some('{') => {
                        self.bump();
                        node.children = self.nodes(true, depth + 1)?;
                        break;
                    }
                    Some(_) => {
                        let first = self.value()?;
                        if self.chars.peek() == Some(&'=') {
                            self.bump();
                            let value = self.value()?;
                            node.props.insert(first, value);
                        } else {
                            node.args.push(first);
                        }
                    }
                }
            }
            if skip_next {
                skip_next = false;
            } else {
                nodes.push(node);
            }
        }
    }
}

fn read(source: &str) -> Result<Vec<Node>, String> {
    let mut reader = Reader {
        chars: source.chars().peekable(),
        line: 1,
    };
    reader.nodes(false, 0)
}

#[derive(Clone, Debug)]
struct Action {
    name: String,
    args: Vec<String>,
}

#[derive(Clone, Debug)]
struct Bind {
    actions: Vec<Action>,
    user: bool,
    origin: String,
}

#[derive(Default)]
struct State {
    modes: BTreeMap<String, BTreeMap<String, Bind>>,
    unlock_first: bool,
    import: Import,
}

pub(super) fn parse(text: &str, defaults: bool) -> Import {
    let mut state = State::default();
    if defaults {
        match read(DEFAULTS) {
            Ok(nodes) => state.apply(&nodes, false, true),
            Err(error) => state
                .import
                .unsupported_syntax
                .push(Issue::new("defaults", error)),
        }
    }
    let mut clear = false;
    match read(text) {
        Ok(nodes) => {
            clear = nodes.iter().any(|node| {
                node.name == "keybinds"
                    && node
                        .props
                        .get("clear-defaults")
                        .is_some_and(|value| value == "true")
            });
            state.apply(&nodes, true, !clear);
            state.default_mode(&nodes);
        }
        Err(error) => state
            .import
            .unsupported_syntax
            .push(Issue::new("KDL", error)),
    }
    let _ = clear;
    state.finish();
    state.import
}

impl State {
    fn apply(&mut self, nodes: &[Node], user: bool, keep_defaults: bool) {
        for node in nodes.iter().filter(|node| node.name == "keybinds") {
            if user {
                if node
                    .props
                    .get("preset")
                    .is_some_and(|preset| preset != "default")
                {
                    self.import.unsupported_syntax.push(Issue::new(
                        format!("line {}: keybinds preset", node.line),
                        "only the default preset is the base of an import",
                    ));
                }
                if !keep_defaults {
                    self.modes.clear();
                }
            }
            for child in &node.children {
                if child.name == "unbind" {
                    let all: Vec<String> = MODES.iter().map(|mode| (*mode).to_owned()).collect();
                    self.unbind(&all, &child.args);
                }
            }
            for child in &node.children {
                match child.name.as_str() {
                    "unbind" => {}
                    "shared" => self.container(child, &MODES.map(String::from), user),
                    "shared_except" => {
                        let modes: Vec<String> = MODES
                            .iter()
                            .filter(|mode| {
                                !child.args.iter().any(|arg| arg.eq_ignore_ascii_case(mode))
                            })
                            .map(|mode| (*mode).to_owned())
                            .collect();
                        self.container(child, &modes, user);
                    }
                    "shared_among" => {
                        let modes: Vec<String> = child
                            .args
                            .iter()
                            .map(|arg| arg.to_ascii_lowercase())
                            .collect();
                        self.container(child, &modes, user);
                    }
                    mode if MODES.contains(&mode.to_ascii_lowercase().as_str()) => {
                        let mode = mode.to_ascii_lowercase();
                        if child
                            .props
                            .get("clear-defaults")
                            .is_some_and(|value| value == "true")
                        {
                            self.modes.remove(&mode);
                        }
                        self.container(child, std::slice::from_ref(&mode), user);
                    }
                    other if user => self.import.unsupported_syntax.push(Issue::new(
                        format!("line {}: {other}", child.line),
                        "unknown keybinds node",
                    )),
                    _ => {}
                }
            }
        }
    }

    fn default_mode(&mut self, nodes: &[Node]) {
        let Some((line, mode)) = nodes
            .iter()
            .rev()
            .filter(|node| node.name == "default_mode")
            .find_map(|node| Some((node.line, node.args.first()?)))
        else {
            return;
        };
        match mode.to_ascii_lowercase().as_str() {
            "locked" => self.unlock_first = true,
            "normal" => {}
            _ => self.import.unsupported_syntax.push(Issue::new(
                format!("line {line}: default_mode {mode}"),
                "only the normal and locked default modes are followed",
            )),
        }
    }

    fn unbind(&mut self, modes: &[String], keys: &[String]) {
        for mode in modes {
            if let Some(binds) = self.modes.get_mut(mode) {
                for key in keys {
                    if let Some(step) = key_step(key) {
                        binds.remove(&step);
                    }
                }
            }
        }
    }

    fn container(&mut self, node: &Node, modes: &[String], user: bool) {
        for child in &node.children {
            match child.name.as_str() {
                "unbind" => self.unbind(modes, &child.args),
                "bind" => {
                    let actions: Vec<Action> = child
                        .children
                        .iter()
                        .map(|action| Action {
                            name: action.name.clone(),
                            args: action.args.clone(),
                        })
                        .collect();
                    for key in &child.args {
                        let origin = format!("line {}: bind \"{key}\"", child.line);
                        let Some(step) = key_step(key) else {
                            if user {
                                self.import.unsupported_syntax.push(Issue::new(
                                    origin,
                                    format!("the key {key:?} is not recognised"),
                                ));
                            }
                            continue;
                        };
                        for mode in modes {
                            self.modes.entry(mode.clone()).or_default().insert(
                                step.clone(),
                                Bind {
                                    actions: actions.clone(),
                                    user,
                                    origin: origin.clone(),
                                },
                            );
                        }
                    }
                }
                other if user => self.import.unsupported_syntax.push(Issue::new(
                    format!("line {}: {other}", child.line),
                    "only bind and unbind are read inside a mode",
                )),
                _ => {}
            }
        }
    }

    fn finish(&mut self) {
        let root = if self.unlock_first {
            "locked"
        } else {
            "normal"
        };
        let mut leads: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
        leads.insert(root.into(), vec![Vec::new()]);
        let mut queue = VecDeque::from([(root.to_owned(), 0usize)]);
        let mut sticky: BTreeMap<String, usize> = BTreeMap::new();
        let mut done: Vec<String> = Vec::new();
        while let Some((mode, depth)) = queue.pop_front() {
            if done.contains(&mode) || depth > 3 {
                continue;
            }
            done.push(mode.clone());
            let Some(binds) = self.modes.get(&mode).cloned() else {
                continue;
            };
            let mode_leads = leads.get(&mode).cloned().unwrap_or_default();
            for (step, bind) in binds {
                let chords: Vec<Vec<String>> = mode_leads
                    .iter()
                    .map(|lead| lead.iter().cloned().chain([step.clone()]).collect())
                    .collect();
                let switch = bind
                    .actions
                    .iter()
                    .filter(|action| action.name == "SwitchToMode")
                    .filter_map(|action| action.args.first())
                    .map(|name| name.to_ascii_lowercase())
                    .next_back();
                let others: Vec<&Action> = bind
                    .actions
                    .iter()
                    .filter(|action| action.name != "SwitchToMode")
                    .collect();
                if others.is_empty() {
                    match switch {
                        Some(target) if target != root && target != mode => {
                            let entries = leads.entry(target.clone()).or_default();
                            let shortest = entries.first().map(Vec::len);
                            entries.extend(chords.into_iter().filter(|chord| {
                                shortest.is_none_or(|length| chord.len() == length)
                            }));
                            queue.push_back((target, depth + 1));
                        }
                        _ => {}
                    }
                    continue;
                }
                if mode == "locked" && root != "locked" {
                    continue;
                }
                match translate(&others, switch.as_deref(), root) {
                    Ok(action) => {
                        if mode != root && switch.as_deref() != Some(root) {
                            *sticky.entry(mode.clone()).or_default() += 1;
                        }
                        for chord in &chords {
                            self.import.bind(action, chord, &bind.origin);
                        }
                    }
                    Err(reason) if bind.user => {
                        let issue = Issue::new(bind.origin.clone(), reason);
                        if !self.import.unsupported_actions.contains(&issue) {
                            self.import.unsupported_actions.push(issue);
                        }
                    }
                    Err(_) => {}
                }
            }
        }
        if !self.unlock_first {
            self.report_locked();
        }
        for (mode, count) in sticky {
            self.import.notes.push(Issue::new(
                format!("{mode} mode"),
                format!(
                    "{count} shortcuts keep the mode active in Zellij; in Muxy each one runs once and the entry shortcut is pressed again"
                ),
            ));
        }
        self.report_unreachable(&done);
    }

    fn report_unreachable(&mut self, done: &[String]) {
        let unreachable: Vec<(String, usize)> = self
            .modes
            .iter()
            .filter(|(mode, _)| !done.contains(mode) && mode.as_str() != "locked")
            .map(|(mode, binds)| {
                (
                    mode.clone(),
                    binds.values().filter(|bind| bind.user).count(),
                )
            })
            .filter(|(_, count)| *count > 0)
            .collect();
        for (mode, count) in unreachable {
            self.import.unsupported_actions.push(Issue::new(
                format!("{mode} mode"),
                format!("{count} bindings are not imported; no shortcut enters this mode"),
            ));
        }
    }

    fn report_locked(&mut self) {
        for bind in self
            .modes
            .get("locked")
            .into_iter()
            .flat_map(BTreeMap::values)
        {
            let handled = self
                .import
                .bindings
                .iter()
                .any(|binding| binding.origin == bind.origin)
                || self
                    .import
                    .unsupported_actions
                    .iter()
                    .any(|issue| issue.origin == bind.origin);
            if bind.user
                && !handled
                && bind
                    .actions
                    .iter()
                    .any(|action| action.name != "SwitchToMode")
            {
                self.import.unsupported_actions.push(Issue::new(
                    bind.origin.clone(),
                    "Muxy has no locked mode, so this binding is not imported",
                ));
            }
        }
    }
}

fn translate(
    actions: &[&Action],
    switch: Option<&str>,
    root: &str,
) -> Result<&'static str, String> {
    if let [action] = actions
        && action.name == "TabNameInput"
        && switch == Some("renametab")
    {
        return Ok("rename_tab");
    }
    if matches!(switch, Some(target) if target != "normal" && target != root) {
        return Err("the shortcut also enters another mode".into());
    }
    let [action] = actions else {
        return Err("several actions cannot run as one Muxy action".into());
    };
    let arg = action.args.first().map(String::as_str);
    let direction = |ids: [&'static str; 4]| match arg {
        Some("Left") => Ok(ids[0]),
        Some("Right") => Ok(ids[1]),
        Some("Up") => Ok(ids[2]),
        Some("Down") => Ok(ids[3]),
        _ => Err(format!(
            "{} {} has no Muxy equivalent",
            action.name,
            arg.unwrap_or("")
        )),
    };
    match action.name.as_str() {
        "NewPane" => match arg.map(str::to_ascii_lowercase).as_deref() {
            Some("down") => Ok("split_down"),
            Some("right") | None => Ok("split_right"),
            Some(other) => Err(format!("NewPane {other} has no Muxy equivalent")),
        },
        "MoveFocus" | "MoveFocusOrTab" => direction([
            "focus_pane_left",
            "focus_pane_right",
            "focus_pane_up",
            "focus_pane_down",
        ]),
        "Resize" => direction([
            "resize_pane_left",
            "resize_pane_right",
            "resize_pane_up",
            "resize_pane_down",
        ]),
        "GoToNextTab" => Ok("next_tab"),
        "GoToPreviousTab" => Ok("previous_tab"),
        "GoToTab" => match arg.and_then(|number| number.parse::<u8>().ok()) {
            Some(1) => Ok("select_tab1"),
            Some(2) => Ok("select_tab2"),
            Some(3) => Ok("select_tab3"),
            Some(4) => Ok("select_tab4"),
            Some(5) => Ok("select_tab5"),
            Some(6) => Ok("select_tab6"),
            Some(7) => Ok("select_tab7"),
            Some(8) => Ok("select_tab8"),
            Some(9) => Ok("select_tab9"),
            _ => Err("this tab number has no Muxy shortcut".into()),
        },
        "NewTab" => Ok("new_tab"),
        "CloseTab" => Ok("close_tab"),
        "CloseFocus" => Ok("close_pane"),
        "ToggleFocusFullscreen" => Ok("toggle_zoom_pane"),
        "ToggleFloatingPanes" => Ok("toggle_floating_terminals"),
        "TogglePaneEmbedOrFloating" => Ok("float_pane"),
        "MoveTab" => match arg {
            Some("Left") => Ok("move_tab_left"),
            Some("Right") => Ok("move_tab_right"),
            _ => Err("MoveTab has no Muxy equivalent here".into()),
        },
        "FocusNextPane" | "SwitchFocus" => Ok("focus_next_pane"),
        "FocusPreviousPane" => Ok("focus_previous_pane"),
        "Detach" => Ok("detach_terminal"),
        "Quit" => Ok("quit"),
        "Clear" => Ok("clear_screen"),
        "Copy" => Ok("copy"),
        "ScrollToBottom" => Ok("scroll_to_bottom"),
        "ScrollToTop" => Ok("scroll_to_top"),
        "ScrollToNextPrompt" => Ok("next_prompt"),
        "ScrollToPreviousPrompt" => Ok("previous_prompt"),
        other => Err(format!("{other} has no Muxy equivalent")),
    }
}

fn key_step(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let (key, modifiers) = words.split_last()?;
    let mut mapped = Vec::new();
    for modifier in modifiers {
        mapped.push(match modifier.to_ascii_lowercase().as_str() {
            "ctrl" => "ctrl",
            "alt" => "alt",
            "shift" => "shift",
            "super" => "cmd",
            _ => return None,
        });
    }
    let named = match key.to_ascii_lowercase().as_str() {
        "left" => Some("left"),
        "right" => Some("right"),
        "up" => Some("up"),
        "down" => Some("down"),
        "home" => Some("home"),
        "end" => Some("end"),
        "pageup" => Some("pageup"),
        "pagedown" => Some("pagedown"),
        "tab" => Some("tab"),
        "delete" | "del" => Some("delete"),
        "insert" => Some("insert"),
        "space" => Some("space"),
        "enter" => Some("enter"),
        "esc" => Some("escape"),
        "backspace" => Some("backspace"),
        _ => None,
    };
    let key = match named {
        Some(name) => name.to_owned(),
        None if key.chars().count() == 1 => {
            if mapped.is_empty() {
                (*key).to_owned()
            } else {
                if key.chars().all(char::is_uppercase) && !mapped.contains(&"shift") {
                    mapped.push("shift");
                }
                key.to_lowercase()
            }
        }
        None => {
            let lower = key.to_ascii_lowercase();
            let function = lower
                .strip_prefix('f')
                .and_then(|number| number.parse::<u8>().ok())
                .is_some_and(|number| (1..=12).contains(&number));
            if function { lower } else { return None }
        }
    };
    Some(modifier_step(&mapped, &key))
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
    fn the_defaults_import_mode_entries_as_sequence_prefixes() {
        let import = parse("", true);
        assert!(import.unsupported_actions.is_empty(), "{import:?}");
        assert!(import.unsupported_syntax.is_empty(), "{import:?}");
        assert_eq!(chords(&import, "new_tab"), ["ctrl-t n"]);
        assert_eq!(chords(&import, "split_down"), ["ctrl-p d"]);
        assert_eq!(chords(&import, "select_tab3"), ["ctrl-t 3"]);
        assert_eq!(chords(&import, "rename_tab"), ["ctrl-t r"]);
        assert_eq!(chords(&import, "quit"), ["ctrl-q"]);
        assert_eq!(chords(&import, "focus_pane_up").len(), 4);
        assert_eq!(import.resolve().conflicts, []);
        assert!(import.notes.iter().any(|note| note.origin == "pane mode"));
    }

    #[test]
    fn user_binds_override_defaults_and_clear_defaults_drops_them() {
        let user = "keybinds {\n  normal {\n    bind \"Ctrl a\" { NewTab; }\n    unbind \"Alt n\"\n  }\n}\n";
        let import = parse(user, true);
        assert_eq!(chords(&import, "new_tab"), ["ctrl-a", "ctrl-t n"]);
        assert!(
            chords(&import, "split_right")
                .iter()
                .all(|chord| chord != "alt-n")
        );

        let cleared = parse(
            "keybinds clear-defaults=true {\n normal { bind \"Alt t\" { NewTab; } }\n}",
            true,
        );
        assert_eq!(cleared.bindings.len(), 1);
        assert_eq!(chords(&cleared, "new_tab"), ["alt-t"]);
    }

    #[test]
    fn shared_nodes_apply_to_the_listed_modes_and_a_mode_reaches_its_keys_through_the_entry() {
        let user = r#"
keybinds clear-defaults=true {
    shared_except "locked" {
        bind "Ctrl g" { SwitchToMode "locked"; }
    }
    normal {
        bind "Ctrl a" { SwitchToMode "tab"; }
    }
    tab {
        bind "c" { NewTab; SwitchToMode "normal"; }
    }
    shared_among "tab" "pane" {
        bind "Alt w" { CloseFocus; }
    }
}
"#;
        let import = parse(user, false);
        assert_eq!(chords(&import, "new_tab"), ["ctrl-a c"]);
        assert_eq!(chords(&import, "close_pane"), ["ctrl-a alt-w"]);
        assert!(
            import
                .unsupported_actions
                .iter()
                .all(|issue| !issue.origin.contains("Ctrl g"))
        );
    }

    #[test]
    fn several_actions_unknown_actions_and_bad_kdl_are_reported() {
        let user = r#"
keybinds clear-defaults=true {
    normal {
        bind "Alt a" { NewPane; NewTab; }
        bind "Alt b" { LaunchPlugin "x"; }
        bind "Alt c" { NewTab; }
        bind "Alt Banana" { NewTab; }
    }
    scroll {
        bind "e" { EditScrollback; }
    }
}
"#;
        let import = parse(user, false);
        assert_eq!(chords(&import, "new_tab"), ["alt-c"]);
        assert_eq!(import.unsupported_actions.len(), 3, "{import:?}");
        assert!(
            import
                .unsupported_actions
                .iter()
                .any(|issue| issue.origin == "scroll mode")
        );
        assert_eq!(import.unsupported_syntax.len(), 1);

        let broken = parse("keybinds {", false);
        assert_eq!(broken.unsupported_syntax.len(), 1);
        assert_eq!(broken.bindings, []);
    }

    #[test]
    fn kdl_comments_continuations_and_slashdash_are_understood() {
        let user = "// c\nkeybinds clear-defaults=true { /* x */ normal {\n bind \"Alt a\" \\\n  { NewTab; } // trailing\n /-bind \"Alt b\" { NewPane; }\n } }";
        let import = parse(user, false);
        assert_eq!(chords(&import, "new_tab"), ["alt-a"]);
        assert_eq!(import.bindings.len(), 1);
    }

    #[test]
    fn modes_that_link_to_each_other_are_entered_by_the_shortest_way() {
        let user = r#"
keybinds clear-defaults=true {
    pane {
        bind "x" { CloseFocus; }
    }
    tab {
        bind "n" { NewTab; }
    }
    shared_except "locked" "pane" {
        bind "Ctrl p" { SwitchToMode "pane"; }
    }
    shared_except "locked" "tab" {
        bind "Ctrl t" { SwitchToMode "tab"; }
    }
    shared_among "normal" "pane" "tab" {
        bind "Alt p" { TogglePaneInGroup; }
    }
}
"#;
        let import = parse(user, false);
        assert_eq!(chords(&import, "close_pane"), ["ctrl-p x"]);
        assert_eq!(chords(&import, "new_tab"), ["ctrl-t n"]);
        let grouping = import
            .unsupported_actions
            .iter()
            .filter(|issue| issue.reason.contains("TogglePaneInGroup"));
        assert_eq!(grouping.count(), 1, "{import:?}");
    }

    #[test]
    fn other_new_panes_and_locked_mode_bindings_are_reported() {
        let user = r#"keybinds clear-defaults=true {
    normal {
        bind "Alt s" { NewPane "stacked"; }
        bind "Alt u" { NewPane "Up"; }
    }
    locked {
        bind "Ctrl g" { SwitchToMode "normal"; }
        bind "Alt t" { NewTab; }
    }
    shared_among "normal" "locked" {
        bind "Alt c" { NewTab; }
    }
}
"#;
        let import = parse(user, false);
        assert_eq!(chords(&import, "new_tab"), ["alt-c"]);
        assert_eq!(import.bindings.len(), 1);
        let origins: Vec<&str> = import
            .unsupported_actions
            .iter()
            .map(|issue| issue.origin.as_str())
            .collect();
        assert_eq!(
            origins,
            [
                "line 3: bind \"Alt s\"",
                "line 4: bind \"Alt u\"",
                "line 8: bind \"Alt t\""
            ]
        );
    }

    #[test]
    fn a_locked_default_mode_keeps_plain_letters_behind_the_unlock_key() {
        let user = r#"
default_mode "locked"
keybinds clear-defaults=true {
    locked {
        bind "Ctrl g" { SwitchToMode "normal"; }
    }
    pane {
        bind "n" { NewPane; SwitchToMode "locked"; }
    }
    session {
        bind "d" { Detach; }
    }
    shared_except "locked" {
        bind "Ctrl g" { SwitchToMode "locked"; }
        bind "Alt f" { ToggleFloatingPanes; }
    }
    shared_except "pane" "locked" {
        bind "p" { SwitchToMode "pane"; }
    }
    shared_except "session" "locked" {
        bind "o" { SwitchToMode "session"; }
    }
}
"#;
        let import = parse(user, true);
        assert_eq!(chords(&import, "split_right"), ["ctrl-g p n"]);
        assert_eq!(chords(&import, "detach_terminal"), ["ctrl-g o d"]);
        assert!(
            import
                .bindings
                .iter()
                .all(|binding| binding.chord.to_string().starts_with("ctrl-g ")),
            "{import:?}"
        );

        let stock = parse("default_mode \"locked\"", true);
        assert_eq!(chords(&stock, "new_tab"), ["ctrl-g ctrl-t n"]);
        assert_eq!(chords(&stock, "quit"), ["ctrl-g ctrl-q"]);
    }

    #[test]
    fn key_names_convert() {
        assert_eq!(key_step("Ctrl Alt a").as_deref(), Some("ctrl-alt-a"));
        assert_eq!(key_step("Alt Left").as_deref(), Some("alt-left"));
        assert_eq!(key_step("H").as_deref(), Some("H"));
        assert_eq!(key_step("Esc").as_deref(), Some("escape"));
        assert_eq!(key_step("Hyper x"), None);
    }

    #[test]
    fn alt_bindings_that_differ_only_in_shift_both_survive() {
        let import = parse(
            "keybinds clear-defaults=true {\n normal {\n bind \"Alt h\" { MoveFocus \"Left\"; }\n bind \"Alt H\" { Resize \"Left\"; }\n }\n}",
            true,
        );
        assert_eq!(chords(&import, "focus_pane_left"), ["alt-h"]);
        assert_eq!(chords(&import, "resize_pane_left"), ["alt-shift-h"]);
    }
}
