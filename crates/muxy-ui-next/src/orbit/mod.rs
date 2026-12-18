#[path = "../../../muxy-ui/src/icon/catalog.rs"]
mod catalog;
#[path = "../../../muxy-ui/src/icon/sf.rs"]
mod sf;
#[path = "../../../muxy-ui/src/icon/orbit.rs"]
mod table;

pub use catalog::{matching, rank};
pub use table::{ICONS, Icon, Orbit};

pub(crate) static SVGS: [rune::Icon; ICONS.len()] = include!(concat!(env!("OUT_DIR"), "/icons.rs"));

#[cfg(test)]
mod tests {
    use super::{ICONS, SVGS};

    #[test]
    fn every_orbit_icon_draws_its_own_svg() {
        for (entry, svg) in ICONS.iter().zip(&SVGS) {
            assert_eq!(svg.name, format!("muxy-{}", entry.name));
            assert!(svg.view_box().is_some(), "{}", entry.name);
        }
    }
}
