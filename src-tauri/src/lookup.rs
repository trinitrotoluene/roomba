//! The lookup's window: opened over the game by a hotkey with the keyboard in its box, and closed again with the
//! keyboard back in the game.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rumterm_core::Input;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewWindow, WindowEvent};

use crate::app_windows::{self, LOOKUP, LOOKUP_SIZE, OVERLAY};
use crate::game::{GameWatch, Place};
use crate::platform::{self, Bounds, WindowId};
use crate::{interact, pages};

/// Between looks at who has the focus, after the lookup has lost it.
const LOOK_EVERY: Duration = Duration::from_millis(40);
/// The focus may only be passing through another window for this long.
const PASSES: Duration = Duration::from_millis(350);
/// How often one opening takes back a focus that the player didn't take away, for its window or its page.
const TAKES_BACK: u32 = 5;
/// Without the focus after this long, Windows has refused it.
const FOCUSED_WITHIN: Duration = Duration::from_millis(150);
/// A game that doesn't take losing the focus in fullscreen has minimised itself by then.
const MINIMISED_WITHIN: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Lookup(Mutex<Shown>);

#[derive(Default)]
struct Shown {
    /// None while it is closed.
    opened: Option<Opened>,
    /// Something is finding out why the focus went.
    judging: bool,
    /// Its page has the keyboard, as far as the web view has said.
    page_focused: bool,
    /// How often this opening has taken the focus back.
    taken_back: u32,
}

#[derive(Clone, Copy)]
struct Opened {
    at: Instant,
    /// What was in front, and gets the focus back.
    before: Option<WindowId>,
    bounds: Bounds,
    cursor: Option<Point>,
}

/// The mouse, in physical pixels of the whole desktop.
type Point = (i32, i32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    Hotkey,
    Escape,
    /// The player clicked elsewhere.
    LostFocus,
    FollowedLink,
    /// Windows didn't let it have the focus.
    NoFocus,
    GameGone,
    /// Its page crashed, or no longer answers.
    PageFailed,
}

impl Why {
    /// In every other case the focus is already where the player wants it.
    fn gives_focus_back(self) -> bool {
        matches!(self, Self::Hotkey | Self::Escape | Self::PageFailed)
    }
}

// Never held during a call to Windows: that may send us an event that needs it.
fn shown(app: &AppHandle) -> MutexGuard<'_, Shown> {
    let lookup = app.state::<Lookup>().inner();
    lookup.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The hotkey was pressed. Only while it is being handled does Windows let us take the focus.
pub fn toggle(app: &AppHandle) {
    let is_open = shown(app).opened.is_some();
    if is_open {
        close(app, Why::Hotkey);
    } else {
        open(app, Input::Lookup(true));
    }
}

/// The player clicked the pinned plan on the overlay. The click was ours, so Windows lets us take the focus.
pub fn open_at_plan(app: &AppHandle) {
    if !is_open(app) {
        open(app, Input::LookupAtPlan);
    }
}

fn open(app: &AppHandle, opened: Input) {
    if let Err(error) = try_open(app, opened) {
        tracing::warn!(%error, "could not open the lookup");
        close(app, Why::NoFocus);
    }
}

fn try_open(app: &AppHandle, opened: Input) -> tauri::Result<()> {
    let place = app.state::<Arc<GameWatch>>().place();
    let window = app
        .get_webview_window(LOOKUP)
        .filter(|_| !pages::is_away(app, LOOKUP));
    let (Some(window), Some(place)) = (window, place) else {
        tracing::info!("the lookup isn't ready");
        return Ok(());
    };
    interact::end(app);
    let bounds = placement(place);
    let now = Opened {
        at: Instant::now(),
        before: before(app, place),
        bounds,
        cursor: cursor(app),
    };
    {
        let mut shown = shown(app);
        shown.opened = Some(now);
        shown.taken_back = 0;
        shown.page_focused = false;
    }

    // Before it shows, for its page to be quick by then.
    keep_memory(app, &window);
    // In this order: crossing to a monitor of another scale resizes it.
    window.set_position(PhysicalPosition::new(bounds.x, bounds.y))?;
    window.set_size(PhysicalSize::new(bounds.width, bounds.height))?;
    window.show()?;
    platform::focus(&window)?;
    app_windows::tell(app, opened);
    tracing::info!(?bounds, "opened the lookup");
    check(app, window, now, place);
    Ok(())
}

