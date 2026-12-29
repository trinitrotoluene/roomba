//! The arrows, alone and with Shift, Enter and Esc, which move the overlay. They are ours only while the player uses it, with the game or the
//! overlay in front, and not a moment longer: the search needs them, and so does every other program.
//!
//! The thread of `game.rs` takes them. Whoever ends the use of the overlay gives them back at once, on any thread.

use std::sync::{Mutex, MutexGuard, PoisonError};

use rumterm_core::view::{KeyPress, MoveKey};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::app_windows::OVERLAY;
use crate::bridge::{self, Message};

const FINE: Modifiers = Modifiers::SHIFT;
/// The arrows alone, and with Shift, which moves the overlay finely.
const KEYS: [(MoveKey, Code, Modifiers); 10] = [
    (MoveKey::Left, Code::ArrowLeft, Modifiers::empty()),
    (MoveKey::Left, Code::ArrowLeft, FINE),
    (MoveKey::Right, Code::ArrowRight, Modifiers::empty()),
    (MoveKey::Right, Code::ArrowRight, FINE),
    (MoveKey::Up, Code::ArrowUp, Modifiers::empty()),
    (MoveKey::Up, Code::ArrowUp, FINE),
    (MoveKey::Down, Code::ArrowDown, Modifiers::empty()),
    (MoveKey::Down, Code::ArrowDown, FINE),
    (MoveKey::Enter, Code::Enter, Modifiers::empty()),
    (MoveKey::Esc, Code::Escape, Modifiers::empty()),
];

/// Those that are ours now.
#[derive(Default)]
pub struct MoveKeys(Mutex<Vec<(MoveKey, Modifiers)>>);

// Never held while a key is taken or given back: that waits for the main thread.
fn ours(app: &AppHandle) -> MutexGuard<'_, Vec<(MoveKey, Modifiers)>> {
    let keys = app.state::<MoveKeys>().inner();
    keys.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Without one that another program holds, the overlay still moves by the others, and by the mouse. `still` says before
/// each whether they are wanted yet.
pub fn take(app: &AppHandle, still: impl Fn() -> bool) {
    let mut missing = Vec::new();
    for (key, code, with) in KEYS {
        if !still() {
            break;
        }
        let taken = app.global_shortcut().on_shortcut(
            Shortcut::new(Some(with), code),
            move |app, _, event| {
                let down = event.state == ShortcutState::Pressed;
                let fine = with == FINE;
                bridge::tell(app, OVERLAY, Message::Key(KeyPress { key, down, fine }));
            },
        );
        match taken {
            Ok(()) => ours(app).push((key, with)),
            Err(error) => {
                tracing::warn!(?key, ?with, %error, "a key of the overlay is another program's");
                missing.push((key, with));
            }
        }
    }
    tracing::info!(taken = ?*ours(app), ?missing, "took the overlay's keys");
    // They may have been given back while the last was on its way to us.
    if !still() {
        give_back(app, "no longer wanted");
    }
}

/// On Windows' main thread, which handles the hotkeys, they are free once this returns.
pub fn give_back(app: &AppHandle, why: &'static str) {
    let keys = std::mem::take(&mut *ours(app));
    if keys.is_empty() {
        return;
    }
    for (key, code, with) in KEYS {
        if keys.contains(&(key, with))
            && let Err(error) = app
                .global_shortcut()
                .unregister(Shortcut::new(Some(with), code))
        {
            tracing::warn!(?key, ?with, %error, "could not give a key back");
        }
    }
    tracing::info!(?keys, why, "gave the overlay's keys back");
    if !cfg!(windows) {
        // The library sends the last of them there only with what it is asked next.
        let _ = app
            .global_shortcut()
            .unregister(Shortcut::new(None, Code::ArrowLeft));
    }
}
