#![allow(clippy::expect_used, reason = "Test fixtures and assertions")]

use std::collections::HashSet;

use muxy_app_core::AppState;
use muxy_core::shortcuts::{ALL, WORKSPACE_CLIPBOARD_CONTEXT};

use super::*;
use crate::test_support::{Harness, stub_boot};

fn command(id: Id) -> Command {
    all().find(|c| c.shortcut == Some(id)).expect("command")
}

fn harness() -> Harness {
    Harness::new(stub_boot(AppState::bootstrap().expect("state")))
}

#[test]
fn command_ids_are_unique_and_reach_their_shortcut_slot() {
    let mut ids = HashSet::new();
    for c in all() {
        assert!(ids.insert(c.id()), "duplicate {}", c.id());
        assert_eq!(c.shortcut.is_none(), c.id() == ABOUT.id());
        if let Some(id) = c.shortcut {
            assert_eq!(id.definition().id, c.id());
        }
    }
}

#[test]
fn palette_and_menu_commands_have_translatable_titles() {
    for c in all() {
        assert!(
            !c.title().is_empty(),
            "missing translation key for {}",
            c.id()
        );
        if c.palette != Palette::Hidden {
            assert!(!c.keywords.is_empty(), "{} cannot be searched", c.id());
        }
    }
}

#[test]
fn every_workspace_shortcut_has_a_command() {
    let scopes = [
        None,
        Some("WorkspaceTabs"),
        Some("Browser"),
        Some(WORKSPACE_CLIPBOARD_CONTEXT),
    ];
    for def in ALL {
        if def.contexts.iter().any(|c| scopes.contains(c)) {
            assert!(all().any(|c| c.id() == def.id), "{}", def.id);
        }
    }
}

fn listed(h: &Harness, id: Id) -> Option<bool> {
    let c = command(id);
    let s = &h.desktop.model;
    (c.palette == Palette::Listed && c.visible(s)).then(|| c.available(s, Win::Main))
}

#[test]
fn palette_tracks_project_terminal_and_split_availability() {
    use Id as I;
    let mut h = harness();
    let terminal = [
        I::Find,
        I::FindNext,
        I::FindPrevious,
        I::PreviousPrompt,
        I::NextPrompt,
        I::SelectCommandOutput,
        I::ScrollToBottom,
        I::IncreaseFontSize,
        I::DecreaseFontSize,
        I::DetachTerminal,
    ];
    let focus = [
        I::FocusPaneLeft,
        I::FocusPaneRight,
        I::FocusPaneUp,
        I::FocusPaneDown,
    ];
    for id in [
        I::ToggleFullScreen,
        I::Zoom,
        I::Quit,
        I::Minimize,
        I::EndAllSessionsAndQuit,
    ] {
        assert_eq!(listed(&h, id), Some(true));
    }
    for id in [I::ExistingTerminals, I::ToggleProjectFocus] {
        assert_eq!(listed(&h, id), Some(false), "{id:?}");
    }
    h.send(command(I::NewHomeTab).message(Win::Main));
    for id in [I::ExistingTerminals, I::ToggleProjectFocus] {
        assert_eq!(listed(&h, id), Some(true), "{id:?}");
    }
    let mut state = AppState::bootstrap().expect("state");
    state
        .add_project(
            ServerId::local(),
            muxy_desktop_core::test_support::directory(),
        )
        .expect("project");
    let mut h = Harness::new(stub_boot(state));
    assert_eq!(listed(&h, I::ExistingTerminals), Some(true));
    for (has_terminal, has_split) in [(false, false), (true, false), (true, true)] {
        for id in terminal {
            assert_eq!(listed(&h, id), Some(has_terminal), "{id:?}");
        }
        for id in focus {
            assert_eq!(listed(&h, id), Some(has_split), "{id:?}");
        }
        if !has_split {
            h.send(
                command(if has_terminal {
                    I::SplitRight
                } else {
                    I::NewTab
                })
                .message(Win::Main),
            );
        }
    }
}

#[test]
fn unsupported_commands_leave_the_palette() {
    let mut h = harness();
    for (feature, id) in [
        (Feature::Updates, Id::CheckForUpdates),
        (Feature::CommandLineTool, Id::InstallCommandLineTool),
    ] {
        h.desktop
            .model
            .capabilities
            .set(feature, Capability::Supported);
        assert_eq!(listed(&h, id), Some(true));
        h.desktop
            .model
            .capabilities
            .set(feature, Capability::Unsupported);
        assert_eq!(listed(&h, id), None);
    }
}

#[test]
fn xwayland_cannot_register_a_global_quick_terminal_shortcut() {
    assert!(wayland(Some("wayland-0".as_ref()), Some("x11")));
    assert!(wayland(None, Some("wayland")));
    assert!(!wayland(None, Some("x11")));
}