/// A click on the overlay may have given it the focus, which was the game's.
fn before(app: &AppHandle, place: Place) -> Option<WindowId> {
    let overlay = app_windows::id(app, OVERLAY);
    let front = platform::foreground();
    if front == overlay { place.game } else { front }
}

/// Looks a little later whether it worked, and what it did to the game.
fn check(app: &AppHandle, window: WebviewWindow, this: Opened, place: Place) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FOCUSED_WITHIN).await;
        let still_open = shown(&app)
            .opened
            .is_some_and(|opened| opened.at == this.at);
        if still_open {
            let front = platform::foreground();
            let has_focus = front.is_some() && front == platform::id_of(&window).ok();
            tracing::info!(has_focus, in_front = ?front.map(platform::look_of), "the lookup, a moment later");
            if !has_focus {
                judge(&app);
            }
        }

        let Some(game) = place.game else { return };
        tokio::time::sleep(MINIMISED_WITHIN - FOCUSED_WITHIN).await;
        if platform::is_minimised(game) {
            tracing::warn!("the game was minimised after the lookup opened");
        }
    });
}

pub fn is_open(app: &AppHandle) -> bool {
    shown(app).opened.is_some()
}

/// While it is closed its web view saves memory.
pub fn keep_memory(app: &AppHandle, window: &WebviewWindow) {
    let app = app.clone();
    if let Err(error) = platform::set_memory(window, move || !is_open(&app)) {
        tracing::warn!(%error, "could not tell the lookup whether to save memory");
    }
}

pub fn close(app: &AppHandle, why: Why) {
    let was = {
        let mut shown = shown(app);
        let Some(was) = shown.opened.take() else {
            return;
        };
        was
    };
    // Before hiding: afterwards Windows has picked a window itself, and may refuse us.
    let granted = was
        .before
        .filter(|_| why.gives_focus_back())
        .map(platform::focus_window);
    if let Some(window) = app.get_webview_window(LOOKUP) {
        if let Err(error) = window.hide() {
            tracing::warn!(%error, "could not hide the lookup");
        }
        keep_memory(app, &window);
    }
    app_windows::tell(app, Input::Lookup(false));
    tracing::info!(?why, focus_back = granted, "closed the lookup");
}

pub fn on_event(app: &AppHandle, event: &WindowEvent) {
    match event {
        // Alt+F4 must not destroy it.
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            close(app, Why::Escape);
        }
        WindowEvent::Focused(true) => shown(app).page_focused = true,
        WindowEvent::Focused(false) => {
            shown(app).page_focused = false;
            judge(app);
        }
        _ => {}
    }
}

/// What the lookup does once it has lost the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    /// It has the focus again. Giving it once more would lose it for a moment, and so start this over without end.
    Keep,
    /// Its window is in front, but its page has lost the keyboard.
    FocusPage,
    /// The player went elsewhere.
    Close,
    /// Nobody asked for it: another program's overlay does this when it hides or shows itself.
    TakeBack,
    Wait,
}

#[derive(Debug, Clone, Copy)]
struct Loss {
    ours_in_front: bool,
    page_focused: bool,
    /// The game, or a window that nobody can use, such as an overlay that lets clicks through.
    nobody_went_there: bool,
    clicked_elsewhere: bool,
    waited: Duration,
}

fn next(loss: Loss) -> Next {
    if loss.ours_in_front {
        if loss.page_focused {
            Next::Keep
        } else {
            Next::FocusPage
        }
    } else if loss.clicked_elsewhere {
        Next::Close
    } else if loss.nobody_went_there {
        Next::TakeBack
    } else if loss.waited < PASSES {
        Next::Wait
    } else {
        Next::Close
    }
}

