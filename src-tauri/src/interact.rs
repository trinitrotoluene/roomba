//! Interact mode: the overlay takes the mouse, so that what it shows can be clicked, and a few keys, so that it can be
//! moved (move_keys.rs). The keyboard stays with the game.

use std::sync::Arc;
use std::time::Duration;

use rumterm_core::Input;
use tauri::{AppHandle, Manager};

use crate::app_windows::OVERLAY;
use crate::game::GameWatch;
use crate::platform::WindowId;
use crate::{app_windows, move_keys, platform};

/// The hotkey was pressed. A hidden overlay shows again: the player wants to use it.
pub fn toggle(app: &AppHandle) {
    let watch = app.state::<Arc<GameWatch>>();
    if watch.interacts() {
        end(app);
        return;
    }
    set_hidden(app, false);
    if watch.begin_interact() {
        app_windows::tell(app, Input::Interact(true));
    }
}

/// The hotkey that hides the overlay was pressed.
pub fn toggle_hidden(app: &AppHandle) {
    set_hidden(app, !app.state::<Arc<GameWatch>>().is_put_away());
}

/// By a hotkey, or from the tray. It isn't remembered.
pub fn set_hidden(app: &AppHandle, hidden: bool) {
    let watch = app.state::<Arc<GameWatch>>();
    if watch.is_put_away() == hidden {
        return;
    }
    tracing::info!(hidden, "the player hid the overlay, or shows it again");
    if hidden {
        end(app);
    }
    watch.set_hidden(hidden);
    app_windows::tell(app, Input::Hidden(hidden));
}

pub fn end(app: &AppHandle) {
    // Before anything else, and before another thread hears of it: the search may open next, and needs them.
    move_keys::give_back(app, "the use of the overlay ends");
    if app.state::<Arc<GameWatch>>().end_interact() {
        app_windows::tell(app, Input::Interact(false));
    }
}

/// A press on the overlay has given it the keyboard, whatever its style says, and is over: the game gets the keyboard back.
/// On the main thread, so that no other window of ours is just taking it.
pub fn give_focus_back(app: &AppHandle, game: WindowId, waited: Duration) {
    let overlay = app_windows::id(app, OVERLAY);
    if overlay.is_none() || platform::foreground() != overlay {
        return;
    }
    let granted = platform::focus_window(game);
    tracing::info!(
        granted,
        waited_ms = waited.as_millis(),
        "the overlay got the focus: gave it back to the game"
    );
}
