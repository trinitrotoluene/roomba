//! The hotkeys. They are ours only while the game is in front, so that they take nothing from other programs.
//!
//! Only the thread of `game.rs` registers them: each call waits for the main thread, which must hold no lock of ours.

use rumterm_core::view::{HotkeyName, HotkeyState, HotkeysView};
use rumterm_core::{HotkeyStates, Hotkeys as Chosen};
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::{interact, lookup};

pub struct Hotkeys {
    lookup: Hotkey,
    interact: Hotkey,
    hide: Hotkey,
}

struct Hotkey {
    keys: String,
    /// None if the settings file names a key that there isn't.
    shortcut: Option<Shortcut>,
    pressed: fn(&AppHandle),
    state: HotkeyState,
}

impl Hotkeys {
    pub fn new(chosen: &Chosen) -> Self {
        Self {
            lookup: Hotkey::new(&chosen.lookup, lookup::toggle),
            interact: Hotkey::new(&chosen.interact, interact::toggle),
            hide: Hotkey::new(&chosen.hide, interact::toggle_hidden),
        }
    }

    /// The game came to the front. A key that another program had is tried again.
    pub fn register(&mut self, app: &AppHandle) {
        for hotkey in [&mut self.lookup, &mut self.interact, &mut self.hide] {
            hotkey.register(app);
        }
    }

    pub fn release(&mut self, app: &AppHandle) {
        for hotkey in [&mut self.lookup, &mut self.interact, &mut self.hide] {
            hotkey.release(app);
        }
    }

    /// Others from now on. They are registered next time.
    pub fn change(&mut self, app: &AppHandle, chosen: &Chosen) {
        for (hotkey, keys) in [
            (&mut self.lookup, &chosen.lookup),
            (&mut self.interact, &chosen.interact),
            (&mut self.hide, &chosen.hide),
        ] {
            if hotkey.keys != *keys {
                hotkey.release(app);
                *hotkey = Hotkey::new(keys, hotkey.pressed);
            }
        }
    }

    /// Whether we could have this key. Trying is the only way to know.
    pub fn is_free(&self, app: &AppHandle, shortcut: Shortcut) -> bool {
        let is_ours = |hotkey: &Hotkey| {
            hotkey.state == HotkeyState::Ready && hotkey.shortcut == Some(shortcut)
        };
        if [&self.lookup, &self.interact, &self.hide]
            .into_iter()
            .any(is_ours)
        {
            return true;
        }
        let tried = app.global_shortcut().register(shortcut);
        if tried.is_ok()
            && let Err(error) = app.global_shortcut().unregister(shortcut)
        {
            tracing::warn!(%error, "could not release a key that was only tried");
        }
        tried.is_ok()
    }

    pub fn states(&self) -> HotkeyStates {
        HotkeyStates {
            lookup: self.lookup.state,
            interact: self.interact.state,
            hide: self.hide.state,
        }
    }
}

/// The keys to use: the default for one that the library doesn't know. The settings keep what the player wrote.
pub fn usable(chosen: &Chosen) -> Chosen {
    let default = Chosen::default();
    let usable = |keys: &String, default: String| {
        if keys.parse::<Shortcut>().is_ok() {
            return keys.clone();
        }
        tracing::warn!(keys, default, "not a key we can use: using the default");
        default
    };
    Chosen {
        lookup: usable(&chosen.lookup, default.lookup),
        interact: usable(&chosen.interact, default.interact),
        hide: usable(&chosen.hide, default.hide),
    }
}

/// A key that the player pressed for one of ours, from the page that heard it.
pub struct Pressed {
    pub shortcut: Shortcut,
    /// As the settings keep it, and show it.
    pub keys: String,
}

/// The key for this one of ours, by its name in the page. Err: why it can't be.
pub fn pressed(name: HotkeyName, keys: &str, in_use: &HotkeysView) -> Result<Pressed, String> {
    let pressed = usable_key(keys)?;
    let is_same = |other: Shortcut| other == pressed.shortcut;
    let others = HotkeyName::ALL.into_iter().filter(|other| *other != name);
    for other in others {
        if in_use.get(other).keys.parse().is_ok_and(is_same) {
            return Err(format!("{} is \"{}\".", pressed.keys, label(other)));
        }
    }
    Ok(pressed)
}

/// As settings has it (`Keys.tsx`).
fn label(name: HotkeyName) -> &'static str {
    match name {
        HotkeyName::Lookup => "Search",
        HotkeyName::Interact => "Use the overlay",
        HotkeyName::Hide => "Show or hide the overlay",
    }
}

fn usable_key(keys: &str) -> Result<Pressed, String> {
    let not_that = || "That key can't be used.".to_owned();
    let shortcut: Shortcut = keys.parse().map_err(|_| not_that())?;
    if is_punctuation(shortcut.key) {
        return Err(not_that());
    }
    let mut name = String::new();
    for (modifier, its_name) in [
        (Modifiers::CONTROL, "Ctrl+"),
        (Modifiers::ALT, "Alt+"),
        (Modifiers::SHIFT, "Shift+"),
    ] {
        if shortcut.mods.contains(modifier) {
            name.push_str(its_name);
        }
    }
    let code = shortcut.key.to_string();
    let key = code
        .strip_prefix("Key")
        .or_else(|| code.strip_prefix("Digit"))
        .unwrap_or(&code);
    name.push_str(key);

    // Windows has its own use for these, and the overlay for the last ones.
    let is_of_windows = shortcut.mods.contains(Modifiers::SUPER)
        || (shortcut.mods.contains(Modifiers::ALT)
            && matches!(shortcut.key, Code::F4 | Code::Tab | Code::Space));
    let is_of_overlay = matches!(
        shortcut.key,
        Code::Escape
            | Code::Enter
            | Code::ArrowLeft
            | Code::ArrowRight
            | Code::ArrowUp
            | Code::ArrowDown
    );
    if is_of_windows || is_of_overlay {
        return Err(format!("{name} can't be used."));
    }
    // What types something would be lost to the game's chat and to the search.
    let types = !shortcut
        .mods
        .intersects(Modifiers::CONTROL | Modifiers::ALT)
        && !types_nothing(shortcut.key);
    if types {
        return Err(format!("{name} needs Ctrl or Alt with it."));
    }
    Ok(Pressed {
        shortcut,
        keys: name,
    })
}

