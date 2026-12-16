use muxy_ui_next::theme::{ColorScheme, Metrics, THEMES};
use rune::{El, el, row};

use super::{Effect, Effects, Kit, PickerRow, S, Win, tr};

const SAME: &str = "/same-as-app";

pub(super) fn rows(s: &S, win: Win) -> Vec<PickerRow> {
    let dark = s.system_dark.unwrap_or_default();
    let mut names: Vec<_> = THEMES.iter().map(|&(name, _)| name).collect();
    names.sort_by_cached_key(|name| name.to_lowercase());
    let mut rows = Vec::new();
    let active = if win == Win::Quick {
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

pub(super) fn swatches(k: &Kit, r: &PickerRow) -> Option<El> {
    if r.id == SAME {
        return None;
    }
    let m = k.ext::<Metrics>();
    let scheme = ColorScheme::named(&r.id, false);
    Some(
        row()
            .gap(-m.space_10())
            .children((0..16).filter_map(|i| scheme.palette_color(i)).map(|c| {
                k.elevate(
                    el().size(m.space_20(), m.space_20())
                        .radius(m.radius_full())
                        .fill(c),
                    &k.elevation.floating,
                )
            })),
    )
}

impl S {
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
