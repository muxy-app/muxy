use std::collections::BTreeMap;

use muxy_app_core::settings::Keymap;
use muxy_core::shortcuts::{ALL, Defaults};
use muxy_ui::runtime::{
    self, App, KeyBinding, KeyBindingContextPredicate as Predicate, TestAppContext,
};

use super::*;
use crate::views::workspace::bind_keys;

const UI_CONTEXTS: &[&str] = &[
    text_input::DEFAULT_CONTEXT,
    text_input::BARE_CONTEXT,
    text_input::MULTILINE_CONTEXT,
    picker::KEY_CONTEXT,
    components::BUTTON_CONTEXT,
    form::KEY_CONTEXT,
    menu::KEY_CONTEXT,
];

const APP_CONTEXTS: &[&str] = &[
    WORKSPACE,
    BROWSER,
    COMPOSER,
    QUICK_TERMINAL,
    QUICK_TERMINAL_CONFIRMATION,
    TERMINAL_PANE,
    TERMINAL_FIND_OPEN,
    TERMINAL_SEARCH_INPUT,
    SETTINGS_TAB,
];

fn check_contexts(predicate: &Predicate, id: &str) {
    match predicate {
        Predicate::Identifier(name) => {
            let name = name.as_ref();
            assert!(
                UI_CONTEXTS.contains(&name) || APP_CONTEXTS.contains(&name),
                "{id} uses unknown context {name}"
            );
        }
        Predicate::Not(inner) => check_contexts(inner, id),
        Predicate::And(left, right) | Predicate::Or(left, right) => {
            check_contexts(left, id);
            check_contexts(right, id);
        }
        other => panic!("unverified predicate for {id}: {other:?}"),
    }
}

#[test]
fn shortcut_predicates_use_contexts_installed_by_the_views() {
    for shortcut in ALL {
        let scopes = shortcut.key_contexts.iter().flat_map(|&contexts| contexts);
        for context in shortcut.contexts.iter().chain(scopes).flatten() {
            check_contexts(&Predicate::parse(context).unwrap(), shortcut.id);
        }
    }
}

#[test]
fn standalone_bindings_match_the_platform_defaults_for_every_ui_action() {
    let mut shipped = BTreeMap::new();
    for binding in muxy_ui::shortcuts::defaults() {
        shipped
            .entry((binding.action.name(), binding.context))
            .or_insert_with(Vec::new)
            .push(binding.key);
    }
    for shortcut in ALL {
        for &context in shortcut.contexts.iter().flatten() {
            if !UI_CONTEXTS.contains(&context) {
                continue;
            }
            let (_, action) = UI_ACTIONS
                .iter()
                .find(|(id, _)| id.name() == shortcut.id)
                .unwrap_or_else(|| panic!("no UI action for {}", shortcut.id));
            let keys = shipped.remove(&(action.name(), Some(context)));
            assert_eq!(
                keys,
                Some(Defaults.keys(shortcut.id, Some(context))),
                "{} in {context}",
                shortcut.id
            );
        }
    }
    assert!(shipped.is_empty(), "unmapped UI bindings: {shipped:?}");
}

fn bind_test_keys(cx: &mut App) {
    bind_keys(&Defaults, cx);
}

#[test]
fn built_in_shortcut_actions_are_registered_by_name() {
    let cx = TestAppContext::single();
    cx.update(bind_test_keys);
    cx.update(|cx| {
        let names = cx.all_action_names();
        let bindings = cx.key_bindings();
        let bindings = bindings.borrow();
        assert!(bindings.bindings().len() > 0);
        for binding in bindings.bindings() {
            let name = binding.action().name();
            assert!(names.contains(&name), "unregistered shortcut action {name}");
        }
    });
}

#[muxy_ui::test]
fn built_in_shortcuts_load(cx: &mut TestAppContext) {
    cx.update(bind_test_keys);
    cx.update(|cx| {
        let keymap = cx.key_bindings();
        let keymap = keymap.borrow();
        let mut loaded: Vec<_> = keymap.bindings().collect();
        for shortcut in ALL {
            assert!(
                shortcut.keys.len() <= shortcut.key_contexts.len(),
                "{}",
                shortcut.id
            );
            for (&key, &contexts) in shortcut.keys.iter().zip(shortcut.key_contexts) {
                assert!(!contexts.is_empty(), "{} {key}", shortcut.id);
                for &context in contexts {
                    let expected = KeyBinding::new(key, runtime::NoAction, context);
                    let Some(index) = loaded.iter().position(|actual| {
                        actual.keystrokes() == expected.keystrokes()
                            && actual.predicate() == expected.predicate()
                    }) else {
                        panic!("missing binding for {} {key} {context:?}", shortcut.id);
                    };
                    loaded.swap_remove(index);
                }
            }
        }
        assert!(loaded.is_empty(), "unexpected bindings: {loaded:?}");
    });
}

#[muxy_ui::test]
fn overriding_ui_keys_replaces_aliases_and_removes_displaced_bindings(cx: &mut TestAppContext) {
    let start = ShortcutId::TextInputDocumentStart;
    let displaced = ShortcutId::MenuOpenSubmenu;
    let keymap = Keymap::default();
    let replacement = keymap.chord(displaced).cloned();
    let keymap = keymap
        .with_binding(start.name(), Some("ctrl-f18".parse().unwrap()))
        .unwrap()
        .with_binding(ShortcutId::MenuHighlightNext.name(), replacement)
        .unwrap();
    cx.update(|cx| bind_keys(&keymap, cx));
    cx.update(|cx| {
        let bindings = cx.key_bindings();
        let bindings = bindings.borrow();
        let loaded: Vec<_> = bindings
            .bindings_for_action(&text_input::DocumentStart)
            .collect();
        assert_eq!(loaded.len(), start.definition().contexts.len());
        for &context in start.definition().contexts {
            let expected = KeyBinding::new("ctrl-f18", text_input::DocumentStart, context);
            assert!(loaded.iter().any(|binding| {
                binding.keystrokes() == expected.keystrokes()
                    && binding.predicate() == expected.predicate()
            }));
        }
        assert!(
            bindings
                .bindings_for_action(&menu::OpenSubmenu)
                .next()
                .is_none()
        );
        let next = bindings
            .bindings_for_action(&menu::HighlightNext)
            .next()
            .unwrap();
        let expected = KeyBinding::new(
            displaced.definition().keys[0],
            menu::HighlightNext,
            Some(menu::KEY_CONTEXT),
        );
        assert_eq!(next.keystrokes(), expected.keystrokes());
    });
}
