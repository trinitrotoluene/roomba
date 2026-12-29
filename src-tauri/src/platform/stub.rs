//! Other systems, for development: the overlay is an ordinary window, and the game a word in a file.
//! How it behaves here proves nothing about Windows.
//!
//! `RUMTERM_STUB_GAME` names a file holding `front`, `behind`, `none` or `stolen`; the pretend game fills the screen.
//! `stolen` is `front`, but it also has the focus while the lookup is open, until that takes it back. After the word there
//! may be another size: `front 1000 700`. `pressed` is `front`, but the overlay has the focus, as a press on it does on
//! Windows, until it gives that back.
#![allow(
    clippy::disallowed_methods,
    clippy::unnecessary_wraps,
    reason = "they are avoided for what they do on Windows; the signatures are those of Windows"
)]

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use tauri::image::Image;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

use super::{
    ActualOverlay, Bounds, Change, Failure, GameWindow, Look, NearMisses, OverlayState, WindowId,
};

const GAME: WindowId = WindowId(1);
const OTHER: WindowId = WindowId(2);
/// GTK doesn't tell whether clicks pass through a window, so the last call stands for the answer.
static LAST: Mutex<Option<OverlayState>> = Mutex::new(None);
/// Our window that was last given the focus. It has it until it hides or gives it away.
static FOCUSED: Mutex<Option<WebviewWindow>> = Mutex::new(None);

pub fn keep_out_of_switcher(_: &WebviewWindow) -> tauri::Result<()> {
    Ok(())
}

pub fn lock_page(
    window: &WebviewWindow,
    _: Option<impl Fn(&str) -> bool + Send + 'static>,
    done: impl FnOnce(std::io::Result<()>) + Send + 'static,
) -> tauri::Result<()> {
    super::empty_refused_downloads(window.app_handle())?;
    done(Ok(()));
    Ok(())
}

pub fn lock_files(
    window: &WebviewWindow,
    done: impl FnOnce(std::io::Result<()>) + Send + 'static,
) -> tauri::Result<()> {
    lock_page(window, None::<fn(&str) -> bool>, done)
}

pub fn watch_page(_: &WebviewWindow, _: impl Fn(Failure) + Send + 'static) -> tauri::Result<()> {
    Ok(())
}

pub fn set_memory(
    _: &WebviewWindow,
    _: impl FnOnce() -> bool + Send + 'static,
) -> tauri::Result<()> {
    Ok(())
}

pub fn cursor(overlay: &WebviewWindow) -> Option<(i32, i32)> {
    let point = overlay.cursor_position().ok()?;
    Some((point.x as i32, point.y as i32))
}

pub fn apply_overlay(
    window: &WebviewWindow,
    state: OverlayState,
    raise: bool,
) -> tauri::Result<Change> {
    let last = LAST
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .replace(state);
    let change = Change {
        styles: None,
        moved: last.is_none_or(|last| last.bounds != state.bounds),
        raised: raise,
        toggled: last.is_none_or(|last| last.visible != state.visible),
    };
    let bounds = state.bounds;
    if !state.visible {
        window.hide()?;
        return Ok(change);
    }
    if change.moved || change.toggled {
        window.set_size(PhysicalSize::new(bounds.width, bounds.height))?;
        window.set_position(PhysicalPosition::new(bounds.x, bounds.y))?;
        window.show()?;
    }
    // Last: GTK panics at this on a window that was never shown.
    window.set_ignore_cursor_events(state.click_through)?;
    Ok(change)
}

pub fn overlay_state(_: &WebviewWindow) -> tauri::Result<ActualOverlay> {
    let last = *LAST.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(ActualOverlay {
        state: last.unwrap_or(OverlayState {
            visible: false,
            click_through: false,
            bounds: Bounds {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
            },
        }),
        topmost: true,
    })
}

pub fn focus(window: &WebviewWindow) -> tauri::Result<bool> {
    window.set_focus()?;
    if let Some(file) = std::env::var_os("RUMTERM_STUB_GAME")
        && pretend_game().as_deref() == Some("stolen")
    {
        std::fs::write(file, "front")?;
    }
    *FOCUSED.lock().unwrap_or_else(PoisonError::into_inner) = Some(window.clone());
    Ok(true)
}

