pub mod cut;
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
        Self::named(symbol).or_else(|| Self::from_sf_symbol(symbol))
    }

    pub fn from_sf_symbol(symbol: &str) -> Option<Self> {
        sf::orbit(symbol)
    }
}

pub fn matching(query: &str) -> Vec<&'static Orbit> {
    let query = query.trim().to_lowercase();
    let mut ranked: Vec<_> = ICONS
        .iter()
        .filter_map(|entry| Some((rank(entry, &query)?, entry)))
        .collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().map(|(_, entry)| entry).collect()
}

fn rank(entry: &Orbit, query: &str) -> Option<u8> {
    if query.is_empty() || entry.name == query {
        Some(0)
    } else if entry.name.starts_with(query) {
        Some(1)
    } else if entry.name.contains(query)
        || entry.title.to_lowercase().contains(query)
        || crate::l10n::translate(entry.title)
            .to_lowercase()
            .contains(query)
    {
        Some(2)
    } else {
        entry.keywords.contains(query).then_some(3)
    }
}

#[cfg(test)]
mod tests;
