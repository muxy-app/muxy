use std::borrow::Cow;
use std::collections::HashSet;

use gpui::{AssetSource, SharedString};

use crate::theme::ColorScheme;

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

const LIBRARY: Embedded = Embedded(ASSETS);

#[derive(Clone, Copy, Debug)]
pub struct Embedded(pub &'static [(&'static str, &'static [u8])]);

impl AssetSource for Embedded {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(self
            .0
            .iter()
            .find(|(key, _)| *key == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(self
            .0
            .iter()
            .filter(|(key, _)| key.starts_with(path))
            .map(|(key, _)| (*key).into())
            .collect())
    }
}

#[derive(Debug)]
pub struct Assets<S = Embedded> {
    host: S,
}

impl Default for Assets {
    fn default() -> Self {
        Self::new(Embedded(&[]))
    }
}

impl<S: AssetSource> Assets<S> {
    pub const fn new(host: S) -> Self {
        Self { host }
    }

    pub fn themes(&self) -> gpui::Result<Vec<(String, ColorScheme)>> {
        let paths = self.list("themes/")?;
        let mut names = HashSet::new();
        let mut themes = Vec::new();
        for path in &paths {
            let Some(file) = path.strip_prefix("themes/") else {
                continue;
            };
            let name = theme_name(file);
            if names.contains(name) {
                continue;
            }
            if let Some(bytes) = self.load(path)?
                && let Ok(source) = std::str::from_utf8(&bytes)
            {
                names.insert(name);
                themes.push((name.to_owned(), ColorScheme::parse(source)));
            }
        }
        Ok(themes)
    }
}

impl<S: AssetSource> AssetSource for Assets<S> {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if let Some(whole) = path.strip_suffix(crate::icon::cut::SUFFIX) {
            return Ok(self
                .load(whole)?
                .map(|bytes| crate::icon::cut::svg(&bytes).map_or(bytes, Cow::Owned)));
        }
        match self.host.load(path)? {
            Some(bytes) => Ok(Some(bytes)),
            None => LIBRARY.load(path),
        }
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let mut paths = self.host.list(path)?;
        paths.extend(LIBRARY.list(path)?);
        let mut seen = HashSet::new();
        paths.retain(|path| seen.insert(path.clone()));
        Ok(paths)
    }
}

pub fn theme_name(path: &str) -> &str {
    path.strip_suffix(".conf")
        .or_else(|| path.strip_suffix(".theme"))
        .unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_override_is_listed_once_and_other_library_assets_still_load() -> gpui::Result<()> {
        let host = Embedded(&[("icons/folder.svg", b"replacement")]);
        let assets = Assets::new(host);
        let library = Assets::default();
        let paths = assets.list("icons/")?;
        assert_eq!(paths.len(), library.list("icons/")?.len());
        let overridden = crate::icon::Icon::Folder.path();
        assert_eq!(paths.first(), Some(&overridden));
        assert_eq!(assets.load(&overridden)?, host.load(&overridden)?);
        let other = crate::icon::Icon::Terminal.path();
        assert!(paths.contains(&other));
        assert_eq!(assets.load(&other)?, library.load(&other)?);
        Ok(())
    }

    #[test]
    fn a_host_theme_replaces_the_library_theme_even_with_a_different_suffix() -> gpui::Result<()> {
        const REPLACEMENT: &str = include_str!("../assets/themes/Nord");
        const HOST: Embedded = Embedded(&[("themes/Dracula.conf", REPLACEMENT.as_bytes())]);
        let assets = Assets::new(HOST);
        let themes = assets.themes()?;
        assert_eq!(themes.len(), Assets::default().themes()?.len());
        let (name, scheme) = &themes[0];
        assert_eq!(name, "Dracula");
        assert_eq!(scheme.palette, ColorScheme::parse(REPLACEMENT).palette);
        Ok(())
    }
}
