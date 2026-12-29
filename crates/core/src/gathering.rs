//! The running gathering session: its clock, and what it gained between two readings.

use std::collections::HashMap;

use crate::catalogue::Catalogue;
use crate::data::Reading;
use crate::freshness::STALE_AFTER;
use crate::view::overlay::{GainView, GatheredView, GatheringView};

/// A session ends by itself after this long, and its clock stops there.
const LONGEST: i64 = 12 * 60 * 60 * 1000;
/// Two readings of one clock differ by how long each was on its way: smaller moves than this aren't shown.
const JITTER: i64 = 2_000;
const GAIN_LASTS: i64 = 60_000;
/// How many items show besides those gained lately.
const MOST_GATHERED: usize = 2;

#[derive(Debug, Default)]
pub struct Gathering {
    session: Option<Session>,
}

#[derive(Debug)]
struct Session {
    id: String,
    clock_zero: i64,
    read_at: i64,
    /// The last question since that reading got no answer, or was refused.
    missed: bool,
    /// None if it has items but none of them has a price.
    worth: Option<f64>,
    hourly: Option<f64>,
    tracked_seconds: i64,
    items: HashMap<String, Gathered>,
}

/// What the session has of one item.
#[derive(Debug, Clone, Copy)]
struct Gathered {
    total: i64,
    last_gain: Option<GainView>,
    /// A reading since the last gain showed no more of it.
    paused: bool,
}

impl Gathering {
    /// A new reading, or none: no session runs.
    pub fn read(&mut self, reading: Option<Reading>, now: i64) {
        let Some(reading) = reading else {
            self.session = None;
            return;
        };
        // The first reading of a session is the baseline: it shows no gains.
        let last = self.session.take().filter(|last| last.id == reading.id);
        let items = gathered(&reading, last.as_ref().map(|last| &last.items), now);
        // The server can say any number.
        let elapsed = reading.elapsed_seconds.saturating_mul(1000);
        let mut clock_zero = now - elapsed.clamp(0, LONGEST);
        if let Some(last) = last
            && (last.clock_zero - clock_zero).abs() < JITTER
        {
            clock_zero = last.clock_zero;
        }
        let unpriced =
            !reading.items.is_empty() && reading.items.iter().all(|item| item.worth.is_none());
        self.session = Some(Session {
            id: reading.id,
            clock_zero,
            read_at: now,
            missed: false,
            worth: (!unpriced).then_some(reading.worth),
            hourly: reading.hourly,
            tracked_seconds: reading.tracked_seconds.max(0),
            items,
        });
    }

    /// It was asked for, and there is no reading. The last figures stay, and say their age once they are old.
    pub fn missed(&mut self) {
        if let Some(session) = &mut self.session {
            session.missed = true;
        }
    }

    /// The clock may have been set back: nothing happened later than now.
    pub fn clock_changed(&mut self, now: i64) {
        if let Some(session) = &mut self.session {
            session.read_at = session.read_at.min(now);
            session.clock_zero = session.clock_zero.min(now);
            for item in session.items.values_mut() {
                if let Some(gain) = &mut item.last_gain {
                    gain.at_ms = gain.at_ms.min(now);
                }
            }
        }
    }

    /// When something changes by itself.
    pub fn deadline(&self, now: i64) -> Option<i64> {
        let session = self.session.as_ref()?;
        let stops = Some(session.clock_zero + LONGEST).filter(|&at| at > now);
        let stale = Some(session.read_at + STALE_AFTER).filter(|&at| session.missed && at > now);
        let fades = session.items.values().filter_map(|item| {
            let fades = item.last_gain?.at_ms + GAIN_LASTS;
            (fades > now).then_some(fades)
        });
        fades.chain(stops).chain(stale).min()
    }

    /// The running session's id.
    pub fn session(&self) -> Option<&str> {
        self.session.as_ref().map(|session| session.id.as_str())
    }

    /// When a reading last showed more of it.
    pub fn gained_at(&self, item: &str) -> Option<i64> {
        let session = self.session.as_ref()?;
        let gain = session.items.get(item)?.last_gain;
        gain.map(|gain| gain.at_ms)
    }

    /// How long it has run.
    pub fn elapsed(&self, now: i64) -> i64 {
        self.session
            .as_ref()
            .map_or(0, |session| now - session.clock_zero)
    }

    /// Its figures, as the page receives them.
    pub fn view(&self, catalogue: &Catalogue, now: i64) -> Option<GatheringView> {
        let session = self.session.as_ref()?;
        let items = shown(&session.items, now).into_iter();
        Some(GatheringView {
            clock_zero_ms: session.clock_zero,
            clock_stopped: now - session.clock_zero >= LONGEST,
            // A price can have a fraction, coins have none.
            worth: session.worth.map(f64::round),
            hourly: session.hourly.filter(|_| session.worth.is_some()),
            tracked_seconds: session.tracked_seconds,
            items: items
                .map(|(key, item)| GatheredView {
                    item: catalogue.item(key),
                    total: item.total,
                    last_gain: item.last_gain,
                })
                .collect(),
            read_at_ms: session.read_at,
            stale: session.missed && now - session.read_at >= STALE_AFTER,
        })
    }
}

