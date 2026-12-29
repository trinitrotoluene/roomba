//! How fresh what we show is.

/// A failure matters once the last success is this old.
pub const STALE_AFTER: i64 = 15_000;
/// Without a session to show its age on, the overlay says so itself after this long.
pub const OFFLINE_AFTER: i64 = 30_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Freshness {
    /// Since when we have been trying.
    from: i64,
    succeeded_at: Option<i64>,
    /// The last thing to happen was a failure.
    failing: bool,
}

impl Freshness {
    pub fn new(now: i64) -> Self {
        Self {
            from: now,
            succeeded_at: None,
            failing: false,
        }
    }

    pub fn succeeded(&mut self, now: i64) {
        self.succeeded_at = Some(now);
        self.failing = false;
    }

    pub fn failed(&mut self) {
        self.failing = true;
    }

    /// The clock may have been set back: nothing happened later than now.
    pub fn clock_changed(&mut self, now: i64) {
        self.from = self.from.min(now);
        self.succeeded_at = self.succeeded_at.map(|at| at.min(now));
    }

    /// Whether what we show is old, because nothing new could be read.
    pub fn is_stale(&self, now: i64) -> bool {
        self.failing && self.succeeded_at.is_some_and(|at| now - at >= STALE_AFTER)
    }

    /// Since when there is no connection, once that has lasted.
    pub fn offline_since(&self, now: i64) -> Option<i64> {
        self.waiting_since()
            .filter(|since| now - since >= OFFLINE_AFTER)
    }

    fn waiting_since(&self) -> Option<i64> {
        match self.succeeded_at {
            None => Some(self.from),
            Some(at) => self.failing.then_some(at),
        }
    }

    pub fn deadline(&self, now: i64) -> Option<i64> {
        let since = self.waiting_since()?;
        [since + STALE_AFTER, since + OFFLINE_AFTER]
            .into_iter()
            .find(|&at| at > now)
    }
}
