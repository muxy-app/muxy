use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

#[test]
fn gpui_and_gpui_platform_crate_paths_do_not_increase_per_file() -> io::Result<()> {
    check_boundary("ui-boundary-allowance.txt", "gpui paths", gpui_paths)
}

#[test]
fn raw_input_painting_and_text_system_access_stay_in_muxy_ui() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let violations = file_counts(root, raw_ui_uses)?;
    assert!(
        violations.is_empty(),
        "Raw UI access in muxy-app: {violations:#?}"
    );
    assert_eq!(fs::read(root.join("ui-raw-allowance.txt"))?, [] as [u8; 0]);
    Ok(())
}

fn check_boundary(file_name: &str, usage: &str, count: fn(&str) -> usize) -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let allowance = root.join(file_name);
    let mut counts = file_counts(root, count)?;
    if std::env::var("MUXY_UPDATE_UI_BOUNDARY").as_deref() == Ok("1") {
        let mut lines = Vec::new();
        for (file, count) in counts {
            writeln!(lines, "{file} {count}")?;
        }
        return fs::write(allowance, lines);
    }

    let mut violations = Vec::new();
    for line in fs::read_to_string(allowance)?.lines() {
        let (file, allowed) = line.rsplit_once(' ').expect("expected a file and count");
        let allowed = allowed.parse::<usize>().expect("invalid allowance count");
        let count = counts.remove(file).unwrap_or_default();
        match count.cmp(&allowed) {
            Ordering::Less => writeln!(
                io::stderr(),
                "Stale {file_name} entry: {line} (now {count})"
            )?,
            Ordering::Equal => {}
            Ordering::Greater => {
                violations.push(format!("{file}: {count} {usage}, {allowed} allowed"));
            }
        }
    }
    for (file, count) in counts {
        violations.push(format!("{file}: {count} {usage}, none allowed"));
    }
    assert!(
        violations.is_empty(),
        "New {usage} in muxy-app. Use muxy-ui instead.\n{}",
        violations.join("\n")
    );
    Ok(())
}

fn file_counts(root: &Path, measure: fn(&str) -> usize) -> io::Result<BTreeMap<String, usize>> {
    let mut counts = BTreeMap::new();
    let mut pending = vec![root.join("src")];
    let this_test = root.join("src/ui_boundary_tests.rs");
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                pending.push(path);
            } else if path != this_test {
                let count = measure(&String::from_utf8_lossy(&fs::read(&path)?));
                if count > 0 {
                    let file = path.strip_prefix(root).expect("file under muxy-app");
                    counts.insert(file.to_string_lossy().replace('\\', "/"), count);
                }
            }
        }
    }
    Ok(counts)
}

fn identifier_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn identifier(source: &str) -> (&str, &str) {
    let end = source.find(|c| !identifier_char(c)).unwrap_or(source.len());
    source.split_at(end)
}

fn gpui_paths(source: &str) -> usize {
    source
        .match_indices("gpui")
        .filter(|&(offset, _)| {
            let (before, path) = source.split_at(offset);
            if before.ends_with(identifier_char) {
                return false;
            }
            let (name, rest) = identifier(path);
            if !matches!(name, "gpui" | "gpui_platform") && !name.starts_with("gpui_platform_") {
                return false;
            }
            rest.trim_start().starts_with("::")
                || rest.split_whitespace().next() == Some("as")
                || matches!(before.split_whitespace().next_back(), Some("use" | "crate"))
        })
        .count()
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
