#[cfg(windows)]
use std::path::Path;
#[cfg(not(windows))]
use std::process::Command;
use std::sync::OnceLock;

use gpui::SharedString;

pub const GENERIC_MONOSPACE: &str = "monospace";
const APPLE_MONOSPACE: &str = ".AppleSystemUIFontMonospaced";

pub fn installed_or_monospace(name: &str, cx: &gpui::App) -> SharedString {
    if name.is_empty()
        || !cx
            .text_system()
            .all_font_names()
            .iter()
            .any(|family| family == name)
    {
        monospace()
    } else {
        name.to_owned().into()
    }
}

pub fn line_height(
    family: SharedString,
    font_size: gpui::Pixels,
    multiplier: f32,
    cx: &gpui::App,
) -> gpui::Pixels {
    let system = cx.text_system();
    let id = system.resolve_font(&gpui::font(family));
    let height =
        system.ascent(id, font_size) + gpui::px(f32::from(system.descent(id, font_size)).abs());
    gpui::px((f32::from(height) * multiplier).ceil())
}

pub fn visible_families(cx: &gpui::App) -> Vec<String> {
    let mut names = cx.text_system().all_font_names();
    names.retain(|name| !name.starts_with('.'));
    names.sort_unstable_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

pub fn family(name: &str) -> SharedString {
    if name == GENERIC_MONOSPACE {
        monospace()
    } else {
        name.to_owned().into()
    }
}

pub fn monospace() -> SharedString {
    static FAMILY: OnceLock<SharedString> = OnceLock::new();
    FAMILY
        .get_or_init(|| {
            if cfg!(target_os = "macos") {
                APPLE_MONOSPACE.into()
            } else {
                system_family().into()
            }
        })
        .clone()
}

#[cfg(not(windows))]
fn system_family() -> String {
    fontconfig_family(GENERIC_MONOSPACE).unwrap_or_else(|| GENERIC_MONOSPACE.to_owned())
}

#[cfg(windows)]
fn system_family() -> String {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    windows_family(&Path::new(&windows).join("Fonts")).to_owned()
}

#[cfg(windows)]
fn windows_family(fonts: &Path) -> &'static str {
    if fonts.join("CascadiaMono.ttf").is_file() {
        "Cascadia Mono"
    } else {
        "Consolas"
    }
}

#[cfg(not(windows))]
fn fontconfig_family(pattern: &str) -> Option<String> {
    let output = Command::new("fc-match")
        .args(["--format", "%{family[0]}", pattern])
        .output()
        .ok()?;
    matched_family(&output.stdout)
}

#[cfg(not(windows))]
fn matched_family(output: &[u8]) -> Option<String> {
    let family = std::str::from_utf8(output).ok()?.trim();
    (!family.is_empty()).then(|| family.to_owned())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn windows_prefers_cascadia_mono_and_falls_back_to_consolas() -> std::io::Result<()> {
        let fonts = std::env::temp_dir().join(format!("muxy-ui-fonts-{}", std::process::id()));
        std::fs::create_dir_all(&fonts)?;
        assert_eq!(windows_family(&fonts), "Consolas");
        std::fs::write(fonts.join("CascadiaMono.ttf"), b"")?;
        assert_eq!(windows_family(&fonts), "Cascadia Mono");
        std::fs::remove_dir_all(&fonts)
    }
}
