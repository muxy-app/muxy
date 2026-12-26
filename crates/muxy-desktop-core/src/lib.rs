pub mod ai;
pub mod app_socket;
pub mod askpass;
pub mod backup;
pub mod boot;
pub mod cli_install;
#[cfg(target_os = "linux")]
pub mod dbus;
pub mod diagnostics;
pub mod extensions;
pub mod favicon;
#[cfg(any(target_os = "linux", windows, test))]
pub mod instance;
#[allow(
    unsafe_code,
    reason = "JavaScriptCore contexts confined to script threads"
)]
pub mod javascript;
pub mod logo;
pub mod opener;
pub mod picker;
pub mod profiler;
pub mod project_icon;
pub mod proxy;
pub mod remote_install;
pub mod remote_servers;
pub mod repository_actions;
pub mod server;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
pub mod updater;
