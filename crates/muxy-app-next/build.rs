use std::env;
use std::io::{self, Write};

fn main() -> io::Result<()> {
    writeln!(io::stdout(), "cargo:rerun-if-changed=build.rs")?;
    if env::var("TARGET").is_ok_and(|target| target.ends_with("-windows-msvc")) {
        writeln!(io::stdout(), "cargo:rustc-link-arg-bins=/STACK:4194304")?;
    }
    Ok(())
}
