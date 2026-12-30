//! What the player chose, and the file that keeps it.

use std::path::Path;
use std::thread;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::data::Account;
use crate::files::{self, FileError};
use crate::notices::Wanted;
use crate::plan::{self, Made, Pin};
use crate::updates::Notes;
use crate::view::{
    AlertOptions, CharacterView, HotkeyName, Look, Movement, OptionsView, PartChoice, Place,
    SoundOptions,
};

const VERSION: u32 = 1;
/// Far more characters than anybody has: the server mustn't fill the file.
const CHARACTERS: usize = 50;
/// Another program may hold the file for a moment. The start of ours waits for it, so not for long.
const READ_TRIES: u32 = 5;
const BETWEEN_TRIES: Duration = Duration::from_millis(100);

/// The file. What it leaves out has its default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    version: u32,
    /// Its fields are the file's own.
    #[serde(flatten, deserialize_with = "read_place")]
    pub place: Place,
    #[serde(deserialize_with = "read_or_default")]
    pub movement: Movement,
    #[serde(deserialize_with = "Look::read")]
    pub look: Look,
    /// The parts of the overlay's panel, in order. None until the player changes them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<PartChoice>>,
    /// Show how much XP a craft under way will give.
    pub craft_xp: bool,
    #[serde(deserialize_with = "read_or_default")]
    pub alerts: AlertOptions,
    #[serde(deserialize_with = "SoundOptions::read")]
    pub sound: SoundOptions,
    /// The player's, as they were seen. Only the player takes the alerts of one away.
    pub characters: Vec<CharacterView>,
    pub hotkeys: Hotkeys,
    /// The craft plan each account pinned, the last one first.
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "read_list")]
    pub pins: Vec<Pin>,
    /// The craft plans that were made here, the last one first. No other is ever changed or deleted.
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "read_list")]
    pub made: Vec<Made>,
    /// Whether to keep a log.
    log: bool,
    pub updates: Notes,
    /// Look at this release rather than the newest: the maintainer tries it before the players have it. Only the file has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub try_release: Option<String>,
    /// Keep one until the program ends, whatever `log` says. The command line asks for it, and the file never holds it.
    #[serde(skip)]
    pub log_this_time: bool,
    /// These aren't what the file has, which couldn't be read and may be good: it is left alone until the program ends.
    #[serde(skip)]
    pub is_unread: bool,
}

/// What can't be, in a file that somebody wrote or another version, is as ever, and costs nothing else.
fn read_or_default<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(
    deserializer: D,
) -> Result<T, D::Error> {
    let written = Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(written).unwrap_or_default())
}

fn read_place<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Place, D::Error> {
    let mut written = Map::deserialize(deserializer)?;
    let corner = written.remove("corner").unwrap_or_default();
    Ok(Place {
        corner: serde_json::from_value(corner).unwrap_or_default(),
        ..serde_json::from_value(Value::Object(written)).unwrap_or_default()
    })
}

/// An entry that can't be costs none of the others.
fn read_list<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    deserializer: D,
) -> Result<Vec<T>, D::Error> {
    let written: Vec<Value> = read_or_default(deserializer)?;
    let list = written.into_iter().map(serde_json::from_value);
    Ok(list.filter_map(Result::ok).collect())
}

/// The keys, by the names the hotkey library reads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Hotkeys {
    pub lookup: String,
    pub interact: String,
    pub hide: String,
}

/// For the key that hides the overlay, which came later than the others: one of them may have the first of these by then.
const HIDES: [&str; 3] = ["F9", "F10", "F6"];

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: VERSION,
            place: Place::default(),
            movement: Movement::default(),
            look: Look::default(),
            parts: None,
            craft_xp: true,
            alerts: AlertOptions::default(),
            sound: SoundOptions::default(),
            characters: Vec::new(),
            hotkeys: Hotkeys::default(),
            pins: Vec::new(),
            made: Vec::new(),
            log: false,
            updates: Notes::default(),
            try_release: None,
            log_this_time: false,
            is_unread: false,
        }
    }
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            lookup: "F7".to_owned(),
            interact: "F8".to_owned(),
            hide: HIDES[0].to_owned(),
        }
    }
}

impl Hotkeys {
    pub fn get(&self, name: HotkeyName) -> &str {
        match name {
            HotkeyName::Lookup => &self.lookup,
            HotkeyName::Interact => &self.interact,
            HotkeyName::Hide => &self.hide,
        }
    }

    #[must_use]
    pub fn with(mut self, name: HotkeyName, keys: String) -> Self {
        match name {
            HotkeyName::Lookup => self.lookup = keys,
            HotkeyName::Interact => self.interact = keys,
            HotkeyName::Hide => self.hide = keys,
        }
        self
    }

