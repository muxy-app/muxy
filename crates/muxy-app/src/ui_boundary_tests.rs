use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

const ALLOWANCE: &str = "ui-boundary-allowance.txt";

#[test]
fn gpui_and_gpui_platform_crate_paths_do_not_increase_per_file() -> io::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let allowance = root.join(ALLOWANCE);
    let mut counts = path_counts(root)?;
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
        let allowed = allowed.parse::<usize>().expect("invalid gpui path count");
        let count = counts.remove(file).unwrap_or_default();
        match count.cmp(&allowed) {
            Ordering::Less => writeln!(
                io::stderr(),
                "Stale {ALLOWANCE} entry: {line} (now {count})"
            )?,
            Ordering::Equal => {}
            Ordering::Greater => {
                violations.push(format!("{file}: {count} paths, {allowed} allowed"));
            }
        }
    }
    for (file, count) in counts {
        violations.push(format!("{file}: {count} paths, none allowed"));
    }
    assert!(
        violations.is_empty(),
        "New gpui paths in muxy-app. Use muxy-ui instead.\n{}",
        violations.join("\n")
    );
    Ok(())
}

fn path_counts(root: &Path) -> io::Result<BTreeMap<String, usize>> {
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
                let count = gpui_paths(&String::from_utf8_lossy(&fs::read(&path)?));
                if count > 0 {
                    let file = path.strip_prefix(root).expect("file under muxy-app");
                    counts.insert(file.to_string_lossy().replace('\\', "/"), count);
                }
            }
        }
    }
    Ok(counts)
}

fn gpui_paths(source: &str) -> usize {
    let identifier_char = |c: char| c == '_' || c.is_alphanumeric();
    source
        .match_indices("gpui")
        .filter(|&(offset, _)| {
            let (before, path) = source.split_at(offset);
            if before.ends_with(identifier_char) {
                return false;
            }
            let end = path.find(|c| !identifier_char(c)).unwrap_or(path.len());
            let (name, rest) = path.split_at(end);
            if !matches!(name, "gpui" | "gpui_platform") && !name.starts_with("gpui_platform_") {
                return false;
            }
            rest.trim_start().starts_with("::")
                || rest.split_whitespace().next() == Some("as")
                || matches!(before.split_whitespace().next_back(), Some("use" | "crate"))
        })
        .count()
}
