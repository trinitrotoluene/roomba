//! What one look after the other makes of the game: whether it is there, in front, or gone for a while.

use std::time::{Duration, Instant};

use rumterm_core::{GameMode, GameState};

/// How long the overlay stays after something else came to the front: the focus may only be passing.
const LINGER: Duration = Duration::from_secs(1);
/// How long the game isn't in front before the overlay's web view saves memory: the player may only be looking something up.
/// Its page plays a sound for a moment after it was hidden, which is over by then.
const SAVES_AFTER: Duration = Duration::from_secs(10);

/// What one look finds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Seen {
    Nothing,
    Elsewhere,
    InFront(GameMode),
}

/// Turns looks into the state everything else goes by.
#[derive(Debug, Default)]
pub(super) struct Presence {
    state: GameState,
    in_front_at: Option<Instant>,
}

impl Presence {
    pub(super) fn state(&self) -> GameState {
        self.state
    }

    pub(super) fn look(&mut self, seen: Seen, now: Instant) -> GameState {
        match seen {
            Seen::Nothing => self.state = GameState::NotRunning,
            Seen::InFront(mode) => {
                self.state = GameState::InFront { mode };
                self.in_front_at = Some(now);
            }
            Seen::Elsewhere => {
                let lingers = self.state.in_front()
                    && self
                        .in_front_at
                        .is_some_and(|at| now.duration_since(at) < LINGER);
                if !lingers {
                    self.state = GameState::Behind;
                }
            }
        }
        self.state
    }
}

/// Whether the overlay's web view is to save memory.
#[derive(Debug, Default)]
pub(super) struct Thrift {
    away_since: Option<Instant>,
    saves: bool,
}

impl Thrift {
    /// Returns what the web view is to be told, if that is something new.
    pub(super) fn look(&mut self, in_front: bool, now: Instant) -> Option<bool> {
        let away_since = (!in_front).then(|| self.away_since.unwrap_or(now));
        self.away_since = away_since;
        let saves = away_since.is_some_and(|since| now.duration_since(since) >= SAVES_AFTER);
        (std::mem::replace(&mut self.saves, saves) != saves).then_some(saves)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_overlay_saves_memory_only_a_while_after_the_game_left_and_at_once_no_more() {
        let start = Instant::now();
        let mut thrift = Thrift::default();
        let told = [
            (0, true),
            (1, false),
            (10, false),
            // The focus was elsewhere for a moment only.
            (11, true),
            (12, false),
            (21, false),
            (22, false),
            (23, false),
            (24, true),
        ]
        .map(|(second, in_front)| thrift.look(in_front, start + Duration::from_secs(second)));
        let (saves, not) = (Some(true), Some(false));
        assert_eq!(told, [None, None, None, None, None, None, saves, None, not]);
    }
}
