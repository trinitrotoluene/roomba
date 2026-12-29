//! What happens when the page of a window has crashed: the player gets the keyboard, the mouse and the keys back at once, and
//! then the page comes back. One that crashes again and again doesn't.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rumterm_core::Input;
use tauri::{AppHandle, Manager, WebviewWindow};

use crate::app_windows::{self, LOOKUP, OVERLAY, SETTINGS};
use crate::game::GameWatch;
use crate::lookup::{self, Why};
use crate::platform::{self, Failure};
use crate::{ending, interact, screens};

/// So many times within this long a page is loaded again. And the program starts itself again only once within it.
const RELOADS: usize = 3;
const WITHIN: Duration = Duration::from_mins(10);
/// A page that was loaded again asks for its view by then, or never will.
const BACK_WITHIN: Duration = Duration::from_secs(10);

pub struct Pages {
    began: Instant,
    /// The program was started by itself, after the last time.
    again: bool,
    pages: Mutex<HashMap<String, Page>>,
}

#[derive(Default)]
struct Page {
    /// It crashed and hasn't said a word since.
    away: bool,
    crashes: Vec<Instant>,
    /// Since when it is to give way to a page that begins anew, and hasn't.
    leaves: Option<Instant>,
    /// Whether its locks are on. None: that isn't known yet, or its process is a new one.
    locked: Option<bool>,
}

impl Pages {
    pub fn new(again: bool) -> Self {
        Self {
            began: Instant::now(),
            again,
            pages: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Page>> {
        self.pages.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the program may start itself again.
    fn may_start_again(&self, now: Instant) -> bool {
        !self.again || now.duration_since(self.began) >= WITHIN
    }
}

impl Page {
    /// Returns whether to load it again.
    fn crashed(&mut self, now: Instant) -> bool {
        self.away = true;
        self.locked = None;
        self.crashes.retain(|at| now.duration_since(*at) < WITHIN);
        self.crashes.push(now);
        self.crashes.len() <= RELOADS
    }

    /// It hasn't come back from its crash at this moment. A later one has a wait of its own.
    fn is_lost(&self, crash: Instant) -> bool {
        self.away && self.crashes.last() == Some(&crash)
    }
}

/// From here on this window's crashes are heard of.
pub fn watch(window: &WebviewWindow, label: &'static str) {
    let app = window.app_handle().clone();
    let watched = platform::watch_page(window, move |failure| {
        let app = app.clone();
        // Not in the web view's own event.
        tauri::async_runtime::spawn(async move { failed(&app, label, failure) });
    });
    if let Err(error) = watched {
        tracing::warn!(%error, label, "would not hear of a crash of its page");
    }
}

/// Whether the window has nothing to show.
pub fn is_away(app: &AppHandle, label: &str) -> bool {
    let pages = app.state::<Pages>();
    let pages = pages.lock();
    pages.get(label).is_some_and(|page| page.away)
}

/// A page has begun: it asks for its view.
pub fn began(app: &AppHandle, label: &str) {
    if label == LOOKUP
        && let Some(window) = app.get_webview_window(LOOKUP)
    {
        lookup::keep_memory(app, &window);
    }
    let was_away = {
        let pages = app.state::<Pages>();
        let mut pages = pages.lock();
        pages
            .get_mut(label)
            .is_some_and(|page| std::mem::take(&mut page.away))
    };
    if !was_away {
        return;
    }
    tracing::info!(label, "its page is back");
    if label == OVERLAY {
        overlay_is_away(app, false);
    }
}

/// The overlay and the search begin anew, with the screens that `change` puts there. Whatever their old pages do: those may be
/// hostile and want to stay, or to have the new ones taken for broken.
pub fn renew(app: &AppHandle, change: impl FnOnce()) {
    let now = Instant::now();
    let windows: Vec<_> = [OVERLAY, LOOKUP]
        .into_iter()
        .filter_map(|label| Some((label, app.get_webview_window(label)?)))
        .collect();
    {
        let pages = app.state::<Pages>();
        let mut pages = pages.lock();
        for (label, _) in &windows {
            pages.entry((*label).to_owned()).or_default().leaves = Some(now);
        }
    }
    change();
    for (label, window) in windows {
        if let Err(error) = app_windows::load(&window, label) {
            tracing::warn!(%error, label, "could not load the page again");
        }
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(BACK_WITHIN).await;
        let stays = {
            let pages = app.state::<Pages>();
            let pages = pages.lock();
            pages.values().any(|page| page.leaves == Some(now))
        };
        if stays {
            start_over(&app, "a page that didn't give way,");
        }
    });
}

/// This window has another page than before.
pub fn loaded(app: &AppHandle, label: &str) {
    let is_after_crash = {
        let pages = app.state::<Pages>();
        let mut pages = pages.lock();
        pages.get_mut(label).is_some_and(|page| {
            page.leaves = None;
            page.locked.is_none() && page.away
        })
    };
    if is_after_crash && let Some(window) = app.get_webview_window(label) {
        // Not in the web view's own event.
        tauri::async_runtime::spawn(async move { app_windows::lock_again(&window) });
    }
}

/// Whether this window's locks could be put on.
pub fn locked(app: &AppHandle, label: &str, locked: bool) {
    let pages = app.state::<Pages>();
    let mut pages = pages.lock();
    pages.entry(label.to_owned()).or_default().locked = Some(locked);
}

/// Whether this window's locks are on. None while that isn't known.
pub fn is_locked(app: &AppHandle, label: &str) -> Option<bool> {
    let pages = app.state::<Pages>();
    let pages = pages.lock();
    pages.get(label).and_then(|page| page.locked)
}

/// Whether what this window's page says is about screens that are gone.
pub fn leaves(app: &AppHandle, label: &str) -> bool {
    let pages = app.state::<Pages>();
    let pages = pages.lock();
    pages.get(label).is_some_and(|page| page.leaves.is_some())
}

fn failed(app: &AppHandle, label: &'static str, failure: Failure) {
    if ending::is_ending() {
        return;
    }
    tracing::error!(label, ?failure, "a page has failed");
    let is_old = leaves(app, OVERLAY) || leaves(app, LOOKUP);
    if !is_old && (label == OVERLAY || label == LOOKUP) {
        // Before the page is loaded again. All windows share the browser process, so any of them may tell of its end.
        screens::page_failed(app);
    }
    match failure {
        Failure::Silent => let_go(app, label),
        Failure::Page => {
            let_go(app, label);
            let now = Instant::now();
            let reload = {
                let pages = app.state::<Pages>();
                let mut pages = pages.lock();
                pages.entry(label.to_owned()).or_default().crashed(now)
            };
            if label == OVERLAY {
                overlay_is_away(app, true);
            }
            bring_back(app, label, reload);
            if label == OVERLAY {
                start_over_if_lost(app, now);
            }
        }
        // All windows had the same one, and each tells of it.
        Failure::Browser => {
            for label in [OVERLAY, LOOKUP, SETTINGS] {
                let_go(app, label);
            }
            start_over(app, "the web view");
        }
    }
}

/// The program starts itself again, or ends if it has done so lately.
fn start_over(app: &AppHandle, what: &'static str) {
    if app.state::<Pages>().may_start_again(Instant::now()) {
        ending::end_and_start_again(app, what);
    } else {
        ending::end(app, what);
    }
}

/// Without its page the overlay stays hidden and F8 does nothing, with no word to the player.
fn start_over_if_lost(app: &AppHandle, crash: Instant) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(BACK_WITHIN).await;
        let is_lost = {
            let pages = app.state::<Pages>();
            let pages = pages.lock();
            pages.get(OVERLAY).is_some_and(|page| page.is_lost(crash))
        };
        if is_lost {
            start_over(&app, "the overlay's page, which didn't come back,");
        }
    });
}

