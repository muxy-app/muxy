use muxy_app_core::{
    Direction,
    settings::{KeyChord, TerminalAction, TerminalBindings},
};
use muxy_core::shortcuts::ShortcutId;
use muxy_desktop_core::repository_actions::Action as AiAction;
use muxy_ui::runtime::{self, App};

use super::Command;
use crate::model::AppModel;
use crate::model::extensions::RunCommand;
use crate::views::git::Kind;
use crate::views::project_editor::Field;
use crate::views::tab_menu::Action as TabAction;

fn tab_shortcut(action: TabAction) -> Option<ShortcutId> {
    use muxy_app_core::{TabCloseScope, TabSide};
    match action {
        TabAction::New(TabSide::Left) => Some(ShortcutId::NewTabToTheLeft),
        TabAction::New(TabSide::Right) => Some(ShortcutId::NewTabToTheRight),
        TabAction::Rename => Some(ShortcutId::RenameTab),
        TabAction::ResetTitle => Some(ShortcutId::ResetTabTitle),
        TabAction::TogglePin => Some(ShortcutId::ToggleTabPin),
        TabAction::CloseTabs(TabCloseScope::Other) => Some(ShortcutId::CloseOtherTabs),
        TabAction::CloseTabs(TabCloseScope::Left) => Some(ShortcutId::CloseTabsToTheLeft),
        TabAction::CloseTabs(TabCloseScope::Right) => Some(ShortcutId::CloseTabsToTheRight),
        TabAction::MoveToWindow => Some(ShortcutId::MoveTabToNewWindow),
        TabAction::ReturnToMainWindow => Some(ShortcutId::MoveTabToMainWindow),
        TabAction::Close
        | TabAction::SetColor(_)
        | TabAction::ResetColor
        | TabAction::MoveToProject(_) => None,
    }
}

