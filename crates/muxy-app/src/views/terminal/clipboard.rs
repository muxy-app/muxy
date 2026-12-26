use muxy_protocol::Modes;
use muxy_ui::runtime;

pub(crate) fn contents(item: &runtime::ClipboardItem, modes: Modes) -> Option<Vec<u8>> {
    if let Some(text) = item.text() {
        return Some(muxy_client::input::paste(&text, modes));
    }
    item.entries()
        .iter()
        .any(|entry| matches!(entry, runtime::ClipboardEntry::Image(_)))
        .then(|| vec![0x16])
}
