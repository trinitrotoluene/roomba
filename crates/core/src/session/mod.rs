//! Starting and ending the gathering session: when the player may, and how the last one went. `change.rs` does it on the
//! network.

pub mod change;
#[cfg(test)]
mod tests;

use crate::jobs::Ticket;
use crate::view::{FailureReason, SessionFailure, SessionState, SessionView};

/// For this long after a session ended a start is ignored: it is a second click on "End".
const NO_START_FOR: i64 = 2_000;
const FAILURE_LASTS: i64 = 60_000;

/// What the player can do to the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Start,
    End,
}

impl Change {
    /// Whether a session runs once it is done.
    fn runs_after(self) -> bool {
        self == Self::Start
    }
}

#[derive(Debug, Default)]
pub struct Control {
    /// None until the first answer since we began to ask.
    runs: Option<bool>,
    under_way: Option<(Ticket, Change)>,
    ended_at: Option<i64>,
    failure: Option<SessionFailure>,
}

impl Control {
    pub fn runs(&self) -> bool {
        self.runs == Some(true)
    }

    /// A start or an end is under way.
    pub fn is_busy(&self) -> bool {
        self.under_way.is_some()
    }

    /// Whether the answer with this ticket is awaited.
    pub fn is_changing(&self, ticket: Ticket) -> bool {
        self.under_way.is_some_and(|(awaited, _)| awaited == ticket)
    }

    /// Whether the player's click is to be acted on.
    pub fn may(&self, change: Change, now: i64) -> bool {
        let second_click =
            change == Change::Start && self.ended_at.is_some_and(|at| now < at + NO_START_FOR);
        !self.is_busy() && self.runs == Some(!change.runs_after()) && !second_click
    }

    pub fn begin(&mut self, ticket: Ticket, change: Change) {
        self.under_way = Some((ticket, change));
        self.failure = None;
    }

    /// Takes the answer with this ticket. Returns what it was that succeeded.
    pub fn finish(
        &mut self,
        ticket: Ticket,
        result: Result<(), FailureReason>,
        now: i64,
    ) -> Option<Change> {
        let (_, change) = self.under_way.take_if(|(awaited, _)| *awaited == ticket)?;
        match result {
            Ok(()) => {
                self.learned(change.runs_after(), now);
                Some(change)
            }
            Err(reason) => {
                self.failure = Some(SessionFailure {
                    ending: change == Change::End,
                    at_ms: now,
                    reason,
                });
                None
            }
        }
    }

    /// Whether a session runs, however that was found out.
    pub fn learned(&mut self, runs: bool, now: i64) {
        if self.runs() && !runs {
            self.ended_at = Some(now);
        }
        self.runs = Some(runs);
        // It worked after all.
        self.failure.take_if(|failure| failure.ending != runs);
    }

    pub fn tick(&mut self, now: i64) {
        self.failure
            .take_if(|failure| now >= failure.at_ms + FAILURE_LASTS);
    }

    pub fn deadline(&self) -> Option<i64> {
        Some(self.failure.as_ref()?.at_ms + FAILURE_LASTS)
    }

    /// The clock may have been set back: nothing happened later than now.
    pub fn clock_changed(&mut self, now: i64) {
        self.ended_at = self.ended_at.map(|at| at.min(now));
        if let Some(failure) = &mut self.failure {
            failure.at_ms = failure.at_ms.min(now);
        }
    }

    pub fn view(&self) -> SessionView {
        SessionView {
            state: match (self.under_way, self.runs) {
                (Some((_, Change::Start)), _) => SessionState::Starting,
                (Some((_, Change::End)), _) => SessionState::Ending,
                (None, None) => SessionState::Unknown,
                (None, Some(true)) => SessionState::Running,
                (None, Some(false)) => SessionState::Idle,
            },
            failure: self.failure.clone(),
        }
    }
}
