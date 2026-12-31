use muxy_core::shortcuts::ShortcutId as Id;
use muxy_ui::runtime::SharedString;

use super::{CommandDef, Label, with_id};
use crate::l10n::{tr, tr_key, translate};

pub(crate) struct Group {
    pub(crate) heading: &'static str,
    pub(crate) actions: &'static [Entry],
}

pub(crate) struct Entry {
    pub(crate) id: Id,
    name: Option<&'static str>,
}

const fn command(id: Id) -> Entry {
    Entry { id, name: None }
}

const fn named(id: Id, name: &'static str) -> Entry {
    Entry {
        id,
        name: Some(name),
    }
}

pub(crate) fn shortcut_title(id: &str) -> Option<SharedString> {
    let entry = GROUPS
        .iter()
        .flat_map(|group| group.actions)
        .find(|entry| entry.id.name() == id)?;
    let number = |ids: &[Id]| ids.iter().position(|id| *id == entry.id);
    Some(if let Some(index) = number(&Id::TABS) {
        tr!("Tab %lld", index + 1)
    } else if let Some(index) = number(&Id::PROJECTS) {
        tr!("Project %lld", index + 1)
    } else if let Some(name) = entry.name {
        translate(name)
    } else {
        with_id(entry.id).map(CommandDef::title)?
    })
}

pub(crate) fn title_in_vertical_tabs(id: Id) -> Option<SharedString> {
    match with_id(id)?.label {
        Label::Placed { down, .. } => Some(translate(down)),
        _ => None,
    }
}

