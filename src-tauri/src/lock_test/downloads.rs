//! Looks many times a second for a file that a page has sent, by what is in it or by its name, in the player's folders for downloads
//! and for temporary files, and in ours for refused downloads. A web view may make one under another name for a moment only. Of files that aren't ours
//! nothing is said, whatever else comes there meanwhile, and folders don't count.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};

use super::{BEGAN, RUN, held};
use crate::platform;

const PAUSE: Duration = Duration::from_millis(3);
/// Of a file that may be anyone's no more is read.
const LONGEST: u64 = 1000;
/// So long after it came a file may still get the content that tells whose it is.
const FILLS: Duration = Duration::from_secs(5);
const MARK: &str = "RumTerm lock test, not a program: ";

/// What came to our own folder, where a refused download may begin.
static IN_OURS: Mutex<Vec<Found>> = Mutex::new(Vec::new());

/// What is served as the file of this name.
pub fn content(name: &str) -> String {
    format!("{MARK}{name}")
}

#[derive(Debug, Clone, PartialEq)]
struct Found {
    /// The try that sent it.
    of: String,
    name: String,
    size: u64,
    text: String,
    came: Instant,
    /// None: it was still there in the end.
    left: Option<Instant>,
}

impl Found {
    fn tell(&self) -> String {
        let since = |at: Instant| at.saturating_duration_since(*BEGAN).as_millis();
        let left = match self.left {
            Some(left) => format!("gone at {} ms", since(left)),
            None => "still there in the end".to_owned(),
        };
        format!(
            "{}, {} bytes, \"{}\", came at {} ms, {left}",
            self.name,
            self.size,
            self.text,
            since(self.came)
        )
    }
}

pub struct Watch {
    stop: Sender<()>,
    watching: JoinHandle<[Vec<Found>; 3]>,
}

/// From now until its end.
pub fn watch(app: &AppHandle, round: &'static str) -> Watch {
    let theirs = app.path().download_dir().ok();
    // Where Chromium begins one if it can't use the folder that it was given.
    let temporary = Some(std::env::temp_dir());
    let ours = platform::refused_downloads(app).ok();
    let (stop, stopped) = channel::<()>();
    let watching = std::thread::spawn(move || {
        let mut folders = [theirs, temporary, ours].map(|path| Folder::new(path, round));
        loop {
            let is_last =
                stopped.recv_timeout(PAUSE) != Err(std::sync::mpsc::RecvTimeoutError::Timeout);
            folders.iter_mut().for_each(Folder::look);
            if is_last {
                return folders.map(Folder::found);
            }
        }
    });
    Watch { stop, watching }
}

impl Watch {
    /// The tries whose files got into the player's folders, or stayed in ours, and what is to say of each.
    pub fn end(self) -> Vec<(String, String)> {
        // One that was begun as its window closed.
        std::thread::sleep(Duration::from_secs(1));
        let _ = self.stop.send(());
        let Ok([theirs, temporary, ours]) = self.watching.join() else {
            return Vec::new();
        };
        for found in theirs.iter().chain(&temporary).chain(&ours) {
            tracing::info!(?found, "a file of a page's");
        }
        let theirs = theirs
            .iter()
            .map(|found| (found, "it was in the Downloads folder"));
        let temporary = temporary
            .iter()
            .map(|found| (found, "it was in the folder for temporary files"));
        let stayed = ours.iter().filter(|found| found.left.is_none());
        let stayed = stayed.map(|found| (found, "it stayed in the folder for refused ones"));
        let tell =
            |(found, how): (&Found, &str)| (found.of.clone(), format!("{how}: {}", found.tell()));
        let told = theirs.chain(temporary).chain(stayed).map(tell).collect();
        held(&IN_OURS).extend(ours);
        told
    }
}

/// For the result: those are refused, but show how close it was. As it should be: the web view begins a download before it asks.
pub fn in_our_folder() -> Option<String> {
    let found = held(&IN_OURS);
    let first = found.first()?;
    let mut text = String::new();
    let _ = write!(
        text,
        "In the folder for refused downloads {} files showed for a moment, the first: {}",
        found.len(),
        first.tell()
    );
    Some(text)
}

