//! What the watching thread and the rest of the program tell each other.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rumterm_core::{Area, Hotkeys, Link, Place as Lies, Stage};
use tauri_plugin_global_shortcut::Shortcut;
use tokio::sync::oneshot;

use super::place::{Place, placement};
use crate::app_windows::OVERLAY;
use crate::platform::{Bounds, WindowId};

/// From one page that the overlay or the search opens in the browser to the next.
const LINK_EVERY: Duration = Duration::from_secs(2);

/// How long after the mouse left the overlay it may still say what was seen: it says so as that ends.
const LAST_WORD: Duration = Duration::from_secs(2);

/// How long the window stays after the player hid the overlay, for its page to show how that goes. A page has no say in it.
const LEAVES_AFTER: Duration = Duration::from_millis(800);

/// What the watching thread and the rest of the program tell each other.
pub struct GameWatch {
    shared: Mutex<Shared>,
    changed: Condvar,
}

pub(super) struct Shared {
    pub(super) wanted: Wanted,
    /// Something was stored since the thread last looked.
    woken: bool,
    pub(super) place: Option<Place>,
    /// What the overlay's page says of itself.
    pub(super) stage: Stage,
    /// Since when the overlay has had the keyboard, which is the game's.
    pub(super) focused: Option<Instant>,
    /// The player can see the overlay, as of the last look.
    pub(super) shown: bool,
    /// When the overlay last stopped taking the mouse.
    left_at: Option<Instant>,
    /// The link that the overlay or the search last opened, and when.
    followed: Option<(Link, Instant)>,
    /// The game counts as in front, as of the last look.
    pub(super) in_front: bool,
    /// The keys that the player chose since.
    pub(super) chosen: Option<Hotkeys>,
    /// Keys that the player would like, and who waits to hear whether they are free.
    pub(super) tries: Vec<(Shortcut, oneshot::Sender<bool>)>,
}

impl Shared {
    pub(super) fn is_usable(&self) -> bool {
        self.shown && self.wanted.interact && self.wanted.can_be_used()
    }
}

