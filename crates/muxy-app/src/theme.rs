use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::rc::Rc;

use muxy_app_core::settings::Appearance;
use muxy_ui::assets::theme_name;
use muxy_ui::runtime::{Window, WindowAppearance};
use muxy_ui::theme::{ColorScheme, Theme};

use crate::assets;
use crate::l10n::tr;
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
        let mut errors = Vec::new();
        let mut entries: BTreeMap<_, _> = match assets::themes() {
            Ok(themes) => themes.iter().cloned().collect(),
            Err(error) => {
                errors.push(error.to_string());
                BTreeMap::new()
            }
        };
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
        entries.sort_by_cached_key(|entry| {
            (
                !assets::is_app_theme(&entry.name),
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
        self.find(name)
            .or_else(|| self.find(Appearance::default().theme(dark)))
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

    pub(crate) fn resolve(&self, name: &str, dark: bool) -> (Rc<Theme>, Palette) {
        let scheme = self
            .selected(name, dark)
            .map_or_else(ColorScheme::default, |entry| entry.scheme.clone());
        (
            Rc::new(Theme::from_scheme(&scheme)),
            Palette::from_scheme(&scheme, dark),
        )
    }
}

const RETIRED: &str = include_str!("../assets/retired-themes.json");

pub(crate) fn keep_retired<'a>(
    directory: &Path,
    selected: impl IntoIterator<Item = &'a str>,
) -> std::io::Result<()> {
    let themes = assets::themes()?;
    let mut retired: Option<serde_json::Map<String, serde_json::Value>> = None;
    for name in selected {
        let name = theme_name(name.trim());
        if name.is_empty()
            || themes.iter().any(|(bundled, _)| bundled == name)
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

pub(crate) fn is_dark(window: &Window) -> bool {
    matches!(
        window.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

#[cfg(test)]
mod tests {
    use muxy_ui::controls::{ButtonColors, ButtonKind, SwitchColors};
    use muxy_ui::runtime::Color;

    use super::*;

    #[test]
    fn a_custom_file_can_override_an_app_theme_used_as_a_fallback() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        let appearance = Appearance::default();
        let bundled = Catalog::load(directory.path());
        for dark in [true, false] {
            let name = appearance.theme(dark);
            assert!(assets::is_app_theme(name));
            assert_eq!(bundled.active_name("missing", dark), name);

            let source = "background = #000000\nforeground = #ffffff\n";
            fs::write(directory.path().join(format!("{name}.theme")), source)?;
            let custom = Catalog::load(directory.path());
            assert_eq!(custom.entries.len(), bundled.entries.len());
            assert_eq!(
                custom.resolve("missing", dark).1,
                Palette::from_scheme(&ColorScheme::parse(source), dark)
            );
        }
        Ok(())
    }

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
        assert!(assets::themes()?.iter().all(|(name, _)| name != "Dracula+"));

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
    fn every_bundled_theme_meets_the_contrast_standard() -> std::io::Result<()> {
        use muxy_ui::terminal::contrast::{contrast, is_dark};
        let mut failures = Vec::new();
        for (name, scheme) in assets::themes()? {
            let background = scheme.background.map(|color| u32::from(color) >> 8);
            let Some(background) = background else {
                failures.push(format!("{name}: no background"));
                continue;
            };
            let dark = is_dark(background);
            let palette = Palette::from_scheme(scheme, dark);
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
        Ok(())
    }

    fn page_and_popover_fills(theme: &Theme) -> [(&'static str, Color); 6] {
        let popover = muxy_ui::popover::surface_color(theme);
        [
            ("page", theme.bg),
            ("sidebar", theme.sidebar()),
            ("field", theme.sunken()),
            ("popover", popover),
            ("hovered row", popover.blend(theme.hover)),
            ("highlighted row", popover.blend(theme.surface)),
        ]
    }

    fn reached(text: Color, fill: Color) -> f32 {
        muxy_ui::theme::contrast_ratio(fill.blend(text), fill)
    }

    fn themes() -> std::io::Result<impl Iterator<Item = (&'static str, Theme)>> {
        Ok(assets::themes()?
            .iter()
            .map(|(name, scheme)| (name.as_str(), Theme::from_scheme(scheme))))
    }

    #[test]
    fn muted_text_is_readable_in_every_bundled_theme() -> std::io::Result<()> {
        let mut failures = Vec::new();
        for (name, theme) in themes()? {
            for (surface, fill) in page_and_popover_fills(&theme) {
                let reached = reached(theme.fg_muted, fill);
                if reached < 4.5 {
                    failures.push(format!("{name} {surface}: {reached:.2}"));
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
        Ok(())
    }

    #[test]
    fn status_words_are_readable_in_every_bundled_theme() -> std::io::Result<()> {
        let mut failures = Vec::new();
        for (name, theme) in themes()? {
            let colors = [
                ("accent", theme.accent),
                ("warning", theme.warning),
                ("error", theme.danger),
                ("success", theme.diff_add),
            ];
            for (color_name, color) in colors {
                for (surface, fill) in page_and_popover_fills(&theme) {
                    let reached = reached(theme.readable(color), fill);
                    if reached < 4.5 {
                        failures.push(format!("{name} {color_name} on {surface}: {reached:.2}"));
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
        Ok(())
    }

    #[test]
    fn the_pane_header_folder_is_readable_in_every_bundled_theme() -> std::io::Result<()> {
        let mut failures = Vec::new();
        for (name, scheme) in assets::themes()? {
            let theme = Theme::from_scheme(scheme);
            let dark =
                muxy_ui::terminal::contrast::is_dark(Palette::from_scheme(scheme, true).background);
            let palette = Palette::from_scheme(scheme, dark);
            let header = muxy_ui::panel::PaneHeader {
                background: muxy_ui::color::rgb(palette.background),
                foreground: muxy_ui::color::rgb(palette.foreground),
            };
            let reached = reached(header.muted(&theme), header.background);
            if reached < 4.5 {
                failures.push(format!("{name}: {reached:.2}"));
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
        Ok(())
    }

    #[test]
    fn selected_text_and_the_caret_show_in_every_bundled_theme() -> std::io::Result<()> {
        let mut failures = Vec::new();
        for (name, theme) in themes()? {
            let inputs = [
                ("page", theme.bg),
                ("sidebar", theme.sidebar()),
                ("field", theme.sunken()),
                ("find bar", theme.raised()),
                ("popover", muxy_ui::popover::surface_color(&theme)),
            ];
            for (surface, fill) in inputs {
                let selected = fill.blend(theme.selection());
                let visible = muxy_ui::theme::contrast_ratio(selected, fill);
                if visible < 1.25 {
                    failures.push(format!("{name} selection on {surface}: {visible:.2}"));
                }
                let text = reached(theme.fg, selected);
                if text < 4.5 {
                    failures.push(format!("{name} selected text on {surface}: {text:.2}"));
                }
                let caret = reached(theme.caret(), fill);
                if caret < 3.0 {
                    failures.push(format!("{name} caret on {surface}: {caret:.2}"));
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
        Ok(())
    }

    fn button_surfaces(theme: &Theme) -> [(&'static str, Color); 4] {
        [
            ("page", theme.bg),
            ("sidebar", theme.sidebar()),
            ("popover", muxy_ui::popover::surface_color(theme)),
            ("dialog footer", theme.footer()),
        ]
    }

    #[test]
    fn filled_and_danger_button_labels_are_readable_in_every_state() -> std::io::Result<()> {
        let mut failures = Vec::new();
        for (name, theme) in themes()? {
            for kind in [
                ButtonKind::Primary,
                ButtonKind::Danger,
                ButtonKind::RowDanger,
            ] {
                let colors = ButtonColors::new(&theme, kind);
                let states = [
                    ("at rest", colors.fill),
                    ("hovered", colors.hover),
                    ("pressed", colors.pressed),
                ];
                for (surface, fill) in button_surfaces(&theme)
                    .into_iter()
                    .chain([("selection bar", theme.selection_bar_fill())])
                {
                    for (state, button) in states {
                        let reached = reached(colors.label, fill.blend(button));
                        if reached < 4.5 {
                            failures.push(format!(
                                "{name} {kind:?} {state} on {surface}: {reached:.2}"
                            ));
                        }
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
        Ok(())
    }

    #[test]
    fn the_knob_of_an_off_switch_shows_in_every_state() -> std::io::Result<()> {
        let mut failures = Vec::new();
        for (name, theme) in themes()? {
            let colors = SwitchColors::new(&theme, false);
            for (state, track) in [
                ("at rest", colors.track),
                ("hovered", colors.hover),
                ("pressed", colors.pressed),
            ] {
                let reached = reached(colors.knob, track);
                if reached < 3.0 {
                    failures.push(format!("{name} {state}: {reached:.2}"));
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
        Ok(())
    }

    #[test]
    fn a_primary_button_visibly_reacts_to_the_pointer_with_any_accent() -> std::io::Result<()> {
        let mut failures = Vec::new();
        let dark_accents = ["#000000", "#101014", "#2a2a2a"].map(|accent| {
            let scheme =
                format!("background = #ffffff\nforeground = #000000\npalette = 4={accent}");
            (accent, Theme::from_scheme(&ColorScheme::parse(&scheme)))
        });
        for (name, theme) in themes()?.chain(dark_accents) {
            let colors = ButtonColors::new(&theme, ButtonKind::Primary);
            let hovered = muxy_ui::theme::contrast_ratio(colors.hover, colors.fill);
            let pressed = muxy_ui::theme::contrast_ratio(colors.pressed, colors.hover);
            let label = [colors.fill, colors.hover, colors.pressed]
                .into_iter()
                .map(|fill| reached(colors.label, fill))
                .fold(f32::MAX, f32::min);
            if hovered < 1.1 || pressed < 1.05 || label < 4.5 {
                failures.push(format!(
                    "{name}: hover {hovered:.2}, pressed {pressed:.2}, label {label:.2}"
                ));
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
        Ok(())
    }

    #[test]
    fn the_focus_ring_and_control_edges_show_in_every_bundled_theme() -> std::io::Result<()> {
        let mut failures = Vec::new();
        for (name, theme) in themes()? {
            for (surface, fill) in button_surfaces(&theme)
                .into_iter()
                .chain([("field", theme.sunken())])
            {
                let ring = reached(theme.focus(), fill);
                if ring < 3.0 {
                    failures.push(format!("{name} focus ring on {surface}: {ring:.2}"));
                }
                let edge = reached(theme.control_edge(), fill);
                if edge < 3.0 && surface != "dialog footer" {
                    failures.push(format!("{name} control edge on {surface}: {edge:.2}"));
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
        Ok(())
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
