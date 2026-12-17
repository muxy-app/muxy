use std::collections::HashMap;

use muxy_app_core::{
    PaneId,
    settings::{KeyChord, Settings, TerminalAction, TerminalBindings},
};
use muxy_core::shortcuts::{ALL, ShortcutSettings};
use rune::{Chord, El, Key, KeyBinding, KeyEvent, KeyPredicate, KeySequence, Keymap, Shortcut, Tx};

use super::{Id, Msg, S, Win, all};
use crate::desktop::{Desktop, dispatch};
use crate::state::effects;

const SHIFTED: &str = "~!@#$%^&*()_+{}|:\"<>?";
const BASE: &str = "`1234567890-=[]\\;',./";

fn stroke(source: &str) -> Option<Chord> {
    let chord = source.parse::<KeyChord>().ok()?;
    let mut key = chord.as_str();
    let mut spec = String::new();
    while key != "-"
        && let Some((modifier, tail)) = key.split_once('-')
    {
        spec.push_str(modifier);
        spec.push('+');
        key = tail;
    }
    if key.len() == 1
        && let Some(i) = SHIFTED.find(key)
    {
        if !spec.contains("shift+") {
            spec.push_str("shift+");
        }
        spec.push(char::from(BASE.as_bytes()[i]));
    } else {
        spec.push_str(key);
    }
    spec.parse().ok()
}

fn sequence(keys: &str) -> Option<KeySequence> {
    let strokes = keys
        .split_whitespace()
        .map(stroke)
        .collect::<Option<Vec<_>>>()?;
    KeySequence::from_chords(strokes).ok()
}

pub(crate) fn menu_shortcut(keys: &str) -> Option<Shortcut> {
    let seq = sequence(keys)?;
    let [one] = seq.chords() else { return None };
    one.to_string().parse().ok()
}

fn priority(context: &str) -> u8 {
    match context {
        "Picker" | "Menu" | "QuickTerminalConfirmation" => 4,
        "TextInput" | "BareInput" | "MultilineInput" | "TerminalSearchInput" => 3,
        c if c.starts_with("WorkspaceTabs") || c.starts_with("QuickTerminal") || c == "true" => 1,
        "TerminalPane && !TextInput && !Picker" => 0,
        _ => 2,
    }
}

pub(crate) fn build(settings: &Settings, terminal: &TerminalBindings) -> Keymap {
    build_with(settings, terminal, None)
}
pub(crate) fn active(s: &S) -> Keymap {
    build_with(&s.settings, &s.terminal.keybindings, Some(s))
}
fn build_with(settings: &Settings, terminal: &TerminalBindings, s: Option<&S>) -> Keymap {
    let mut bindings = Vec::new();
    let mut add = |id: &str, scope: Option<&'static str>| {
        let context = scope.unwrap_or("true");
        for (alias, key) in settings.keymap.keys(id, scope).iter().enumerate() {
            if let Some(seq) = sequence(key) {
                bindings.push((context, alias, seq, id.to_owned()));
            }
        }
    };
    for def in ALL {
        for &scope in def.contexts {
            add(def.id, scope);
        }
    }
    for custom in &settings.commands {
        add(&custom.shortcut_id(), Some("WorkspaceTabs"));
    }

    if let Some(s) = s {
        for (id, _, _, key) in s.extension_keys() {
            if let Some(seq) = key.and_then(|k| sequence(&k))
                && !bindings.iter().any(|(_, _, other, _)| *other == seq)
            {
                bindings.push(("WorkspaceTabs", 0, seq, id));
            }
        }
    }
    for key in terminal.bindings.keys() {
        if let Some(seq) = sequence(key.as_str()) {
            bindings.push((
                "TerminalPane && !TextInput && !Picker",
                0,
                seq,
                format!("terminal.{key}"),
            ));
        }
    }

    bindings.sort_by_key(|(context, alias, ..)| (std::cmp::Reverse(priority(context)), *alias));
    let mut taken: HashMap<KeySequence, Vec<&str>> = HashMap::new();
    let mut map = Keymap::new();
    let mut prefixes = Vec::new();
    for (context, _, seq, id) in bindings {
        if let [first, _, ..] = seq.chords() {
            prefixes.push((*first, context));
        }
        let earlier = taken.entry(seq.clone()).or_default();
        if earlier.contains(&context) {
            continue;
        }
        if id.starts_with("terminal.") {
            earlier.extend(prefixes.iter().filter_map(|(first, scope)| {
                (seq.chords().first() == Some(first)).then_some(*scope)
            }));
        }
        let context = if id == Id::InsertPath.name() && context == "WorkspaceTabs" {
            "(WorkspaceTabs || InsertPath)"
        } else {
            context
        };
        let mut guard = context.to_owned();
        if !earlier.is_empty() {
            guard = format!("({context}) && !({})", earlier.join(" || "));
        }
        earlier.push(context);
        map.push(KeyBinding::new(seq, id).when(KeyPredicate::new(&guard)));
    }
    map
}

