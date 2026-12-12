mod backup;
mod browser;
mod catalog;
mod custom_commands;
mod file_openers;
mod layout;
mod opener;
mod pane_docking;
mod pane_moves;
mod project_layouts;
mod restore;
mod servers;
mod setting_keys;
mod settings;
mod settings_tab;
mod state;
mod store;
mod tab_groups;
mod tab_windows;
mod tabs;
mod terminal_preferences;
mod webview;
mod workspaces;

pub(crate) fn state_with_project()
-> Result<(muxy_app_core::AppState, muxy_app_core::ProjectId), muxy_app_core::AppError> {
    let mut state = muxy_app_core::AppState::bootstrap()?;
    let project = state.add_project(muxy_app_core::ServerId::local(), std::env::temp_dir())?;
    Ok((state, project))
}
