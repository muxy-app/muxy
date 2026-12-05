use std::io::{self, Write};
use std::process::{Command, Stdio};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Copied {
    System,
    Terminal,
}

impl Copied {
    pub(crate) fn message(self, count: usize) -> String {
        match self {
            Self::System => format!("Copied {count} characters"),
            Self::Terminal => format!("Sent {count} characters to the terminal's clipboard"),
        }
    }
}

pub(crate) fn copy(text: &str) -> io::Result<Copied> {
    if !crate::terminal::over_ssh() && system(text) {
        return Ok(Copied::System);
    }
    let mut stdout = io::stdout();
    stdout.write_all(sequence(text).as_bytes())?;
    stdout.flush()?;
    Ok(Copied::Terminal)
}

fn system(text: &str) -> bool {
    let tools: &[(&str, &[&str])] = if cfg!(windows) {
        &[]
    } else if cfg!(target_os = "macos") {
        &[("pbcopy", &[])]
    } else if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        &[("wl-copy", &[])]
    } else if std::env::var_os("DISPLAY").is_some() {
        &[
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
        ]
    } else {
        &[]
    };
    tools.iter().any(|(program, arguments)| {
        let Ok(mut child) = Command::new(program)
            .args(*arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        let written = child
            .stdin
            .take()
            .is_some_and(|mut input| input.write_all(text.as_bytes()).is_ok());
        child.wait().is_ok_and(|status| status.success()) && written
    })
}

fn sequence(text: &str) -> String {
    format!(
        "\x1b]52;c;{}\x07",
        muxy_core::base64::encode(text.as_bytes())
    )
}
