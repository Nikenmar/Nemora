//! Nemora's journal: the file the web build's `tauri-plugin-log` 2.10 writes and Settings, About
//! opens, `%LOCALAPPDATA%\com.cmrdevs.nemora\logs\Nemora.log`. One line a record, as the plugin
//! writes it: `[2026-12-18][14:03:59][target][LEVEL] message`, the time in UTC. Past 40 000 bytes
//! the file begins anew (the plugin's `RotationStrategy::KeepOne`). Only the installed Nemora writes
//! there; any other run tells the console what goes wrong, and nothing else.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use log::{Level, LevelFilter, Log, Metadata, Record};

/// The plugin's file name: the product's.
const NAME: &str = "Nemora.log";
/// Past this the file begins anew, as the plugin's does.
const MOST: u64 = 40_000;

/// Where the web build keeps its journal.
pub fn folder() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(local).join("com.cmrdevs.nemora").join("logs"))
}

/// Starts the journal; with `writes_file` the records go into the web build's file too.
pub fn start(writes_file: bool) {
    let file = writes_file.then(folder).flatten().and_then(|folder| match Writer::open(&folder) {
        Ok(writer) => Some(Mutex::new(writer)),
        Err(error) => {
            eprintln!("the journal {}: {error}", folder.display());
            None
        }
    });
    let level = if file.is_some() { LevelFilter::Info } else { LevelFilter::Warn };
    if log::set_boxed_logger(Box::new(Journal { file })).is_ok() {
        log::set_max_level(level);
    }
}

/// A record as the plugin writes it, at this time in milliseconds since 1970 (UTC).
pub fn line(at_ms: i64, target: &str, level: Level, message: &str) -> String {
    let seconds = at_ms.div_euclid(1000);
    let (days, of_day) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let (year, month, day) = nemora_core::time::civil_from_days(days);
    let (hour, minute, second) = (of_day / 3600, of_day / 60 % 60, of_day % 60);
    format!("[{year:04}-{month:02}-{day:02}][{hour:02}:{minute:02}:{second:02}][{target}][{level}] {message}\n")
}

struct Journal {
    file: Option<Mutex<Writer>>,
}

/// Nemora's own records from Info, everyone else's from Warn: GPUI's and its crates' notes are many.
fn is_kept(about: &Metadata) -> bool {
    about.level() <= Level::Warn || about.target().starts_with("nemora")
}

impl Log for Journal {
    fn enabled(&self, about: &Metadata) -> bool {
        match self.file {
            Some(_) => is_kept(about),
            None => about.level() <= Level::Warn && about.target().starts_with("nemora"),
        }
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let message = record.args().to_string();
        if record.level() <= Level::Warn && record.target().starts_with("nemora") {
            eprintln!("{}: {message}", record.target());
        }
        if let Some(file) = &self.file {
            let at = nemora_core::time::now_ms();
            let written = line(at, record.target(), record.level(), &message);
            if let Ok(mut file) = file.lock() {
                file.write(written.as_bytes());
            }
        }
    }

    fn flush(&self) {}
}

/// The journal's file and how much is in it.
struct Writer {
    path: PathBuf,
    file: File,
    size: u64,
}

impl Writer {
    fn open(folder: &Path) -> std::io::Result<Self> {
        std::fs::create_dir_all(folder)?;
        let path = folder.join(NAME);
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let size = file.metadata()?.len();
        let mut writer = Self { path, file, size };
        if writer.size >= MOST {
            writer.begin_anew()?;
        }
        Ok(writer)
    }

    fn begin_anew(&mut self) -> std::io::Result<()> {
        std::fs::remove_file(&self.path)?;
        self.file = OpenOptions::new().create(true).append(true).open(&self.path)?;
        self.size = 0;
        Ok(())
    }

    /// Writes one line; a journal that cannot be written is not worth stopping for.
    fn write(&mut self, line: &[u8]) {
        if self.size + line.len() as u64 > MOST && self.begin_anew().is_err() {
            return;
        }
        if self.file.write_all(line).is_ok() {
            self.size += line.len() as u64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MOST, NAME, Writer, line};
    use log::Level;

    #[test]
    fn a_line_as_the_plugin_writes_it() {
        // 2026-12-18 14:03:59 UTC.
        let at = ((nemora_core::time::days_from_civil(2026, 12, 18) * 24 + 14) * 60 + 3) * 60_000 + 59_500;
        assert_eq!(
            line(at, "nemora_shell::music", Level::Warn, "the device went away"),
            "[2026-12-18][14:03:59][nemora_shell::music][WARN] the device went away\n"
        );
    }

    #[test]
    fn a_full_journal_begins_anew() {
        let folder = std::env::temp_dir().join(format!("nemora-journal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let mut writer = Writer::open(&folder).unwrap();
        let record = vec![b'x'; 1000];
        for _ in 0..40 {
            writer.write(&record);
        }
        assert_eq!(std::fs::metadata(folder.join(NAME)).unwrap().len(), MOST);
        writer.write(b"one more\n");
        assert_eq!(std::fs::read(folder.join(NAME)).unwrap(), b"one more\n");
        drop(writer);
        // Opened past the limit, it begins anew at once.
        std::fs::write(folder.join(NAME), vec![b'y'; MOST as usize]).unwrap();
        assert_eq!(Writer::open(&folder).unwrap().size, 0);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
