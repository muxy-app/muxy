pub mod agent;
mod appearance;
mod browser;
mod chord;
mod commands;
mod composer;
mod config;
mod document;
mod error;
mod ghostty;
pub mod import;
mod keymap;
pub mod keys;
mod paired;
mod private_file;
mod profile;
mod proxy;
mod quick_terminal;
mod servers;
mod worktrees;

pub use worktrees::{
    DEFAULT_WORKTREE_FOLDER, SUGGESTED_WORKTREE_TEMPLATE, WorktreeLocation, WorktreeSettings,
    sanitized_component,
};

pub use appearance::{
    AgentSessionsPosition, AgentsPanelDensity, AgentsPanelDock, AgentsPanelGrouping,
    AgentsPanelIcon, Appearance, ExtensionsLayout, HostFilter, InterfaceSize, ProjectOrder,
    SidebarCollapsedStyle, SidebarView,
};
pub use browser::BrowserSettings;
pub use chord::KeyChord;
pub const MAX_SEQUENCE_STEPS: usize = chord::MAX_STEPS;
pub use commands::{CustomCommand, RunIn};
pub use composer::{ComposerPosition, ComposerPresentation, ComposerSettings};
pub use config::{
    ClipboardSettings, CloseBehavior, CommitChoices, NewPaneDirectory, OpenerSettings,
    PaneSettings, PanelLayout, ProjectSettings, Settings, WindowSettings,
};
pub use error::{Error, Result};
pub use ghostty::{
    CellHeight, FontMap, FontOptions, OptionAsAlt, PaddingColor, TerminalAction, TerminalBindings,
    TerminalColor, TerminalEdit, TerminalOptions, TerminalSettings,
};
pub use keymap::{Keymap, SEND_KEY};
pub use paired::PairingTokens;
pub use profile::{
    Bindings, KeymapProfiles, MAX_NAME as MAX_PROFILE_NAME, MUXY as MUXY_PROFILE, ProfileInfo,
    ProfileKind,
};
pub use proxy::{DEFAULT_PROXY_BYPASS, ProxyKind, ProxySettings};
pub use quick_terminal::QuickTerminalSettings;
pub use servers::{PairedServer, ServerEntry};