pub(crate) fn bind_commands(
    mut root: El,
    win: Win,
    commands: impl Iterator<Item = super::Command>,
) -> El {
    for command in commands {
        root = root.on_action_id(command.id(), move |d: &mut Desktop, tx| {
            dispatch(d, command.message(win), tx);
            true
        });
    }
    root.key_context("WorkspaceTabs")
}

pub(crate) fn workspace(root: El, s: &S, win: Win) -> El {
    let mut root = bind_commands(root, win, all());
    for custom in &s.settings.commands {
        let id = custom.id.clone();
        root = root.on_action_id(custom.shortcut_id(), move |d: &mut Desktop, tx| {
            dispatch(d, Msg::CustomCommand(win, id.clone()), tx);
            true
        });
    }
    for (id, _, _, _) in s.extension_keys() {
        root = root.on_action_id(id.clone(), move |d: &mut Desktop, tx| {
            if let Some(msg) = d.model.extension_key(&id) {
                dispatch(d, msg, tx);
            }
            true
        });
    }
    root.on_any_press(|_: &mut Desktop, button, _, tx| match button {
        rune::PointerButton::Back => tx.dispatch_action(Id::NavigateBack.name()),
        rune::PointerButton::Forward => tx.dispatch_action(Id::NavigateForward.name()),
        _ => {}
    })
}

fn default_chord(event: &KeyEvent) -> Option<KeyChord> {
    let mac = cfg!(target_os = "macos");
    let m = event.mods;
    if m.is_empty() {
        return None;
    }
    let mut name = String::new();
    for (modifier, held) in [
        ("cmd-", m.logo || mac && m.cmd),
        ("ctrl-", m.ctrl || !mac && m.cmd),
        ("alt-", m.alt),
        ("shift-", m.shift),
    ] {
        if held {
            name.push_str(modifier);
        }
    }
    match &event.key {
        Key::Enter => name.push_str("enter"),
        Key::Backspace => name.push_str("backspace"),
        Key::Home => name.push_str("home"),
        Key::End => name.push_str("end"),
        Key::Left => name.push_str("left"),
        Key::Right => name.push_str("right"),
        Key::PageUp => name.push_str("pageup"),
        Key::PageDown => name.push_str("pagedown"),
        Key::Command(c) => name.push(c.to_ascii_lowercase()),
        _ => return None,
    }
    name.parse().ok()
}

fn apply_binding(d: &mut Desktop, win: Win, pane: PaneId, key: &KeyChord, tx: &mut Tx) -> bool {
    let Some(action) = d.model.terminal.keybindings.action(key) else {
        return false;
    };
    if *action == TerminalAction::Unbind {
        return false;
    }
    if *action == TerminalAction::Paste {
        tx.dispatch_action(Id::Paste.name());
        return true;
    }
    send(d, Msg::TerminalBinding(win, pane, action.clone()), tx)
}

fn send(d: &mut Desktop, msg: Msg, tx: &mut Tx) -> bool {
    if !effects::dispatch(d, msg, tx) {
        tx.live_only();
    }
    true
}

