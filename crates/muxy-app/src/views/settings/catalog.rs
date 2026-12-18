use muxy_core::tr_key;

use super::Category;

pub(super) struct Setting {
    pub(super) id: &'static str,
    pub(super) label: &'static str,
    pub(super) description: &'static str,
    pub(super) category: Category,
    pub(super) section: &'static str,
}

const SETTINGS: &[Setting] = &[
    Setting {
        id: "backup-export",
        label: tr_key!("Export backup"),
        description: tr_key!(
            "Save settings, themes, extension preferences, projects, workspaces, and terminal layouts to a .muxy file."
        ),
        category: Category::Backup,
        section: tr_key!("Backup & Restore"),
    },
    Setting {
        id: "backup-restore",
        label: tr_key!("Restore backup"),
        description: tr_key!(
            "Choose a .muxy backup or a 1.x settings.json file. Review the import before applying it on the next launch."
        ),
        category: Category::Backup,
        section: tr_key!("Backup & Restore"),
    },
    Setting {
        id: "backup-legacy",
        label: tr_key!("Import from Muxy 1.x"),
        description: tr_key!(
            "Import supported settings and local projects from the installed 1.x app, only its projects and workspaces, or a backup file. Unsupported options are skipped."
        ),
        category: Category::Backup,
        section: tr_key!("Migration"),
    },
    Setting {
        id: "backup-files",
        label: tr_key!("Configuration files"),
        description: tr_key!(
            "Open configuration files in the system editor. After editing app settings, run muxy config reload or restart Muxy. Terminal settings reload when Muxy or Settings becomes active."
        ),
        category: Category::Backup,
        section: tr_key!("Configuration"),
    },
];

pub(super) fn control_label(id: &str) -> Option<&'static str> {
    setting(id).map(|setting| setting.label).or(match id {
        "file-pattern" => Some(tr_key!("File pattern")),
        "file-opener" => Some(tr_key!("Open with")),
        "command-name" => Some(tr_key!("Name")),
        "command-text" => Some(tr_key!("Command")),
        "quick-width" => Some(tr_key!("Width")),
        "quick-height" => Some(tr_key!("Height")),
        "browser-profile-name" => Some(tr_key!("Profile name")),
        "codepoint-range" => Some(tr_key!("Range")),
        "keybind-parameter" => Some(tr_key!("Value")),
        "keybind-action" => Some(tr_key!("Action")),
        "padding-left" => Some(tr_key!("Left padding")),
        "padding-right" => Some(tr_key!("Right padding")),
        "padding-top" => Some(tr_key!("Top padding")),
        "padding-bottom" => Some(tr_key!("Bottom padding")),
        _ => None,
    })
}

pub(super) fn settings() -> impl Iterator<Item = &'static Setting> {
    SETTINGS
        .iter()
        .chain(super::fields::FIELDS.iter().map(|field| &field.setting))
}

pub(super) fn setting(id: &str) -> Option<&'static Setting> {
    settings().find(|setting| setting.id == id)
}

pub(super) fn search_aliases(id: &str) -> &'static str {
    match id {
        "interface-size" => "zoom density",
        "file-rules" | "file-registrations" | "always-ask-files" => {
            "open files with opener default custom extension associations patterns chooser"
        }
        "extension-sidebar" => "custom replace",
        "server" => "stop restart connect local mac computer",
        _ => "",
    }
}
