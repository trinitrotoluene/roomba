//! The stamina of the player's characters that are in the game, with a session or without one.

use crate::data::Stamina;
use crate::freshness::{OFFLINE_AFTER, STALE_AFTER};
use crate::view::overlay::{StaminaListView, StaminaState, StaminaView};

/// Two messages tell the time that is left differently: smaller moves than this aren't shown.
const JITTER: u64 = 2_000;
const SHOWN: usize = 6;
/// An account missing from a message may only be reconnecting. After this it is logged off.
const MISSING_LASTS: i64 = 8_000;
/// Not full for so long, though it never went below nine tenths, is worth showing too. A swing and its rest are shorter.
const COMES_AFTER: i64 = 60_000;
/// Whoever works on once it is full again does so within this: the list needn't go and come back.
const GOES_AFTER: i64 = 30_000;

#[derive(Debug, Default)]
pub struct StaminaList {
    /// Whom the list shows, and after the first six those who wait for a row. Those in the session come first.
    rows: Vec<Row>,
    /// Those logged off, without a row: they may come back as they were.
    away: Vec<Row>,
    /// When the connection that tells of stamina last said anything: until then the figures held.
    heard_at: Option<i64>,
    /// Since when that connection has been gone. The first message about stamina after it ends this.
    cut_off_at: Option<i64>,
    worth: Worth,
}

/// Whether the list is worth showing while nothing else is.
#[derive(Debug, Default)]
struct Worth {
    showing: bool,
    /// Since when it has been otherwise, so far for too short a time: somebody isn't full, or all are.
    since: Option<i64>,
}

/// An account in the game, or one that was.
#[derive(Debug)]
struct Row {
    stamina: Stamina,
    empty_at: Option<i64>,
    /// It ran out and hasn't recovered.
    stuck: bool,
    /// It ran out while there was no connection, and we said so ourselves.
    found_out: bool,
    /// The connection was lost since the last message that had this account.
    unseen: bool,
    missing_since: Option<i64>,
    /// It has been missing for too long.
    offline: bool,
}

/// Worth an alert.
#[derive(Debug, Clone, PartialEq)]
pub struct StaminaNews {
    pub account: String,
    pub name: String,
    pub place: Option<u32>,
    pub what: StaminaChange,
    pub at_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaminaChange {
    Refilled,
    Stuck,
}

impl StaminaList {
    /// The connection that tells of stamina said something. After a loss only stamina itself makes the figures new.
    pub fn heard(&mut self, now: i64) {
        if self.cut_off_at.is_none() {
            self.heard_at = Some(now);
        }
    }

    /// That connection is gone, or couldn't be opened.
    pub fn connection_lost(&mut self, now: i64) {
        self.cut_off_at.get_or_insert(now);
        for row in self.rows.iter_mut().chain(&mut self.away) {
            row.unseen = true;
        }
    }

    /// A whole message. `own`: the signed-in account.
    pub fn read(&mut self, message: Vec<Stamina>, own: Option<&str>, now: i64) -> Vec<StaminaNews> {
        self.heard_at = Some(now);
        self.cut_off_at = None;
        let news = message
            .iter()
            .flat_map(|stamina| self.news_of(stamina, now))
            .collect();
        self.seat(message, own, now);
        news
    }

    /// The server tells once that an account ran out. If that was while we had no connection, we say it.
    fn news_of(&self, stamina: &Stamina, now: i64) -> Vec<StaminaNews> {
        let mut news: Vec<_> = news_in(stamina).collect();
        let mut rows = self.rows.iter().chain(&self.away);
        let Some(last) = rows.find(|row| row.is_of(stamina)) else {
            return news;
        };
        if last.found_out && !has_recovered(stamina) {
            // The server noticed too, but later.
            news.retain(|news| news.what != StaminaChange::Stuck);
        } else if last.ran_out_unseen(stamina) {
            news.push(news_of(stamina, StaminaChange::Stuck, now));
        }
        news
    }

