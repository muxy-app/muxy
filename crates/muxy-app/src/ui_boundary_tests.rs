use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

#[test]
fn raw_input_painting_and_text_system_access_stay_in_muxy_ui() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut violations = BTreeMap::new();
    let mut pending = vec![root.join("src")];
    let this_test = root.join("src/ui_boundary_tests.rs");
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                pending.push(path);
            } else if path != this_test {
                let count = raw_ui_uses(&String::from_utf8_lossy(&fs::read(&path)?));
                if count > 0 {
                    let file = path.strip_prefix(root).expect("file under muxy-app");
                    violations.insert(file.to_string_lossy().replace('\\', "/"), count);
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "Raw UI access in muxy-app: {violations:#?}"
    );
    Ok(())
}

fn identifier_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn identifier(source: &str) -> (&str, &str) {
    let end = source.find(|c| !identifier_char(c)).unwrap_or(source.len());
    source.split_at(end)
}

fn raw_ui_uses(source: &str) -> usize {
    let phases = source
        .split(|c| !identifier_char(c))
        .filter(|&word| word == "DispatchPhase")
        .count();
    let calls = source
        .match_indices('.')
        .chain(source.match_indices("::"))
        .filter(|&(offset, separator)| {
            let (method, rest) = identifier(source[offset + separator.len()..].trim_start());
            let rest = rest.trim_start();
            let forbidden = matches!(
                method,
                "on_mouse_event"
                    | "on_key_event"
                    | "intercept_keystrokes"
                    | "set_window_cursor_style"
                    | "set_cursor_style"
                    | "handle_input"
                    | "insert_hitbox"
                    | "with_content_mask"
                    | "prepaint_at"
                    | "request_layout"
                    | "text_system"
            ) || method.starts_with("paint_");
            forbidden && (rest.starts_with('(') || rest.starts_with("::"))
        })
        .count();
    phases + calls
}