/// Its name says where the key is on an American keyboard, and the library takes it for what is typed there. On another
/// layout those are two keys.
fn is_punctuation(key: Code) -> bool {
    matches!(
        key,
        Code::Backquote
            | Code::Backslash
            | Code::BracketLeft
            | Code::BracketRight
            | Code::Comma
            | Code::Equal
            | Code::Minus
            | Code::Period
            | Code::Quote
            | Code::Semicolon
            | Code::Slash
            | Code::IntlBackslash
            | Code::IntlRo
            | Code::IntlYen
    )
}

fn types_nothing(key: Code) -> bool {
    let name = key.to_string();
    let is_function = name
        .strip_prefix('F')
        .is_some_and(|number| number.parse::<u8>().is_ok());
    is_function
        || matches!(
            key,
            Code::Insert | Code::PageUp | Code::PageDown | Code::Pause | Code::ScrollLock
        )
}

impl Hotkey {
    fn new(keys: &str, pressed: fn(&AppHandle)) -> Self {
        Self {
            keys: keys.to_owned(),
            shortcut: keys.parse().ok(),
            pressed,
            state: HotkeyState::Off,
        }
    }

    fn register(&mut self, app: &AppHandle) {
        let Some(shortcut) = self.shortcut else {
            return;
        };
        if self.state == HotkeyState::Ready {
            return;
        }
        let (keys, pressed) = (self.keys.clone(), self.pressed);
        let registered = app
            .global_shortcut()
            .on_shortcut(shortcut, move |app, _, event| {
                // The library also tells of the release, from a thread of its own.
                if event.state == ShortcutState::Pressed {
                    tracing::info!(keys, "pressed");
                    if cfg!(windows) {
                        pressed(app);
                    } else {
                        // The library itself waits there until we are done, and with it the main thread.
                        let app = app.clone();
                        std::thread::spawn(move || pressed(&app));
                    }
                }
            });
        self.state = match registered {
            Ok(()) => {
                tracing::info!(keys = self.keys, "registered");
                HotkeyState::Ready
            }
            Err(error) => {
                if self.state != HotkeyState::Taken {
                    tracing::warn!(keys = self.keys, %error, "taken by another program");
                }
                HotkeyState::Taken
            }
        };
    }

    fn release(&mut self, app: &AppHandle) {
        let Some(shortcut) = self.shortcut else {
            return;
        };
        // A key that another program has stays marked so, for settings to show, until it is tried again.
        if self.state != HotkeyState::Ready {
            return;
        }
        match app.global_shortcut().unregister(shortcut) {
            Ok(()) => tracing::info!(keys = self.keys, "released"),
            Err(error) => tracing::warn!(keys = self.keys, %error, "could not release"),
        }
        self.state = HotkeyState::Off;
    }
}

#[cfg(test)]
mod tests {
    use rumterm_core::view::HotkeyView;

    use super::*;

    #[test]
    fn a_key_is_kept_as_it_is_shown_and_never_one_that_types_or_that_windows_needs() {
        let kept = |keys| usable_key(keys).map(|pressed| pressed.keys);
        for (keys, shown) in [
            ("F9", "F9"),
            ("Shift+F9", "Shift+F9"),
            ("shift+alt+ctrl+KeyK", "Ctrl+Alt+Shift+K"),
            ("Ctrl+Digit1", "Ctrl+1"),
            ("PageUp", "PageUp"),
        ] {
            assert_eq!(kept(keys).as_deref(), Ok(shown));
            // The file is read by the same library at the next start.
            let again = usable_key(shown).unwrap().shortcut;
            assert_eq!(again, keys.parse().unwrap());
        }
        for keys in [
            "K",
            "Shift+K",
            "Space",
            "Enter",
            "Escape",
            "Ctrl+Up",
            "Alt+F4",
            "Super+K",
            "Ctrl",
            "",
            "calc.exe",
            "Ctrl+Semicolon",
            "Ctrl+;",
            "Ctrl+Alt+Backquote",
        ] {
            assert!(kept(keys).is_err(), "{keys}");
        }
    }

    #[test]
    fn no_two_share_a_key_however_it_is_written() {
        let view = |keys: &str| HotkeyView {
            keys: keys.to_owned(),
            state: HotkeyState::Ready,
            unusable: None,
        };
        let in_use = HotkeysView {
            lookup: view("F7"),
            interact: view("shift+ctrl+F8"),
            hide: view("F9"),
        };
        let chosen = |name, keys| pressed(name, keys, &in_use).map(|pressed| pressed.keys);
        assert_eq!(
            chosen(HotkeyName::Lookup, "Ctrl+Shift+F8").unwrap_err(),
            "Ctrl+Shift+F8 is \"Use the overlay\"."
        );
        assert!(chosen(HotkeyName::Interact, "F7").is_err());
        assert!(chosen(HotkeyName::Interact, "F9").is_err());
        assert!(chosen(HotkeyName::Hide, "F7").is_err());
        assert_eq!(chosen(HotkeyName::Lookup, "F7").as_deref(), Ok("F7"));
        assert_eq!(chosen(HotkeyName::Lookup, "F8").as_deref(), Ok("F8"));
    }
}