    /// Those of the first message come by name, the player's own before them; who joins later comes last.
    fn seat(&mut self, mut message: Vec<Stamina>, own: Option<&str>, now: i64) {
        let first = self.rows.is_empty();
        for row in &mut self.rows {
            row.missing_since.get_or_insert(now);
        }
        message.sort_by_cached_key(|stamina| {
            let account = &stamina.account;
            (
                !first || own != Some(account.id.as_str()),
                account.name.to_lowercase(),
                account.id.clone(),
            )
        });
        let mut is_new_order = false;
        for stamina in message {
            if let Some(row) = self.rows.iter_mut().find(|row| row.is_of(&stamina)) {
                is_new_order |= row.stamina.in_session != stamina.in_session;
                *row = row_of(stamina, Some(row), now);
            } else {
                let last = self.away.iter().position(|row| row.is_of(&stamina));
                let last = last.map(|index| self.away.remove(index));
                self.rows.push(row_of(stamina, last.as_ref(), now));
                is_new_order = true;
            }
        }
        // Only then: one that was given another's row below keeps it.
        if is_new_order {
            self.rows.sort_by_key(|row| !row.stamina.in_session);
        }
    }

    /// Who is here but has no row takes that of one who isn't, in place. Nobody else moves.
    fn fill_rows(&mut self) {
        let shown = |rows: &[Row]| rows.iter().take(SHOWN).position(|row| row.offline);
        let waiting = |rows: &[Row]| {
            let is_next =
                |(index, row): (usize, &Row)| index >= SHOWN && row.missing_since.is_none();
            rows.iter().enumerate().position(is_next)
        };
        while let (Some(gone), Some(next)) = (shown(&self.rows), waiting(&self.rows)) {
            let next = self.rows.remove(next);
            self.rows.push(next);
            // The last one takes its place.
            let gone = self.rows.swap_remove(gone);
            self.rows.push(gone);
        }
    }

    /// Another session runs, or none: nobody keeps a row for having been in the last.
    pub fn session_changed(&mut self) {
        self.let_go(|row| row.offline);
    }

    fn let_go(&mut self, goes: impl Fn(&Row) -> bool) {
        let (gone, rows) = std::mem::take(&mut self.rows).into_iter().partition(goes);
        self.rows = rows;
        self.away.extend::<Vec<Row>>(gone);
    }

    /// What time alone changes. While a session runs, who logs off from it keeps the row.
    pub fn tick(&mut self, session_runs: bool, now: i64) {
        for row in &mut self.rows {
            row.offline |= row
                .missing_since
                .is_some_and(|since| now - since >= MISSING_LASTS);
        }
        self.let_go(|row| row.offline && !(session_runs && row.stamina.in_session));
        self.fill_rows();
        self.worth.look(&self.rows, now);
    }

    /// The clock may have been set back: nothing happened later than now.
    pub fn clock_changed(&mut self, now: i64) {
        self.heard_at = self.heard_at.map(|at| at.min(now));
        self.cut_off_at = self.cut_off_at.map(|at| at.min(now));
        self.worth.since = self.worth.since.map(|at| at.min(now));
        for row in &mut self.rows {
            row.missing_since = row.missing_since.map(|at| at.min(now));
        }
    }

    /// When something changes by itself.
    pub fn deadline(&self, now: i64) -> Option<i64> {
        let missing = self.rows.iter().filter(|row| !row.offline);
        let missing = missing.filter_map(|row| Some(row.missing_since? + MISSING_LASTS));
        let cut_off = self.cut_off_at.filter(|_| !self.rows.is_empty());
        let grows_old = cut_off.into_iter().flat_map(|at| {
            let times = [at + STALE_AFTER, at + OFFLINE_AFTER];
            times.into_iter().filter(|&at| at > now)
        });
        missing.chain(grows_old).chain(self.worth.deadline()).min()
    }

    /// The figures are so old that they say nothing by themselves.
    pub fn is_lost(&self, now: i64) -> bool {
        self.cut_off_at.is_some_and(|at| now - at >= OFFLINE_AFTER)
    }

    /// None: no character is in the game.
    pub fn view(&self, now: i64) -> Option<StaminaListView> {
        let is_stale = self.cut_off_at.is_some_and(|at| now - at >= STALE_AFTER);
        (!self.rows.is_empty()).then(|| StaminaListView {
            characters: self.rows.iter().take(SHOWN).map(Row::view).collect(),
            more: self.rows.len().saturating_sub(SHOWN),
            worth_showing: self.worth.showing,
            stale_since_ms: self.heard_at.filter(|_| is_stale),
        })
    }
}

impl Worth {
    /// It comes at once when a character is below nine tenths, and else after a while; it goes a while after all are full.
    fn look(&mut self, rows: &[Row], now: i64) {
        let here = || rows.iter().filter(|row| !row.offline);
        let is_full = here().all(|row| row.stamina.now >= row.stamina.max);
        if here().next().is_none() {
            *self = Self::default();
        } else if self.showing != is_full {
            self.since = None;
        } else {
            let since = *self.since.get_or_insert(now);
            let is_low = here().any(|row| !is_nearly_full(&row.stamina));
            if is_low || now - since >= self.waits() {
                *self = Self {
                    showing: !self.showing,
                    since: None,
                };
            }
        }
    }

