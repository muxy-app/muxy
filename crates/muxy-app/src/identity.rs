use std::path::PathBuf;

use muxy_core::release::Channel;
use muxy_ui::AppIdentity;

pub(crate) fn muxy(channel: Channel, executable: Result<PathBuf, String>) -> AppIdentity {
    AppIdentity {
        display_name: channel.app_name().to_owned(),
        app_id: channel.bundle_identifier().to_owned(),
        executable,
        url_scheme: channel.url_scheme().to_owned(),
        notification_activator: match channel {
            Channel::Beta => 0x54ac1e3f_edc8_440c_b48b_4eb3f2f03a76,
            Channel::Stable => 0x25672a44_f13e_44de_9729_cd667e787c78,
        },
        toast_group: "muxy".to_owned(),
        program_name: "muxy-app".to_owned(),
        drop_down_panel_name: "Quick Terminal".to_owned(),
        drop_down_panel_id: "muxy-quick-panel".to_owned(),
        drop_down_shortcut_id: "muxy-quick-shortcut".to_owned(),
        browser_world: "muxy-browser".to_owned(),
        portal_token_prefix: "muxy".to_owned(),
        webview_scheme: "muxy-ext".to_owned(),
        webview_handler: "muxy".to_owned(),
        log_prefix: "muxy".to_owned(),
    }
}

pub(crate) fn install() {
    muxy_ui::identity::install(muxy(
        Channel::current(),
        muxy_core::executable::current_path().map_err(|error| error.to_string()),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_webview_scripts_post_to_the_handler_the_identity_registers() {
        let handler = muxy(Channel::Stable, Err(String::new())).webview_handler;
        let access = format!("messageHandlers?.{handler};");
        for script in [
            include_str!("views/webview/bridge.js"),
            include_str!("views/webview/automation.rs"),
        ] {
            assert!(script.contains(&access), "{access}");
        }
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    fn entry(key: &str, name: &'static str, value: &str) -> (String, &'static str, String) {
        (key.to_owned(), name, value.to_owned())
    }

    fn identity(channel: Channel) -> AppIdentity {
        let executable = match channel {
            Channel::Beta => r"C:\Muxy Beta\muxy-app.exe",
            Channel::Stable => r"C:\Muxy\muxy-app.exe",
        };
        muxy(channel, Ok(PathBuf::from(executable)))
    }

    #[test]
    fn the_stable_channel_registers_the_same_keys_as_before() {
        let identity = identity(Channel::Stable);
        assert_eq!(identity.toast_group, "muxy");
        assert_eq!(
            muxy_ui::registry::url_scheme_values(&identity),
            Ok(vec![
                entry(r"Software\Classes\muxy", "", "URL:Muxy"),
                entry(r"Software\Classes\muxy", "URL Protocol", ""),
                entry(
                    r"Software\Classes\muxy\shell\open\command",
                    "",
                    r#""C:\Muxy\muxy-app.exe" "%1""#
                ),
            ])
        );
        assert_eq!(
            muxy_ui::notifications::registration(&identity),
            Ok(vec![
                entry(
                    r"Software\Classes\AppUserModelId\com.muxy.app",
                    "DisplayName",
                    "Muxy"
                ),
                entry(
                    r"Software\Classes\AppUserModelId\com.muxy.app",
                    "CustomActivator",
                    "{25672A44-F13E-44DE-9729-CD667E787C78}"
                ),
                entry(
                    r"Software\Classes\CLSID\{25672A44-F13E-44DE-9729-CD667E787C78}\LocalServer32",
                    "",
                    r#""C:\Muxy\muxy-app.exe""#
                ),
            ])
        );
    }

    #[test]
    fn the_beta_channel_registers_the_same_keys_as_before() {
        let identity = identity(Channel::Beta);
        assert_eq!(identity.toast_group, "muxy");
        assert_eq!(
            muxy_ui::registry::url_scheme_values(&identity),
            Ok(vec![
                entry(r"Software\Classes\muxy-beta", "", "URL:Muxy Beta"),
                entry(r"Software\Classes\muxy-beta", "URL Protocol", ""),
                entry(
                    r"Software\Classes\muxy-beta\shell\open\command",
                    "",
                    r#""C:\Muxy Beta\muxy-app.exe" "%1""#
                ),
            ])
        );
        assert_eq!(
            muxy_ui::notifications::registration(&identity),
            Ok(vec![
                entry(
                    r"Software\Classes\AppUserModelId\com.muxy-beta.app",
                    "DisplayName",
                    "Muxy Beta"
                ),
                entry(
                    r"Software\Classes\AppUserModelId\com.muxy-beta.app",
                    "CustomActivator",
                    "{54AC1E3F-EDC8-440C-B48B-4EB3F2F03A76}"
                ),
                entry(
                    r"Software\Classes\CLSID\{54AC1E3F-EDC8-440C-B48B-4EB3F2F03A76}\LocalServer32",
                    "",
                    r#""C:\Muxy Beta\muxy-app.exe""#
                ),
            ])
        );
    }

    #[test]
    fn nothing_is_registered_when_the_executable_is_unknown() {
        let identity = muxy(Channel::Stable, Err("no path".to_owned()));
        assert_eq!(
            muxy_ui::registry::url_scheme_values(&identity),
            Err("no path".to_owned())
        );
        assert_eq!(
            muxy_ui::notifications::registration(&identity),
            Err("no path".to_owned())
        );
    }
}