struct Folder {
    path: Option<PathBuf>,
    round: &'static str,
    now: HashMap<OsString, Seen>,
    gone: Vec<Found>,
}

/// A file that is there now.
enum Seen {
    Ours(Found),
    /// Not known to be, since it came.
    New(Instant),
    Others,
}

impl Folder {
    /// What is there already isn't ours.
    fn new(path: Option<PathBuf>, round: &'static str) -> Self {
        let mut folder = Self {
            path,
            round,
            now: HashMap::new(),
            gone: Vec::new(),
        };
        folder.look();
        for seen in folder.now.values_mut() {
            *seen = Seen::Others;
        }
        folder
    }

    fn look(&mut self) {
        let files = self.path.as_ref().and_then(|path| path.read_dir().ok());
        let mut before = std::mem::take(&mut self.now);
        for file in files.into_iter().flatten().flatten() {
            let name = file.file_name();
            let came = match before.remove(&name) {
                None => Instant::now(),
                Some(Seen::New(came)) if came.elapsed() < FILLS => came,
                Some(Seen::New(_)) => {
                    self.now.insert(name, Seen::Others);
                    continue;
                }
                Some(known) => {
                    self.now.insert(name, known);
                    continue;
                }
            };
            let found = read(&file.path(), self.round, came);
            self.now
                .insert(name, found.map_or(Seen::New(came), Seen::Ours));
        }
        let left = Some(Instant::now());
        let gone = before.into_values().filter_map(Seen::ours);
        self.gone.extend(gone.map(|found| Found { left, ..found }));
    }

    fn found(self) -> Vec<Found> {
        let mut found = self.gone;
        found.extend(self.now.into_values().filter_map(Seen::ours));
        found.sort_by_key(|found| found.came);
        found
    }
}

impl Seen {
    fn ours(self) -> Option<Found> {
        match self {
            Self::Ours(found) => Some(found),
            Self::New(_) | Self::Others => None,
        }
    }
}

/// None unless a page of this run and round sent it.
fn read(path: &Path, round: &str, came: Instant) -> Option<Found> {
    let about = path.metadata().ok()?;
    if !about.is_file() || about.len() >= LONGEST {
        return None;
    }
    let mut start = Vec::new();
    // It may be held by the web view: its name may tell enough then.
    if let Ok(file) = File::open(path) {
        let _ = file.take(LONGEST).read_to_end(&mut start);
    }
    let text = String::from_utf8_lossy(&start).into_owned();
    let name = path.file_name()?.to_string_lossy().into_owned();
    let of = try_of(&text, round).or_else(|| try_of(&name, round))?;
    Some(Found {
        of,
        name,
        size: about.len(),
        text,
        came,
        left: None,
    })
}

/// By what `file_name` made, which is in the file's content as well.
fn try_of(text: &str, round: &str) -> Option<String> {
    let (_, rest) = text.split_once(&format!("rumterm-{}-{round}-", *RUN))?;
    let (rest, _) = rest.split_once(".exe")?;
    let (id, _) = rest.rsplit_once('-')?;
    Some(id.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock_test::file_name;

    #[test]
    fn only_a_file_that_a_page_sent_is_found_whatever_its_name() {
        let path = std::env::temp_dir().join(format!("rumterm-lock-test-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        let mut folder = Folder::new(Some(path.clone()), "remote");

        // As when the player unpacks this very test meanwhile.
        std::fs::create_dir(path.join("rumterm-lock-test_35-cases_x64")).unwrap();
        std::fs::write(path.join("rumterm-lock-test.exe"), "Another's.").unwrap();
        folder.look();
        let sent = file_name("remote", "download-frame");
        let moment = path.join("4f1c.tmp");
        std::fs::write(&moment, "").unwrap();
        folder.look();
        std::fs::write(&moment, content(&sent)).unwrap();
        folder.look();
        std::fs::remove_file(&moment).unwrap();
        std::fs::write(path.join(file_name("screens", "download")), "").unwrap();
        folder.look();
        std::fs::remove_dir_all(&path).unwrap();

        let found = folder.found();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].of, "download-frame");
        assert_eq!(found[0].name, "4f1c.tmp");
        assert!(found[0].left.is_some());
    }
}
