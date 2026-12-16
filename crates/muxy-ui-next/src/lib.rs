mod containers;
mod controls;
mod forms;
mod icon;
mod input;
mod keybinding;
mod lists;
pub mod motion;
mod overlay;
mod picker;
mod status;
mod text;
pub mod theme;

pub use containers::{Panel, PanelPlacement, card, page, scroll_area, scrollbar, section};
pub use controls::{Button, ButtonKind, State, checkbox, segmented, spinner, tabs, toggle};
pub use forms::{Field, NumberRange, PathPicker, ShortcutRecorder};
pub use icon::Icon;
pub use input::TextInput;
pub use keybinding::keybinding;
pub use lists::{ListRow, drag_handle, list, reorderable_list, row_actions, tree, virtual_list};
pub use muxy_core::tr;
pub use overlay::{
    Dialog, DialogAnswer, DialogButton, DialogState, DialogStyle, Menu, MenuEntry, MenuItem,
    MenuMark, MenuState, OverlayStack, Popover, Toast, ToastRegion, in_window_popup_menus,
};
pub use picker::{Picker, PickerEvent, PickerFilter, PickerRow, PickerState, PickerTab};
pub use rune_kit::{Divider, Placement};
pub use status::{ContentState, Status};
pub use text::{Text, Tooltip, help_look};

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

pub const DEFAULT_WINDOW_SIZE: (u16, u16) = (1200, 800);
pub const GRID_CELL: (f32, f32) = (9.0, 18.0);
pub const GRID_TEXT: rune::TextStyle = rune::TextStyle::new(14.0, 400.0).mono();

pub mod project_list {
    use rune::{TextStyle, tok::space};

    pub use rune::tok::theme;
    pub const PADDING: f32 = space::S6;
    pub const GAP: f32 = space::S3;
    pub const TITLE: TextStyle = TextStyle::new(20.0, 600.0);
    pub const NAME: TextStyle = TextStyle::new(15.0, 400.0);
}
