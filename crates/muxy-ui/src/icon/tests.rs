use std::{collections::HashMap, sync::Arc};

use gpui::AssetSource;
use muxy_core::l10n::{Language, PluralCategory, set_language};

use super::{ICONS, Icon, matching};
use crate::assets::Assets;

fn names(query: &str) -> Vec<&'static str> {
    matching(query).iter().map(|entry| entry.name).collect()
}

#[test]
fn every_icon_is_bundled_and_found_by_its_name() {
    let assets = Assets::default();
    for (index, entry) in ICONS.iter().enumerate() {
        assert_eq!(entry.icon as usize, index, "{} is out of order", entry.name);
        assert_eq!(Icon::named(entry.name), Some(entry.icon));
        let bytes = assets.load(entry.path).ok().flatten();
        assert!(
            bytes.is_some_and(|bytes| bytes.starts_with(b"<svg")),
            "{} is not bundled",
            entry.path
        );
    }
}

#[test]
fn symbols_resolve_orbit_names_before_sf_symbol_names() {
    assert_eq!(Icon::from_symbol("folder"), Some(Icon::Folder));
    assert_eq!(Icon::from_symbol("pull-request"), Some(Icon::PullRequest));
    assert_eq!(Icon::from_symbol("house.fill"), Some(Icon::Home));
    assert_eq!(Icon::from_symbol("no.such.symbol"), None);
}

#[test]
fn project_icons_read_orbit_values_and_earlier_sf_values() {
    assert_eq!(
        Icon::from_project("sf:orbit.layout.split.2x2"),
        Some(Icon::LayoutSplit2x2)
    );
    assert_eq!(Icon::from_project("sf:folder.fill"), Some(Icon::Folder));
    assert_eq!(Icon::from_project("sf:orbit.no.such.icon"), None);
    assert_eq!(Icon::from_project("rocket"), None);
    assert_eq!(
        Icon::from_project(&Icon::Rocket.project_value()),
        Some(Icon::Rocket)
    );
}

#[test]
fn searches_titles_names_keywords_and_translated_titles() {
    assert_eq!(matching("  ").len(), ICONS.len());
    assert_eq!(names(" FOLDER OPEN "), ["folder-open"]);
    assert_eq!(names("folder-plus"), ["folder-plus"]);
    for entry in &ICONS {
        assert_eq!(names(entry.name)[0], entry.name);
    }
    assert!(names("git").contains(&"branch"));
    assert_eq!(names("no such icon"), Vec::<&str>::new());

    set_language(Some(Arc::new(Language::new(
        HashMap::from([("Folder Open".into(), "Dossier ouvert".into())]),
        HashMap::new(),
        |_| PluralCategory::Other,
    ))));
    assert_eq!(names(" DOSSIER OUVERT "), ["folder-open"]);
    assert_eq!(names("Folder Open"), ["folder-open"]);
    set_language(None);
    assert_eq!(names("dossier"), Vec::<&str>::new());
}
