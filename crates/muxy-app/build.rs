use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

fn main() -> io::Result<()> {
    let output = env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("OUT_DIR is missing"))?;
    let mut paths = Vec::new();
    for directory in ["icons", "themes"] {
        for entry in fs::read_dir(format!("assets/{directory}"))? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| io::Error::other("non-UTF-8 asset name"))?;
            if !name.starts_with('.') {
                paths.push(format!("{directory}/{name}"));
            }
        }
    }
    paths.sort_unstable();
    let mut source = Vec::new();
    writeln!(source, "static ASSETS: &[(&str, &[u8])] = &[")?;
    for path in paths {
        writeln!(
            source,
            r#"({path:?}, include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/", {path:?}))),"#
        )?;
    }
    writeln!(source, "];")?;
    fs::write(PathBuf::from(output).join("assets.rs"), source)?;
    writeln!(io::stdout(), "cargo:rerun-if-changed=assets")
}
