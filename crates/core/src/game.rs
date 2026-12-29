//! Where the game is, as the shell sees it.

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, TS)]
#[serde(tag = "state", rename_all = "camelCase")]
#[ts(export)]
pub enum GameState {
    #[default]
    NotRunning,
    /// Another window has been in front for a second, or the game is minimised.
    Behind,
    InFront {
        mode: GameMode,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum GameMode {
    Windowed,
    /// Fills its monitor, and Windows composes it like any window.
    Borderless,
    /// Fullscreen with the screen to itself.
    Exclusive,
    /// There is no game: the primary monitor stands in for one.
    Desktop,
}

impl GameState {
    pub fn in_front(self) -> bool {
        matches!(self, Self::InFront { .. })
    }
}