pub(crate) const GROUPS: &[Group] = &[
    Group {
        heading: tr_key!("Tabs"),
        actions: &[
            command(Id::NewTab),
            command(Id::NewHomeTab),
            command(Id::NewTabInProject),
            command(Id::CloseTab),
            command(Id::NextTab),
            command(Id::PreviousTab),
            command(Id::MoveTabLeft),
            command(Id::MoveTabRight),
            command(Id::RenameTab),
            command(Id::ResetTabTitle),
            command(Id::ToggleTabPin),
            command(Id::CloseOtherTabs),
            command(Id::CloseTabsToTheLeft),
            command(Id::CloseTabsToTheRight),
            command(Id::NewTabToTheLeft),
            command(Id::NewTabToTheRight),
            command(Id::MoveTabToNewWindow),
            command(Id::MoveTabToMainWindow),
            command(Id::ShowTabMenu),
            command(Id::ExistingTerminals),
            command(Id::SelectTab1),
            command(Id::SelectTab2),
            command(Id::SelectTab3),
            command(Id::SelectTab4),
            command(Id::SelectTab5),
            command(Id::SelectTab6),
            command(Id::SelectTab7),
            command(Id::SelectTab8),
            command(Id::SelectTab9),
        ],
    },
    Group {
        heading: tr_key!("Panes"),
        actions: &[
            command(Id::SplitRight),
            command(Id::SplitDown),
            command(Id::SplitLeft),
            command(Id::SplitUp),
            command(Id::ClosePane),
            command(Id::FocusPaneLeft),
            command(Id::FocusPaneRight),
            command(Id::FocusPaneUp),
            command(Id::FocusPaneDown),
            command(Id::FocusNextPane),
            command(Id::FocusPreviousPane),
            command(Id::ToggleZoomPane),
            command(Id::EqualizeSplits),
            command(Id::ResizePaneLeft),
            command(Id::ResizePaneRight),
            command(Id::ResizePaneUp),
            command(Id::ResizePaneDown),
            command(Id::MovePaneToNewTab),
            command(Id::MovePaneToNewWindow),
            command(Id::DetachTerminal),
            command(Id::CopySessionId),
            command(Id::ShowPaneMenu),
            command(Id::FloatPane),
            command(Id::DockFloatingTerminal),
            command(Id::ToggleFloatingTerminals),
            command(Id::ShowFloatingTerminalInAllProjects),
            command(Id::ShowFloatingTerminalInItsProject),
        ],
    },
    Group {
        heading: tr_key!("Projects"),
        actions: &[
            command(Id::AddProject),
            command(Id::SwitchProject),
            command(Id::NextProject),
            command(Id::PreviousProject),
            command(Id::RenameProject),
            command(Id::RemoveProject),
            command(Id::CopyProjectPath),
            command(Id::RevealProject),
            command(Id::OpenProjectInDefaultApp),
            command(Id::ApplyLayout),
            command(Id::ToggleProjectFocus),
            command(Id::NewWorktree),
            command(Id::SwitchWorktree),
            command(Id::ToggleWorktrees),
            command(Id::HideWorktree),
            command(Id::HiddenWorktrees),
            command(Id::ShowProjectMenu),
            command(Id::NewWorkspace),
            command(Id::SwitchWorkspace),
            command(Id::SelectProject1),
            command(Id::SelectProject2),
            command(Id::SelectProject3),
            command(Id::SelectProject4),
            command(Id::SelectProject5),
            command(Id::SelectProject6),
            command(Id::SelectProject7),
            command(Id::SelectProject8),
            command(Id::SelectProject9),
        ],
    },
    Group {
        heading: tr_key!("Terminal"),
        actions: &[
            named(Id::Copy, tr_key!("Copy")),
            named(Id::Paste, tr_key!("Paste")),
            command(Id::SelectAll),
            command(Id::Find),
            command(Id::FindNext),
            command(Id::FindPrevious),
            named(Id::TerminalCloseFind, tr_key!("Close Find")),
            command(Id::InsertPath),
            command(Id::PreviousPrompt),
            command(Id::NextPrompt),
            command(Id::SelectCommandOutput),
            command(Id::ScrollToTop),
            command(Id::ScrollToBottom),
            command(Id::ClearScreen),
            command(Id::IncreaseFontSize),
            command(Id::DecreaseFontSize),
            command(Id::ResetFontSize),
        ],
    },
    Group {
        heading: tr_key!("Browser"),
        actions: &[
            command(Id::NewBrowserTab),
            command(Id::BrowserFocusAddress),
            command(Id::BrowserReload),
            command(Id::BrowserBack),
            command(Id::BrowserForward),
            command(Id::BrowserZoomIn),
            command(Id::BrowserZoomOut),
            command(Id::BrowserZoomReset),
            command(Id::BrowserCopyUrl),
            command(Id::BrowserInspect),
            command(Id::BrowserOpenExternally),
        ],
    },
    Group {
        heading: tr_key!("Composer"),
        actions: &[
            command(Id::ToggleComposer),
            command(Id::EnhancePrompt),
            named(Id::ComposerSubmit, tr_key!("Send")),
            named(Id::ComposerInsert, tr_key!("Send Without Return")),
            named(Id::ComposerClose, tr_key!("Close Composer")),
        ],
    },
    Group {
        heading: tr_key!("Git"),
        actions: &[
            command(Id::SwitchBranch),
            command(Id::NewBranch),
            command(Id::ShowGitChanges),
            command(Id::CommitChanges),
            command(Id::CreatePullRequest),
            command(Id::ShowPullRequest),
        ],
    },
    Group {
        heading: tr_key!("View"),
        actions: &[
            command(Id::ToggleCommandPalette),
            command(Id::NavigateBack),
            command(Id::NavigateForward),
            command(Id::ToggleSidebar),
            command(Id::FilterSidebar),
            command(Id::ToggleAgentsPanel),
            command(Id::ToggleAgentSessions),
            command(Id::ToggleStatusBar),
            command(Id::ToggleTopBarButtons),
            command(Id::ToggleThemePicker),
            command(Id::ToggleFullScreen),
            command(Id::DismissNotice),
        ],
    },
    Group {
        heading: tr_key!("App"),
        actions: &[
            command(Id::OpenSettings),
            command(Id::OpenKeyboardShortcuts),
            named(Id::OpenConfiguration, tr_key!("Open Configuration")),
            command(Id::ReloadConfiguration),
            command(Id::CreateCustomCommand),
            command(Id::CreateExtension),
            command(Id::ManageExtensions),
            command(Id::ShowServers),
            command(Id::ShowServersPopover),
            command(Id::ShowServerStatus),
            command(Id::RestartServer),
            command(Id::ShowProxySettings),
            command(Id::CheckForUpdates),
            command(Id::InstallCommandLineTool),
            command(Id::ShowWelcomeTour),
            command(Id::ShowTip),
            command(Id::Minimize),
            command(Id::Zoom),
            command(Id::HideApp),
            command(Id::HideOthers),
            command(Id::ShowAll),
            command(Id::Quit),
            command(Id::EndAllSessionsAndQuit),
        ],
    },
    Group {
        heading: tr_key!("Settings"),
        actions: &[
            named(Id::CloseSettings, tr_key!("Close Settings")),
            named(Id::SearchSettings, tr_key!("Search Settings")),
            named(Id::FocusSettingsNavbar, tr_key!("Focus Settings Sidebar")),
            named(Id::NextSettingsControl, tr_key!("Next Control")),
            named(Id::PreviousSettingsControl, tr_key!("Previous Control")),
        ],
    },
    Group {
        heading: tr_key!("Text fields"),
        actions: &[
            named(Id::TextInputLeft, tr_key!("Move Left")),
            named(Id::TextInputRight, tr_key!("Move Right")),
            named(Id::TextInputUp, tr_key!("Move Up")),
            named(Id::TextInputDown, tr_key!("Move Down")),
            named(Id::TextInputWordLeft, tr_key!("Move Word Left")),
            named(Id::TextInputWordRight, tr_key!("Move Word Right")),
            named(Id::TextInputHome, tr_key!("Move to Line Start")),
            named(Id::TextInputEnd, tr_key!("Move to Line End")),
            named(Id::TextInputDocumentStart, tr_key!("Move to Start")),
            named(Id::TextInputDocumentEnd, tr_key!("Move to End")),
            named(Id::TextInputPageUp, tr_key!("Move Page Up")),
            named(Id::TextInputPageDown, tr_key!("Move Page Down")),
            named(Id::TextInputSelectLeft, tr_key!("Select Left")),
            named(Id::TextInputSelectRight, tr_key!("Select Right")),
            named(Id::TextInputSelectUp, tr_key!("Select Up")),
            named(Id::TextInputSelectDown, tr_key!("Select Down")),
            named(Id::TextInputSelectWordLeft, tr_key!("Select Word Left")),
            named(Id::TextInputSelectWordRight, tr_key!("Select Word Right")),
            named(Id::TextInputSelectHome, tr_key!("Select to Line Start")),
            named(Id::TextInputSelectEnd, tr_key!("Select to Line End")),
            named(Id::TextInputSelectDocumentStart, tr_key!("Select to Start")),
            named(Id::TextInputSelectDocumentEnd, tr_key!("Select to End")),
            named(Id::TextInputSelectPageUp, tr_key!("Select Page Up")),
            named(Id::TextInputSelectPageDown, tr_key!("Select Page Down")),
            named(Id::TextInputSelectAll, tr_key!("Select All")),
            named(Id::TextInputCut, tr_key!("Cut")),
            named(Id::TextInputCopy, tr_key!("Copy")),
            named(Id::TextInputPaste, tr_key!("Paste")),
            named(Id::TextInputUndo, tr_key!("Undo")),
            named(Id::TextInputRedo, tr_key!("Redo")),
            named(Id::TextInputBackspace, tr_key!("Delete Backward")),
            named(Id::TextInputDelete, tr_key!("Delete Forward")),
            named(Id::TextInputDeleteWord, tr_key!("Delete Word")),
            named(Id::TextInputInsertNewline, tr_key!("Insert Line Break")),
            named(Id::TextInputSubmit, tr_key!("Submit")),
            named(Id::TextInputCancel, tr_key!("Cancel")),
            named(
                Id::TextInputShowCharacterPalette,
                tr_key!("Show Character Palette"),
            ),
        ],
    },
    Group {
        heading: tr_key!("Lists and pickers"),
        actions: &[
            named(Id::PopoverSelectNext, tr_key!("Highlight Next")),
            named(Id::PopoverSelectPrevious, tr_key!("Highlight Previous")),
            named(Id::PopoverConfirm, tr_key!("Choose")),
            named(Id::PopoverSecondaryConfirm, tr_key!("Secondary Action")),
            named(Id::PopoverTabPressed, tr_key!("Next Action")),
            named(Id::PopoverShiftTabPressed, tr_key!("Previous Action")),
            named(Id::PopoverNextTab, tr_key!("Next Tab")),
            named(Id::PopoverPreviousTab, tr_key!("Previous Tab")),
            named(Id::PopoverNavigateBack, tr_key!("Back")),
            named(Id::PopoverDismiss, tr_key!("Close")),
        ],
    },
    Group {
        heading: tr_key!("Menus"),
        actions: &[
            named(Id::MenuHighlightNext, tr_key!("Highlight Next")),
            named(Id::MenuHighlightPrevious, tr_key!("Highlight Previous")),
            named(Id::MenuHighlightFirst, tr_key!("Highlight First")),
            named(Id::MenuHighlightLast, tr_key!("Highlight Last")),
            named(Id::MenuConfirmHighlighted, tr_key!("Choose")),
            named(Id::MenuOpenSubmenu, tr_key!("Open Submenu")),
            named(Id::MenuCloseSubmenu, tr_key!("Close Submenu")),
            named(Id::MenuDismissMenu, tr_key!("Close Menu")),
        ],
    },
    Group {
        heading: tr_key!("Buttons and forms"),
        actions: &[
            named(Id::ButtonActivate, tr_key!("Press Button")),
            named(Id::FormNextControl, tr_key!("Next Control")),
            named(Id::FormPreviousControl, tr_key!("Previous Control")),
        ],
    },
];
