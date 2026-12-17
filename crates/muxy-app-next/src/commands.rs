mod available;
pub(crate) mod keymap;
pub(crate) mod menu;
#[cfg(test)]
mod tests;

use std::borrow::Cow;

use muxy_app_core::{Direction, ServerId, TabCloseScope, TabSide, settings::TerminalAction};
use muxy_core::{
    capability::{Capabilities, Capability, Feature},
    l10n,
    release::Channel,
    shortcuts::ShortcutId as Id,
    tr_key,
};

use crate::state::{
    S,
    messages::{Msg, ProjectCmd, SessionCmd},
    tabs::TabCmd,
    window::Win,
};

fn wayland(display: Option<&std::ffi::OsStr>, session: Option<&str>) -> bool {
    display.is_some_and(|v| !v.is_empty())
        || session.is_some_and(|s| s.eq_ignore_ascii_case("wayland"))
}
pub(crate) fn wayland_session() -> bool {
    cfg!(target_os = "linux")
        && wayland(
            std::env::var_os("WAYLAND_DISPLAY").as_deref(),
            std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
        )
}

pub(crate) fn backends() -> Capabilities {
    let mut caps = Capabilities::default();
    caps.set(Feature::Notifications, Capability::Unsupported);
    caps.set(Feature::Updates, muxy_desktop_core::updater::CAPABILITY);
    caps.set(
        Feature::CommandLineTool,
        muxy_desktop_core::cli_install::CAPABILITY,
    );
    caps.set(
        Feature::AppHiding,
        Capability::of(cfg!(target_os = "macos")),
    );
    caps.set(Feature::SshRemotes, Capability::of(!cfg!(windows)));
    caps.set(Feature::ExtensionWebviews, Capability::of(!cfg!(windows)));
    caps.set(
        Feature::ExtensionScripts,
        muxy_desktop_core::javascript::CAPABILITY,
    );
    caps.set(Feature::BrowserPanes, Capability::of(!cfg!(windows)));
    caps.set(
        Feature::ClipboardImages,
        Capability::of(cfg!(target_os = "macos")),
    );
    let quick = if wayland_session() {
        Capability::Unavailable(muxy_core::tr!("Quick Terminal requires an X11 desktop session. Wayland dropdown placement, hiding and activation are not supported by the window backend yet.").into_owned())
    } else {
        Capability::of(cfg!(any(target_os = "macos", target_os = "linux")))
    };
    caps.set(Feature::QuickTerminal, quick);
    caps
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Palette {
    Listed,
    Placed,
    Hidden,
}

#[derive(Clone, Copy)]
pub(crate) struct Command {
    pub(crate) shortcut: Option<Id>,
    key: &'static str,
    pub(crate) palette: Palette,
    pub(crate) keywords: &'static str,
}

macro_rules! commands {
    ($($palette:ident $id:ident $key:expr $(, $words:literal)?;)+) => {
        const COMMANDS: &[Command] = &[$(Command {
            shortcut: Some(Id::$id),
            key: $key,
            palette: Palette::$palette,
            keywords: commands!(@words $key $(, $words)?),
        },)+];
    };
    (@words $key:expr, $words:literal) => { $words };
    (@words $key:expr) => { $key };
}

commands! {
    Listed ToggleComposer tr_key!("Toggle Composer");
    Listed EnhancePrompt tr_key!("Enhance Prompt"), "rewrite composer draft";
    Listed NewTab tr_key!("New Tab");
    Listed NewHomeTab tr_key!("New Home Tab");
    Listed CloseTab tr_key!("Close Tab");
    Listed SplitRight tr_key!("Split Right");
    Listed SplitDown tr_key!("Split Down");
    Listed ClosePane tr_key!("Close Pane");
    Listed ToggleZoomPane tr_key!("Toggle Pane Zoom");
    Listed EqualizeSplits tr_key!("Equalize Splits");
    Listed NextProject tr_key!("Next Project");
    Listed PreviousProject tr_key!("Previous Project");
    Listed NextTab tr_key!("Next Tab");
    Listed PreviousTab tr_key!("Previous Tab");
    Listed ToggleSidebar tr_key!("Toggle Sidebar");
    Listed ToggleAgentsPanel tr_key!("Toggle Agents Panel");
    Listed ToggleAgentSessions tr_key!("Toggle Agent Sessions"), "harness history resume providers";
    Listed NewWorktree tr_key!("New Worktree…");
    Listed SwitchWorktree tr_key!("Switch Worktree…");
    Listed Find tr_key!("Find…");
    Listed FindNext tr_key!("Find Next");
    Listed FindPrevious tr_key!("Find Previous");
    Listed InsertPath tr_key!("Insert Path…"), "Insert Path File Folder Directory Browse Type Cursor";
    Listed PreviousPrompt tr_key!("Previous Prompt");
    Listed NextPrompt tr_key!("Next Prompt");
    Listed SelectCommandOutput tr_key!("Select Command Output");
    Listed ScrollToBottom tr_key!("Scroll to Bottom");
    Listed IncreaseFontSize tr_key!("Increase Font Size");
    Listed DecreaseFontSize tr_key!("Decrease Font Size");
    Listed DetachTerminal tr_key!("Detach Terminal");
    Listed FocusPaneLeft tr_key!("Focus Pane Left");
    Listed FocusPaneRight tr_key!("Focus Pane Right");
    Listed FocusPaneUp tr_key!("Focus Pane Up");
    Listed FocusPaneDown tr_key!("Focus Pane Down");
    Listed ExistingTerminals tr_key!("Existing Terminals…");
    Listed ToggleFullScreen tr_key!("Toggle Full Screen");
    Listed Minimize tr_key!("Minimize"), "Minimize Window";
    Listed Zoom tr_key!("Zoom"), "Zoom Window Maximize Restore";
    Listed Quit tr_key!("Quit %@"), "Quit";
    Listed EndAllSessionsAndQuit tr_key!("End All Sessions and Quit");
    Listed MoveTabToNewWindow tr_key!("Move Tab to New Window"), "Detach Tab Window Separate";
    Listed MovePaneToNewTab tr_key!("Move Pane to New Tab"), "Split Pane Tab Break Out";
    Listed MovePaneToNewWindow tr_key!("Move Pane to New Window"), "Detach Pane Window Separate";
    Listed FloatPane tr_key!("Float Pane"), "Floating Terminal Panel Overlay Pop Out";
    Listed DockFloatingTerminal tr_key!("Dock Floating Terminal"), "Floating Terminal Dock Tab Return";
    Listed ShowFloatingTerminalInAllProjects tr_key!("Show Floating Terminal in All Projects"), "Floating Terminal Global Everywhere Scope";
    Listed ShowFloatingTerminalInItsProject tr_key!("Show Floating Terminal Only in Its Project"), "Floating Terminal Project Scope";
    Listed ToggleFloatingTerminals tr_key!("Toggle Floating Terminals"), "Floating Terminals Show Hide";
    Listed CheckForUpdates tr_key!("Check for Updates…"), "Check for Updates";
    Listed InstallCommandLineTool tr_key!("Install Command Line Tool…");
    Listed NewBrowserTab tr_key!("New Browser Tab");
    Placed AddProject tr_key!("Open Project…");
    Placed NewTabInProject tr_key!("New Tab in Project…");
    Placed SwitchProject tr_key!("Switch Project…"), "Switch Project";
    Placed SwitchWorkspace tr_key!("Switch Workspace…"), "Switch Workspace";
    Placed OpenSettings tr_key!("Settings…"), "Settings Open Settings";
    Listed ShowWelcomeTour tr_key!("Show Welcome Tour"), "Onboarding Welcome Tour Getting Started Intro Guide";
    Placed ToggleThemePicker tr_key!("Change Theme…"), "Change Theme Picker";
    Placed ShowServers tr_key!("Servers…"), "Servers Remote Clients Pairing";
    Hidden ToggleCommandPalette tr_key!("Command Palette…");
    Hidden HideApp tr_key!("Hide %@");
    Hidden HideOthers tr_key!("Hide Others");
    Hidden ShowAll tr_key!("Show All");
    Listed NavigateBack tr_key!("Back"), "Back Navigate History Previous Location";
    Listed NavigateForward tr_key!("Forward"), "Forward Navigate History Next Location";
    Hidden OpenConfiguration tr_key!("Settings…");
    Listed OpenKeyboardShortcuts tr_key!("Keyboard Shortcuts…"), "Keyboard Shortcuts Keybindings Keymap Settings";
    Listed ReloadConfiguration tr_key!("Reload Configuration"), "Reload Configuration Terminal Settings Config";
    Listed ToggleStatusBar tr_key!("Toggle Status Bar"), "Toggle Status Bar Show Hide";
    Listed ToggleTopBarButtons tr_key!("Toggle Top Bar Buttons"), "Toggle Top Bar Toolbar Title Bar Buttons Show Hide Zen Minimal";
    Listed RenameTab tr_key!("Rename Tab…"), "Rename Tab Title";
    Listed ResetTabTitle tr_key!("Reset Tab Title");
    Listed ToggleTabPin tr_key!("Toggle Tab Pin"), "Toggle Tab Pin Unpin";
    Listed CloseOtherTabs tr_key!("Close Other Tabs");
    Listed CloseTabsToTheLeft tr_key!("Close Tabs to the Left");
    Listed CloseTabsToTheRight tr_key!("Close Tabs to the Right");
    Listed NewTabToTheLeft tr_key!("New Tab to the Left");
    Listed NewTabToTheRight tr_key!("New Tab to the Right");
    Listed MoveTabLeft tr_key!("Move Tab Left"), "Move Tab Left Reorder Previous";
    Listed MoveTabRight tr_key!("Move Tab Right"), "Move Tab Right Reorder Next";
    Listed MoveTabToMainWindow tr_key!("Move Tab to Main Window"), "Move Tab to Main Window Return Attach";
    Listed RenameProject tr_key!("Rename Project…"), "Rename Project Worktree";
    Listed RemoveProject tr_key!("Remove Project…"), "Remove Project Worktree Delete";
    Listed CopyProjectPath tr_key!("Copy Project Path"), "Copy Project Path Folder Directory";
    Listed RevealProject if cfg!(target_os = "macos") { tr_key!("Reveal Project in Finder") } else { tr_key!("Show Project in File Manager") }, "Reveal Project in Finder Show File Manager Folder Directory";
    Listed ApplyLayout tr_key!("Apply Layout…"), "Apply Layout Project Tabs Panes";
    Listed ToggleProjectFocus tr_key!("Toggle Project Focus"), "Toggle Project Focus Show All Projects Sidebar";
    Listed ToggleWorktrees tr_key!("Toggle Worktrees"), "Toggle Worktrees Show Hide Sidebar";
    Listed OpenProjectInDefaultApp tr_key!("Open Project in Default App"), "Open Project in Default App Editor IDE";
    Listed NewWorkspace tr_key!("New Workspace…");
    Listed ResizePaneLeft tr_key!("Resize Pane Left"), "Resize Pane Left Split Divider";
    Listed ResizePaneRight tr_key!("Resize Pane Right"), "Resize Pane Right Split Divider";
    Listed ResizePaneUp tr_key!("Resize Pane Up"), "Resize Pane Up Split Divider";
    Listed ResizePaneDown tr_key!("Resize Pane Down"), "Resize Pane Down Split Divider";
    Listed FocusNextPane tr_key!("Focus Next Pane");
    Listed FocusPreviousPane tr_key!("Focus Previous Pane");
    Listed ClearScreen tr_key!("Clear Screen"), "Clear Screen Terminal Scrollback";
    Listed SelectAll tr_key!("Select All"), "Select All Terminal Text";
    Listed ScrollToTop tr_key!("Scroll to Top");
    Listed ResetFontSize tr_key!("Reset Font Size");
    Listed CreateExtension tr_key!("Create Extension…"), "Create Extension new make build agent";
    Listed ManageExtensions tr_key!("Manage Extensions"), "Manage Extensions settings installed marketplace";
    Listed ShowTip tr_key!("Show Muxy Tip"), "Show Muxy Tip Tips";
    Listed BrowserFocusAddress tr_key!("Focus Address Bar"), "Focus Address Bar Browser URL Location";
    Listed BrowserReload tr_key!("Reload Page"), "Reload Page Browser Refresh";
    Listed BrowserBack tr_key!("Page Back"), "Page Back Browser History Previous";
    Listed BrowserForward tr_key!("Page Forward"), "Page Forward Browser History Next";
    Listed BrowserZoomIn tr_key!("Zoom In Page"), "Zoom In Page Browser Bigger";
    Listed BrowserZoomOut tr_key!("Zoom Out Page"), "Zoom Out Page Browser Smaller";
    Listed BrowserZoomReset tr_key!("Reset Page Zoom"), "Reset Page Zoom Browser Actual Size";
    Listed BrowserCopyUrl tr_key!("Copy Page Address"), "Copy Page Address Browser URL Link";
    Listed BrowserInspect tr_key!("Open Web Inspector"), "Open Web Inspector Browser Developer Tools DevTools";
    Listed BrowserOpenExternally tr_key!("Open Page in Default Browser"), "Open Page in Default Browser External";
    Hidden Copy tr_key!("Copy");
    Hidden Paste tr_key!("Paste");
}

pub(crate) const ABOUT: Command = Command {
    shortcut: None,
    key: tr_key!("About %@"),
    palette: Palette::Hidden,
    keywords: "",
};

pub(crate) fn by_shortcut(id: Id) -> Option<Command> {
    all().find(|c| c.shortcut == Some(id))
}

pub(crate) fn all() -> impl Iterator<Item = Command> {
    let numbers = |ids: [Id; 9], key| {
        ids.into_iter().map(move |id| Command {
            shortcut: Some(id),
            key,
            ..ABOUT
        })
    };
    COMMANDS
        .iter()
        .copied()
        .chain([ABOUT])
        .chain(numbers(Id::TABS, tr_key!("Tab %lld")))
        .chain(numbers(Id::PROJECTS, tr_key!("Project %lld")))
}

impl Command {
    pub(crate) fn id(self) -> &'static str {
        self.shortcut.map_or("open_about", Id::name)
    }

    pub(crate) fn title(self) -> Cow<'static, str> {
        let name = Channel::current().app_name();
        let argument = match self.shortcut {
            None | Some(Id::Quit | Id::HideApp) => l10n::Arg::from(name),
            Some(id) => {
                let Some(i) = index(id, &Id::TABS).or_else(|| index(id, &Id::PROJECTS)) else {
                    return l10n::translate(self.key);
                };
                l10n::Arg::from(i + 1)
            }
        };
        Cow::Owned(l10n::format(self.key, &[argument]))
    }

    pub(crate) fn message(self, win: Win) -> Msg {
        Msg::Command(win, self)
    }

    pub(crate) fn menu_shortcut(
        self,
        keys: &muxy_app_core::settings::Keymap,
    ) -> Option<rune::Shortcut> {
        keymap::menu_shortcut(keys.chord(self.shortcut?)?.as_str())
    }

    pub(crate) fn terminal_action(self) -> Option<TerminalAction> {
        Some(match self.shortcut? {
            Id::Copy => TerminalAction::Copy,
            Id::SelectAll => TerminalAction::SelectAll,
            Id::ClearScreen => TerminalAction::ClearScreen,
            Id::ScrollToTop => TerminalAction::ScrollTop,
            Id::ScrollToBottom => TerminalAction::ScrollBottom,
            Id::IncreaseFontSize => TerminalAction::IncreaseFontSize(1.0),
            Id::DecreaseFontSize => TerminalAction::DecreaseFontSize(1.0),
            Id::ResetFontSize => TerminalAction::ResetFontSize,
            _ => return None,
        })
    }

    pub(crate) fn resolve(self, s: &S, win: Win) -> Option<Msg> {
        use Id as I;
        let id = self.shortcut?;
        let tab = || s.command_tab(win).map(|t| t.id);
        let pane = || s.active(win);
        let project = || s.state.current_project_id();
        let select = |id| Msg::Project(Win::Main, ProjectCmd::Select(id));
        let session = |cmd| Msg::Session(win, cmd);
        if let Some(action) = self.terminal_action() {
            return Some(Msg::TerminalBinding(win, pane()?, action));
        }
        let cmd = match id {
            I::SelectCommandOutput => {
                return Some(session(SessionCmd::SelectOutput(pane()?, None)));
            }
            I::NewWorkspace => {
                return Some(Msg::Sidebar(crate::state::sidebar::Action::NewWorkspace(
                    None,
                )));
            }
            I::RenameProject => {
                return Some(Msg::Sidebar(crate::state::sidebar::Action::Rename(
                    project()?,
                )));
            }
            I::RemoveProject if s.state.current_project()?.parent_id.is_some() => {
                return Some(Msg::Worktree(win, project()?, id));
            }
            I::ToggleSidebar => return Some(Msg::Sidebar(crate::state::sidebar::Action::Toggle)),
            I::ToggleProjectFocus => {
                return Some(Msg::Sidebar(crate::state::sidebar::Action::Focus(
                    if s.settings.appearance.sidebar_focus {
                        None
                    } else {
                        Some(s.current_parent()?)
                    },
                )));
            }
            I::ToggleWorktrees => {
                return Some(Msg::Sidebar(crate::state::sidebar::Action::Worktrees(
                    s.current_parent()?,
                )));
            }
            I::ToggleFloatingTerminals => TabCmd::Float(crate::state::floating::Action::Toggle),
            I::NewTab => TabCmd::New,
            I::NewHomeTab => TabCmd::Home(ServerId::local(), None),
            I::CloseTab => TabCmd::Close(tab()?),
            I::ClosePane => return Some(session(SessionCmd::Close(pane()?))),
            I::DetachTerminal => return Some(session(SessionCmd::Detach(pane()?))),
            I::Quit => return Some(session(SessionCmd::Quit)),
            I::EndAllSessionsAndQuit => return Some(session(SessionCmd::EndAll)),
            I::SplitRight => TabCmd::Split(pane()?, Direction::Right),
            I::SplitDown => TabCmd::Split(pane()?, Direction::Down),
            I::ToggleZoomPane => TabCmd::Zoom(pane()?),
            I::EqualizeSplits => TabCmd::Equalize(pane()?),
            I::NextTab | I::PreviousTab => TabCmd::Cycle(id == I::NextTab),
            I::NextProject | I::PreviousProject => {
                return Some(select(s.cycle_target(id == I::NextProject)?));
            }
            I::FocusPaneLeft => TabCmd::Neighbor(Direction::Left),
            I::FocusPaneRight => TabCmd::Neighbor(Direction::Right),
            I::FocusPaneDown => TabCmd::Neighbor(Direction::Down),
            I::FocusPaneUp => TabCmd::Neighbor(Direction::Up),
            I::ResizePaneLeft => TabCmd::Resize(Direction::Left),
            I::ResizePaneRight => TabCmd::Resize(Direction::Right),
            I::ResizePaneDown => TabCmd::Resize(Direction::Down),
            I::ResizePaneUp => TabCmd::Resize(Direction::Up),
            I::FocusNextPane | I::FocusPreviousPane => {
                let panes = s.command_tab(win)?.layout.leaves();
                TabCmd::Focus(cycle(&panes, pane()?, id == I::FocusNextPane)?)
            }
            I::RenameTab => TabCmd::Rename(tab()?),
            I::ResetTabTitle => TabCmd::Title(tab()?, None),
            I::ToggleTabPin => TabCmd::Pin(tab()?),
            I::CloseOtherTabs => TabCmd::CloseAround(tab()?, TabCloseScope::Other),
            I::CloseTabsToTheLeft => TabCmd::CloseAround(tab()?, TabCloseScope::Left),
            I::CloseTabsToTheRight => TabCmd::CloseAround(tab()?, TabCloseScope::Right),
            I::NewTabToTheLeft => TabCmd::Beside(tab()?, TabSide::Left),
            I::NewTabToTheRight => TabCmd::Beside(tab()?, TabSide::Right),
            I::CopyProjectPath => return Some(Msg::Project(win, ProjectCmd::CopyPath(project()?))),
            I::RevealProject => return Some(Msg::Project(win, ProjectCmd::RevealPath(project()?))),
            I::RemoveProject if s.state.current_project()?.parent_id.is_none() => {
                return Some(Msg::Project(win, ProjectCmd::Remove(project()?)));
            }
            _ if let Some(i) = index(id, &I::PROJECTS) => {
                return Some(select(
                    s.preferred_worktree(*s.navigation_projects().get(i)?),
                ));
            }
            _ if let Some(i) = index(id, &I::TABS) => TabCmd::Select(*s.navigation_tabs().get(i)?),
            _ => s.move_command(win, id)?,
        };
        Some(Msg::Tab(win, cmd))
    }
}