impl Command {
    pub(crate) fn shortcut(self, model: &AppModel, cx: &App) -> Option<String> {
        if let Self::ExtensionItem(index) = self {
            let item = model.offered_extension_item(index)?;
            return RunCommand::key(&item.owner, &item.command, cx).map(Into::into);
        }
        let current_id = model.state.current_project_id();
        let current_server = model.status_server();
        let action = match self {
            Self::AddProject(server) if current_server == server => Some(ShortcutId::AddProject),
            Self::TerminalCopy(_) => Some(ShortcutId::Copy),
            Self::TerminalPaste(_) => Some(ShortcutId::Paste),
            Self::TerminalSelectCommandOutput(_) => Some(ShortcutId::SelectCommandOutput),
            Self::SplitPane(_, Direction::Right) => Some(ShortcutId::SplitRight),
            Self::SplitPane(_, Direction::Down) => Some(ShortcutId::SplitDown),
            Self::SplitPane(_, Direction::Left) => Some(ShortcutId::SplitLeft),
            Self::SplitPane(_, Direction::Up) => Some(ShortcutId::SplitUp),
            Self::ToggleZoomPane(_) => Some(ShortcutId::ToggleZoomPane),
            Self::EqualizeSplits(_) => Some(ShortcutId::EqualizeSplits),
            Self::ClosePane(_) => Some(ShortcutId::ClosePane),
            Self::PaneAction(_, _, shortcut) => shortcut,
            Self::DetachTerminal(_) => Some(ShortcutId::DetachTerminal),
            Self::ExistingSessions(_) => Some(ShortcutId::ExistingTerminals),
            Self::Tab(_, TabAction::Close) => Some(ShortcutId::CloseTab),
            Self::Tab(id, action) if model.active_tab() == Some(id) => tab_shortcut(action),
            Self::CopySessionId(pane) if model.active_pane() == Some(pane) => {
                Some(ShortcutId::CopySessionId)
            }
            Self::MovePaneToWindow(pane) if model.active_pane() == Some(pane) => {
                Some(ShortcutId::MovePaneToNewWindow)
            }
            Self::FloatPane(pane) if model.active_pane() == Some(pane) => {
                Some(ShortcutId::FloatPane)
            }
            Self::OpenInBrowser(pane, None) if model.active_pane() == Some(pane) => {
                Some(ShortcutId::BrowserOpenExternally)
            }
            Self::BrowserInspect(pane) if model.active_pane() == Some(pane) => {
                Some(ShortcutId::BrowserInspect)
            }
            Self::CopyPath(id) if current_id == Some(id) => Some(ShortcutId::CopyProjectPath),
            Self::RevealPath(id) if current_id == Some(id) => Some(ShortcutId::RevealProject),
            Self::EditProject(id, Field::Name) if current_id == Some(id) => {
                Some(ShortcutId::RenameProject)
            }
            Self::RemoveProject(id) if current_id == Some(id) => Some(ShortcutId::RemoveProject),
            Self::ProjectLayouts(id) if current_id == Some(id) => Some(ShortcutId::ApplyLayout),
            Self::NewProjectTab(id) if current_id == Some(id) => Some(ShortcutId::NewTab),
            Self::Worktrees(id) if model.current_parent_project() == Some(id) => {
                Some(ShortcutId::ToggleWorktrees)
            }
            Self::HideWorktree(id, true) if current_id == Some(id) => {
                Some(ShortcutId::HideWorktree)
            }
            Self::HiddenWorktrees(id) if model.current_parent_project() == Some(id) => {
                Some(ShortcutId::HiddenWorktrees)
            }
            Self::FocusProject(None) => Some(ShortcutId::ToggleProjectFocus),
            Self::FocusProject(Some(id)) if model.current_parent_project() == Some(id) => {
                Some(ShortcutId::ToggleProjectFocus)
            }
            Self::NewWorkspace(None) => Some(ShortcutId::NewWorkspace),
            Self::ProxySettings => Some(ShortcutId::ShowProxySettings),
            Self::GitPicker(Kind::Branches) => Some(ShortcutId::SwitchBranch),
            Self::GitPicker(Kind::Changes) => Some(ShortcutId::ShowGitChanges),
            Self::AiAction(AiAction::Commit) => Some(ShortcutId::CommitChanges),
            Self::AiAction(AiAction::CreatePullRequest) => Some(ShortcutId::CreatePullRequest),
            Self::PullRequest(_) => Some(ShortcutId::ShowPullRequest),
            Self::CreateExtension => Some(ShortcutId::CreateExtension),
            Self::NewBrowserTab => Some(ShortcutId::NewBrowserTab),
            Self::ToggleAgentSessions => Some(ShortcutId::ToggleAgentSessions),
            Self::OpenSettings => Some(ShortcutId::OpenSettings),
            Self::ManageExtensions => Some(ShortcutId::ManageExtensions),
            _ => None,
        };
        let chord = action.and_then(|action| model.settings.keymap.chord(action));
        let terminal_action = match self {
            Self::TerminalCopy(_) => Some(TerminalAction::Copy),
            Self::TerminalPaste(_) => Some(TerminalAction::Paste),
            Self::TerminalSelectAll(_) => Some(TerminalAction::SelectAll),
            _ => None,
        };
        let terminal = match self {
            Self::TerminalCopy(id)
            | Self::TerminalPaste(id)
            | Self::TerminalSelectAll(id)
            | Self::TerminalSelectCommandOutput(id)
            | Self::SplitPane(id, _)
            | Self::ToggleZoomPane(id)
            | Self::EqualizeSplits(id)
            | Self::ClosePane(id)
            | Self::PaneAction(id, _, _)
            | Self::DetachTerminal(id)
            | Self::CopySessionId(id) => model.terminal(&id).map(|pane| pane.view.read(cx)),
            _ => None,
        };
        let bindings = terminal.map(|pane| &pane.terminal.keybindings);
        let chord = resolved_chord(chord, terminal_action.as_ref(), bindings, cx)?;
        Some(crate::views::command_palette::chord_label(chord.as_str()))
    }
}

pub(crate) fn resolved_chord<'a>(
    chord: Option<&'a KeyChord>,
    action: Option<&'a TerminalAction>,
    bindings: Option<&'a TerminalBindings>,
    cx: &App,
) -> Option<&'a KeyChord> {
    chord
        .filter(|chord| {
            bindings.is_none_or(|bindings| {
                bindings
                    .bindings
                    .get(chord)
                    .is_none_or(|bound| action == Some(bound))
            })
        })
        .or_else(|| {
            let bindings = bindings?;
            bindings.chords_for_action(action?).find(|chord| {
                bindings.bindings.contains_key(chord) || !application_handles(chord, cx)
            })
        })
}

fn application_handles(chord: &KeyChord, cx: &App) -> bool {
    let Ok(key) = runtime::Keystroke::parse_with_os(chord.as_str(), crate::OS) else {
        return true;
    };
    let mut contexts = [
        runtime::KeyContext::new_with_defaults(cx.platform_info().os),
        runtime::KeyContext::default(),
        runtime::KeyContext::default(),
    ];
    contexts[1].add(crate::shortcuts::WORKSPACE);
    contexts[2].add(crate::shortcuts::TERMINAL_PANE);
    let (bindings, pending) = cx
        .key_bindings()
        .borrow()
        .bindings_for_input(&[key], &contexts);
    !bindings.is_empty() || pending
}
