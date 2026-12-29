//! The screens of the overlay and of the search, which the site makes and serves ("pack"). They are code that runs in our
//! windows, and nobody has signed them: whoever holds the site may have written them. So nothing here is trusted. What
//! keeps the player safe is what a window can do at all (its file in `src-tauri/capabilities/`, and the locks in `app_windows.rs`), never what is
//! checked here.

mod fetch;
mod shelf;

use std::collections::BTreeMap;
#[cfg(debug_assertions)]
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub use fetch::{Fetcher, Found, Site};
pub use shelf::{Screen, Shelf};

/// What the program and its screens agree on (`contract/interface`). Another number: neither understands the other.
pub const CONTRACT: u32 = 1;
/// What a pack is made of, no more and no less, and how large each may be, in bytes.
pub const FILES: [(&str, usize); 4] = [
    ("overlay.js", LARGEST_SCRIPT),
    ("overlay.css", LARGEST_STYLE),
    ("search.js", LARGEST_SCRIPT),
    ("search.css", LARGEST_STYLE),
];
const LARGEST_SCRIPT: usize = 1024 * 1024;
const LARGEST_STYLE: usize = 128 * 1024;

const MINUTE: Duration = Duration::from_mins(1);
/// Between two looks for others, and as long again at most, so that not everyone asks at once.
const EVERY: Duration = Duration::from_hours(4);
/// After looks that failed: doubled each time, up to the first with nothing to show, and to the second otherwise.
const MOST_WITHOUT: Duration = Duration::from_mins(15);

/// Screens as they are used and stored. The text of each file, in the order of `FILES`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pack {
    contract: u32,
    /// Made of what is in it (`Manifest::id`), never what the site calls it.
    pub id: String,
    /// The day it was built, as the site says.
    pub built: String,
    files: [String; 4],
}

/// What the site says of its newest pack: `manifest.json`.
#[derive(Debug, Deserialize)]
struct Manifest {
    contract: u32,
    #[serde(default)]
    built: String,
    #[serde(default)]
    files: BTreeMap<String, File>,
}

/// These tell whether a file came whole. They don't tell who made it: whoever changes the file changes them too.
#[derive(Debug, Clone, Deserialize)]
struct File {
    size: usize,
    sha256: String,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    #[error("status {0}")]
    Status(u16),
    #[error("{0}")]
    Transport(&'static str),
    #[error("too large")]
    TooLarge,
    #[error("not a manifest of ours")]
    NotAManifest,
    #[error("made for another program")]
    OtherContract,
    #[error("a file isn't as the manifest says")]
    NotWhole,
    #[error("the folder can't be read")]
    Folder,
}

impl Manifest {
    fn parse(text: &[u8]) -> Result<Self, Problem> {
        let manifest: Self = serde_json::from_slice(text).map_err(|_| Problem::NotAManifest)?;
        // Another contract's may look otherwise.
        if manifest.contract != CONTRACT {
            return Ok(manifest);
        }
        let is_hex = |text: &str, length| {
            text.len() == length && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        };
        // Settings shows it, and nothing else of the site's.
        let is_day = manifest.built.len() == 10
            && manifest.built.bytes().enumerate().all(|(at, b)| {
                if at == 4 || at == 7 {
                    b == b'-'
                } else {
                    b.is_ascii_digit()
                }
            });
        let are_ours = manifest.files.len() == FILES.len()
            && FILES.iter().all(|(name, largest)| {
                let file = manifest.files.get(*name);
                file.is_some_and(|file| file.size <= *largest && is_hex(&file.sha256, 64))
            });
        if is_day && are_ours {
            Ok(manifest)
        } else {
            Err(Problem::NotAManifest)
        }
    }