/// `before`: what the last reading of this session had. The first shows no gains.
fn gathered(
    reading: &Reading,
    before: Option<&HashMap<String, Gathered>>,
    now: i64,
) -> HashMap<String, Gathered> {
    let items = reading.items.iter().filter(|item| item.quantity > 0);
    items
        .map(|item| {
            let last = before.and_then(|before| before.get(&item.key));
            let total = item.quantity;
            let gathered = match before {
                Some(_) => gathered_since(last, total, now),
                None => Gathered {
                    total,
                    last_gain: None,
                    paused: false,
                },
            };
            (item.key.clone(), gathered)
        })
        .collect()
}

fn gathered_since(last: Option<&Gathered>, total: i64, now: i64) -> Gathered {
    let rise = total - last.map_or(0, |last| last.total);
    let gain = last.and_then(|last| last.last_gain);
    if rise <= 0 {
        // It may have fallen, as the server can judge a gain again.
        let last_gain = gain.map(|gain| GainView {
            quantity: gain.quantity.min(total),
            ..gain
        });
        return Gathered {
            total,
            last_gain,
            paused: true,
        };
    }
    let paused = last.is_some_and(|last| last.paused);
    let goes_on = gain.filter(|gain| !paused || now - gain.at_ms < GAIN_LASTS);
    Gathered {
        total,
        last_gain: Some(GainView {
            quantity: rise + goes_on.map_or(0, |gain| gain.quantity),
            at_ms: now,
        }),
        paused: false,
    }
}

/// Those gained in the last minute, and the most gathered of the others.
fn shown(items: &HashMap<String, Gathered>, now: i64) -> Vec<(&String, &Gathered)> {
    let is_recent = |item: &Gathered| {
        item.last_gain
            .is_some_and(|gain| now - gain.at_ms < GAIN_LASTS)
    };
    let mut all: Vec<_> = items.iter().collect();
    // Of equal totals always the same comes first.
    all.sort_by_key(|&(key, item)| (!is_recent(item), std::cmp::Reverse(item.total), key));
    let recent = all.iter().filter(|(_, item)| is_recent(item)).count();
    all.truncate(recent + MOST_GATHERED);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Any time will do.
    const START: i64 = 1_800_000_000_000;

    fn read(gathering: &mut Gathering, session: &str, items: &[(&str, i64)], now: i64) {
        let items = items.iter().map(|&(key, quantity)| crate::data::Gathered {
            key: key.to_owned(),
            quantity,
            worth: None,
        });
        let reading = Reading {
            id: session.to_owned(),
            elapsed_seconds: 600,
            tracked_seconds: 600,
            worth: 0.0,
            hourly: None,
            items: items.collect(),
        };
        gathering.read(Some(reading), now);
    }

    /// The last gain of the only item: how much, and how many seconds after the start.
    fn gain(gathering: &Gathering) -> Option<(i64, i64)> {
        let view = gathering.view(&Catalogue::default(), START)?;
        let gain = view.items.first()?.last_gain?;
        Some((gain.quantity, (gain.at_ms - START) / 1_000))
    }

    #[test]
    fn gains_add_up_until_there_was_a_pause_and_a_minute_has_passed() {
        let mut gathering = Gathering::default();
        for (second, total, expected) in [
            // What was there before isn't gained.
            (0, 10, None),
            (10, 13, Some((3, 10))),
            // No pause: a minute alone changes nothing.
            (80, 15, Some((5, 80))),
            // A pause of less than a minute neither.
            (90, 15, Some((5, 80))),
            (100, 16, Some((6, 100))),
            (110, 16, Some((6, 100))),
            (160, 20, Some((4, 160))),
            // It fell: never more than there is.
            (170, 3, Some((3, 160))),
            (180, 0, None),
        ] {
            read(&mut gathering, "a", &[("1", total)], START + second * 1_000);
            assert_eq!(gain(&gathering), expected, "after {second} seconds");
        }
        read(&mut gathering, "a", &[("1", 5)], START + 190_000);
        assert_eq!(gain(&gathering), Some((5, 190)));
        read(&mut gathering, "b", &[("1", 9)], START + 200_000);
        assert_eq!(gain(&gathering), None);
    }

    #[test]
    fn items_are_all_the_recent_ones_and_the_two_most_gathered_others() {
        let mut gathering = Gathering::default();
        let before = [("a", 5), ("b", 9), ("d", 7), ("c", 7), ("e", 1), ("f", 1)];
        read(&mut gathering, "a", &before, START);
        let after = [("a", 5), ("b", 9), ("d", 7), ("c", 7), ("e", 2), ("f", 3)];
        read(&mut gathering, "a", &after, START + 1_000);
        let keys = |now| {
            let view = gathering.view(&Catalogue::default(), now).unwrap();
            let items = view.items.into_iter();
            items.map(|item| item.item.key).collect::<Vec<_>>()
        };
        assert_eq!(keys(START + 60_999), ["f", "e", "b", "c"]);
        assert_eq!(gathering.deadline(START + 1_000), Some(START + 61_000));
        assert_eq!(keys(START + 61_000), ["b", "c"]);
    }
}