/// Finds out why the focus went, from what is in front and where the mouse is: we never watch what the player presses.
fn judge(app: &AppHandle) {
    let this = {
        let mut shown = shown(app);
        let Some(this) = shown.opened.filter(|_| !shown.judging) else {
            return;
        };
        shown.judging = true;
        this
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let why = judged(&app, this).await;
        shown(&app).judging = false;
        if let Some(why) = why {
            close(&app, why);
        }
    });
}

/// None: it stays open, or is closed or another one by now.
async fn judged(app: &AppHandle, this: Opened) -> Option<Why> {
    let window = app.get_webview_window(LOOKUP)?;
    let ours = platform::id_of(&window).ok();
    let game = app
        .state::<Arc<GameWatch>>()
        .place()
        .and_then(|place| place.game);
    let mut lost_at = Instant::now();
    loop {
        tokio::time::sleep(LOOK_EVERY).await;
        if shown(app).opened.is_none_or(|opened| opened.at != this.at) {
            return None;
        }
        let front = platform::foreground();
        let look = front.map(platform::look_of);
        let cursor = cursor(app);
        let loss = Loss {
            ours_in_front: front.is_some() && front == ours,
            page_focused: shown(app).page_focused,
            nobody_went_there: match &look {
                Some(look) => front == game || look.unusable,
                // As it is for a moment on every way from one window to another.
                None => lost_at.elapsed() >= PASSES,
            },
            clicked_elsewhere: cursor != this.cursor
                && cursor.is_some_and(|point| !holds(this.bounds, point)),
            waited: lost_at.elapsed(),
        };
        let next = next(loss);
        tracing::info!(?next, ?loss, in_front = ?look, open_ms = this.at.elapsed().as_millis(), "the lookup lost the focus");
        match next {
            Next::Wait => {}
            Next::Close => return Some(Why::LostFocus),
            Next::Keep => return None,
            Next::FocusPage => {
                if take_back(app)
                    && let Err(error) = platform::focus_page(&window)
                {
                    tracing::warn!(%error, "could not give the lookup's page the keyboard");
                }
                return None;
            }
            Next::TakeBack => {
                if !take_back(app) || !platform::focus(&window).unwrap_or(false) {
                    return Some(Why::NoFocus);
                }
                lost_at = Instant::now();
            }
        }
    }
}

/// Counts one more time. False: this opening has done it often enough.
fn take_back(app: &AppHandle) -> bool {
    let mut shown = shown(app);
    shown.taken_back += 1;
    shown.taken_back <= TAKES_BACK
}

fn cursor(app: &AppHandle) -> Option<Point> {
    let point = app.cursor_position().ok()?;
    Some((point.x as i32, point.y as i32))
}

fn holds(bounds: Bounds, (x, y): Point) -> bool {
    (bounds.x..bounds.x + bounds.width).contains(&x)
        && (bounds.y..bounds.y + bounds.height).contains(&y)
}

/// Centred, a quarter down the game.
fn placement(place: Place) -> Bounds {
    let Place { area, scale, .. } = place;
    let width = ((LOOKUP_SIZE.0 * scale).round() as i32).min(area.width);
    let height = ((LOOKUP_SIZE.1 * scale).round() as i32).min(area.height);
    Bounds {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height / 4).min(area.height - height),
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Another program's overlay may take the focus as it hides, which must not close the lookup: only the player does.
    #[test]
    fn only_the_player_closes_it_by_going_elsewhere() {
        let stolen = Loss {
            ours_in_front: false,
            page_focused: false,
            nobody_went_there: true,
            clicked_elsewhere: false,
            waited: Duration::ZERO,
        };
        let to_a_program = Loss {
            nobody_went_there: false,
            ..stolen
        };
        assert_eq!(next(stolen), Next::TakeBack);
        assert_eq!(
            next(Loss {
                clicked_elsewhere: true,
                ..stolen
            }),
            Next::Close
        );
        assert_eq!(next(to_a_program), Next::Wait);
        assert_eq!(
            next(Loss {
                waited: PASSES,
                ..to_a_program
            }),
            Next::Close
        );
        let in_front = Loss {
            ours_in_front: true,
            ..stolen
        };
        assert_eq!(next(in_front), Next::FocusPage);
        assert_eq!(
            next(Loss {
                page_focused: true,
                ..in_front
            }),
            Next::Keep
        );
    }
}
