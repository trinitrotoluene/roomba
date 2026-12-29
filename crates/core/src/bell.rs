//! When the bell rings: with a notification that comes while the player sees the overlay. Where the sound is played is the
//! page's.

/// As the screen has it: an older one doesn't come out by itself any more.
const FRESH: i64 = 60_000;
/// Several at once ring once.
const APART: i64 = 2_000;
/// Just hidden, it rings still: the site is quiet until it hears that we no longer play.
const LASTS: i64 = 2_000;

#[derive(Debug, Default)]
pub struct Bell {
    /// Another number each time it is to ring.
    rings: u32,
    /// The newest notification that rang, or was to be quiet.
    heard: i64,
    rang_at: i64,
    is_visible: bool,
    hidden_at: Option<i64>,
}

impl Bell {
    pub fn rings(&self) -> u32 {
        self.rings
    }

    /// What there is by now was there before we looked.
    pub fn hush(&mut self, now: i64) {
        self.heard = self.heard.max(now);
    }

    /// `newest` is when the last notification came. While nobody sees the overlay it counts as heard: a sound on return
    /// would come too late.
    pub fn look(&mut self, newest: Option<i64>, is_visible: bool, now: i64) {
        if self.is_visible && !is_visible {
            self.hidden_at = Some(now);
        }
        self.is_visible = is_visible;
        let Some(newest) = newest.filter(|at| *at > self.heard) else {
            return;
        };
        self.heard = newest;
        let rings = is_visible || self.hidden_at.is_some_and(|at| now - at < LASTS);
        if rings && now - newest < FRESH && now - self.rang_at >= APART {
            self.rang_at = now;
            self.rings = self.rings.wrapping_add(1);
        }
    }

    /// The clock may have been set back: nothing happened later than now.
    pub fn clock_changed(&mut self, now: i64) {
        self.heard = self.heard.min(now);
        self.rang_at = self.rang_at.min(now);
        self.hidden_at = self.hidden_at.map(|at| at.min(now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: i64 = 1_800_000_000_000;

    #[test]
    fn it_rings_once_for_what_is_new_and_never_late() {
        let mut bell = Bell::default();
        let mut rings = |newest: i64, is_visible: bool, now: i64| {
            bell.look(Some(START + newest), is_visible, START + now);
            bell.rings()
        };
        assert_eq!(rings(0, true, 0), 1);
        // The same, and one right after it.
        assert_eq!(rings(0, true, 5_000), 1);
        assert_eq!(rings(6_000, true, 6_000), 2);
        assert_eq!(rings(7_000, true, 7_000), 2);
        // One that is told of too late.
        assert_eq!(rings(40_000, true, 100_000), 2);
        // Hidden: a second later it rings still, after three no more, nor on return.
        assert_eq!(rings(40_000, false, 200_000), 2);
        assert_eq!(rings(201_000, false, 201_000), 3);
        assert_eq!(rings(203_000, false, 203_000), 3);
        assert_eq!(rings(203_000, true, 204_000), 3);
        bell.hush(START + 210_000);
        bell.look(Some(START + 210_000), true, START + 211_000);
        assert_eq!(bell.rings(), 3);
    }
}