    fn mended(mut self) -> Self {
        let is_free = |keys: &str| {
            [&self.lookup, &self.interact]
                .iter()
                .all(|other| !other.eq_ignore_ascii_case(keys))
        };
        if !is_free(&self.hide)
            && let Some(free) = HIDES.into_iter().find(|keys| is_free(keys))
        {
            self.hide = free.to_owned();
        }
        self
    }
}

impl Settings {
    /// Never fails. A file that can't be understood is put aside, for the player to mend.
    pub fn load(path: &Path) -> Self {
        Self::load_with(path, || thread::sleep(BETWEEN_TRIES))
    }

    fn load_with(path: &Path, wait: impl Fn()) -> Self {
        let mut read = files::read::<Self>(path);
        for _ in 1..READ_TRIES {
            if !matches!(read, Err(FileError::Io(_))) {
                break;
            }
            wait();
            read = files::read(path);
        }
        match read {
            Ok(None) => Self::default(),
            Ok(Some(settings)) => settings.mended(),
            Err(FileError::Io(error)) => {
                tracing::warn!(%error, "could not read the settings: using the defaults, and saving nothing");
                Self {
                    is_unread: true,
                    ..Self::default()
                }
            }
            Err(error) => {
                tracing::warn!(%error, "could not understand the settings: using the defaults");
                let aside = path.with_extension("bad.json");
                if let Err(error) = std::fs::rename(path, aside) {
                    tracing::warn!(%error, "could not put the old settings aside");
                }
                Self::default()
            }
        }
    }

    /// Someone may have written what can't be in the file.
    fn mended(mut self) -> Self {
        if !self.place.is_sound() {
            self.place = Place {
                corner: self.place.corner,
                ..Place::default()
            };
        }
        self.parts = self.parts.filter(|parts| PartChoice::are_sound(parts));
        self.pins = plan::mended(self.pins);
        self.made = plan::mended_made(self.made);
        self.hotkeys = self.hotkeys.mended();
        self
    }

    pub fn save(&self, path: &Path) -> Result<(), FileError> {
        files::write(path, self)
    }

    pub fn options(&self) -> OptionsView {
        OptionsView {
            place: self.place,
            movement: self.movement,
            look: self.look.clone(),
            parts: self.parts.clone(),
            craft_xp: self.craft_xp,
            alerts: self.alerts,
            sound: self.sound,
            log: self.log || self.log_this_time,
        }
    }

    /// A character that is new here has its alerts, and one with another name keeps what was chosen for it. Only the game's
    /// own word, as it is `seen` there, renames one: two sources that differ would take turns. Returns whether anything changed.
    pub fn meet(&mut self, account: &Account, seen: bool) -> bool {
        let is_full = self.characters.len() >= CHARACTERS;
        let known = self.characters.iter_mut().find(|it| it.id == account.id);
        match known {
            Some(known) if !seen || known.name == account.name => return false,
            Some(known) => known.name.clone_from(&account.name),
            None if is_full => return false,
            None => self.characters.push(CharacterView {
                id: account.id.clone(),
                name: account.name.clone(),
                alerts: true,
            }),
        }
        true
    }

    /// If an update has just ended, one way or the other: whether settings opens again.
    pub fn after_update(&self) -> Option<bool> {
        self.updates.trying.as_ref().map(|it| it.reopen)
    }

    /// What this account pinned.
    pub fn pin_of(&self, account: &str) -> Option<&Pin> {
        self.pins.iter().find(|pin| pin.account == account)
    }

    /// Of a character. Empty: it isn't known.
    pub fn name_of(&self, id: &str) -> String {
        let character = self.characters.iter().find(|it| it.id == id);
        character.map_or_else(String::new, |it| it.name.clone())
    }

