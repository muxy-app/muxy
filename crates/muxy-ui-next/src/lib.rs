pub mod motion;
pub mod theme;

pub use muxy_core::tr;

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
