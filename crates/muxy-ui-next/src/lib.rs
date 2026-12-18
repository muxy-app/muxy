#[cfg(target_os = "macos")]
#[path = "../../muxy-ui/src/bitmap.rs"]
#[allow(
    unsafe_code,
    dead_code,
    reason = "Shared AppKit bitmap drawing, Rune needs only RGBA"
)]
mod bitmap;
mod l10n {
    pub(crate) use muxy_core::tr_key;
}
mod containers;
mod controls;
mod find_bar;
mod forms;
mod icon;
mod input;
mod keybinding;
mod lists;
#[cfg(target_os = "macos")]
pub mod menu_bar;
pub mod motion;
mod overlay;
mod picker;
mod status;
#[path = "../../muxy-ui/src/symbols.rs"]
pub mod symbols;
mod text;
mod thumb;
pub use thumb::ScrollThumb;
pub mod theme;

pub use containers::{
    FloatingPanel, Panel, PanelPlacement, card, page, page_with_layout, scroll_area, scrollbar,
    section, settings_scrollbar,
};
pub use controls::{
    Button, ButtonKind, State, checkbox, checkbox_state, chip, progress_circle, segmented,
    segmented_row, spinner, spinner_sized, tabs, toggle,
};
pub use find_bar::{FindBar, FindEvent, FindOptions};
pub use forms::{Field, NumberRange, PathPicker, ShortcutRecorder};
pub use icon::Icon;
pub use input::TextInput;
#[cfg(target_os = "macos")]
pub use keybinding::held_modifiers;
pub use keybinding::{keybinding, shortcut_badge};
pub use lists::{ListRow, drag_handle, list, reorderable_list, tree, tree_row, virtual_list};
pub use muxy_core::tr;
pub use overlay::{
    Dialog, DialogAnswer, DialogButton, DialogState, DialogStyle, Menu, MenuEntry, MenuItem,
    MenuMark, MenuState, OverlayStack, Popover, Toast, ToastRegion, in_window_popup_menus,
};
pub use picker::{
    Picker, PickerEvent, PickerFilter, PickerLayout, PickerRow, PickerState, PickerTab,
};
pub use rune_kit::{
    Divider, Kit, NumberFieldState, Placement, ScrollBar, TextArea, TextAreaMetrics,
};
pub use status::{ContentState, Status};
pub use text::{Text, Tooltip, help_look};
pub use theme::DEFAULT_WINDOW_SIZE;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Size {
    Compact,
    #[default]
    Default,
    Large,
}

impl Size {
    fn icon(self, m: theme::Metrics) -> f32 {
        match self {
            Self::Compact => m.icon_sm(),
            Self::Default => m.icon_md(),
            Self::Large => m.icon_lg(),
        }
    }
}

#[cfg(target_os = "macos")]
pub fn system_symbol(name: &str, size: f32) -> Option<rune::Pixels> {
    weighted_symbol(name, size, 0.0)
}

#[cfg(target_os = "macos")]
fn weighted_symbol(name: &str, size: f32, weight: f64) -> Option<rune::Pixels> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSImage, NSImageSymbolConfiguration, NSImageSymbolScale};
    use objc2_foundation::NSString;
    let _main = MainThreadMarker::new()?;
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        None,
    )?;
    let config = NSImageSymbolConfiguration::configurationWithPointSize_weight_scale(
        f64::from(size),
        weight,
        NSImageSymbolScale::Medium,
    );
    let image = image.imageWithSymbolConfiguration(&config)?;
    let natural = image.size();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let dimension = |v: f64| {
        (0.0..=2048.0)
            .contains(&v)
            .then(|| (v * 2.0).round().max(1.0) as u32)
    };
    let (w, h) = (dimension(natural.width)?, dimension(natural.height)?);
    Some(rune::Pixels::from_rgba(
        w,
        h,
        bitmap::render_rgba(&image, w, h)?,
    ))
}

#[cfg(target_os = "macos")]
pub fn image_rgba(image: &objc2_app_kit::NSImage, width: u32, height: u32) -> Option<Vec<u8>> {
    bitmap::render_rgba(image, width, height)
}

#[cfg(target_os = "macos")]
pub fn application_icon(path: &std::path::Path) -> Option<rune::Pixels> {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSSize, NSString};

    const SIDE: u32 = 64;
    let size = f64::from(SIDE);
    let image = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(path.to_str()?));
    image.setSize(NSSize::new(size, size));
    Some(rune::Pixels::from_rgba(
        SIDE,
        SIDE,
        bitmap::render_rgba(&image, SIDE, SIDE)?,
    ))
}
