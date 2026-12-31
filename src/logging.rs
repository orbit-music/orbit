//! Notes about what went wrong, on the console and in a file that can be sent with a bug report.

use std::{
    backtrace::Backtrace,
    borrow::Cow,
    env, fs,
    io::{self, Write},
    panic,
    path::{Path, PathBuf},
};

use env_logger::{Env, Logger, Target};
use log::{LevelFilter, Log, Metadata, Record};

use crate::config;

/// Problems only. Fonts are looked for that may not exist or have no letters, which is fine, but
/// the text systems warn about each.
const PROBLEMS: &str = "warn,gpui::text_system=error,gpui_platform_apple::text_system=error";
const FILE: &str = "orbit.log";
const OLDER_FILE: &str = "orbit.old.log";
/// The file starts over when it is this big. The one before it is kept.
const MOST_BYTES: u64 = 1024 * 1024;
/// Some libraries write down everything they got when they do not understand it.
const LONGEST_NOTE: usize = 16 * 1024;
/// Marks the notes about crashes, which Rust itself already shows on the console.
const CRASH: &str = "crash";

/// Writes down problems from now on, and what happened if the app crashes.
pub fn init() {
    // RUST_LOG can ask for more on the console. The file never has more, because the details can
    // be private.
    let console = env_logger::Builder::from_env(Env::default().default_filter_or(PROBLEMS)).build();
    let opened = config::log_folder().and_then(|folder| LogFile::open(&folder));
    let (file, problem) = match opened {
        Ok(file) => (Some(file_logger(file)), None),
        Err(error) => (None, Some(error)),
    };
    let most = file.as_ref().map_or(LevelFilter::Off, Logger::filter);
    log::set_max_level(most.max(console.filter()));
    if log::set_boxed_logger(Box::new(Both { console, file })).is_err() {
        return;
    }
    if let Some(error) = problem {
        log::warn!("Could not open the log file: {error}");
    }
    let show = panic::take_hook();
    panic::set_hook(Box::new(move |crash| {
        show(crash);
        log::error!(target: CRASH, "{crash}");
        // Finding the names for this can take seconds, which the app may not have anymore.
        log::error!(target: CRASH, "It happened here:\n{}", Backtrace::force_capture());
    }));
}

/// Saves everything that was written down as one file, the oldest first.
pub fn save_to(path: &Path) -> io::Result<()> {
    fs::write(path, collect(&config::log_folder()?)?)
}

fn collect(folder: &Path) -> io::Result<Vec<u8>> {
    let mut notes = config::read(&folder.join(OLDER_FILE))?.unwrap_or_default();
    notes.extend(config::read(&folder.join(FILE))?.ok_or(io::ErrorKind::NotFound)?);
    Ok(notes)
}

struct Both {
    console: Logger,
    file: Option<Logger>,
}

impl Log for Both {
    fn enabled(&self, metadata: &Metadata) -> bool {
        let file = self.file.as_ref();
        self.console.enabled(metadata) || file.is_some_and(|file| file.enabled(metadata))
    }

    fn log(&self, record: &Record) {
        if record.target() != CRASH {
            self.console.log(record);
        }
        if let Some(file) = &self.file {
            file.log(record);
        }
    }

    fn flush(&self) {}
}

fn file_logger(file: LogFile) -> Logger {
    env_logger::Builder::new()
        .parse_filters(PROBLEMS)
        .target(Target::Pipe(Box::new(file)))
        .format(|line, record| {
            let time = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
            let (level, target) = (record.level(), record.target());
            writeln!(line, "{time} {level} {target}: {}", record.args())
        })
        .build()
}

/// The log file, which takes one whole note at a time.
struct LogFile {
    path: PathBuf,
    file: fs::File,
    size: u64,
    /// The home folder has the person's name in it.
    home: Vec<String>,
}

impl LogFile {
    fn open(folder: &Path) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let path = folder.join(FILE);
        let file = open(&path)?;
        let home = env::home_dir().map(|home| home.display().to_string());
        let mut log = Self {
            size: file.metadata()?.len(),
            path,
            file,
            home: home.map(|home| spellings(&home)).unwrap_or_default(),
        };
        let time = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let (version, system) = (env!("CARGO_PKG_VERSION"), env::consts::OS);
        let start = format!(
            "{time} {} {version} started on {system} ({})\n",
            crate::NAME,
            env::consts::ARCH
        );
        log.write_all(start.as_bytes())?;
        Ok(log)
    }

    fn start_over(&mut self) -> io::Result<()> {
        fs::rename(&self.path, self.path.with_file_name(OLDER_FILE))?;
        self.file = open(&self.path)?;
        self.size = 0;
        Ok(())
    }
}

