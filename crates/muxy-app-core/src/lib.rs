pub mod agent_sessions;
mod agent_skills;
pub mod backup;
pub mod browser;
pub mod closing;
pub mod composer;
mod error;
pub mod extension_link;
pub mod extensions;
mod groups;
mod ids;
mod layout;
pub mod localization;
pub mod modal;
pub mod opener;
mod pane;
mod panel_sizes;
mod panes;
mod project;
pub mod project_layouts;
pub mod project_selector;
pub mod qr;
pub mod restore;
mod servers;
pub mod session_link;
mod set_aside;
mod settings_tab;
mod state;
pub mod store;
mod tab;
mod tab_windows;
pub mod terminal;
pub use muxy_protocol::title;
pub mod webview;
mod window;
mod workspace;

pub use error::AppError;
pub use groups::{TabGroup, TabGroups};
pub use ids::{GroupId, PaneId, ProjectId, ServerId, TabId, TabWindowId, WorkspaceId};
pub use layout::{Axis, Branch, Direction, Layout};
pub use pane::{Pane, PaneContent, failed_exit};
pub use panel_sizes::{PanelSize, PanelSizes};
pub use panes::PlacedPane;
pub use project::{
    Color, PROJECT_COLORS, Project, ProjectKind, ProjectStatus, RemovedProject, initial,
};
pub use set_aside::LocalCatalog;
pub use state::AppState;
pub use tab::{Tab, TabCloseScope, TabSide};
pub use tab_windows::{FloatScope, Floating, PaneDrop, SessionMove, TabPlace, TabWindow};
pub use window::{WindowBounds, WindowState};
pub use workspace::Workspace;

mod catalog;

pub mod settings;

pub mod activity;
