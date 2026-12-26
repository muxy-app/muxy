use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use muxy_core::sync::Unpoison;

struct FileLogger(Mutex<File>);

impl log::Log for FileLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Info
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            let timestamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let message = record
                .args()
                .to_string()
                .replace('\r', "\\r")
                .replace('\n', "\\n");
            let mut file = self.0.lock().unpoison();
            if let Err(error) = writeln!(file, "{timestamp} {} {message}", record.level()) {
                let _ = writeln!(io::stderr(), "muxy-server: logging failed: {error}");
            }
        }
    }

    fn flush(&self) {
        let _ = self.0.lock().unpoison().flush();
    }
}

pub(crate) fn init(path: &Path) -> io::Result<()> {
    let file = muxy_core::files::private_file()
        .create(true)
        .append(true)
        .open(path)?;
    log::set_boxed_logger(Box::new(FileLogger(Mutex::new(file)))).map_err(io::Error::other)?;
    log::set_max_level(log::LevelFilter::Info);
    Ok(())
}