    /// The whole hash of what the files are said to be. The site calls a pack by the first twelve of its digits, and could
    /// call any other the same: a hostile pack under the name of the good one would then never be replaced by that.
    fn id(&self) -> Result<String, Problem> {
        let files = self.files()?.map(|(name, File { size, sha256 })| {
            format!(r#""{name}":{{"size":{size},"sha256":"{sha256}"}}"#)
        });
        let text = format!("[{},{{{}}}]", self.contract, files.join(","));
        Ok(hash(text.as_bytes()))
    }

    /// What it says of each file, in the order of `FILES`.
    fn files(&self) -> Result<[(&'static str, File); 4], Problem> {
        let mut files = Vec::new();
        for (name, _) in FILES {
            let file = self.files.get(name).ok_or(Problem::NotAManifest)?;
            files.push((name, file.clone()));
        }
        files.try_into().map_err(|_| Problem::NotAManifest)
    }
}

fn hash(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl File {
    fn check(&self, bytes: Vec<u8>) -> Result<String, Problem> {
        if bytes.len() != self.size || hash(&bytes) != self.sha256 {
            return Err(Problem::NotWhole);
        }
        String::from_utf8(bytes).map_err(|_| Problem::NotWhole)
    }
}

impl Pack {
    /// Of a manifest and the files it names. Any that isn't exactly as named spoils all of it.
    pub fn new(
        manifest: &[u8],
        mut read: impl FnMut(&str) -> Option<Vec<u8>>,
    ) -> Result<Self, Problem> {
        let manifest = Manifest::parse(manifest)?;
        if manifest.contract != CONTRACT {
            return Err(Problem::OtherContract);
        }
        let mut files = <[String; 4]>::default();
        for (place, (name, file)) in files.iter_mut().zip(manifest.files()?) {
            *place = file.check(read(name).ok_or(Problem::NotWhole)?)?;
        }
        Ok(Self {
            contract: CONTRACT,
            id: manifest.id()?,
            built: manifest.built,
            files,
        })
    }

    /// For the lock test alone, which plays the site.
    pub fn made_up(files: [String; 4]) -> Self {
        let sums = files.each_ref().map(|file| hash(file.as_bytes()));
        Self {
            contract: CONTRACT,
            id: hash(sums.concat().as_bytes()),
            built: String::new(),
            files,
        }
    }

    /// From a folder of this computer, for development.
    #[cfg(debug_assertions)]
    pub fn from_folder(folder: &Path) -> Result<Self, Problem> {
        let read = |name: &str| std::fs::read(folder.join(name)).ok();
        Self::new(&read("manifest.json").ok_or(Problem::Folder)?, read)
    }

    pub fn file(&self, name: &str) -> Option<&str> {
        let mut all = FILES.iter().zip(&self.files);
        all.find(|((known, _), _)| *known == name)
            .map(|(_, text)| text.as_str())
    }
}

/// How long to wait before looking again. `failures`: in a row. `random`: from 0 to 1.
pub fn next_look(failures: u32, has_screens: bool, random: f64) -> Duration {
    let wait = if failures == 0 {
        EVERY
    } else {
        let most = if has_screens { EVERY } else { MOST_WITHOUT };
        (MINUTE * 2_u32.pow(failures.min(9) - 1)).min(most)
    };
    let most_more = if failures == 0 { 1.0 } else { 0.5 };
    wait + wait.mul_f64(most_more * random.clamp(0.0, 1.0))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A manifest and its files, as the site serves them.
    pub fn made(script: &str) -> (serde_json::Value, BTreeMap<String, Vec<u8>>) {
        let files: BTreeMap<_, _> = FILES
            .iter()
            .map(|(name, _)| ((*name).to_owned(), format!("{script} /* {name} */").into()))
            .collect();
        let named: BTreeMap<_, _> = files
            .iter()
            .map(|(name, file): (_, &Vec<u8>)| {
                let sha256 = hash(file);
                let entry = serde_json::json!({ "size": file.len(), "sha256": sha256 });
                (name.clone(), entry)
            })
            .collect();
        let manifest = serde_json::json!({
            "contract": CONTRACT, "id": "0123456789ab", "built": "2026-01-02", "files": named,
        });
        (manifest, files)
    }

    pub fn pack(script: &str) -> Pack {
        let (manifest, files) = made(script);
        Pack::new(manifest.to_string().as_bytes(), |name| {
            files.get(name).cloned()
        })
        .unwrap()
    }

    type Change<'a> = &'a dyn Fn(&mut serde_json::Value, &mut BTreeMap<String, Vec<u8>>);

    #[test]
    fn only_the_four_files_exactly_as_named_make_a_pack() {
        let taken = |change: Change| {
            let (mut manifest, mut files) = made("export {}");
            change(&mut manifest, &mut files);
            Pack::new(manifest.to_string().as_bytes(), |name| {
                files.get(name).cloned()
            })
        };
        let good = taken(&|_, _| {}).unwrap();
        assert_eq!(
            good.file("search.css"),
            Some("export {} /* search.css */"),
            "each under its own name"
        );
        assert_eq!(good.file("reads.json"), None);

        let not_ours: [Change; 8] = [
            &|manifest, _| manifest["files"]["../x.js"] = manifest["files"]["search.js"].clone(),
            &|manifest, _| {
                let files = manifest["files"].as_object_mut().unwrap();
                let file = files.remove("search.js").unwrap();
                files.insert("../search.js".to_owned(), file);
            },
            &|manifest, _| {
                manifest["files"]
                    .as_object_mut()
                    .unwrap()
                    .remove("search.css");
            },
            &|manifest, _| manifest["files"]["search.css"]["size"] = (LARGEST_STYLE + 1).into(),
            &|manifest, _| manifest["files"]["search.js"]["size"] = (-1).into(),
            &|manifest, _| manifest["files"]["search.js"]["sha256"] = "../../x".into(),
            &|manifest, _| manifest["built"] = "<b>today</b>".into(),
            // No telephone number either.
            &|manifest, _| manifest["built"] = "0900123456".into(),
        ];
        for (index, change) in not_ours.iter().enumerate() {
            assert_eq!(taken(change), Err(Problem::NotAManifest), "{index}");
        }

        let not_whole: [Change; 4] = [
            &|_, files| {
                files.remove("overlay.css");
            },
            // Half a download.
            &|_, files| files.get_mut("overlay.js").unwrap().truncate(5),
            // Another pack's file of the same length.
            &|_, files| files.get_mut("overlay.js").unwrap()[0] = b'E',
            &|_, files| {
                files.insert("search.js".to_owned(), b"<!doctype html>".to_vec());
            },
        ];
        for (index, change) in not_whole.iter().enumerate() {
            assert_eq!(taken(change), Err(Problem::NotWhole), "{index}");
        }
        // Settings shows the site's own name for it.
        assert!(good.id.starts_with("907ce7125b03"), "{}", good.id);
        let other = taken(&|manifest, _| manifest["contract"] = (CONTRACT + 1).into());
        assert_eq!(other, Err(Problem::OtherContract));
    }

    /// Else a hostile pack under a good one's name would stay, as one that we have.
    #[test]
    fn a_pack_goes_by_what_is_in_it_and_not_by_the_name_the_site_gives_it() {
        let id = |script: &str, name: &str| {
            let (mut manifest, files) = made(script);
            manifest["id"] = name.into();
            let pack = Pack::new(manifest.to_string().as_bytes(), |name| {
                files.get(name).cloned()
            });
            pack.unwrap().id
        };
        assert_ne!(id("good", "0123456789ab"), id("evil", "0123456789ab"));
        assert_eq!(id("good", "0123456789ab"), id("good", "../../x.js"));
    }

    #[test]
    fn looks_are_hours_apart_and_never_two_in_a_minute() {
        assert_eq!(next_look(0, true, 0.0), EVERY);
        assert_eq!(next_look(0, true, 1.0), 2 * EVERY);
        assert_eq!(next_look(1, false, 0.0), MINUTE);
        assert!((1..100).all(|failures| {
            let without = next_look(failures, false, 1.0);
            let with = next_look(failures, true, 1.0);
            without >= MINUTE && without <= 2 * MOST_WITHOUT && with >= MINUTE && with <= 2 * EVERY
        }));
        assert_eq!(next_look(50, false, 0.0), MOST_WITHOUT);
    }
}
