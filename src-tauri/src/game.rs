//! The thread that watches the game's window and places the overlay on it.
//!
//! It alone calls `platform::apply_overlay`. Whoever else changes what is wanted stores that in [`GameWatch`] and
//! wakes it.

mod monitors;
mod place;
mod presence;
mod watch;

use std::sync::Arc;
use std::time::{Duration, Instant};

use rumterm_core::{
    EngineHandle, GameMode, GameState, HotkeyStates, Hotkeys as ChosenHotkeys, Input, Shape, Sight,
};
use tauri::{AppHandle, Manager, WebviewWindow};

pub use self::monitors::{Monitor, Monitors};
pub use self::place::Place;
pub use self::watch::{Followed, GameWatch};

use self::place::{is_as_wanted, mode, place_of, size_of, window_for};
use self::presence::{Presence, Seen, Thrift};
use self::watch::Wanted;
use crate::app_windows::{LOOKUP, OVERLAY, SETTINGS};
use crate::diagnostics::Diagnostics;
use crate::ending;
use crate::hotkeys::Hotkeys;
use crate::platform::{self, GameWindow, WindowId};
use crate::{app_windows, interact, logging, lookup, move_keys};

const LOOK_EVERY: Duration = Duration::from_millis(500);
/// Between looks at the mouse, while the overlay is used.
const FOLLOW_EVERY: Duration = Duration::from_millis(16);
/// Between two tries to give the game the keyboard back, if Windows refused.
const GIVES_BACK_EVERY: Duration = Duration::from_millis(500);
/// How long the overlay may take to hear that its window has another size, before it shows itself all the same.
const HEARS_WITHIN: Duration = Duration::from_secs(1);
/// A look this late means that the computer slept.
const SLEPT: i64 = 30_000;

/// What doesn't change while the program runs.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Without the game the primary monitor stands in for it.
    pub always_show: bool,
}

/// Starts the thread. If it ends, the program does.
pub fn start(
    app: &AppHandle,
    overlay: WebviewWindow,
    engine: EngineHandle,
    watch: Arc<GameWatch>,
    options: Options,
    hotkeys: ChosenHotkeys,
) -> std::io::Result<()> {
    let app = app.clone();
    let watcher = Watcher {
        app: app.clone(),
        overlay,
        engine,
        watch,
        options,
        presence: Presence::default(),
        thrift: Thrift::default(),
        sent: None,
        hotkeys: Hotkeys::new(&hotkeys),
        has_hotkeys: false,
        hotkeys_sent: None,
        lookup_created: false,
        zoomed: [(OVERLAY, 100), (LOOKUP, 100)],
        looked_at: None,
        log_writable: true,
        log_on: false,
        stuck: false,
        shown_at: None,
        shape: Shape::default(),
        stale_since: None,
        has_focus: false,
        gave_back: None,
        has_keys: None,
        diagnostics: Diagnostics::default(),
    };
    std::thread::Builder::new()
        .name("game".to_owned())
        .spawn(move || {
            // A panic is logged by the hook of `logging`; this makes sure that it isn't survived.
            let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| watcher.run()));
            ending::end(
                &app,
                if ended.is_err() {
                    "game thread panicked"
                } else {
                    "game thread"
                },
            );
        })?;
    Ok(())
}

