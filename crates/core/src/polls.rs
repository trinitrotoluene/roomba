//! What is asked of the API over and over, and when to ask again.

use crate::jobs::{Job, Ticket};

const SECOND: i64 = 1_000;
const MINUTE: i64 = 60 * SECOND;
/// Failures double the wait, up to this.
const LONGEST_WAIT: i64 = 5 * MINUTE;

pub const ORDERS_EVERY: i64 = 2 * MINUTE;
pub const SITE_ALERTS_EVERY: i64 = MINUTE;
pub const ACCOUNTS_EVERY: i64 = 60 * MINUTE;

/// How often to ask whether a session runs, while none does. The player who has just started one is waiting to see it.
pub fn running_every(in_front: bool) -> i64 {
    if in_front { 10 * SECOND } else { MINUTE }
}

/// How often to read a running session.
pub fn reading_every(elapsed: i64, in_front: bool) -> i64 {
    if !in_front {
        MINUTE
    } else if elapsed < 2 * MINUTE {
        5 * SECOND
    } else {
        30 * SECOND
    }
}

/// The same while the server tells of it unasked: only in case it stops to, with the connection still there.
pub const TOLD_SESSION_EVERY: i64 = 5 * MINUTE;

/// Everything that is asked over and over. The lists of them are in this type alone, and name every field: a new poll
/// doesn't compile until each list says what becomes of it.
#[derive(Debug, Default)]
pub struct Polls {
    /// Whether a gathering session runs, or how the running one stands.
    pub gathering: Poll,
    pub accounts: Poll,
    pub orders: Poll,
    pub site_alerts: Poll,
    pub catalogue: Poll,
}

impl Polls {
    fn all(&self) -> [&Poll; 5] {
        let Self {
            gathering,
            accounts,
            orders,
            site_alerts,
            catalogue,
        } = self;
        [gathering, accounts, orders, site_alerts, catalogue]
    }

    /// Those that ask about the signed-in account. The catalogue is the same for everyone, so it keeps its time when
    /// the player signs out or the game closes.
    fn of_the_account(&mut self) -> [&mut Poll; 4] {
        let Self {
            gathering,
            accounts,
            orders,
            site_alerts,
            catalogue: _,
        } = self;
        [gathering, accounts, orders, site_alerts]
    }

    /// Asks everything about the account again, now.
    pub fn restart(&mut self, now: i64) {
        for poll in self.of_the_account() {
            poll.restart(now);
        }
    }

    /// Asks nothing more about the account, and drops the answers still on their way.
    pub fn stop(&mut self) {
        for poll in self.of_the_account() {
            poll.stop();
        }
    }

    /// The server can be reached again: what failed needn't wait out its turn.
    pub fn retry_failed(&mut self, now: i64) {
        self.catalogue.retry_if_failed(now);
        for poll in self.of_the_account() {
            poll.retry_if_failed(now);
        }
    }

    /// Starts the jobs that are due. `start` gives the ticket that the answer will carry.
    pub fn start_due(&mut self, now: i64, gathers: bool, mut start: impl FnMut(Job) -> Ticket) {
        let Self {
            gathering,
            accounts,
            orders,
            site_alerts,
            catalogue,
        } = self;
        let about_gathering = if gathers { Job::Reading } else { Job::Running };
        for (poll, job) in [
            (gathering, about_gathering),
            (accounts, Job::Accounts),
            (orders, Job::Orders),
            (site_alerts, Job::SiteAlerts),
            (catalogue, Job::Catalogue),
        ] {
            if poll.is_due(now) {
                poll.ask(start(job));
            }
        }
    }

    /// When the next one is due.
    pub fn deadline(&self) -> Option<i64> {
        self.all().into_iter().filter_map(Poll::deadline).min()
    }
}

/// One thing that is asked over and over. Not started, it never comes due.
#[derive(Debug, Default)]
pub struct Poll {
    due: Option<i64>,
    /// The ticket of the answer that it is waiting for.
    asked: Option<Ticket>,
    /// How many failures there were in a row.
    failures: u32,
    /// Asked for while an answer was on its way.
    sooner: Option<i64>,
}

impl Poll {
    /// Due now, whatever was before: an answer still on its way is dropped.
    pub fn restart(&mut self, now: i64) {
        *self = Self {
            due: Some(now),
            ..Self::default()
        };
    }

    /// Asks nothing until it is restarted, and drops an answer on its way.
    pub fn stop(&mut self) {
        *self = Self::default();
    }

    pub fn is_due(&self, now: i64) -> bool {
        self.asked.is_none() && self.due.is_some_and(|due| due <= now)
    }

    pub fn deadline(&self) -> Option<i64> {
        self.due.filter(|_| self.asked.is_none())
    }

    /// It was asked for, and this ticket will bring the answer.
    pub fn ask(&mut self, ticket: Ticket) {
        self.asked = Some(ticket);
    }

    pub fn is_asked(&self) -> bool {
        self.asked.is_some()
    }

    pub fn has_failed(&self) -> bool {
        self.failures > 0
    }

    pub fn retry_if_failed(&mut self, now: i64) {
        if self.has_failed() {
            self.hasten(now);
        }
    }

    /// Not later than `at`.
    pub fn hasten(&mut self, at: i64) {
        let time = if self.asked.is_some() {
            &mut self.sooner
        } else {
            &mut self.due
        };
        *time = Some(time.map_or(at, |due| due.min(at)));
    }

    /// Takes the answer with this ticket. Returns false if nobody waits for it, so that it must be dropped.
    pub fn answered(&mut self, ticket: Ticket) -> bool {
        let awaited = self.asked == Some(ticket);
        if awaited {
            self.asked = None;
            self.due = None;
        }
        awaited
    }

    /// Plans the next turn, after an answer or a failure.
    pub fn plan(&mut self, now: i64, every: i64, succeeded: bool, random: &mut Random) {
        self.failures = if succeeded { 0 } else { self.failures + 1 };
        let wait = if succeeded {
            every
        } else {
            // Something asked once an hour needn't fail for an hour.
            let first = every.min(MINUTE);
            (first << self.failures.min(10)).min(LONGEST_WAIT)
        };
        // Not all at the same moment after a restart of the server.
        let due = now + wait + random.up_to(wait / 10);
        self.due = Some(self.sooner.take().map_or(due, |sooner| sooner.min(due)));
    }
}

/// Random numbers, good enough to spread requests and for nothing else.
#[derive(Debug)]
pub struct Random(u64);

impl Random {
    pub fn new(seed: i64) -> Self {
        Self(seed.unsigned_abs() | 1)
    }

    pub fn up_to(&mut self, most: i64) -> i64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        let most = most.unsigned_abs();
        i64::try_from(self.0 % (most + 1)).unwrap_or(0)
    }
}
