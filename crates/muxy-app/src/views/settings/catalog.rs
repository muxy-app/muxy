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
    Setting {
        id: "quick-enabled",
        label: tr_key!("Enable Quick Terminal"),
        description: tr_key!("Show a persistent home-directory shell with a shortcut."),
        category: Category::QuickTerminal,
        section: tr_key!("General"),
    },
    Setting {
        id: "quick-pinned",
        label: tr_key!("Pin Quick Terminal"),
        description: tr_key!(
            "Keep Quick Terminal open and above other windows when it loses focus. Same as its pin button."
        ),
        category: Category::QuickTerminal,
        section: tr_key!("General"),
    },
    Setting {
        id: "quick-shortcut",
        label: tr_key!("Open Quick Terminal"),
        description: tr_key!("Record a system-wide shortcut to open Quick Terminal."),
        category: Category::QuickTerminal,
        section: tr_key!("Shortcut"),
    },
    Setting {
        id: "quick-size",
        label: tr_key!("Terminal size"),
        description: tr_key!("Width 480–1200; height 280–800 pixels."),
        category: Category::QuickTerminal,
        section: tr_key!("Size"),
    },
    Setting {
        id: "quick-light-theme",
        label: tr_key!("Light theme"),
        description: tr_key!(
            "Colors for Quick Terminal when macOS uses light appearance. Same as App follows the app's light theme."
        ),
        category: Category::QuickTerminal,
        section: tr_key!("Appearance"),
    },
    Setting {
        id: "quick-dark-theme",
        label: tr_key!("Dark theme"),
        description: tr_key!(
            "Colors for Quick Terminal when macOS uses dark appearance. Same as App follows the app's dark theme."
        ),
        category: Category::QuickTerminal,
        section: tr_key!("Appearance"),
    },
    Setting {
        id: "quick-transparency",
        label: tr_key!("Terminal transparency"),
        description: tr_key!("Transparency of the terminal background."),
        category: Category::QuickTerminal,
        section: tr_key!("Appearance"),
    },
    Setting {
        id: "quick-blur",
        label: tr_key!("Background vibrancy"),
        description: tr_key!("Vibrancy of the glass background."),
        category: Category::QuickTerminal,
        section: tr_key!("Appearance"),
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
