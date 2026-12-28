//! The log, which is a file, so that it is still there after a crash. The app can show and share it.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};

use jiff::ZonedDateTime;
use log::{LevelFilter, Metadata, Record};

/// After that, a new file starts. The one before stays, so there are never more than two.
const MAX_SIZE: u64 = 300_000;
const NOW: &str = "curiosa.log";
const BEFORE: &str = "curiosa-before.log";

static LOG: OnceLock<LogFile> = OnceLock::new();

/// How important a line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Level {
    /// Something doesn't work.
    Error,
    /// Something isn't as it should be.
    Warning,
    /// What the app does.
    Info,
}

struct LogFile {
    folder: PathBuf,
    file: Mutex<Option<(File, u64)>>,
}

/// Starts to write the log into this folder. Only the first call counts.
#[uniffi::export]
pub fn start_log(folder: String) {
    let log = LogFile { folder: folder.into(), file: Mutex::new(None) };
    if LOG.set(log).is_err() {
        return;
    }
    let Some(log) = LOG.get() else { return };
    if log::set_logger(log).is_ok() {
        log::set_max_level(LevelFilter::Debug);
        let show = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            log::error!("{panic}");
            show(panic);
        }));
    }
}

/// Writes a line of the Kotlin side. It must have no titles, whole addresses or logins.
#[uniffi::export]
pub fn log_line(level: Level, words: String) {
    let level = match level {
        Level::Error => log::Level::Error,
        Level::Warning => log::Level::Warn,
        Level::Info => log::Level::Info,
    };
    log::log!(target: "curiosa_app", level, "{words}");
}

/// Writes what a video server answered. Of the address, only what doesn't identify anyone.
#[uniffi::export]
pub fn log_stream(url: String, answer: String) {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let kind = path.rsplit_once('.').map_or("", |(_, kind)| kind);
    let kind = if (1..=4).contains(&kind.len()) { kind } else { "no" };
    log::debug!(target: "curiosa_app", "{} ({kind} file): {answer}", curiosa_core::masked_url(&url));
}

/// The whole log, the oldest line first.
#[uniffi::export]
pub fn log_text() -> String {
    LOG.get().map(LogFile::text).unwrap_or_default()
}

impl LogFile {
    fn text(&self) -> String {
        let read = |name| std::fs::read(self.folder.join(name)).unwrap_or_default();
        String::from_utf8_lossy(&[read(BEFORE), read(NOW)].concat()).into_owned()
    }

    fn write(&self, line: &str) -> std::io::Result<()> {
        let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        let path = self.folder.join(NOW);
        if file.as_ref().is_some_and(|(_, size)| *size > MAX_SIZE) {
            *file = None;
            std::fs::rename(&path, self.folder.join(BEFORE))?;
        }
        let (file, size) = match &mut *file {
            Some(open) => open,
            none => {
                std::fs::create_dir_all(&self.folder)?;
                let new = OpenOptions::new().append(true).create(true).open(path)?;
                let size = new.metadata()?.len();
                none.insert((new, size))
            }
        };
        file.write_all(line.as_bytes())?;
        *size += line.len() as u64;
        Ok(())
    }
}

impl log::Log for LogFile {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        let ours = metadata.target().starts_with("curiosa");
        metadata.level() <= if ours { log::Level::Debug } else { log::Level::Warn }
    }

    fn log(&self, record: &Record<'_>) {
        if self.enabled(record.metadata()) {
            let time = ZonedDateTime::now().strftime("%m-%d %H:%M:%S%.3f");
            let line =
                format!("{time} {} {}: {}\n", record.level(), record.target(), record.args());
            // There is nowhere else to say it.
            _ = self.write(&line);
        }
    }

    fn flush(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_stays_small() {
        let folder = tempfile::tempdir().unwrap();
        let log = || LogFile { folder: folder.path().into(), file: Mutex::new(None) };
        log().write("first\n").unwrap();
        let again = log();
        again.write("second\n").unwrap();
        assert_eq!(again.text(), "first\nsecond\n", "it goes on after a restart");
        let line = "x".repeat(99_999) + "\n";
        for _ in 0..10 {
            again.write(&line).unwrap();
        }
        let size = again.text().len() as u64;
        assert!((MAX_SIZE..=2 * MAX_SIZE + 200_000).contains(&size), "{size}");
        assert!(!again.text().contains("first"));
    }
}