    /// For news that isn't about stamina, of which alone characters can be turned off.
    pub fn wanted(&self) -> Wanted<'static> {
        Wanted {
            alerts: self.alerts,
            quiet: &[],
        }
    }

    /// Those whose stamina the player doesn't want to hear of.
    pub fn quiet(&self) -> Vec<String> {
        let quiet = self.characters.iter().filter(|it| !it.alerts);
        quiet.map(|it| it.id.clone()).collect()
    }

    pub fn with(&self, options: OptionsView) -> Self {
        // The window sends all options, also those that weren't changed. A log for this time only must not become one for
        // ever because of it.
        let is_log_changed = options.log != self.options().log;
        Self {
            place: options.place,
            movement: options.movement,
            look: options.look,
            parts: options.parts,
            craft_xp: options.craft_xp,
            alerts: options.alerts,
            sound: options.sound.mended(),
            log: if is_log_changed {
                options.log
            } else {
                self.log
            },
            log_this_time: self.log_this_time && options.log,
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::Corner;

    #[test]
    fn a_file_that_cannot_be_read_is_tried_again_and_a_damaged_one_is_put_aside() {
        let name = format!("rumterm-test-settings-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let path = folder.join("settings.json");
        // A folder can't be read as a file.
        std::fs::create_dir_all(&path).unwrap();
        let never = Settings::load_with(&path, || {});
        let mended = Settings::load_with(&path, || {
            if path.is_dir() {
                std::fs::remove_dir(&path).unwrap();
                std::fs::write(&path, r#"{"corner":"topRight"}"#).unwrap();
            }
        });
        std::fs::write(&path, "{").unwrap();
        let damaged = Settings::load_with(&path, || {});
        let is_aside = folder.join("settings.bad.json").exists() && !path.exists();
        std::fs::remove_dir_all(&folder).unwrap();

        assert!(never.is_unread);
        assert!(!mended.is_unread);
        assert_eq!(mended.place.corner, Corner::TopRight);
        assert!(!damaged.is_unread);
        assert!(is_aside);
    }

    #[test]
    fn a_value_that_nobody_knows_costs_only_itself() {
        let written = r#"{
            "corner": "middle", "x": 120, "movement": "wild", "alerts": {"sales": "loud"}, "craftXp": false,
            "pins": [{"account": "1"}, {"account": "2", "slug": "PlankPlan1"}], "hotkeys": {"lookup": "F2"}
        }"#;
        let settings: Settings = serde_json::from_str(written).unwrap();
        let expected = Settings {
            place: Place {
                x: 120.0,
                ..Place::default()
            },
            craft_xp: false,
            pins: vec![Pin::new("2".to_owned(), "PlankPlan1".to_owned())],
            hotkeys: Hotkeys::default().with(HotkeyName::Lookup, "F2".to_owned()),
            ..Settings::default()
        };
        assert_eq!(settings, expected);
    }

    #[test]
    fn a_log_for_this_time_is_not_remembered_unless_the_player_turns_it_on() {
        let settings = Settings {
            log_this_time: true,
            ..Settings::default()
        };
        let shown = settings.options();
        assert!(shown.log);
        let moved = settings.with(OptionsView {
            movement: Movement::Calm,
            ..shown.clone()
        });
        assert!(moved.options().log);
        assert!(!moved.log);

        let off = moved.with(OptionsView {
            log: false,
            ..shown.clone()
        });
        assert!(!off.options().log);
        let on = off.with(shown);
        let file = serde_json::to_string(&on).unwrap();
        let next: Settings = serde_json::from_str(&file).unwrap();
        assert!(next.options().log);
    }

    #[test]
    fn parts_that_nobody_knows_yet_stay_as_the_file_has_them() {
        let written = r#""parts":[{"id":"later","on":true},{"id":"items","on":false}]"#;
        let settings: Settings = serde_json::from_str(&format!("{{{written}}}")).unwrap();
        let settings = settings.mended();
        let changed = settings.with(OptionsView {
            movement: Movement::Calm,
            ..settings.options()
        });
        assert!(serde_json::to_string(&changed).unwrap().contains(written));

        let twice = r#"{"parts":[{"id":"items","on":true},{"id":"items","on":false}]}"#;
        let settings: Settings = serde_json::from_str(twice).unwrap();
        assert_eq!(settings.mended(), Settings::default());
    }

    #[test]
    fn a_key_the_player_chose_before_there_was_one_to_hide_the_overlay_stays_theirs() {
        let written = r#"{"hotkeys":{"lookup":"F9","interact":"F8"}}"#;
        let settings: Settings = serde_json::from_str(written).unwrap();
        let hotkeys = settings.mended().hotkeys;
        assert_eq!((&*hotkeys.lookup, &*hotkeys.hide), ("F9", "F10"));
    }

    #[test]
    fn a_file_of_an_earlier_version_keeps_its_corner_and_no_log() {
        let settings: Settings = serde_json::from_str(r#"{"corner":"topRight"}"#).unwrap();
        let place = Place {
            corner: Corner::TopRight,
            ..Place::default()
        };
        assert_eq!(settings.place, place);
        assert!(!settings.options().log);
        assert_eq!(settings.hotkeys, Hotkeys::default());

        let moved = Settings {
            place: Place { x: 120.0, ..place },
            hotkeys: Hotkeys::default().with(HotkeyName::Interact, "Ctrl+Shift+K".to_owned()),
            ..settings
        };
        let file = serde_json::to_string(&moved).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&file).unwrap(), moved);
    }
}