/// What became of a link that a page asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Followed {
    Opened,
    /// The second click of two: the first has opened it.
    Again,
    /// Nobody can have clicked it, for this reason.
    Refused(&'static str),
    /// The browser didn't open.
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Wanted {
    /// Where the overlay lies on the game.
    lies: Lies,
    /// How large the player has it and the search, in percent.
    pub(super) size: u8,
    /// The overlay takes the mouse.
    pub(super) interact: bool,
    /// How often it began to.
    pub(super) uses: u32,
    /// The player hid the overlay: it lets every click through, and draws only notifications as they come out.
    hidden: bool,
    /// Not even those, so that there is nothing to show.
    quiet_when_hidden: bool,
    /// The player has just hidden it: until then its window stays, and takes no click.
    leaves_at: Option<Instant>,
    /// Its page crashed, and isn't back yet.
    page_away: bool,
    /// Settings waits for the player to press a key, which must reach it.
    pub(super) listens: bool,
    pub(super) ending: bool,
}

impl Wanted {
    pub(super) fn is_hidden(self) -> bool {
        (self.hidden && self.quiet_when_hidden && self.leaves_at.is_none()) || self.page_away
    }

    fn can_be_used(self) -> bool {
        !self.hidden && !self.page_away
    }
}

impl GameWatch {
    pub fn new(lies: Lies, size: u8) -> Arc<Self> {
        Arc::new(Self {
            shared: Mutex::new(Shared {
                wanted: Wanted {
                    lies,
                    size,
                    interact: false,
                    uses: 0,
                    hidden: false,
                    quiet_when_hidden: false,
                    leaves_at: None,
                    page_away: false,
                    listens: false,
                    ending: false,
                },
                woken: false,
                place: None,
                stage: Stage::default(),
                focused: None,
                shown: false,
                left_at: None,
                followed: None,
                in_front: false,
                chosen: None,
                tries: Vec::new(),
            }),
            changed: Condvar::new(),
        })
    }

    // Held for a moment only, never during a call that waits for the main thread.
    pub(super) fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn want(&self, change: impl FnOnce(&mut Wanted)) {
        let mut shared = self.lock();
        let before = shared.wanted;
        change(&mut shared.wanted);
        let on = shared.wanted.interact;
        let turned = before.interact != on;
        if turned && !on {
            shared.left_at = Some(Instant::now());
        }
        if shared.wanted != before {
            shared.woken = true;
            self.changed.notify_one();
        }
        drop(shared);
        if turned {
            tracing::info!(on, "F8: the use of the overlay begins or ends");
        }
    }

    pub fn place(&self) -> Option<Place> {
        self.lock().place
    }

    pub fn interacts(&self) -> bool {
        self.lock().wanted.interact
    }

    /// Returns false when there is no overlay to use.
    pub fn begin_interact(&self) -> bool {
        let shared = self.lock();
        let possible = shared.place.is_some() && shared.wanted.can_be_used();
        drop(shared);
        if possible {
            self.want(|wanted| {
                wanted.interact = true;
                wanted.uses = wanted.uses.wrapping_add(1);
            });
        }
        possible
    }

    /// Returns whether it was on.
    pub fn end_interact(&self) -> bool {
        let was = self.lock().wanted.interact;
        self.want(|wanted| wanted.interact = false);
        was
    }

    /// Whether the player can see the overlay, as of the last look.
    pub fn is_shown(&self) -> bool {
        self.lock().shown
    }

    /// Whether the player can have clicked something in the overlay.
    pub fn is_usable(&self) -> bool {
        self.lock().is_usable()
    }

    /// The same, or it was so a moment ago.
    pub fn was_usable(&self, now: Instant) -> bool {
        let shared = self.lock();
        let just_left = shared
            .left_at
            .is_some_and(|at| now.duration_since(at) < LAST_WORD);
        shared.is_usable() || just_left
    }

    /// Opens a link by `open`, if the window may. The overlay's page can ask whenever it likes, clicked or not.
    pub fn follow(
        &self,
        label: &str,
        link: &Link,
        now: Instant,
        open: impl FnOnce() -> bool,
    ) -> Followed {
        if label != OVERLAY {
            return Followed::Refused("a link of another window");
        }
        if !self.is_usable() {
            return Followed::Refused("a link nobody can have clicked");
        }
        self.open_once(link, now, open)
    }

    /// Opens a page by `open`, unless one was opened a moment ago: however many are asked for at once, one opens.
    pub fn open_once(&self, link: &Link, now: Instant, open: impl FnOnce() -> bool) -> Followed {
        {
            let mut shared = self.lock();
            if let Some((last, at)) = &shared.followed
                && now.duration_since(*at) < LINK_EVERY
            {
                return if last == link {
                    Followed::Again
                } else {
                    Followed::Refused("a second link at once")
                };
            }
            // Before it opens, so that many asked for at the same moment are still one.
            shared.followed = Some((link.clone(), now));
        }
        if open() {
            return Followed::Opened;
        }
        self.lock().followed = None;
        Followed::Failed
    }

    /// Where the player has the overlay, and how large.
    pub fn set_place(&self, lies: Lies, size: u8) {
        self.want(|wanted| (wanted.lies, wanted.size) = (lies, size));
    }

    /// The overlay's page says where it is drawn; none if it can't go on. While that matters the thread looks often
    /// anyway, so this doesn't wake it.
    pub fn hear(&self, area: Option<Area>) {
        let mut shared = self.lock();
        let before = shared.stage.page_size();
        shared.stage.hear(area, Instant::now());
        let size = shared.stage.page_size();
        drop(shared);
        if size != before {
            tracing::info!(?before, now = ?size, "the overlay's page has another size");
        }
    }

    /// A press on the overlay has given it the keyboard. The thread gives that back to the game.
    pub fn overlay_focused(&self) {
        let mut shared = self.lock();
        shared.focused.get_or_insert_with(Instant::now);
        shared.woken = true;
        self.changed.notify_one();
    }

    /// The player hides the overlay, or shows it again.
    pub fn set_hidden(&self, hidden: bool) {
        let leaves_at = (hidden && self.is_shown()).then(|| Instant::now() + LEAVES_AFTER);
        self.want(|wanted| (wanted.hidden, wanted.leaves_at) = (hidden, leaves_at));
    }

    /// The player wants no notifications while the overlay is hidden.
    pub fn set_quiet_when_hidden(&self, quiet: bool) {
        self.want(|wanted| wanted.quiet_when_hidden = quiet);
    }

    /// The overlay's page crashed, or is back. What it said before is about one that is gone.
    pub fn set_page_away(&self, away: bool) {
        if away {
            self.hear(None);
        }
        self.want(|wanted| wanted.page_away = away);
    }

    /// Whether the player has hidden the overlay.
    pub fn is_put_away(&self) -> bool {
        self.lock().wanted.hidden
    }

    /// Where the overlay itself lies at rest, whether the player sees it or not.
    pub fn at_rest(&self) -> Option<(Place, Bounds)> {
        let shared = self.lock();
        let place = shared.place?;
        Some((place, placement(place, shared.wanted.lies)))
    }

    /// The game's window, while that or one of ours over it is in front.
    pub fn game_in_front(&self) -> Option<WindowId> {
        let shared = self.lock();
        shared.place.filter(|_| shared.in_front)?.game
    }

    /// While settings is in front and listens, our keys are nobody's.
    pub fn set_listening(&self, listens: bool) {
        self.want(|wanted| wanted.listens = listens);
    }

    /// The keys to use from now on.
    pub fn use_hotkeys(&self, chosen: Hotkeys) {
        let mut shared = self.lock();
        shared.chosen = Some(chosen);
        shared.woken = true;
        self.changed.notify_one();
    }

    /// Whether no other program has this key.
    pub async fn is_free(&self, shortcut: Shortcut) -> bool {
        let (reply, answer) = oneshot::channel();
        {
            let mut shared = self.lock();
            shared.tries.push((shortcut, reply));
            shared.woken = true;
            self.changed.notify_one();
        }
        answer.await.unwrap_or(false)
    }

    /// Hides the overlay for good: the program is about to end.
    pub fn end(&self) {
        self.want(|wanted| wanted.ending = true);
    }

    /// Returns whether something was stored, too, or the overlay's window is to go now.
    pub(super) fn wait(&self, at_most: Duration) -> (Wanted, bool) {
        let shared = self.lock();
        let leaves_in = shared
            .wanted
            .leaves_at
            .map(|at| at.saturating_duration_since(Instant::now()));
        let at_most = leaves_in.map_or(at_most, |left| left.min(at_most));
        let (mut shared, _) = self
            .changed
            .wait_timeout_while(shared, at_most, |shared| !shared.woken)
            .unwrap_or_else(PoisonError::into_inner);
        let left = shared
            .wanted
            .leaves_at
            .take_if(|at| *at <= Instant::now())
            .is_some();
        let woken = std::mem::take(&mut shared.woken) || left;
        (shared.wanted, woken)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::app_windows::LOOKUP;

    #[test]
    fn the_window_stays_for_a_moment_only_as_the_player_hides_it_and_takes_no_click() {
        let watch = GameWatch::new(Lies::default(), 100);
        watch.set_quiet_when_hidden(true);
        let is_gone = || watch.wait(Duration::ZERO).0.is_hidden();
        // Nobody saw it.
        watch.set_hidden(true);
        assert!(is_gone());

        watch.set_hidden(false);
        watch.lock().shown = true;
        watch.set_hidden(true);
        assert!(!is_gone() && !watch.lock().wanted.can_be_used());
        // Its page crashed, which doesn't wait.
        watch.set_page_away(true);
        assert!(is_gone());
        watch.set_page_away(false);
        assert!(!is_gone());
        let began = Instant::now();
        let mut looks = 0;
        while !watch.wait(LEAVES_AFTER * 10).0.is_hidden() {
            looks += 1;
            assert!(looks < 3);
        }
        assert!(began.elapsed() < LEAVES_AFTER * 2);

        // Shown again meanwhile it just stays.
        watch.set_hidden(false);
        watch.set_hidden(true);
        watch.set_hidden(false);
        assert!(!is_gone() && watch.lock().wanted.leaves_at.is_none());
    }

    #[test]
    fn the_overlay_opens_a_link_only_when_it_can_be_clicked_and_not_two_at_once() {
        let watch = GameWatch::new(Lies::default(), 100);
        let now = Instant::now();
        let opened = Cell::new(0);
        let follow = |label, link: &Link, at, works| {
            watch.follow(label, link, at, || {
                opened.set(opened.get() + 1);
                works
            })
        };
        let unusable = Followed::Refused("a link nobody can have clicked");

        watch.lock().wanted.interact = true;
        assert_eq!(follow(OVERLAY, &Link::Orders, now, true), unusable);
        assert!(!watch.is_usable() && !watch.was_usable(now));
        watch.lock().shown = true;
        assert!(watch.is_usable());
        watch.set_hidden(true);
        assert_eq!(follow(OVERLAY, &Link::Orders, now, true), unusable);
        watch.set_hidden(false);
        watch.end_interact();
        // What was seen can still be said as the mouse leaves, but nothing started.
        assert!(!watch.is_usable());
        assert!(watch.was_usable(Instant::now()));
        assert!(!watch.was_usable(Instant::now() + LAST_WORD));
        assert_eq!(follow(OVERLAY, &Link::Orders, now, true), unusable);
        assert_eq!(opened.get(), 0);

        watch.lock().wanted.interact = true;
        assert_eq!(follow(OVERLAY, &Link::Orders, now, false), Followed::Failed);
        // The browser didn't open, so the player may click again at once.
        assert_eq!(follow(OVERLAY, &Link::Orders, now, true), Followed::Opened);
        let soon = now + LINK_EVERY / 2;
        assert_eq!(follow(OVERLAY, &Link::Orders, soon, true), Followed::Again);
        assert_eq!(
            follow(OVERLAY, &Link::Notifications, soon, true),
            Followed::Refused("a second link at once")
        );
        assert_eq!(opened.get(), 2);
        assert_eq!(
            follow(OVERLAY, &Link::Notifications, now + LINK_EVERY, true),
            Followed::Opened
        );

        // The search, by the same count.
        let search = |link: &Link| watch.open_once(link, now + LINK_EVERY, || panic!("a second"));
        assert_eq!(search(&Link::Notifications), Followed::Again);
        assert_eq!(
            search(&Link::Orders),
            Followed::Refused("a second link at once")
        );

        let of_another = Followed::Refused("a link of another window");
        assert_eq!(follow(LOOKUP, &Link::Orders, now, true), of_another);
    }
}