impl S {
    fn move_command(&self, win: Win, id: Id) -> Option<TabCmd> {
        use crate::state::floating::Action;
        use crate::state::moves::{Destination, Moving};
        use Id as I;
        let window = || self.command_tab(win)?.window.as_ref().map(|w| w.id);
        let tab = self.command_tab(win)?.id;
        let pane = self.active(win)?;
        Some(match id {
            I::MoveTabToNewWindow => TabCmd::Drop(Moving::Tab(tab), Destination::Window(None)),
            I::MovePaneToNewWindow => TabCmd::Drop(Moving::Pane(pane), Destination::Window(None)),
            I::MoveTabToMainWindow | I::DockFloatingTerminal => self.return_tab(win)?,
            I::FloatPane => TabCmd::Float(Action::Float(pane)),
            I::ShowFloatingTerminalInAllProjects => TabCmd::Float(Action::Scope(
                window()?,
                muxy_app_core::FloatScope::AllProjects,
            )),
            I::ShowFloatingTerminalInItsProject => {
                TabCmd::Float(Action::Scope(window()?, muxy_app_core::FloatScope::Project))
            }
            I::MovePaneToNewTab => Moving::Pane(pane).to(muxy_app_core::TabPlace::end(
                self.state.pane_project(pane)?.id,
            )),
            I::MoveTabLeft | I::MoveTabRight => {
                TabCmd::Move(tab, self.move_target(id == I::MoveTabRight)?)
            }
            _ => return None,
        })
    }
}

fn index(id: Id, ids: &[Id]) -> Option<usize> {
    ids.iter().position(|v| *v == id)
}

fn cycle<T: Copy + Eq>(ids: &[T], active: T, forward: bool) -> Option<T> {
    let Some(i) = ids.iter().position(|id| *id == active) else {
        return ids.first().copied();
    };
    let step = if forward { 1 } else { ids.len() - 1 };
    Some(ids[(i + step) % ids.len()])
}
