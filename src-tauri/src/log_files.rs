//! The log's files, in a folder of our own: `overlay.log`, and `overlay.old.log`, which is what the first one was before
//! it was full. Together they never hold more than they are given.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const NEW: &str = "overlay.log";
const OLD: &str = "overlay.old.log";

pub struct LogFiles {
    folder: PathBuf,
    /// The most that one of the two may hold.
    half: u64,
    /// None until something is written, and after a failure: the next line then tries again.
    open: Option<Open>,
}

struct Open {
    file: File,
    length: u64,
}

impl LogFiles {
    /// `most`: what both files may hold together, in bytes.
    pub fn new(folder: PathBuf, most: u64) -> Self {
        Self {
            folder,
            half: most / 2,
            open: None,
        }
    }

    /// Goes on with the file of the last time. Without this the first line does it.
    pub fn open(&mut self) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        let path = self.folder.join(NEW);
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        let length = file.metadata()?.len();
        self.open = Some(Open { file, length });
        Ok(())
    }

    /// Writes one line, the end of it cut off should it be too long for a whole file.
    pub fn write(&mut self, line: &[u8]) -> io::Result<()> {
        let written = self.try_to_write(line);
        if written.is_err() {
            // How much got there isn't known, so its length is read again.
            self.open = None;
        }
        written
    }

    fn try_to_write(&mut self, line: &[u8]) -> io::Result<()> {
        let line = usize::try_from(self.half)
            .ok()
            .and_then(|half| line.get(..half))
            .unwrap_or(line);
        if self.open.is_none() {
            self.open()?;
        }
        let length = line.len() as u64;
        if self
            .open
            .as_ref()
            .is_some_and(|open| open.length + length > self.half)
        {
            self.start_over()?;
        }
        if let Some(open) = &mut self.open {
            open.file.write_all(line)?;
            open.length += length;
        }
        Ok(())
    }

    /// The new file becomes the old one, whose lines go.
    fn start_over(&mut self) -> io::Result<()> {
        // Closed first, as Windows may not rename an open file.
        self.open = None;
        let new = self.folder.join(NEW);
        if fs::rename(&new, self.folder.join(OLD)).is_err() {
            // Another program holds one of them. Rather lose these lines than grow.
            File::create(&new)?;
        }
        self.open()
    }
}

/// Deletes the log: our two files alone, and the folder if nothing else is in it.
pub fn delete(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        // There is no log.
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_str().is_some_and(is_ours) {
            // A file that another program holds is deleted at the next start.
            let _ = fs::remove_file(entry.path());
        }
    }
    let _ = fs::remove_dir(folder);
}

fn is_ours(name: &str) -> bool {
    name == NEW || name == OLD
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder for one test, deleted at its end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("rumterm-test-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn names(&self) -> Vec<String> {
            let entries = fs::read_dir(&self.0).unwrap();
            let name = |entry: io::Result<fs::DirEntry>| entry.unwrap().file_name();
            let mut names: Vec<_> = entries
                .map(|entry| name(entry).into_string().unwrap())
                .collect();
            names.sort();
            names
        }

        /// Both files, oldest line first.
        fn text(&self) -> String {
            [OLD, NEW]
                .map(|name| fs::read_to_string(self.0.join(name)).unwrap_or_default())
                .concat()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_log_never_grows_past_its_limit_and_loses_its_oldest_lines_first() {
        let folder = Folder::new("limit");
        let most = 100;
        let all: Vec<String> = (0..500).map(|number| format!("line {number}\n")).collect();
        for part in all.chunks(7) {
            // As at every start of the program.
            let mut log = LogFiles::new(folder.0.clone(), most);
            for line in part {
                log.write(line.as_bytes()).unwrap();
                assert!(folder.text().len() as u64 <= most);
            }
        }
        assert!(all.concat().ends_with(&folder.text()));
        assert!(folder.text().len() as u64 > most / 2);

        let mut log = LogFiles::new(folder.0.clone(), most);
        log.write(&[b'x'; 1_000]).unwrap();
        assert!(folder.text().len() as u64 <= most);
        assert_eq!(folder.names(), [NEW, OLD]);
    }

    #[test]
    fn only_our_own_files_are_deleted() {
        let folder = Folder::new("delete");
        let ours = [NEW, OLD];
        let others = ["overlay.log.txt", "overlay.mine.log", "x.log"];
        for name in ours.iter().chain(&others) {
            fs::write(folder.0.join(name), "").unwrap();
        }
        delete(&folder.0);
        assert_eq!(folder.names(), others);

        for name in others {
            fs::remove_file(folder.0.join(name)).unwrap();
        }
        delete(&folder.0);
        assert!(!folder.0.exists());
    }
}
