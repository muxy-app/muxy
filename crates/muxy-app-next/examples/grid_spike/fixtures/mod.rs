use std::fmt::Write;

use muxy_client::RunGrid;
use muxy_protocol::{SavedScreen, Size};
use muxy_terminal::{Terminal, TerminalError};

fn screen(cols: u16, lines: &[&str]) -> Result<RunGrid, TerminalError> {
    let size = Size {
        cols,
        rows: u16::try_from(lines.len()).unwrap_or(u16::MAX),
    };
    let mut terminal = Terminal::new(size, 0)?;
    terminal.feed(lines.join("\r\n").as_bytes());
    let cursor = terminal.cursor()?;
    let mut grid = RunGrid::from_saved(SavedScreen {
        size,
        cursor,
        rows: terminal.screen()?,
        graphics: terminal.graphics()?,
        reason: None,
    });
    grid.cursor = cursor;
    Ok(grid)
}

pub(crate) const IMAGE_ROW: u16 = 15;

pub(crate) fn sample() -> Result<RunGrid, TerminalError> {
    screen(
        76,
        &[
            "",
            "  \x1b[36mMenlo\x1b[0m     Regular   \x1b[1mBold\x1b[0m   \x1b[3mItalic\x1b[0m   \x1b[1;3mBold italic\x1b[0m   \x1b[7m Inverse \x1b[0m",
            "  Colour    \x1b[31mred\x1b[0m  \x1b[32mgreen\x1b[0m  \x1b[34mblue\x1b[0m  \x1b[38;2;255;178;103mtrue colour\x1b[0m  \x1b[30;43m black on gold \x1b[0m",
            "  Lines     \x1b[4msingle\x1b[0m  \x1b[1;4:2mdouble\x1b[0m  \x1b[3;4:3;58:2::255:110:120mcurly\x1b[0m  \x1b[4:4mdotted\x1b[0m  \x1b[4:5mdashed\x1b[0m  \x1b[9mstrike\x1b[0m",
            "",
            "  Wide      |中文|日本|한글|漢字|    |1234|1234|1234|1234|",
            "  Emoji     |😀🚀|👩‍💻🌍|🍎🔥|🐈🎉|    e\u{301} + a\u{308}",
            "  Nerd      |\u{f07b}|\u{f120}|\u{f09b}|\u{e0a0}|    Agave Nerd Font Mono",
            "",
            "  Box       ┌─────────┬─────────┐",
            "            │ pane 01 │ pane 02 │    \x1b[30;46m main \x1b[36;44m\u{e0b0}\x1b[37m build \x1b[34;40m\u{e0b0}\x1b[0m  powerline",
            "            ├─────────┼─────────┤",
            "            │ pane 03 │ pane 04 │    ░░░░░░▒▒▒▒▒▒▓▓▓▓▓▓  shades",
            "            └─────────┴─────────┘",
            "",
            "  Layers    \x1b[37;45m   fill   |   text above image   |   fill   \x1b[0m",
            "",
            "  \x1b[32m$\x1b[0m cursor \x1b[6 q\x1b[s",
            "\x1b[u",
        ],
    )
}

pub(crate) fn ruler() -> Result<RunGrid, TerminalError> {
    let mut line = String::new();
    for column in (10..=200).step_by(10) {
        let _ = write!(line, "......{column:03}\x1b[37;44m|\x1b[0m");
    }
    screen(
        218,
        &[
            "Menlo    natural spacing / tracking / pinned      Blue fills mark every tenth cell.\x1b[?25l",
            &line,
            &line,
            &line,
        ],
    )
}

pub(crate) fn faces() -> Result<RunGrid, TerminalError> {
    let lines = ["1", "3", "1;3"].map(|sgr| format!("\x1b[{sgr}m{}\x1b[0m", "Abcd1234".repeat(10)));
    screen(
        80,
        &[
            "Menlo    bold / italic / bold italic    First row spans, second row pinned\x1b[?25l",
            &lines[0],
            &lines[0],
            &lines[1],
            &lines[1],
            &lines[2],
            &lines[2],
        ],
    )
}