pub fn focus_window(_: WindowId) -> bool {
    if let Some(file) = std::env::var_os("RUMTERM_STUB_GAME")
        && pretend_game().as_deref() == Some("pressed")
    {
        let _ = std::fs::write(file, "front");
    }
    *FOCUSED.lock().unwrap_or_else(PoisonError::into_inner) = None;
    true
}

pub fn raise(_: &WebviewWindow) -> tauri::Result<()> {
    Ok(())
}

pub fn is_covered(_: WindowId, _: Bounds) -> bool {
    pretend_game().as_deref() == Some("behind")
}

pub fn focus_page(window: &WebviewWindow) -> tauri::Result<()> {
    window.set_focus()
}

pub fn is_minimised(_: WindowId) -> bool {
    false
}

pub fn id_of(window: &WebviewWindow) -> tauri::Result<WindowId> {
    Ok(id_by(window.label()))
}

/// Any number that differs from window to window and from the pretend ones.
fn id_by(label: &str) -> WindowId {
    WindowId(
        label
            .bytes()
            .fold(1000, |id, byte| id * 31 + isize::from(byte)),
    )
}

fn pretend_game() -> Option<String> {
    let word = game_file()?.split_whitespace().next()?.to_owned();
    (word != "none").then_some(word)
}

fn game_file() -> Option<String> {
    std::fs::read_to_string(std::env::var_os("RUMTERM_STUB_GAME")?).ok()
}

fn pretend_size() -> Option<(i32, i32)> {
    let file = game_file()?;
    let mut numbers = file.split_whitespace().skip(1).map(str::parse);
    Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
}

/// `screen` is the primary monitor's.
pub fn find_game(screen: Option<Bounds>) -> Option<GameWindow> {
    pretend_game()?;
    let mut area = screen?;
    if let Some(size) = pretend_size() {
        (area.width, area.height) = size;
    }
    Some(GameWindow {
        id: GAME,
        class: "stub".to_owned(),
        title: "stub".to_owned(),
        area,
        minimised: false,
        style: 0,
        ex_style: 0,
    })
}

pub fn foreground() -> Option<WindowId> {
    if pretend_game().as_deref() == Some("stolen") {
        return Some(GAME);
    }
    let focused = FOCUSED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    if let Some(window) = focused.filter(|window| window.is_visible().unwrap_or(false)) {
        return id_of(&window).ok();
    }
    Some(match pretend_game()?.as_str() {
        "front" => GAME,
        "pressed" => id_by(crate::app_windows::OVERLAY),
        _ => OTHER,
    })
}

pub fn class_of(window: WindowId) -> String {
    format!("stub {}", window.0)
}

pub fn look_of(window: WindowId) -> Look {
    Look {
        class: class_of(window),
        ex_style: 0,
        area: Bounds {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        },
        ours: window != GAME && window != OTHER,
        unusable: false,
    }
}

pub fn near_misses() -> NearMisses {
    NearMisses::default()
}

pub fn notification_state() -> Option<i32> {
    None
}

pub fn is_exclusive(_: Option<i32>) -> bool {
    false
}

pub fn only_system_libraries() -> bool {
    true
}

pub fn tray_icon(app: &AppHandle) -> Option<Image<'_>> {
    app.default_window_icon().cloned()
}

pub fn attach_console() {}

/// A file stands for what Windows starts, beside that of the pretend game if there is one.
fn started_file(name: &str) -> PathBuf {
    let folder = std::env::var_os("RUMTERM_STUB_GAME")
        .and_then(|file| PathBuf::from(file).parent().map(PathBuf::from))
        .unwrap_or_else(std::env::temp_dir);
    folder.join(format!("{name} (started with the system)"))
}

pub fn started_with_windows(name: &str) -> Option<String> {
    std::fs::read_to_string(started_file(name)).ok()
}

pub fn start_with_windows(name: &str, command: Option<&str>) -> std::io::Result<()> {
    let file = started_file(name);
    match command {
        Some(command) => std::fs::write(file, command),
        None if file.exists() => std::fs::remove_file(file),
        None => Ok(()),
    }
}
