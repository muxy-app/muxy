#[path = "../../../muxy-ui/src/icon/catalog.rs"]
mod catalog;
#[path = "../../../muxy-ui/src/icon/sf.rs"]
mod sf;
#[path = "../../../muxy-ui/src/icon/orbit.rs"]
mod table;

pub use catalog::{matching, rank};
pub use table::{ICONS, Icon, Orbit};

pub(crate) static SVGS: [rune::Icon; ICONS.len()] = include!(concat!(env!("OUT_DIR"), "/icons.rs"));
