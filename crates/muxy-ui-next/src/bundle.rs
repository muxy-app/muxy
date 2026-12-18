use std::io::{self, Write};
use std::{env, fs, path::PathBuf};

fn main() -> io::Result<()> {
    let output = env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("missing OUT_DIR"))?;
    let output = PathBuf::from(output);
    let themes = "../muxy-ui/assets/themes";
    let mut bundle = fs::File::create(output.join("themes.rs"))?;
    writeln!(bundle, "&[")?;
    for file in files(themes)? {
        let name = file
            .strip_suffix(".conf")
            .or_else(|| file.strip_suffix(".theme"))
            .unwrap_or(&file);
        writeln!(bundle, "({name:?}, {}),", include(themes, &file))?;
    }
    writeln!(bundle, "]")?;

    let icons = "../muxy-ui/assets/icons";
    let mut names: Vec<String> = files(icons)?
        .iter()
        .filter_map(|file| file.strip_suffix(".svg"))
        .filter(|name| !name.starts_with("provider-"))
        .map(str::to_owned)
        .collect();
    names.sort();
    let mut bundle = fs::File::create(output.join("icons.rs"))?;
    writeln!(bundle, "[")?;
    for name in names {
        let id = format!("muxy-{name}");
        let source = include(icons, &format!("{name}.svg"));
        writeln!(bundle, "rune::Icon::svg({id:?}, {source}),")?;
    }
    writeln!(bundle, "]")
}

fn files(directory: &str) -> io::Result<Vec<String>> {
    writeln!(io::stdout(), "cargo:rerun-if-changed={directory}")?;
    let mut names = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if let Some(name) = entry.file_name().to_str()
            && entry.path().is_file()
            && !name.starts_with('.')
        {
            names.push(name.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

fn include(directory: &str, file: &str) -> String {
    let source = format!("/{directory}/{file}");
    format!("include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), {source:?}))")
}
