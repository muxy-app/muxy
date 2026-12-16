use std::io::{self, Write};
use std::{env, fs, path::PathBuf};

fn main() -> io::Result<()> {
    let themes = "../muxy-ui/assets/themes";
    writeln!(io::stdout(), "cargo:rerun-if-changed={themes}")?;
    let output = env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("missing OUT_DIR"))?;
    let mut bundle = fs::File::create(PathBuf::from(output).join("themes.rs"))?;
    let mut paths = fs::read_dir(themes)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<Vec<_>>>()?;
    paths.sort();
    writeln!(bundle, "&[")?;
    for path in paths {
        let Some(file) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if path.is_file() && !file.starts_with('.') {
            let name = file
                .strip_suffix(".conf")
                .or_else(|| file.strip_suffix(".theme"))
                .unwrap_or(file);
            let source = format!("/{themes}/{file}");
            writeln!(
                bundle,
                "({name:?}, include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), {source:?}))),"
            )?;
        }
    }
    writeln!(bundle, "]")
}
