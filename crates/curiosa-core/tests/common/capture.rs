use std::sync::Mutex;

/// Keeps the log for a test. All tests of a program share it.
struct Capture;

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

impl log::Log for Capture {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.target().starts_with("curiosa")
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            let (level, target) = (record.level(), record.target());
            LINES.lock().unwrap().push(format!("{level} {target} {}", record.args()));
        }
    }

    fn flush(&self) {}
}

pub fn start(level: log::LevelFilter) {
    let _ = log::set_logger(&Capture);
    log::set_max_level(level);
}

/// The messages since the last time.
pub fn take() -> Vec<String> {
    std::mem::take(&mut LINES.lock().unwrap())
}
