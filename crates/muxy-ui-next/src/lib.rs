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
mod text;
mod thumb;
pub use thumb::ScrollThumb;
pub mod theme;

pub use containers::{Panel, PanelPlacement, card, page, scroll_area, scrollbar, section};
pub use controls::{Button, ButtonKind, State, checkbox, segmented, spinner, tabs, toggle};
pub use find_bar::{FindBar, FindEvent, FindOptions};
pub use forms::{Field, NumberRange, PathPicker, ShortcutRecorder};
pub use icon::Icon;
pub use input::TextInput;
pub use keybinding::keybinding;
pub use lists::{ListRow, drag_handle, list, reorderable_list, tree, tree_row, virtual_list};
pub use muxy_core::tr;
pub use overlay::{
    Dialog, DialogAnswer, DialogButton, DialogState, DialogStyle, Menu, MenuEntry, MenuItem,
    MenuMark, MenuState, OverlayStack, Popover, Toast, ToastRegion, in_window_popup_menus,
};
pub use picker::{Picker, PickerEvent, PickerFilter, PickerRow, PickerState, PickerTab};
pub use rune_kit::{Divider, Kit, Placement, ProgressCircle};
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
