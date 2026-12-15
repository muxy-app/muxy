use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use gpui::{Window, WindowAppearance};
use muxy_ui::theme::{ColorScheme, Theme};
use muxy_ui::tr;

use crate::views::terminal::colors::Palette;

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub(crate) name: String,
    pub(crate) scheme: ColorScheme,
}

#[derive(Debug)]
pub(crate) struct Catalog {
    pub(crate) entries: Vec<Entry>,
    pub(crate) errors: Vec<String>,
}

impl Catalog {
    pub(crate) fn load(directory: &Path) -> Self {
        let mut entries: BTreeMap<_, _> = muxy_ui::assets::Assets::themes()
            .map(|(name, source)| (name.to_owned(), ColorScheme::parse(source)))
            .collect();
        let mut errors = Vec::new();
        if let Err(error) = fs::create_dir_all(directory)
            .and_then(|()| Self::read_directory(directory, &mut entries, &mut errors))
        {
            errors.push(
                tr!(
                    "Could not load themes from %@: %@",
                    directory.display().to_string(),
                    error.to_string()
                )
                .to_string(),
            );
        }
        let mut entries: Vec<_> = entries
            .into_iter()
            .map(|(name, scheme)| Entry { name, scheme })
            .collect();
        entries.sort_by_key(|entry| {
            (
                !matches!(entry.name.as_str(), "Muxy" | "Muxy Light"),
                entry.name.to_lowercase(),
                entry.name.clone(),
            )
        });
        Self { entries, errors }
    }

    fn read_directory(
        directory: &Path,
        entries: &mut BTreeMap<String, ColorScheme>,
        errors: &mut Vec<String>,
    ) -> std::io::Result<()> {
        let mut paths = fs::read_dir(directory)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        paths.sort();
        for path in paths {
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if name.starts_with('.') || !path.is_file() {
                continue;
            }
            match fs::read_to_string(&path) {
                Ok(source) => {
                    let scheme = ColorScheme::parse(&source);
                    if scheme.background.is_none() || scheme.foreground.is_none() {
                        errors.push(
                            tr!(
                                "Theme %@ needs valid background and foreground colors",
                                name
                            )
                            .to_string(),
                        );
                        continue;
                    }
                    entries.insert(theme_name(name).to_owned(), scheme);
                }
                Err(error) => errors
                    .push(tr!("Could not read theme %@: %@", name, error.to_string()).to_string()),
            }
        }
        Ok(())
    }

    fn selected(&self, name: &str, dark: bool) -> Option<&Entry> {
        let fallback = if dark { "Muxy" } else { "Muxy Light" };
        self.find(name).or_else(|| self.find(fallback))
    }

    fn find(&self, name: &str) -> Option<&Entry> {
        [name, theme_name(name)]
            .into_iter()
            .find_map(|name| self.entries.iter().find(|entry| entry.name == name))
    }

    pub(crate) fn active_name(&self, name: &str, dark: bool) -> String {
        self.selected(name, dark)
            .map_or_else(String::new, |entry| entry.name.clone())
    }

    pub(crate) fn resolve(&self, name: &str, dark: bool) -> (Theme, Palette) {
        let scheme = self
            .selected(name, dark)
            .map_or_else(ColorScheme::default, |entry| entry.scheme.clone());
        (
            Theme::from_scheme(&scheme),
            Palette::from_scheme(&scheme, dark),
        )
    }
}

const RETIRED: &str = include_str!("../assets/retired-themes.json");

pub(crate) fn keep_retired<'a>(
    directory: &Path,
    selected: impl IntoIterator<Item = &'a str>,
) -> std::io::Result<()> {
    let mut retired: Option<serde_json::Map<String, serde_json::Value>> = None;
    for name in selected {
        let name = theme_name(name.trim());
        if name.is_empty()
            || muxy_ui::assets::Assets::themes().any(|(bundled, _)| bundled == name)
            || has_own(directory, name)?
        {
            continue;
        }
        let retired =
            retired.get_or_insert_with(|| serde_json::from_str(RETIRED).unwrap_or_default());
        let Some((file, source)) = retired
            .get_key_value(name)
            .and_then(|(file, source)| Some((file, source.as_str()?)))
        else {
            continue;
        };
        fs::create_dir_all(directory)?;
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(directory.join(file))
        {
            Ok(mut output) => std::io::Write::write_all(&mut output, source.as_bytes())?,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn has_own(directory: &Path, name: &str) -> std::io::Result<bool> {
    match fs::read_dir(directory) {
        Ok(entries) => {
            for entry in entries {
                if entry?
                    .file_name()
                    .to_str()
                    .is_some_and(|file| theme_name(file) == name)
                {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn theme_name(file: &str) -> &str {
    file.strip_suffix(".conf")
        .or_else(|| file.strip_suffix(".theme"))
        .unwrap_or(file)
}

pub(crate) fn is_dark(window: &Window) -> bool {
    matches!(
        window.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selected_retired_theme_is_kept_as_a_custom_theme() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        let themes = directory.path().join("themes");
        let retired: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(RETIRED).map_err(std::io::Error::other)?;
        let source = retired
            .get("Dracula+")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| std::io::Error::other("Dracula+ is not retired"))?;
        assert!(muxy_ui::assets::Assets::themes().all(|(name, _)| name != "Dracula+"));

        keep_retired(&themes, ["Dracula+", "Dracula", "", "Not A Theme"])?;

        let files: Vec<_> = fs::read_dir(&themes)?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect::<std::io::Result<_>>()?;
        assert_eq!(files, ["Dracula+"]);
        assert_eq!(fs::read_to_string(themes.join("Dracula+"))?, source);
        let catalog = Catalog::load(&themes);
        assert_eq!(catalog.errors, Vec::<String>::new());
        assert_eq!(catalog.active_name("Dracula+", true), "Dracula+");
        assert_eq!(
            catalog.resolve("Dracula+", true).1,
            Palette::from_scheme(&ColorScheme::parse(source), true)
        );
        Ok(())
    }

    #[test]
    fn every_bundled_theme_meets_the_contrast_standard() {
        use crate::views::terminal::contrast::{contrast, is_dark};
        let mut failures = Vec::new();
        for (name, source) in muxy_ui::assets::Assets::themes() {
            let scheme = ColorScheme::parse(source);
            let background = scheme.background.map(|color| u32::from(color) >> 8);
            let Some(background) = background else {
                failures.push(format!("{name}: no background"));
                continue;
            };
            let dark = is_dark(background);
            let palette = Palette::from_scheme(&scheme, dark);
            let accent = if dark { 4.5 } else { 3.0 };
            let checks = [(palette.foreground, 7.0, 16), (palette.indexed(8), 3.0, 8)]
                .into_iter()
                .chain(
                    (1..=6)
                        .chain(9..=14)
                        .map(|index| (palette.indexed(index), accent, index)),
                );
            for (color, minimum, index) in checks {
                let reached = contrast(color, background);
                if reached < minimum {
                    failures.push(format!("{name} color {index}: {reached:.2} < {minimum}"));
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }

    #[test]
    fn a_users_own_theme_with_a_retired_name_is_never_overwritten() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        let own = "background = #000000\nforeground = #ffffff\n";
        fs::write(directory.path().join("Dracula+.conf"), own)?;
        keep_retired(directory.path(), ["Dracula+"])?;
        assert_eq!(
            fs::read_to_string(directory.path().join("Dracula+.conf"))?,
            own
        );
        assert!(!directory.path().join("Dracula+").exists());
        Ok(())
    }
}
