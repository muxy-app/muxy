use muxy_ui_next::theme::{ColorScheme, Metrics, THEMES};
use rune::{El, el, row};

use super::{Effect, Effects, Kit, PickerRow, S, Win, tr};

pub(in crate::state) type Themes = std::rc::Rc<std::collections::BTreeMap<String, ColorScheme>>;
pub(in crate::state) fn custom(dir: &std::path::Path) -> Themes {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            if name.starts_with('.') || !path.is_file() {
                return None;
            }
            let colors = ColorScheme::parse(&std::fs::read_to_string(&path).ok()?);
            colors.background?;
            colors.foreground?;
            Some((base(name).to_owned(), colors))
        })
        .collect::<std::collections::BTreeMap<_, _>>()
        .into()
}
fn base(name: &str) -> &str {
    name.strip_suffix(".conf")
        .or_else(|| name.strip_suffix(".theme"))
        .unwrap_or(name)
}
pub(in crate::state) const SAME: &str = "/same-as-app";

pub(in crate::state) fn rows(s: &S, quick: bool, dark: bool) -> Vec<PickerRow> {
    let mut names: Vec<_> = THEMES.iter().map(|&(name, _)| name).collect();
    names.extend(s.themes.keys().map(String::as_str));
    names.sort_by_cached_key(|name| name.to_lowercase());
    names.dedup();
    let mut rows = Vec::new();
    let active = if quick {
        rows.push(PickerRow::new(SAME, tr!("Same as App")));
        s.settings.quick_terminal.theme(dark).unwrap_or(SAME)
    } else {
        s.settings.appearance.theme(dark)
    };
    rows.extend(names.into_iter().map(|name| PickerRow::new(name, name)));
    for row in &mut rows {
        row.current = row.id == active;
    }
    rows
}

pub(in crate::state) fn swatches(
    themes: Themes,
    compact: bool,
) -> impl Fn(&Kit, &PickerRow) -> Option<El> {
    move |k, r| {
        if r.id == SAME {
            return None;
        }
        let m = k.ext::<Metrics>();
        let m = if compact { m.times(0.6) } else { *m };
        let scheme = themes
            .get(&r.id)
            .cloned()
            .unwrap_or_else(|| ColorScheme::named(&r.id, false));
        Some(row().gap(-m.space_10()).children(
            (0..16).filter_map(|i| scheme.palette_color(i)).map(|c| {
                k.elevate(
                    el().size(m.space_20(), m.space_20())
                        .radius(m.radius_full())
                        .fill(c),
                    &k.elevation.floating,
                )
            }),
        ))
    }
}
impl S {
    pub(crate) fn scheme(&self, name: &str, dark: bool) -> ColorScheme {
        self.themes
            .get(name)
            .or_else(|| self.themes.get(base(name)))
            .cloned()
            .unwrap_or_else(|| ColorScheme::named(name, dark))
    }
    pub(crate) fn theme(&self, win: Win, dark: bool) -> &str {
        let app = self.settings.appearance.theme(dark);
        match self
            .windows
            .get(&win)
            .and_then(|ui| ui.palette.preview.as_deref())
        {
            Some(SAME) => app,
            Some(name) => name,
            None if win == Win::Quick => self.settings.quick_terminal.theme(dark).unwrap_or(app),
            None => app,
        }
    }

    pub(super) fn preview_theme(&mut self, win: Win, name: Option<String>, out: &mut Effects) {
        let ui = self.windows.entry(win).or_default();
        if ui.palette.preview != name {
            ui.palette.preview = name;
            ui.terminal = crate::terminal::WindowStyle::default();
            out.push(Effect::RedrawShared);
        }
    }

    pub(super) fn accept_theme(&mut self, win: Win, theme: String, out: &mut Effects) {
        self.preview_theme(win, None, out);
        let dark = self.system_dark.unwrap_or_default();
        if win == Win::Quick {
            self.settings
                .quick_terminal
                .set_theme(dark, (theme != SAME).then_some(theme));
            out.push(Effect::SaveQuickTheme);
        } else {
            let appearance = &mut self.settings.appearance;
            let old = Box::new(appearance.clone());
            if dark {
                appearance.dark_theme = theme;
            } else {
                appearance.light_theme = theme;
            }
            self.send_colors(dark, out);
            out.push(Effect::Appearance(old));
        }
        for ui in self.windows.values_mut() {
            ui.terminal = crate::terminal::WindowStyle::default();
        }
        self.refresh_palettes();
        out.push(Effect::RedrawShared);
    }
}
