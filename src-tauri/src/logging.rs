//! The log. It is off, and no file is there, unless the player turns it on in Settings or starts the program with
//! `--log`. A debug build also writes it to the terminal it was started from, on or off. A release never does, as a terminal
//! can make whoever writes to it wait.
//!
//! Never log a token, a callback URL, a request's or response's body, or the title of another program's window.

use std::cmp::Ordering::{Equal, Greater, Less};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use tauri::{AppHandle, Manager};
use tracing::Level;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::fmt::writer::MakeWriterExt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, fmt};

use crate::log_files::{self, LogFiles};

/// What the log may take on the disk, all of its files together.
const LARGEST: u64 = 5_000_000;
/// The most of a host's name, or of an address's scheme, that is worth a place in the log.
const NAME_LENGTH: usize = 100;

/// Where lines go. None while the log is off.
static FILES: Mutex<Option<LogFiles>> = Mutex::new(None);
/// As `FILES` has it, for those who mustn't wait for a line to be written.
static ON: AtomicBool = AtomicBool::new(false);
/// The last thing written to the file got there.
static WRITABLE: AtomicBool = AtomicBool::new(true);
/// Has the thread that writes finish when it is dropped.
static WRITER: Mutex<Option<WorkerGuard>> = Mutex::new(None);

pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Whether what is logged gets to the file. A log that is off has nothing to complain of.
pub fn is_writable() -> bool {
    WRITABLE.load(Ordering::Relaxed)
}

pub fn folder(app: &AppHandle) -> tauri::Result<PathBuf> {
    Ok(app.path().app_local_data_dir()?.join("logs"))
}

/// The folder as settings shows it: on Windows by its variable, which is short, works in Explorer and holds no name of the
/// player's.
pub fn shown_folder(app: &AppHandle) -> tauri::Result<String> {
    let folder = folder(app)?.display().to_string();
    let local = std::env::var("LOCALAPPDATA").ok();
    let short = local.and_then(|local| by_variable(&folder, &local));
    Ok(short.unwrap_or(folder))
}

/// Returns None if the folder isn't below that of the variable.
fn by_variable(folder: &str, local: &str) -> Option<String> {
    let local = local.trim_end_matches('\\');
    let (start, rest) = folder.split_at_checked(local.len())?;
    let is_below = !local.is_empty() && start.eq_ignore_ascii_case(local) && rest.starts_with('\\');
    is_below.then(|| format!("%LOCALAPPDATA%{rest}"))
}

/// Makes `tracing` write to the log, once at the start. The log itself is still off.
pub fn start() {
    let (file, writer) = tracing_appender::non_blocking(ToFiles);
    *lock(&WRITER) = Some(writer);

    let chosen = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    // Whatever RUST_LOG says: some libraries print whole messages at `trace`, a token among them.
    let quiet_libraries =
        filter_fn(|event| event.target().starts_with("rumterm_") || *event.level() <= Level::WARN);
    let terminal = io::stderr.with_filter(|_| cfg!(debug_assertions));
    tracing_subscriber::registry()
        .with(chosen)
        .with(quiet_libraries)
        .with(
            fmt::layer()
                .with_ansi(false)
                .with_writer(file.and(terminal)),
        )
        .init();
    std::panic::set_hook(Box::new(|panic| tracing::error!(%panic, "panicked")));
}

/// Turns the log on or off, at once. Off, its files are deleted. Returns whether it was off and is on now.
///
/// Never fails: a program that can't write its log still runs, and settings says so.
pub fn set(app: &AppHandle, on: bool) -> bool {
    let mut files = lock(&FILES);
    if files.is_some() == on {
        return false;
    }
    if !on {
        // First of all, so that no file is open when it is deleted.
        *files = None;
        ON.store(false, Ordering::Relaxed);
        WRITABLE.store(true, Ordering::Relaxed);
        delete(app);
        return false;
    }
    let opened = folder(app).map_err(io::Error::other).and_then(|folder| {
        let new = files.insert(LogFiles::new(folder, LARGEST));
        new.open()
    });
    WRITABLE.store(opened.is_ok(), Ordering::Relaxed);
    ON.store(files.is_some(), Ordering::Relaxed);
    files.is_some()
}

/// Deletes what an earlier run left, while the log is off.
pub fn delete(app: &AppHandle) {
    if let Ok(folder) = folder(app) {
        log_files::delete(&folder);
    }
}

/// Writes out what waits. Tauri ends the process without dropping anything, so this is called by hand.
pub fn finish() {
    let writer = lock(&WRITER).take();
    drop(writer);
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes to the files, if the log is on. Runs on a thread of its own, one line at a time.
struct ToFiles;

impl Write for ToFiles {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        if let Some(files) = &mut *lock(&FILES) {
            let written = files.write(line);
            WRITABLE.store(written.is_ok(), Ordering::Relaxed);
            written?;
        }
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        // Nothing is held back.
        Ok(())
    }
}

/// Something a page can bring about over and over. Only so much of it is logged for each start, or it would push out everything
/// else.
pub struct Few {
    what: &'static str,
    most: u32,
    logged: AtomicU32,
}

impl Few {
    pub const fn new(what: &'static str, most: u32) -> Self {
        Self {
            what,
            most,
            logged: AtomicU32::new(0),
        }
    }

    pub fn log(&self, line: impl FnOnce()) {
        // What nobody could read must not use up the lines of a log that is turned on later.
        if !is_on() {
            return;
        }
        match self.logged.fetch_add(1, Ordering::Relaxed).cmp(&self.most) {
            Less => line(),
            Equal => tracing::warn!(what = self.what, "no more of these are logged"),
            Greater => {}
        }
    }
}

/// A page tried what no page may. Of the address only the scheme is told: the rest may hold a secret.
pub fn refused(label: &str, what: &'static str, address: &str) {
    static REFUSED: Few = Few::new("refused", 100);
    #[cfg(feature = "lock-test")]
    crate::lock_test::refused(what, address);
    REFUSED.log(|| {
        let scheme = address.split(':').next().unwrap_or_default();
        tracing::warn!(label, what, scheme = name(scheme), "refused");
    });
}

/// A name that a page chose, for the log.
pub fn name(name: &str) -> String {
    name.chars().take(NAME_LENGTH).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_shown_by_the_variable_only_if_it_is_below_it() {
        let folder = r"C:\Users\Wrenna\AppData\Local\app.rumbagh.overlay\logs";
        for local in [
            r"C:\Users\Wrenna\AppData\Local",
            r"c:\users\wrenna\appdata\local\",
        ] {
            assert_eq!(
                by_variable(folder, local).unwrap(),
                r"%LOCALAPPDATA%\app.rumbagh.overlay\logs"
            );
        }
        for local in ["", r"\", r"D:\Local", r"C:\Users\Wrenna\AppData\Loc"] {
            assert_eq!(by_variable(folder, local), None, "{local}");
        }
    }
}
