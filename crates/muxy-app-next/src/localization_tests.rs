use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

#[test]
fn english_catalog_lists_every_translated_string() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let base = include_str!("../../muxy-app/localization/en.lproj/Localizable.strings");
    let existing: BTreeSet<_> = base.lines().collect();
    let mut additions = BTreeSet::new();
    let calls = regex::Regex::new(r"\btr(?:_key)?!\(\s*")?;
    let literal = regex::Regex::new(r#"^"(?:[^"\\]|\\.)*""#)?;
    let mut pending = vec![root.join("src"), root.join("../muxy-ui-next/src")];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                if !path.ends_with("tests") {
                    pending.push(path);
                }
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs")
                || path.to_string_lossy().ends_with("tests.rs")
            {
                continue;
            }
            let source = fs::read_to_string(&path)?;
            for call in calls.find_iter(&source) {
                let rest = &source[call.end()..];
                if rest.starts_with('$') {
                    continue;
                }
                let key = literal
                    .find(rest)
                    .ok_or_else(|| format!("Expected a literal in {}", path.display()))?
                    .as_str();
                let text: String = serde_json::from_str(key)?;
                assert!(
                    !text.contains('%') || muxy_core::l10n::format::tokens(&text).is_some(),
                    "{text}"
                );
                let line = format!("{key} = {key};");
                if !existing.contains(line.as_str()) {
                    additions.insert(line);
                }
            }
        }
    }
    let path = root.join("src/Localizable.strings");
    let generated = additions
        .into_iter()
        .map(|line| line + "\n")
        .collect::<String>();
    if std::env::var_os("MUXY_UPDATE_LOCALIZATION").is_some() {
        fs::write(&path, &generated)?;
    }
    assert_eq!(fs::read_to_string(path)?, generated);
    Ok(())
}