    fn waits(&self) -> i64 {
        if self.showing {
            GOES_AFTER
        } else {
            COMES_AFTER
        }
    }

    fn deadline(&self) -> Option<i64> {
        Some(self.since? + self.waits())
    }
}

pub fn news_in(stamina: &Stamina) -> impl Iterator<Item = StaminaNews> {
    [
        (StaminaChange::Refilled, stamina.refilled_at_ms),
        (StaminaChange::Stuck, stamina.stuck_at_ms),
    ]
    .into_iter()
    .filter_map(move |(what, at)| Some(news_of(stamina, what, at?)))
}

fn news_of(stamina: &Stamina, what: StaminaChange, at_ms: i64) -> StaminaNews {
    StaminaNews {
        account: stamina.account.id.clone(),
        name: stamina.account.name.clone(),
        place: stamina.place,
        what,
        at_ms,
    }
}

/// It has more than a tenth, so it isn't out of stamina any more.
pub fn has_recovered(stamina: &Stamina) -> bool {
    f64::from(stamina.now) > (f64::from(stamina.max) / 10.0).round()
}

/// It has nine tenths at least: that it was full is still news.
pub fn is_nearly_full(stamina: &Stamina) -> bool {
    i64::from(stamina.now) * 10 >= i64::from(stamina.max) * 9
}

fn steady(new: Option<i64>, old: Option<i64>) -> Option<i64> {
    let is_same = |new: &i64| old.is_some_and(|old| new.abs_diff(old) < JITTER);
    if new.as_ref().is_some_and(is_same) {
        old
    } else {
        new
    }
}

fn row_of(mut stamina: Stamina, last: Option<&Row>, now: i64) -> Row {
    let empty_at = stamina
        .empty_in_seconds
        .map(|seconds| now + i64::from(seconds) * 1000);
    let empty_at = steady(empty_at, last.and_then(|last| last.empty_at));
    stamina.starving_at_ms = steady(
        stamina.starving_at_ms,
        last.and_then(|last| last.stamina.starving_at_ms),
    );
    let recovered = has_recovered(&stamina);
    let found_out = last.is_some_and(|last| last.found_out || last.ran_out_unseen(&stamina));
    let stuck = found_out || stamina.stuck_at_ms.is_some() || last.is_some_and(|last| last.stuck);
    Row {
        stuck: stuck && !recovered,
        found_out: found_out && !recovered,
        unseen: false,
        empty_at,
        missing_since: None,
        offline: false,
        stamina,
    }
}

impl Row {
    fn is_of(&self, stamina: &Stamina) -> bool {
        self.stamina.account.id == stamina.account.id
    }

    fn is_out(&self) -> bool {
        self.stamina.now <= 0 || self.stuck
    }

    /// It wasn't out before the connection was lost, is now, and the server doesn't say so in this message.
    fn ran_out_unseen(&self, stamina: &Stamina) -> bool {
        self.unseen && !self.is_out() && stamina.now <= 0 && stamina.stuck_at_ms.is_none()
    }

