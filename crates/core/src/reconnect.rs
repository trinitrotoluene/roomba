//! When to open the socket, and again after a loss. There is never more than one.

use crate::input::Loss;
use crate::jobs::Ticket;
use crate::polls::Random;

const SHORTEST: i64 = 2_000;
const SPREAD: i64 = 3_000;
const LONGEST: i64 = 60_000;
const BUSY: i64 = 30_000;

#[derive(Debug, Default)]
pub struct Reconnect {
    /// The connection we have, or are opening. News of any other is dropped.
    connection: Option<Ticket>,
    open_at: Option<i64>,
    /// How many connections in a row were lost without the server saying anything.
    losses: u32,
    verifies: u32,
    /// How often in a row the server refused us because there were too many connections.
    busy: u32,
    /// The server refused the last token, so the next connection needs another.
    refused: bool,
    /// Not before this, because there were too many connections.
    not_before: i64,
    /// The next try was brought forward since the server could last be reached again.
    hastened: bool,
}

impl Reconnect {
    pub fn start(&mut self, now: i64) {
        *self = Self {
            open_at: Some(now),
            ..Self::default()
        };
    }

    /// Returns whether there was a connection to close.
    pub fn stop(&mut self) -> bool {
        std::mem::take(self).connection.is_some()
    }

    pub fn is_due(&self, now: i64) -> bool {
        self.open_at.is_some_and(|at| at <= now)
    }

    pub fn deadline(&self) -> Option<i64> {
        self.open_at
    }

    pub fn is_open(&self) -> bool {
        self.connection.is_some()
    }

    /// Notes that a connection is being opened. Returns whether the server refused the last token.
    pub fn opening(&mut self, ticket: Ticket) -> bool {
        self.connection = Some(ticket);
        self.open_at = None;
        std::mem::take(&mut self.refused)
    }

    pub fn is_current(&self, ticket: Ticket) -> bool {
        self.connection == Some(ticket)
    }

    pub fn heard(&mut self) {
        self.losses = 0;
        self.verifies = 0;
        self.busy = 0;
        self.hastened = false;
    }

    /// The server answered a question, so it needn't take the whole wait until the next try. That counts once: a server
    /// that answers but refuses sockets gets no more tries than the waits allow.
    pub fn server_answered(&mut self, now: i64, random: &mut Random) {
        let Some(at) = self.open_at.filter(|_| !self.hastened) else {
            return;
        };
        let sooner = (now + SHORTEST + random.up_to(SPREAD)).max(self.not_before);
        if sooner < at {
            tracing::info!(
                seconds = (sooner - now) / 1000,
                "the server answers again: the socket opens sooner"
            );
            self.open_at = Some(sooner);
            self.hastened = true;
        }
    }

    /// It can't be reached at all. When it can again, that is a new recovery.
    pub fn server_unreachable(&mut self) {
        self.hastened = false;
    }

    /// Plans the next connection, if there was one to lose.
    pub fn lost(&mut self, loss: Loss, now: i64, random: &mut Random) {
        if self.connection.take().is_none() {
            return;
        }
        if loss == Loss::Verify {
            self.refused = true;
            self.verifies += 1;
            // Another token is tried at once, but only once: if it is refused too, a third won't help.
            if self.verifies == 1 {
                self.open_at = Some(now);
                return;
            }
        }
        let (first, before) = if loss == Loss::Busy {
            (BUSY, &mut self.busy)
        } else {
            (SHORTEST + random.up_to(SPREAD), &mut self.losses)
        };
        let wait = (first << (*before).min(10)).min(LONGEST);
        *before += 1;
        self.not_before = if loss == Loss::Busy { now + BUSY } else { now };
        tracing::info!(seconds = wait / 1000, "the socket opens again later");
        self.open_at = Some(now + wait);
    }
}
