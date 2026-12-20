use super::Category;
use crate::l10n::tr_key;

pub(super) struct Setting {
    pub(super) id: &'static str,
    pub(super) label: &'static str,
    pub(super) description: &'static str,
    pub(super) category: Category,
    pub(super) section: &'static str,
}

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

pub(super) fn setting(id: &str) -> Option<&'static Setting> {
    super::fields::FIELDS
        .iter()
        .find(|field| field.setting.id == id)
        .map(|field| &field.setting)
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