impl Write for LogFile {
    fn write(&mut self, note: &[u8]) -> io::Result<usize> {
        let mut text = String::from_utf8_lossy(note);
        for home in &self.home {
            if text.contains(home) {
                text = Cow::Owned(text.replace(home, "~"));
            }
        }
        if text.len() > LONGEST_NOTE {
            let end = text.floor_char_boundary(LONGEST_NOTE);
            text = Cow::Owned(format!("{}...\n", &text[..end]));
        }
        if self.size > 0 && self.size + text.len() as u64 > MOST_BYTES {
            self.start_over()?;
        }
        self.file.write_all(text.as_bytes())?;
        self.size += text.len() as u64;
        Ok(note.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Opens a file to add to it. Only its owner can read it.
fn open(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// How a path can appear in a note. Backslashes are doubled where it is quoted.
fn spellings(path: &str) -> Vec<String> {
    let path = path.trim_end_matches(['/', '\\']);
    if path.is_empty() {
        return Vec::new();
    }
    let quoted = path.replace('\\', "\\\\");
    if quoted == path {
        vec![quoted]
    } else {
        vec![quoted, path.to_owned()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        env::temp_dir().join(format!("orbit-music-{name}-{}", std::process::id()))
    }

    #[test]
    fn notes_are_added_without_the_home_folder() {
        let folder = folder("log");
        let home = env::home_dir().unwrap().display().to_string();
        for note in ["first", "second"] {
            let mut log = LogFile::open(&folder).unwrap();
            log.write_all(format!("{note} {home}/song\n").as_bytes())
                .unwrap();
        }
        let text = fs::read_to_string(folder.join(FILE)).unwrap();
        assert_eq!(text.matches("started on").count(), 2);
        assert!(text.contains("first ~/song\n") && text.contains("second ~/song\n"));
        assert!(!text.contains(&home));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(folder.join(FILE)).unwrap().permissions();
            assert_eq!(mode.mode() & 0o777, 0o600);
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_files_never_get_big() {
        let folder = folder("big-log");
        let mut log = LogFile::open(&folder).unwrap();
        // Longer than allowed, and cutting it must not split a letter.
        let note = "é".repeat(LONGEST_NOTE);
        for _ in 0..200 {
            log.write_all(note.as_bytes()).unwrap();
        }
        for name in [FILE, OLDER_FILE] {
            let size = fs::metadata(folder.join(name)).unwrap().len();
            assert!(size > 0 && size <= MOST_BYTES, "{name} has {size} bytes");
        }
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn both_files_are_saved_as_one() {
        let folder = folder("saved-log");
        assert!(collect(&folder).is_err());
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(FILE), "new\n").unwrap();
        assert_eq!(collect(&folder).unwrap(), b"new\n");
        fs::write(folder.join(OLDER_FILE), "old\n").unwrap();
        assert_eq!(collect(&folder).unwrap(), b"old\nnew\n");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_problems_are_written_down() {
        let folder = folder("log-levels");
        let logger = file_logger(LogFile::open(&folder).unwrap());
        for (level, text) in [(log::Level::Info, "fine"), (log::Level::Warn, "broken")] {
            let args = format_args!("it is {text}");
            logger.log(
                &Record::builder()
                    .level(level)
                    .target("a")
                    .args(args)
                    .build(),
            );
        }
        let text = fs::read_to_string(folder.join(FILE)).unwrap();
        assert!(text.ends_with(" WARN a: it is broken\n"), "{text}");
        assert!(!text.contains("fine"));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn windows_paths_are_found_quoted_or_not() {
        assert_eq!(
            spellings(r"C:\Users\me"),
            [r"C:\\Users\\me", r"C:\Users\me"]
        );
        assert_eq!(spellings("/home/me/"), ["/home/me"]);
        assert!(spellings("/").is_empty());
    }
}