    fn view(&self) -> StaminaView {
        let Stamina {
            account, now, max, ..
        } = &self.stamina;
        StaminaView {
            id: account.id.clone(),
            name: account.name.clone(),
            place: self.stamina.place,
            in_session: self.stamina.in_session,
            now: *now,
            max: *max,
            state: if self.offline {
                StaminaState::Offline
            } else if self.is_out() {
                StaminaState::Out
            } else if now >= max {
                StaminaState::Full
            } else if let Some(empty_at_ms) = self.empty_at {
                StaminaState::Draining { empty_at_ms }
            } else {
                StaminaState::Idle
            },
            starving_at_ms: self.stamina.starving_at_ms.filter(|_| !self.offline),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Account;

    /// Any time will do.
    const START: i64 = 1_800_000_000_000;

    fn stamina(name: &str, now: i32, in_session: bool) -> Stamina {
        Stamina {
            account: Account {
                id: name.to_owned(),
                name: name.to_owned(),
            },
            now,
            max: 200,
            empty_in_seconds: None,
            refilled_at_ms: None,
            stuck_at_ms: None,
            in_session,
            place: None,
            starving_at_ms: None,
        }
    }

    /// A message with these characters, whose names are their ids. The player's own is "own", and those after "|" aren't in
    /// the session, which runs if there is one.
    fn see(list: &mut StaminaList, here: &str, now: i64) {
        let (inside, outside) = here.split_once('|').unwrap_or(("", here));
        let of = |names: &str, in_session| {
            let names = names.split_whitespace();
            names
                .map(|name| stamina(name, 100, in_session))
                .collect::<Vec<_>>()
        };
        let message = [of(outside, false), of(inside, true)].concat();
        list.read(message, Some("own"), now);
        list.tick(here.contains('|'), now);
    }

    /// The rows from the first, those who are offline in brackets, and how many have none.
    fn rows(list: &StaminaList) -> String {
        let view = list.view(START).unwrap();
        let rows = view.characters.iter().map(|row| match row.state {
            StaminaState::Offline => format!("({})", row.name),
            _ => row.name.clone(),
        });
        let rows: Vec<String> = rows.collect();
        format!("{} +{}", rows.join(" "), view.more)
    }

    #[test]
    fn characters_keep_their_rows_unless_one_who_is_here_needs_it() {
        let mut list = StaminaList::default();
        see(&mut list, "d own c|", START);
        assert_eq!(rows(&list), "own c d +0");
        see(&mut list, "d a b own|", START + 1_000);
        assert_eq!(rows(&list), "own c d a b +0");
        assert_eq!(list.deadline(START + 1_000), Some(START + 9_000));
        list.tick(true, START + 9_000);
        assert_eq!(rows(&list), "own (c) d a b +0");

        // "e" has the last row, and "f" takes that of "c", which waits when it is back.
        see(&mut list, "own a b d e f|", START + 10_000);
        assert_eq!(rows(&list), "own f d a b e +1");
        see(&mut list, "own a b c d e f|", START + 11_000);
        assert_eq!(rows(&list), "own f d a b e +1");
        see(&mut list, "own b c d e f|", START + 12_000);
        list.tick(true, START + 20_000);
        assert_eq!(rows(&list), "own f d c b e +1");

        list.session_changed();
        assert_eq!(rows(&list), "own f d c b e +0");
    }

    #[test]
    fn those_in_the_session_come_first_and_only_they_keep_a_row_once_logged_off() {
        let mut list = StaminaList::default();
        see(&mut list, "own a b", START);
        assert_eq!(rows(&list), "own a b +0");
        // It starts, with two of them.
        see(&mut list, "b a|own", START + 1_000);
        assert_eq!(rows(&list), "a b own +0");
        see(&mut list, "b|", START + 2_000);
        list.tick(true, START + 10_000);
        assert_eq!(rows(&list), "(a) b +0");
        // It ends.
        list.tick(false, START + 11_000);
        assert_eq!(rows(&list), "b +0");
        see(&mut list, "", START + 12_000);
        list.tick(false, START + 20_000);
        assert_eq!(list.view(START + 20_000), None);
    }

    /// Whether the list shows by itself, as "Miri" has so much after so many seconds.
    fn shows(steps: &[(i64, i32, bool)]) {
        let mut list = StaminaList::default();
        for &(second, now, expected) in steps {
            let now_ms = START + second * 1_000;
            // Between two messages it wakes by itself.
            while let Some(at) = list.deadline(now_ms).filter(|&at| at < now_ms) {
                list.tick(false, at);
            }
            let message = vec![stamina("own", 200, false), stamina("Miri", now, false)];
            list.read(message, Some("own"), now_ms);
            list.tick(false, now_ms);
            let view = list.view(now_ms).unwrap();
            assert_eq!(view.worth_showing, expected, "after {second} seconds");
        }
    }

    #[test]
    fn a_swing_or_two_do_not_bring_the_list_and_a_short_rest_does_not_take_it_away() {
        // About full, whatever the pace.
        shows(&[
            (0, 200, false),
            (1, 190, false),
            (50, 199, false),
            (51, 200, false),
            (52, 190, false),
            (111, 198, false),
            (112, 198, true),
        ]);
        // At work, with a rest of less than half a minute.
        shows(&[
            (0, 181, false),
            (1, 179, true),
            (5, 195, true),
            (6, 200, true),
            (35, 200, true),
            (35, 198, true),
            (36, 200, true),
            (65, 200, true),
            (66, 200, false),
            (67, 199, false),
        ]);
    }
}
