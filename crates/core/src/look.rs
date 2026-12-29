//! How the overlay, its search and settings look. The screens draw the themes, and settings has its own list (contract/interface): the
//! program keeps which one the player chose, and only checks its form. The size is the program's.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use ts_rs::TS;

const LONGEST_THEME: usize = 32;
/// Of what is drawn, in percent of its own size.
const SIZES: [u8; 4] = [90, 100, 115, 130];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Look {
    /// An id of the screens', or "system": dusk or dawn, as Windows is. Our pages make it one of the two, and so they do with one
    /// that they don't know, which stays saved.
    pub theme: String,
    /// How see-through the panels are, in percent. A theme may allow less than 100.
    pub clear: u8,
    /// How large the overlay and its search are, in percent.
    pub size: u8,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            theme: "system".to_owned(),
            clear: 4,
            size: 100,
        }
    }
}

impl Look {
    pub fn is_sound(&self) -> bool {
        is_theme(&self.theme) && self.clear <= 100 && SIZES.contains(&self.size)
    }

    /// From the file, where someone may have written anything: what can't be is as ever, and the rest of the file stands.
    pub fn read<'de, D: Deserializer<'de>>(file: D) -> Result<Self, D::Error> {
        let written = Value::deserialize(file)?;
        let number = |name: &str| written.get(name)?.as_u64()?.try_into().ok();
        let default = Self::default();
        let theme = written.get("theme").and_then(Value::as_str);
        Ok(Self {
            theme: theme
                .filter(|id| is_theme(id))
                .map_or(default.theme, str::to_owned),
            clear: number("clear")
                .filter(|clear| *clear <= 100)
                .unwrap_or(default.clear),
            size: number("size")
                .filter(|size| SIZES.contains(size))
                .unwrap_or(default.size),
        })
    }
}

fn is_theme(id: &str) -> bool {
    (1..=LONGEST_THEME).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settings;
    use crate::view::Movement;

    #[test]
    fn what_cannot_be_in_the_file_is_as_ever_and_the_rest_stands() {
        let look = |written: &str| {
            let file = format!(r#"{{"movement":"calm","look":{written}}}"#);
            let settings: Settings = serde_json::from_str(&file).unwrap();
            assert_eq!(settings.movement, Movement::Calm);
            settings.look
        };
        let dusk = Look {
            theme: "dusk".to_owned(),
            clear: 60,
            size: 130,
        };
        assert_eq!(look(r#"{"theme":"dusk","clear":60,"size":130}"#), dusk);
        // Of a later version: our pages show the default in its place.
        assert_eq!(look(r#"{"theme":"later"}"#).theme, "later");
        for wrong in [
            r#"{"theme":"a b","clear":101,"size":99}"#,
            r#"{"theme":"","clear":-1,"size":400}"#,
            r#"{"theme":7,"clear":"4","size":1.5}"#,
            r#"{"theme":"url(x)","clear":4.5}"#,
            "{}",
            "null",
            "[]",
            r#""dusk""#,
        ] {
            assert_eq!(look(wrong), Look::default(), "{wrong}");
        }
        assert_eq!(
            look(r#"{"theme":"dusk","clear":999,"size":130}"#),
            Look {
                clear: 4,
                ..dusk.clone()
            }
        );

        assert!(dusk.is_sound() && Look::default().is_sound());
        assert!(
            !Look {
                size: 120,
                ..dusk.clone()
            }
            .is_sound()
        );
        assert!(
            !Look {
                clear: 101,
                ..dusk.clone()
            }
            .is_sound()
        );
        assert!(
            !Look {
                theme: "<b>".to_owned(),
                ..dusk
            }
            .is_sound()
        );
    }
}
