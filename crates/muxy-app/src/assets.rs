use std::io;
use std::sync::LazyLock;

use muxy_protocol::AgentProvider;
use muxy_ui::assets::{Assets, Embedded, theme_name};
use muxy_ui::runtime::{self, SharedString};
use muxy_ui::theme::ColorScheme;

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

pub(crate) const BUNDLED: Assets = Assets::new(Embedded(ASSETS));

pub(crate) fn themes() -> io::Result<&'static [(String, ColorScheme)]> {
    static THEMES: LazyLock<runtime::Result<Vec<(String, ColorScheme)>>> =
        LazyLock::new(|| BUNDLED.themes());
    THEMES
        .as_deref()
        .map_err(|error| io::Error::other(error.to_string()))
}

pub(crate) fn is_app_theme(name: &str) -> bool {
    ASSETS.iter().any(|(path, _)| {
        path.strip_prefix("themes/")
            .is_some_and(|file| theme_name(file) == name)
    })
}

pub(crate) fn provider_icon_path(id: &str) -> SharedString {
    let name = if id == "droid" { "factory" } else { id };
    SharedString::from(format!("icons/provider-{name}.svg"))
}

pub(crate) fn agent_icon_path(provider: AgentProvider) -> Option<SharedString> {
    let id = match provider {
        AgentProvider::Claude => "claude",
        AgentProvider::Codex => "codex",
        AgentProvider::OpenCode => "opencode",
        AgentProvider::Cursor => "cursor",
        AgentProvider::Copilot => "copilot",
        AgentProvider::Droid => "droid",
        AgentProvider::Pi => "pi",
        AgentProvider::Grok => "grok",
        AgentProvider::Kiro => "kiro",
        AgentProvider::Xal => "xal",
        AgentProvider::Antigravity => "antigravity",
        AgentProvider::OhMyPi => "omp",
        AgentProvider::Hermes => "hermes",
        AgentProvider::Unrecognized(_) => return None,
    };
    Some(provider_icon_path(id))
}

#[cfg(test)]
mod tests {
    use muxy_app_core::agent_sessions::PROVIDERS;
    use muxy_ui::runtime::AssetSource;

    use super::*;

    #[test]
    fn every_provider_logo_loads_from_the_app_bundle() -> runtime::Result<()> {
        let agents = PROVIDERS
            .into_iter()
            .map(|provider| agent_icon_path(provider).expect("known provider"));
        let ai = crate::ai::PROVIDERS
            .iter()
            .map(|provider| provider_icon_path(provider.id));
        for path in agents.chain(ai) {
            assert!(
                BUNDLED.load(&path)?.is_some_and(|logo| !logo.is_empty()),
                "{path}"
            );
            assert!(Assets::default().load(&path)?.is_none(), "{path}");
        }
        Ok(())
    }

    #[test]
    fn the_apps_pins_replace_the_librarys() -> runtime::Result<()> {
        for name in ["pin", "pin-off"] {
            let path = muxy_ui::icon::Icon::named(name).expect("pin icon").path();
            let library = Assets::default().load(&path)?.expect("library icon");
            let app = BUNDLED.load(&path)?.expect("app icon");
            assert_ne!(app, library);
            assert_eq!(app, Embedded(ASSETS).load(&path)?.expect("app file"));
        }
        Ok(())
    }
}
