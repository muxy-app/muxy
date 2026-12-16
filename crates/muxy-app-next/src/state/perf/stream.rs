use std::fmt::Write as _;
use std::io::{BufWriter, Write as _};

use muxy_protocol::{Modes, ScreenFrame, Size};
use muxy_terminal::Terminal;

use super::Result;

pub(super) const SIZE: Size = Size {
    cols: 200,
    rows: 60,
};
pub(super) const FRAMES: usize = 500;
const CHUNK: usize = 100_000;

pub(super) enum Stream {
    Yes(Vec<u8>),
    Cat(Vec<u8>),
    Htop,
    Emoji,
    Memory,
}

impl Stream {
    pub(super) fn new(name: &str) -> Result<Self> {
        match name {
            "key" => Ok(Self::Yes(vec![b'x'])),
            "yes" => Ok(Self::Yes(b"y\r\n".repeat(1000))),
            "cat" => Ok(Self::Cat(cat_file()?)),
            "htop" | "still" | "motion" | "divider" => Ok(Self::Htop),
            "emoji" | "idle" | "rebuild" => Ok(Self::Emoji),
            "memory" => Ok(Self::Memory),
            _ => Err(format!("unknown stream {name}").into()),
        }
    }

    fn feed(&self, terminal: &mut Terminal, tick: usize, pane: usize) -> Result<()> {
        match self {
            Self::Yes(bytes) => terminal.feed(bytes),
            Self::Cat(bytes) => {
                let start = (tick % FRAMES) * CHUNK;
                terminal.feed(&bytes[start..start + CHUNK]);
            }
            Self::Htop => {
                let mut screen = String::with_capacity(16_000);
                for row in 1..=SIZE.rows {
                    let pid = 1000 * (pane + 1) + usize::from(row);
                    let cpu = (tick + pid * 13) % 100;
                    let mem = (tick * 7 + pid) % 4096;
                    let command = format!("worker --queue {pane} --job {pid} --batch {tick}");
                    write!(
                        screen,
                        "\x1b[{row};1H\x1b[3{}m{pid:5}  muxy    \x1b[32m{cpu:2}% CPU  \x1b[36m{mem:4} MiB  \x1b[37;4{}m{command:<166}\x1b[0m",
                        1 + cpu % 6,
                        row % 2 * 4
                    )?;
                }
                terminal.feed(screen.as_bytes());
            }
            Self::Emoji => {
                let line = format!(
                    "\x1b[36m🤖 agent {pane}  🔍 task {tick:06}\x1b[0m  🧭 plan  👩‍💻 edit  🧪 tests  ✅ passed  📦 build  🚀 ready\r\n"
                );
                terminal.feed(line.as_bytes());
            }
            Self::Memory => {
                let row = tick % usize::from(SIZE.rows) + 1;
                let glyph = ["🔍", "🐛", "🧪", "🚀", "📦", "✅", "🤖"][(tick + pane) % 7];
                let line = format!(
                    "\x1b[{row};1H\x1b[36m{glyph} task {tick:06}  \x1b[32magent {pane}\x1b[0m  running workspace checks"
                );
                terminal.feed(line.as_bytes());
            }
        }
        Ok(())
    }

    pub(super) fn frames(
        &self,
        terminals: &mut [Terminal],
        tick: usize,
    ) -> Result<Vec<ScreenFrame>> {
        terminals
            .iter_mut()
            .enumerate()
            .map(|(pane, terminal)| {
                self.feed(terminal, tick, pane)?;
                frame(terminal, tick)
            })
            .collect()
    }
}

pub(super) fn frame(terminal: &mut Terminal, tick: usize) -> Result<ScreenFrame> {
    Ok(ScreenFrame {
        size: SIZE,
        graphics: None,
        seq: tick.try_into()?,
        reset: false,
        rows: terminal.take_changed_rows()?,
        cursor: terminal.cursor()?,
        modes: Modes::default(),
    })
}

fn cat_file() -> Result<Vec<u8>> {
    let path = tempfile::NamedTempFile::new()?;
    let mut file = BufWriter::new(path.as_file());
    for line in 0..500_000 {
        writeln!(
            file,
            "{line:06} {:<91}\r",
            "muxy workspace output  compiling terminal and desktop dependencies  status ok"
        )?;
    }
    file.flush()?;
    let bytes = std::fs::read(&path)?;
    if bytes.len() != FRAMES * CHUNK {
        return Err("wrong cat file length".into());
    }
    Ok(bytes)
}
