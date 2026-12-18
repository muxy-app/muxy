mod catalog;
mod orbit;
mod raster;
mod sf;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod sfsymbol;
pub mod svg;

pub use catalog::{matching, rank};
pub use orbit::{ICONS, Icon, Orbit};
pub use raster::tinted_svg;
#[cfg(target_os = "macos")]
pub use raster::tinted_symbol;

use gpui::SharedString;

impl Icon {
    pub fn path(self) -> SharedString {
        SharedString::new_static(self.entry().path)
    }
}

#[cfg(test)]
mod tests;