pub(crate) fn terminal(mut host: El, pane: PaneId, win: Win, bindings: &TerminalBindings) -> El {
    let accepts_keys = move |d: &Desktop, tx: &Tx| {
        tx.key_on_focused()
            && d.model.active(win) == Some(pane)
            && d.model.preedit(win, pane).is_none()
    };
    if !bindings.bindings.is_empty() {
        let custom: Vec<_> = bindings
            .bindings
            .keys()
            .filter_map(|key| {
                Some((
                    stroke(key.as_str())?,
                    format!("terminal.{key}"),
                    key.clone(),
                ))
            })
            .collect();
        host = host.on_key_preview(move |d: &mut Desktop, ev, tx| {
            accepts_keys(d, tx)
                && tx.pending_key_sequence().is_none()
                && custom.iter().any(|(chord, id, key)| {
                    rune::StrokeRef::from_tx(ev, tx).matches(chord, tx.key_platform())
                        && tx.shortcut_label(id).is_some()
                        && apply_binding(d, win, pane, key, tx)
                })
        });
    }
    let input = move |d: &mut Desktop, ev: &KeyEvent, tx: &mut Tx, up| {
        d.model
            .key_input(win, pane, ev, tx, up)
            .is_some_and(|cmd| send(d, Msg::Session(win, cmd), tx))
    };
    host.focusable(true)
        .key_context("TerminalPane")
        .on_action_any(Id::Paste.name(), |tx| {
            tx.request_paste();
            tx.live_only();
            true
        })
        .on_drop_files(move |d, paths, tx| {
            crate::state::input::drop_content(
                d,
                pane,
                rune::ClipboardContent::new("").with_files(paths.to_vec()),
                tx,
            );
        })
        .on_drop_text(move |d, text, tx| {
            crate::state::input::drop_content(d, pane, rune::ClipboardContent::new(text), tx);
        })
        .on_action_any(Id::TextInputSelectAll.name(), |tx| {
            tx.dispatch_action(Id::SelectAll.name());
            true
        })
        .on_key(move |d: &mut Desktop, ev, tx| {
            accepts_keys(d, tx)
                && (default_chord(ev).is_some_and(|key| {
                    !d.model.terminal.keybindings.bindings.contains_key(&key)
                        && apply_binding(d, win, pane, &key, tx)
                }) || input(d, ev, tx, false))
        })
        .on_key_up(move |d, ev, tx| input(d, ev, tx, true))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, reason = "Catalog assertions")]

    use super::*;
    use muxy_ui_next::{
        TextInput,
        theme::{ColorScheme, Metrics},
    };
    use rune::{Env, KeyContext, Mods, Runtime, StrokeRef, TextEdit, col};

    fn context(tags: &str) -> KeyContext {
        tags.split_whitespace()
            .fold(KeyContext::new(), KeyContext::with_tag)
    }

    fn assert_action(map: &Keymap, ctx: &KeyContext, keys: &str, action: &str) {
        let chord = menu_shortcut(keys).expect(keys).to_chord();
        let matches: Vec<_> = map
            .bindings()
            .iter()
            .filter(|b| {
                b.predicate().is_none_or(|p| p.matches(ctx)) && b.sequence().chords() == [chord]
            })
            .map(KeyBinding::action)
            .collect();
        assert_eq!(matches, [Some(action)], "{keys} in {ctx:?}");
    }

    #[test]
    fn catalog_and_menu_resolve_one_action_in_every_declared_context() {
        let mut settings = Settings::default();
        let mut unused =
            (1..=24).flat_map(|n| [format!("ctrl-alt-f{n}"), format!("ctrl-alt-shift-f{n}")]);
        for def in ALL.iter().filter(|d| d.keys.is_empty()) {
            let key = unused.next().expect("spare chord").parse().expect("chord");
            settings.keymap = settings
                .keymap
                .with_binding(def.id, Some(key))
                .expect(def.id);
        }
        let map = build(&settings, &TerminalBindings::default());
        let mut contexts = std::collections::HashSet::new();
        for def in ALL {
            for &scope in def.contexts {
                let tag = scope.unwrap_or("").split_whitespace().next().unwrap_or("");
                let ctx = context(tag);
                let keys = if def.keys.is_empty() {
                    vec![
                        settings
                            .keymap
                            .binding(def.id)
                            .expect("assigned")
                            .to_string(),
                    ]
                } else {
                    muxy_core::shortcuts::Defaults.keys(def.id, scope)
                };
                for key in keys {
                    assert_action(&map, &ctx, &key, def.id);
                }
                contexts.insert(ctx);
            }
        }
        for tag in [
            "TerminalPane",
            "TextInput",
            "TextInput Picker",
            "Browser",
            "SettingsTab",
            "MultilineInput Composer",
        ] {
            contexts.insert(context(tag).with_tag("WorkspaceTabs"));
        }
        for ctx in contexts {
            assert!(map.detect_conflicts_in(&ctx).is_empty(), "{ctx:?}");
        }
    }

    #[test]
    fn shifted_symbols_and_minus_match_the_key_event_and_menu() {
        for (binding, key, mods) in [
            ("cmd--", '-', Mods::LOGO),
            ("cmd-+", '+', Mods::LOGO | Mods::SHIFT),
            ("ctrl-alt-{", '{', Mods::CTRL | Mods::ALT | Mods::SHIFT),
            ("cmd-shift-?", '?', Mods::LOGO | Mods::SHIFT),
        ] {
            let event = KeyEvent {
                key: Key::Command(key),
                mods,
            };
            let menu = menu_shortcut(binding).expect(binding);
            assert!(menu.to_chord().matches(&event), "{binding}");
            assert_eq!(
                sequence(binding).expect(binding).chords(),
                [menu.to_chord()]
            );
        }
    }

    #[test]
    fn a_prefix_waits_for_the_rest_of_a_chord_and_has_no_native_equivalent() {
        let keys = "ctrl-k ctrl-d";
        let map =
            Keymap::new().with_binding(KeyBinding::new(sequence(keys).expect("chord"), "split"));
        assert!(menu_shortcut(keys).is_none());
        let press = |c| KeyEvent {
            key: Key::Command(c),
            mods: Mods::CTRL,
        };
        let mut rt = Runtime::new(
            0,
            |_, _| {
                col().on_action_id("split", |n: &mut i32, _| {
                    *n += 1;
                    true
                })
            },
            (600.0, 400.0),
            Env::default(),
        )
        .with_keymap(map);
        rt.frame(0.0);
        rt.key(press('k'));
        rt.frame(0.0);
        assert!(rt.pending_key_sequence().is_some());
        assert_eq!(rt.state, 0);
        rt.key(press('d'));
        rt.frame(0.0);
        assert_eq!(rt.state, 1);
    }

    #[test]
    fn nested_contexts_win_over_workspace_and_editor_bindings() {
        let map = build(&Settings::default(), &TerminalBindings::default());
        for (tags, action) in [
            ("WorkspaceTabs", Id::NextTab),
            ("WorkspaceTabs TextInput Picker", Id::PopoverNextTab),
            ("WorkspaceTabs TextInput Picker", Id::PopoverConfirm),
            ("WorkspaceTabs Composer MultilineInput", Id::ComposerInsert),
            ("WorkspaceTabs Browser", Id::BrowserBack),
            ("WorkspaceTabs SettingsTab", Id::CloseSettings),
            ("WorkspaceTabs TextInput", Id::TextInputCopy),
        ] {
            assert_action(
                &map,
                &context(tags),
                action.definition().keys[0],
                action.name(),
            );
        }
        let event = KeyEvent {
            key: Key::Command('['),
            mods: Mods::CTRL,
        };
        let ctx = context("WorkspaceTabs TerminalPane");
        let matches = map.match_strokes(&[StrokeRef::from_event(&event)], &ctx, &[&ctx]);
        assert_eq!(matches.exact, [Some(Id::PreviousProject.name().into())]);
    }

    #[test]
    fn editor_selection_beats_a_rebound_workspace_action() {
        type Form = (TextEdit, usize);
        let mut settings = Settings::default();
        let chord = settings.keymap.chord(Id::TextInputSelectAll).cloned();
        settings.keymap = settings
            .keymap
            .with_binding(Id::NewTab.name(), chord)
            .expect("override");
        let map = build(&settings, &TerminalBindings::default());
        let mut rt = Runtime::new(
            (TextEdit::new("edit me"), 0),
            |s: &Form, _| {
                let k = ColorScheme::default().kit(Metrics::new(1.0));
                col()
                    .key_context("WorkspaceTabs")
                    .on_action_id(Id::NewTab.name(), |s: &mut Form, _| {
                        s.1 += 1;
                        true
                    })
                    .child(
                        TextInput::new("name", &s.0, |s: &mut Form| &mut s.0)
                            .label("Name")
                            .build(&k),
                    )
            },
            (600.0, 400.0),
            Env::default(),
        )
        .with_keymap(map);
        rt.frame(0.0);
        let event = KeyEvent {
            key: Key::Command('a'),
            mods: Mods::CMD,
        };
        let new_tab = all()
            .find(|c| c.shortcut == Some(Id::NewTab))
            .expect("command");
        assert!(
            new_tab
                .menu_shortcut(&settings.keymap)
                .expect("rebound")
                .to_chord()
                .matches(&event)
        );
        rt.key(event.clone());
        rt.frame(0.0);
        assert_eq!(rt.state.1, 1);
        rt.update(|_, tx| tx.focus("name", false));
        rt.frame(0.0);
        rt.key(event);
        rt.frame(0.0);
        assert_eq!(rt.state.1, 1);
        assert_eq!(rt.state.0.selected(), "edit me");
    }
}
