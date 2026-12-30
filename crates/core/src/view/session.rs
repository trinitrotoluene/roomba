//! Whether a session runs, and how starting or ending it went.

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SessionView {
    pub state: SessionState,
    pub failure: Option<SessionFailure>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SessionState {
    Unknown,
    Idle,
    Starting,
    Running,
    Ending,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SessionFailure {
    /// Else it was a start.
    pub ending: bool,
    pub at_ms: i64,
    pub reason: FailureReason,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum FailureReason {
    /// The server's own words, for the player.
    Refused {
        text: String,
    },
    NoAccounts,
    OutOfDate,
    Unreachable,
    /// Whether it happened isn't known.
    Unsure,
    /// The session did start, but from zero: there was nothing to keep.
    NothingKept,
}
