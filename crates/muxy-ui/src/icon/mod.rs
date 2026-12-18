mod orbit;
mod raster;
mod sf;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod sfsymbol;
pub mod svg;

pub use orbit::{ICONS, Icon, Orbit};
pub use raster::tinted_svg;
#[cfg(target_os = "macos")]
pub use raster::tinted_symbol;

use gpui::SharedString;

pub const PROJECT_PREFIX: &str = "orbit:";

impl Icon {
    pub fn entry(self) -> &'static Orbit {
        &ICONS[self as usize]
    }

    pub fn name(self) -> &'static str {
        self.entry().name
    }

    pub fn path(self) -> SharedString {
        SharedString::new_static(self.entry().path)
    }

    pub fn named(name: &str) -> Option<Self> {
        ICONS
            .binary_search_by(|entry| entry.name.cmp(name))
            .ok()
            .map(|index| ICONS[index].icon)
    }

    pub fn from_symbol(symbol: &str) -> Option<Self> {
        Self::named(symbol).or_else(|| sf::orbit(symbol))
    }

    pub fn from_project(icon: &str) -> Option<Self> {
        icon.strip_prefix(PROJECT_PREFIX)
            .and_then(Self::named)
            .or_else(|| icon.strip_prefix("sf:").and_then(sf::orbit))
    }

    pub fn project_value(self) -> String {
        format!("{PROJECT_PREFIX}{}", self.name())
    }
}

pub fn matching(query: &str) -> Vec<&'static Orbit> {
    let query = query.trim().to_lowercase();
    ICONS
        .iter()
        .filter(|entry| {
            query.is_empty()
                || entry.name.contains(&query)
                || entry.title.to_lowercase().contains(&query)
                || muxy_core::l10n::translate(entry.title)
                    .to_lowercase()
                    .contains(&query)
                || entry.keywords.contains(&query)
        })
        .collect()
}

#[cfg(test)]
mod tests;