/// What the window has of the player's: the keyboard, the mouse and keys.
fn let_go(app: &AppHandle, label: &str) {
    let watch = app.state::<Arc<GameWatch>>();
    match label {
        OVERLAY => {
            interact::end(app);
            if let Some(game) = watch.game_in_front() {
                interact::give_focus_back(app, game, Duration::ZERO);
            }
        }
        LOOKUP => lookup::close(app, Why::PageFailed),
        SETTINGS => watch.set_listening(false),
        _ => {}
    }
}

fn bring_back(app: &AppHandle, label: &'static str, reload: bool) {
    let Some(window) = app.get_webview_window(label) else {
        return;
    };
    let done = match label {
        OVERLAY | LOOKUP | SETTINGS if reload => app_windows::load(&window, label),
        OVERLAY => {
            ending::end(app, "the overlay's page");
            Ok(())
        }
        // It stays closed. The overlay goes on without it.
        LOOKUP => Ok(()),
        // The player can open it again. So it is with signing in, which has to begin anew.
        _ => window.destroy(),
    };
    if let Err(error) = done {
        tracing::error!(%error, label, "could not bring its page back");
        if label == OVERLAY {
            start_over(app, "the overlay's page");
        }
    }
}

/// Without its page the overlay is hidden, and plays no sound.
fn overlay_is_away(app: &AppHandle, away: bool) {
    let watch = app.state::<Arc<GameWatch>>();
    watch.set_page_away(away);
    app_windows::tell(app, Input::PageAway(away));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_crashes_each_time_is_given_up_and_one_that_does_so_seldom_is_not() {
        let start = Instant::now();
        let mut page = Page {
            locked: Some(true),
            ..Page::default()
        };
        let crashes = [0, 1, 2, 3].map(|second| page.crashed(start + Duration::from_secs(second)));
        assert_eq!(crashes, [true, true, true, false]);
        assert!(page.away);
        // It gets no screens until it is locked again.
        assert_eq!(page.locked, None);

        let mut page = Page::default();
        assert!((0..20).all(|turn| page.crashed(start + WITHIN / 2 * turn)));
    }

    #[test]
    fn a_page_is_lost_only_if_it_never_came_back_from_that_crash() {
        let first = Instant::now();
        let second = first + Duration::from_secs(5);
        let mut page = Page::default();
        page.crashed(first);
        assert!(page.is_lost(first));
        page.crashed(second);
        assert!(!page.is_lost(first) && page.is_lost(second));
        page.away = false;
        assert!(!page.is_lost(second));
    }

    #[test]
    fn the_program_starts_itself_again_but_not_at_once_after_that() {
        let first = Pages::new(false);
        assert!(first.may_start_again(first.began));
        let again = Pages::new(true);
        assert!(!again.may_start_again(again.began));
        assert!(again.may_start_again(again.began + WITHIN));
    }
}
