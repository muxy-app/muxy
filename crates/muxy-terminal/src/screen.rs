use std::hash::BuildHasher;

use foldhash::quality::FixedState;

pub use muxy_protocol::{
    Color, Cursor, CursorShape, InputModes, Modes, Modifiers, MouseAction, MouseButton, MouseEvent,
    Row, Run, ScrollDirection, Size, Style, Underline,
};

pub(crate) fn hash_runs(runs: &[Run]) -> u64 {
    FixedState::default().hash_one(runs)
}
