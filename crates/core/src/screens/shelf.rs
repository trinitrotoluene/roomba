//! The screens that we have: the newest, and the last that worked, to go back to. One file holds both, which is replaced
//! whole or not at all.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{CONTRACT, Pack};
use crate::files;

/// So many starts of the program in a row that ended early, and its screens are to blame, whatever they say of themselves.
const MOST_STARTS: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Overlay,
    Search,
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shelf {
    newest: Option<Kept>,
    /// Both of its screens have worked.
    last: Option<Pack>,
    /// The id of a pack that failed. It isn't taken again until there was another.
    refused: Option<String>,
    /// Starts of the program since the last that went well.
    starts: u32,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Kept {
    pack: Pack,
    overlay_works: bool,
    search_works: bool,
}

impl Kept {
    fn works(&self) -> bool {
        self.overlay_works && self.search_works
    }
}

impl Shelf {
    /// Empty if there is none, or it can't be read.
    pub fn load(path: &Path) -> Self {
        let mut shelf = files::read::<Self>(path)
            .inspect_err(|error| tracing::warn!(%error, "could not read the stored screens"))
            .ok()
            .flatten()
            .unwrap_or_default();
        // Those of the program before an update.
        shelf.last.take_if(|pack| pack.contract != CONTRACT);
        shelf.newest.take_if(|kept| kept.pack.contract != CONTRACT);
        shelf
    }

    /// If it fails, as on a full disk, the file is as it was, and so is the next start.
    pub fn save(&self, path: &Path) {
        if let Err(error) = files::write(path, self) {
            tracing::warn!(%error, "could not store the screens");
        }
    }

    /// Those to show.
    pub fn newest(&self) -> Option<&Pack> {
        self.newest.as_ref().map(|kept| &kept.pack)
    }

    /// No need to fetch it: it is here, or doesn't work.
    pub fn knows(&self, id: &str) -> bool {
        self.newest().is_some_and(|pack| pack.id == id) || self.refused.as_deref() == Some(id)
    }

    /// Whether the newest that came failed, and what we have is older.
    pub fn has_refused(&self) -> bool {
        self.refused.is_some()
    }

    pub fn bring(&mut self, pack: Pack) {
        self.refused = None;
        self.starts = 0;
        // The site went back to what it had. It has worked, and what came between isn't to come back: that may be why.
        let worked = self.last.take_if(|last| last.id == pack.id).is_some();
        let kept = Kept {
            pack,
            overlay_works: worked,
            search_works: worked,
        };
        let before = self.newest.replace(kept).filter(Kept::works);
        if let Some(before) = before.filter(|_| !worked) {
            self.last = Some(before.pack);
        }
    }

    /// Both screens of the newest have worked. Until then it is on trial.
    pub fn is_proven(&self) -> bool {
        self.newest.as_ref().is_some_and(Kept::works)
    }

    /// Whether we still wait to hear of this screen of that pack.
    pub fn waits_for(&self, screen: Screen, id: &str) -> bool {
        self.newest.as_ref().is_some_and(|kept| {
            kept.pack.id == id
                && !match screen {
                    Screen::Overlay => kept.overlay_works,
                    Screen::Search => kept.search_works,
                }
        })
    }

    /// The program starts. After too many that ended early it goes back to the last screens that worked or, if it is those,
    /// begins with none: ones that end the program within a moment would else keep it from ever getting others.
    pub fn begins(&mut self) {
        let Some(id) = self.newest().map(|pack| pack.id.clone()) else {
            return;
        };
        self.starts += 1;
        if self.starts > MOST_STARTS && !self.fails(&id) {
            *self = Self::default();
        }
    }

    /// The program has asked the site, so that whatever happens next, newer screens are here. Returns whether that is news.
    /// Those whose overlay hasn't worked yet may still take the program down.
    pub fn lives(&mut self) -> bool {
        let works = self.newest.as_ref().is_some_and(|kept| kept.overlay_works);
        works && std::mem::take(&mut self.starts) > 0
    }

    /// Returns whether that is news.
    pub fn works(&mut self, screen: Screen, id: &str) -> bool {
        if !self.waits_for(screen, id) {
            return false;
        }
        if let Some(kept) = self.newest.as_mut() {
            match screen {
                Screen::Overlay => kept.overlay_works = true,
                Screen::Search => kept.search_works = true,
            }
        }
        true
    }

    /// Goes back to the last that worked, if this one never has. Returns whether it did. Without one it stays: it may have
    /// been the computer's fault, and there is nothing else to show.
    pub fn fails(&mut self, id: &str) -> bool {
        if self.is_proven() || self.newest().is_none_or(|pack| pack.id != id) {
            return false;
        }
        let Some(pack) = self.last.take() else {
            return false;
        };
        self.refused = Some(id.to_owned());
        self.starts = 0;
        self.newest = Some(Kept {
            pack,
            overlay_works: true,
            search_works: true,
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::tests::pack;
    use super::*;

    const OLD: &str = "old";
    const NEW: &str = "new";

    fn id(script: &str) -> String {
        pack(script).id
    }

    fn proven() -> Shelf {
        let mut shelf = Shelf::default();
        bring_working(&mut shelf, OLD);
        shelf
    }

    fn bring_working(shelf: &mut Shelf, script: &str) {
        shelf.bring(pack(script));
        shelf.works(Screen::Overlay, &id(script));
        shelf.works(Screen::Search, &id(script));
        assert!(shelf.is_proven());
    }

    #[test]
    fn what_fails_gives_way_to_the_last_that_worked_and_never_comes_again() {
        let mut shelf = proven();
        shelf.bring(pack(NEW));
        shelf.works(Screen::Overlay, &id(NEW));
        assert!(shelf.fails(&id(NEW)), "its search doesn't work");
        assert_eq!(shelf.newest(), Some(&pack(OLD)));
        assert!(shelf.has_refused() && shelf.knows(&id(NEW)) && !shelf.knows(&id("third")));
        // One that has worked isn't given up for a later fault.
        assert!(!shelf.fails(&id(OLD)) && shelf.is_proven());

        // What never worked isn't what to go back to.
        shelf.bring(pack("third"));
        assert!(!shelf.has_refused());
        shelf.bring(pack("fourth"));
        shelf.fails(&id("fourth"));
        assert_eq!(shelf.newest(), Some(&pack(OLD)));

        let mut first = Shelf::default();
        first.bring(pack(NEW));
        assert!(!first.fails(&id(NEW)) && first.newest().is_some());
    }

    #[test]
    fn what_came_before_the_site_went_back_to_older_screens_is_gone() {
        let mut shelf = proven();
        bring_working(&mut shelf, "hostile");
        shelf.bring(pack(OLD));
        assert!(shelf.is_proven() && !shelf.fails(&id(OLD)));
        shelf.bring(pack(NEW));
        assert!(shelf.fails(&id(NEW)));
        assert_eq!(shelf.newest(), Some(&pack(OLD)));
    }

    #[test]
    fn what_takes_the_program_down_each_time_is_given_up_whatever_it_says() {
        let start = |shelf: &mut Shelf| {
            shelf.begins();
            shelf.newest().cloned()
        };
        let mut shelf = proven();
        shelf.bring(pack(NEW));
        for _ in 0..MOST_STARTS {
            assert_eq!(start(&mut shelf), Some(pack(NEW)));
            // Not even its overlay has worked.
            assert!(!shelf.lives());
        }
        assert_eq!(start(&mut shelf), Some(pack(OLD)));

        // Those say that they work, and end the program before it has asked for others.
        bring_working(&mut shelf, "hostile");
        for _ in 0..MOST_STARTS {
            assert_eq!(start(&mut shelf), Some(pack("hostile")));
        }
        assert_eq!(start(&mut shelf), None);
        assert_eq!(shelf, Shelf::default());

        // Without the game there is no search yet, however often the program starts.
        shelf.bring(pack(NEW));
        for _ in 0..10 {
            assert_eq!(start(&mut shelf), Some(pack(NEW)));
            shelf.works(Screen::Overlay, &id(NEW));
            assert!(shelf.lives() && !shelf.lives());
        }
    }

    #[test]
    fn a_write_that_fails_or_stops_halfway_leaves_what_was_there() {
        let folder = std::env::temp_dir().join(format!("rumterm-screens-{}", std::process::id()));
        let path = folder.join("screens.json");
        let mut shelf = proven();
        shelf.save(&path);
        // Cut off halfway: the file it was written to first, never the real one.
        fs::write(path.with_extension("new"), b"{ \"newest\": { \"pa").unwrap();
        assert_eq!(Shelf::load(&path), shelf);

        // Nothing can be written there, as on a full disk or without the right to.
        fs::remove_file(path.with_extension("new")).unwrap();
        fs::create_dir(path.with_extension("new")).unwrap();
        shelf.bring(pack(NEW));
        shelf.save(&path);
        assert_eq!(Shelf::load(&path), proven());

        fs::write(&path, b"not ours").unwrap();
        assert_eq!(Shelf::load(&path), Shelf::default());
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(Shelf::load(&path), Shelf::default());
    }
}