struct Watcher {
    app: AppHandle,
    overlay: WebviewWindow,
    engine: EngineHandle,
    watch: Arc<GameWatch>,
    options: Options,
    presence: Presence,
    thrift: Thrift,
    /// What the engine was last told.
    sent: Option<GameState>,
    hotkeys: Hotkeys,
    /// They were registered, all that were free.
    has_hotkeys: bool,
    hotkeys_sent: Option<HotkeyStates>,
    lookup_created: bool,
    /// The size that the pages of these windows are drawn in, in percent.
    zoomed: [(&'static str, u8); 2],
    /// By the wall clock, which goes on while the computer sleeps.
    looked_at: Option<i64>,
    log_writable: bool,
    /// The log was on at the last look.
    log_on: bool,
    /// The overlay isn't as wanted although we asked, and the log says so.
    stuck: bool,
    /// Where the player sees the overlay, as of the last look at the game.
    shown_at: Option<Place>,
    /// What it was last to have.
    shape: Shape,
    /// Since when its page hasn't heard that its window has another size.
    stale_since: Option<Instant>,
    /// The overlay had the keyboard at the last look.
    has_focus: bool,
    /// When the game was last given that back.
    gave_back: Option<Instant>,
    /// The arrows, Enter and Esc were asked for, in this of `uses`.
    has_keys: Option<u32>,
    diagnostics: Diagnostics,
}

impl Watcher {
    /// Returns when nobody listens any more.
    fn run(mut self) {
        let mut looked = Instant::now();
        loop {
            let waits = self.waits_for_page();
            let is_awake = self.shape.used || self.has_focus || waits;
            let pause = if is_awake { FOLLOW_EVERY } else { LOOK_EVERY };
            let (wanted, woken) = self.watch.wait(pause);
            if !woken && is_awake && !waits && looked.elapsed() < LOOK_EVERY {
                self.follow(wanted);
                continue;
            }
            looked = Instant::now();
            if !self.look(wanted) {
                return;
            }
        }
    }

    /// One look at the game; false when the engine is gone.
    fn look(&mut self, wanted: Wanted) -> bool {
        if self.slept() && !self.engine.tell(Input::Woke) {
            return false;
        }
        let monitors = Monitors::read(&self.app);
        let found = platform::find_game(monitors.primary.map(|monitor| monitor.area));
        let front = platform::foreground();
        let (seen, place) = self.judge(found.as_ref(), front, &monitors, wanted.size);
        self.zoom(wanted.size);

        let was_in_front = self.presence.state().in_front();
        let state = self.presence.look(seen, Instant::now());
        {
            let mut shared = self.watch.lock();
            shared.place = place;
            shared.in_front = state.in_front();
        }
        // Before the overlay shows, for its page to be quick by then.
        if let Some(saves) = self.thrift.look(state.in_front(), Instant::now())
            && let Err(error) = platform::set_memory(&self.overlay, move || saves)
        {
            tracing::warn!(%error, "could not tell the overlay whether to save memory");
        }
        if logging::is_on() != self.log_on {
            // A log that was just turned on hasn't been told about the game yet.
            self.log_on = !self.log_on;
            self.diagnostics = Diagnostics::default();
        }
        self.diagnostics.game(found.as_ref(), place, state);
        self.diagnostics.front(state, front);

        self.return_focus();

        if place.is_some() && !self.lookup_created {
            self.lookup_created = true;
            app_windows::create_lookup(&self.app);
        }
        if !state.in_front() {
            interact::end(&self.app);
        }
        if state == GameState::NotRunning {
            lookup::close(&self.app, lookup::Why::GameGone);
        }

        let shown = place.filter(|_| state.in_front() && !wanted.is_hidden() && !wanted.ending);
        self.watch.lock().shown = shown.is_some();
        self.shown_at = shown;
        self.shape = self.reshape(wanted);
        self.place_overlay(shown, state.in_front() && !was_in_front);
        self.keep_keys(wanted);
        let listens = wanted.listens && self.is(front, SETTINGS);
        self.keep_hotkeys(state.in_front() && !listens);

        // The overlay shows itself when it hears of this, and mustn't begin in the wrong place.
        let shows = state.in_front() && !self.sent.is_some_and(GameState::in_front);
        let state = if shows && self.waits_for_page() {
            None
        } else {
            (self.sent.replace(state) != Some(state)).then_some(Input::Game(state))
        };
        let writable = logging::is_writable();
        let log = (std::mem::replace(&mut self.log_writable, writable) != writable)
            .then_some(Input::LogWritable(writable));
        let hotkeys = self.hotkeys.states();
        let hotkeys = (self.hotkeys_sent.replace(hotkeys) != Some(hotkeys))
            .then_some(Input::Hotkeys(hotkeys));
        let mut news = state.into_iter().chain(log).chain(hotkeys);
        news.all(|input| self.engine.tell(input))
    }

    fn slept(&mut self) -> bool {
        let now = rumterm_core::now_ms();
        let last = self.looked_at.replace(now).unwrap_or(now);
        // Backwards too: when the clock is set back, every time we wait for would come too late.
        let slept = (now - last).abs() > SLEPT;
        if slept {
            tracing::info!(
                seconds = (now - last) / 1000,
                "slept, or the clock was changed"
            );
        }
        slept
    }

    fn judge(
        &self,
        found: Option<&GameWindow>,
        front: Option<WindowId>,
        monitors: &Monitors,
        size: u8,
    ) -> (Seen, Option<Place>) {
        let place = place_of(found, monitors, size, self.options.always_show);
        let Some(game) = found else {
            return match place {
                Some(_) => (Seen::InFront(GameMode::Desktop), place),
                None => (Seen::Nothing, None),
            };
        };
        // While the player uses our own windows over the game, it counts as in front.
        let in_front = front == Some(game.id)
            || self.is(front, OVERLAY)
            || self.is(front, LOOKUP)
            // Settings may be used without the game as well.
            || (self.is(front, SETTINGS) && !platform::is_covered(game.id, game.area));
        let seen = if in_front && !game.minimised {
            let exclusive = platform::is_exclusive(platform::notification_state());
            Seen::InFront(mode(
                game.area,
                monitors.holding(game.area).map(|monitor| monitor.area),
                exclusive,
            ))
        } else {
            Seen::Elsewhere
        };
        (seen, place)
    }

    /// The pages of the overlay and of the search are drawn as large as the player wants. They only see that they have more
    /// or less room.
    fn zoom(&mut self, size: u8) {
        for (label, drawn) in &mut self.zoomed {
            // The search's is made later.
            let window = Some(&*drawn)
                .filter(|drawn| **drawn != size)
                .and_then(|_| self.app.get_webview_window(label));
            let Some(window) = window else { continue };
            match window.set_zoom(f64::from(size) / 100.0) {
                Ok(()) => *drawn = size,
                Err(error) => tracing::warn!(%error, label, "could not change the size"),
            }
        }
    }

    /// Whether this is our window with that label.
    fn is(&self, window: Option<WindowId>, label: &str) -> bool {
        window.is_some() && window == app_windows::id(&self.app, label)
    }

    /// Our keys, as the player last chose them, are ours just as long as they are wanted.
    fn keep_hotkeys(&mut self, wanted: bool) {
        let (chosen, tries) = {
            let mut shared = self.watch.lock();
            (shared.chosen.take(), std::mem::take(&mut shared.tries))
        };
        if let Some(chosen) = &chosen {
            self.hotkeys.change(&self.app, chosen);
        }
        match keys_due(self.has_hotkeys, chosen.is_some(), wanted) {
            Some(true) => self.hotkeys.register(&self.app),
            Some(false) => self.hotkeys.release(&self.app),
            None => {}
        }
        self.has_hotkeys = wanted;
        for (shortcut, reply) in tries {
            // Whoever asked may be gone.
            let _ = reply.send(self.hotkeys.is_free(&self.app, shortcut));
        }
    }

    /// Between two looks at the game: whether the mouse is on the overlay, and whether its page still answers.
    fn follow(&mut self, wanted: Wanted) {
        self.return_focus();
        let shape = self.reshape(wanted);
        if shape != self.shape {
            self.shape = shape;
            self.place_overlay(self.shown_at, false);
        }
        self.keep_keys(wanted);
    }

    /// What the overlay is to have now. If its page has stopped, the player no longer uses it.
    fn reshape(&mut self, wanted: Wanted) -> Shape {
        let area = self.shown_at.map(|place| (place.area, place.scale));
        // The mouse is another program's while that is in front, though the overlay lingers.
        let cursor = area
            .filter(|_| wanted.interact && self.is_ours_in_front(&[LOOKUP, SETTINGS]))
            .and_then(|(area, _)| {
                let (x, y) = platform::cursor(&self.overlay)?;
                Some((f64::from(x - area.x), f64::from(y - area.y)))
            });
        let sight = Sight {
            shown: self.shown_at.is_some(),
            used: wanted.interact,
            cursor,
            size: area.map_or((1.0, 1.0), |(area, _)| size_of(area)),
            scale: area.map_or(1.0, |(_, scale)| scale),
        };
        let shape = self.watch.lock().stage.look(sight, Instant::now());
        if shape.gave_up && wanted.interact {
            tracing::warn!(
                "the overlay's page has stopped answering: the mouse and the keys are the game's again"
            );
            interact::end(&self.app);
        }
        shape
    }

    /// Gives the game the keyboard back that a press on the overlay took, but not before the button is up: on Windows the web
    /// view would lose the mouse in the middle of a drag.
    fn return_focus(&mut self) {
        let now = Instant::now();
        let front = platform::foreground();
        self.has_focus = self.is(front, OVERLAY);
        let (game, since) = {
            let mut shared = self.watch.lock();
            if !self.has_focus {
                // None is a moment on the way from one window to another.
                if front.is_some() {
                    shared.focused = None;
                }
                return;
            }
            let since = *shared.focused.get_or_insert(now);
            if shared.wanted.interact && shared.stage.may_be_pressed(since, now) {
                return;
            }
            let Some(game) = shared.place.and_then(|place| place.game) else {
                return;
            };
            (game, since)
        };
        let again = self
            .gave_back
            .is_some_and(|at| at > since && now.duration_since(at) < GIVES_BACK_EVERY);
        if again {
            return;
        }
        self.gave_back = Some(now);
        let app = self.app.clone();
        let asked = self.app.run_on_main_thread(move || {
            interact::give_focus_back(&app, game, now.duration_since(since));
        });
        if let Err(error) = asked {
            tracing::warn!(%error, "could not give the game the focus back");
        }
    }

    /// The game, what stands in for it, the overlay, or one of these other windows of ours. None in front is a moment on the way
    /// from one to another.
    fn is_ours_in_front(&self, others: &[&str]) -> bool {
        let Some(game) = self.shown_at.and_then(|place| place.game) else {
            return self.shown_at.is_some();
        };
        let Some(front) = platform::foreground() else {
            return true;
        };
        front == game
            || self.is(Some(front), OVERLAY)
            || others.iter().any(|label| self.is(Some(front), label))
    }

    /// The arrows, Enter and Esc are ours just as long as the overlay is used.
    fn keep_keys(&mut self, wanted: Wanted) {
        let is_used = || self.watch.lock().is_usable();
        let wants =
            (self.shape.used && is_used() && self.is_ours_in_front(&[])).then_some(wanted.uses);
        if wants == self.has_keys {
            return;
        }
        if wants.is_some() {
            move_keys::take(&self.app, is_used);
        } else {
            move_keys::give_back(
                &self.app,
                "the overlay isn't used, or another program is in front",
            );
        }
        self.has_keys = wants;
    }

    /// Whether the overlay's page is about to hear that its window has another size.
    fn waits_for_page(&mut self) -> bool {
        let is_stale = self.shown_at.is_some_and(|place| {
            let stage = &self.watch.lock().stage;
            stage.is_stale(size_of(place.area), place.scale)
        });
        if !is_stale {
            self.stale_since = None;
            return false;
        }
        let since = self.stale_since.get_or_insert_with(Instant::now);
        since.elapsed() < HEARS_WITHIN
    }

    /// `renew`: the game has just come to the front, perhaps under another topmost window.
    fn place_overlay(&mut self, place: Option<Place>, renew: bool) {
        let actual = match platform::overlay_state(&self.overlay) {
            Ok(actual) => actual,
            Err(error) => {
                tracing::warn!(%error, "could not read the overlay's state");
                return;
            }
        };
        let state = window_for(place, self.shape, actual.state.bounds);
        if is_as_wanted(state, actual) && !renew {
            self.stuck = false;
            return;
        }
        let raise = renew || !actual.state.visible || !actual.topmost;
        let change = match platform::apply_overlay(&self.overlay, state, raise) {
            Ok(change) => change,
            Err(error) => {
                tracing::warn!(%error, ?state, "could not place the overlay");
                return;
            }
        };
        match platform::overlay_state(&self.overlay) {
            Ok(actual) if is_as_wanted(state, actual) => {
                self.stuck = false;
                tracing::info!(
                    change = format_args!("{change:x?}"),
                    click_through = state.click_through,
                    visible = state.visible,
                    bounds = ?state.bounds,
                    scale = ?place.map(|place| place.scale),
                    "changed the overlay's window"
                );
            }
            Ok(actual) if !self.stuck => {
                tracing::warn!(?state, ?actual, ?change, "the overlay isn't as asked");
                self.stuck = true;
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "could not read the overlay's state"),
        }
    }
}

/// Whether to register our keys now, or to release them. After a change one of them may still be ours, and another
/// isn't yet.
fn keys_due(ours: bool, changed: bool, wanted: bool) -> Option<bool> {
    (ours != wanted || (changed && wanted)).then_some(wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_given_back_though_the_other_was_changed_in_that_same_look() {
        assert_eq!(keys_due(true, true, false), Some(false));
        assert_eq!(keys_due(true, true, true), Some(true));
        assert_eq!(keys_due(true, false, true), None);
        assert_eq!(keys_due(false, true, false), None);
    }
}
