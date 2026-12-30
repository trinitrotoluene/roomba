//! The running gathering session, or what is gathered without one: its clock, and what it gained between two readings.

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
/// Without a session we are told every 30 seconds at least. After this long without a word nobody knows whether it goes on.
const TOLD_FOR: i64 = 75_000;
/// Two readings without a session are of the same gathering if it began at the same time, but for how long each was on its way.
const SAME_WITHIN: i64 = 60_000;
/// How many items show besides those gained lately.
const MOST_GATHERED: usize = 2;

#[derive(Debug, Default)]
pub struct Gathering {
    now: Option<Gathers>,
    /// This connection said last that nothing is gathered: what it tells of next has just begun.
    is_none: bool,
}

#[derive(Debug)]
struct Gathers {
    /// The session's. None: none runs.
    id: Option<String>,
    clock_zero: i64,
    read_at: i64,
    /// The last question since that reading got no answer, or was refused.
    missed: bool,
    /// None if it has items but none of them has a price.
    worth: Option<f64>,
    hourly: Option<f64>,
    tracked_seconds: i64,
    items: HashMap<String, Gathered>,
    /// What monsters gave. None: no reading said.
    loot: Option<HashMap<String, Gathered>>,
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
    /// A new reading, or none: no session runs, and nothing is gathered without one. `is_kept`: a session of it has just begun with
    /// what was gathered without one, as the player asked.
    pub fn read(&mut self, reading: Option<Reading>, is_kept: bool, now: i64) {
        let was_none = std::mem::replace(&mut self.is_none, reading.is_none());
        let last = self.now.take();
        let Some(reading) = reading else {
            return;
        };
        // The server can say any number.
        let elapsed = reading.elapsed_seconds.saturating_mul(1000);
        let mut clock_zero = now - elapsed.clamp(0, LONGEST);
        let last = last.filter(|last| {
            let apart = (last.clock_zero - clock_zero).abs();
            match (&last.id, &reading.id) {
                (None, None) => apart < SAME_WITHIN,
                (None, Some(_)) => is_kept && apart < SAME_WITHIN,
                (had, id) => had == id,
            }
        });
        // The first reading is the baseline and shows no gains, unless all of it was gathered as we listened.
        let nothing = HashMap::new();
        let has_begun = was_none && reading.id.is_none();
        let before = last.as_ref().map(|last| &last.items);
        let items = gathered(
            &reading.items,
            before.or(has_begun.then_some(&nothing)),
            now,
        );
        let before = last.as_ref().and_then(|last| last.loot.as_ref());
        let loot = match &reading.loot {
            Some(loot) => Some(gathered(
                loot,
                before.or(has_begun.then_some(&nothing)),
                now,
            )),
            None => before.cloned(),
        };
        if let Some(last) = last
            && (last.id != reading.id || (last.clock_zero - clock_zero).abs() < JITTER)
        {
            clock_zero = last.clock_zero;
        }
        let unpriced =
            !reading.items.is_empty() && reading.items.iter().all(|item| item.worth.is_none());
        self.now = Some(Gathers {
            id: reading.id,
            clock_zero,
            read_at: now,
            missed: false,
            worth: (!unpriced).then_some(reading.worth),
            hourly: reading.hourly,
            tracked_seconds: reading.tracked_seconds.max(0),
            items,
            loot,
        });
    }

    /// It was asked for, and there is no reading. The last figures stay, and say their age once they are old.
    pub fn missed(&mut self) {
        if let Some(gathers) = &mut self.now {
            gathers.missed = true;
        }
    }

    /// A session can still be asked for.
    pub fn connection_lost(&mut self) {
        if self.session().is_none() {
            self.missed();
        }
    }

    /// Of what the first message has nobody can say when it was gathered.
    pub fn connection_opened(&mut self) {
        self.is_none = false;
    }

    /// The clock may have been set back: nothing happened later than now.
    pub fn clock_changed(&mut self, now: i64) {
        if let Some(gathers) = &mut self.now {
            gathers.read_at = gathers.read_at.min(now);
            gathers.clock_zero = gathers.clock_zero.min(now);
            let loot = gathers.loot.iter_mut().flat_map(HashMap::values_mut);
            for item in gathers.items.values_mut().chain(loot) {
                if let Some(gain) = &mut item.last_gain {
                    gain.at_ms = gain.at_ms.min(now);
                }
            }
        }
    }

    /// When something changes by itself.
    pub fn deadline(&self, now: i64) -> Option<i64> {
        let gathers = self.now.as_ref()?;
        let stops = Some(gathers.clock_zero + LONGEST).filter(|&at| at > now);
        let stale = Some(gathers.read_at + STALE_AFTER).filter(|&at| gathers.missed && at > now);
        let goes = gathers.goes_at().filter(|&at| at > now);
        let loot = gathers.loot.iter().flat_map(HashMap::values);
        let fades = gathers.items.values().chain(loot).filter_map(|item| {
            let fades = item.last_gain?.at_ms + GAIN_LASTS;
            (fades > now).then_some(fades)
        });
        fades.chain(stops).chain(stale).chain(goes).min()
    }

    /// When it began, by our clock.
    pub fn began_at(&self) -> Option<i64> {
        self.now.as_ref().map(|gathers| gathers.clock_zero)
    }

    /// The running session's id. None: none runs, whatever is gathered.
    pub fn session(&self) -> Option<&str> {
        self.now.as_ref()?.id.as_deref()
    }

    /// When a reading last showed more of it, as loot too.
    pub fn gained_at(&self, item: &str) -> Option<i64> {
        let gathers = self.now.as_ref()?;
        let loot = gathers.loot.as_ref().and_then(|loot| loot.get(item));
        let had = gathers.items.get(item).into_iter().chain(loot);
        had.filter_map(|item| Some(item.last_gain?.at_ms)).max()
    }

    /// How long the session has run.
    pub fn elapsed(&self, now: i64) -> i64 {
        let session = self.now.as_ref().filter(|it| it.id.is_some());
        session.map_or(0, |session| now - session.clock_zero)
    }

    /// Its figures, as the page receives them.
    pub fn view(&self, catalogue: &Catalogue, now: i64) -> Option<GatheringView> {
        let gathers = self.now.as_ref()?;
        if gathers.goes_at().is_some_and(|at| at <= now) {
            return None;
        }
        let shown = |items| {
            let items = shown(items, now).into_iter();
            items
                .map(|(key, item)| GatheredView {
                    item: catalogue.item(key),
                    total: item.total,
                    last_gain: item.last_gain,
                })
                .collect()
        };
        Some(GatheringView {
            no_session: gathers.id.is_none(),
            clock_zero_ms: gathers.clock_zero,
            clock_stopped: now - gathers.clock_zero >= LONGEST,
            // A price can have a fraction, coins have none.
            worth: gathers.worth.map(f64::round),
            hourly: gathers.hourly.filter(|_| gathers.worth.is_some()),
            tracked_seconds: gathers.tracked_seconds,
            items: shown(&gathers.items),
            loot: gathers.loot.as_ref().map(shown).unwrap_or_default(),
            read_at_ms: gathers.read_at,
            stale: gathers.missed && now - gathers.read_at >= STALE_AFTER,
        })
    }
}

impl Gathers {
    /// When it is too old to show. A session's figures stay, and say their age.
    fn goes_at(&self) -> Option<i64> {
        self.id.is_none().then_some(self.read_at + TOLD_FOR)
    }
}

/// `before`: what there was of it at the last reading. None: nobody knows, and it shows no gains.
fn gathered(
    items: &[crate::data::Gathered],
    before: Option<&HashMap<String, Gathered>>,
    now: i64,
) -> HashMap<String, Gathered> {
    let items = items.iter().filter(|item| item.quantity > 0);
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

    /// With "" no session runs.
    fn read(gathering: &mut Gathering, session: &str, items: &[(&str, i64)], now: i64) {
        read_of(gathering, session, items, false, now);
    }

    fn read_of(
        gathering: &mut Gathering,
        session: &str,
        items: &[(&str, i64)],
        is_kept: bool,
        now: i64,
    ) {
        let items = items.iter().map(|&(key, quantity)| crate::data::Gathered {
            key: key.to_owned(),
            quantity,
            worth: None,
        });
        let reading = Reading {
            loot: None,
            id: Some(session.to_owned()).filter(|id| !id.is_empty()),
            elapsed_seconds: 600,
            tracked_seconds: 600,
            worth: 0.0,
            hourly: None,
            items: items.collect(),
        };
        gathering.read(Some(reading), is_kept, now);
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
    fn what_begins_without_a_session_is_all_gained_unless_it_began_before_we_listened() {
        let mut gathering = Gathering::default();
        read(&mut gathering, "", &[("1", 6)], START);
        assert_eq!(gain(&gathering), None);
        // Told late, and still the same.
        read(&mut gathering, "", &[("1", 9)], START + 5_000);
        assert_eq!(gain(&gathering), Some((3, 5)));

        gathering.read(None, false, START + 10_000);
        read(&mut gathering, "", &[("1", 4)], START + 20_000);
        assert_eq!(gain(&gathering), Some((4, 20)));
        // A session from zero begins with what it has, whatever was gathered before it.
        read(&mut gathering, "a", &[("1", 9)], START + 81_000);
        assert_eq!(gain(&gathering), None);
        assert_eq!(gathering.session(), Some("a"));

        gathering.read(None, false, START + 82_000);
        gathering.connection_opened();
        read(&mut gathering, "", &[("1", 5)], START + 90_000);
        assert_eq!(gain(&gathering), None);
    }

    #[test]
    fn loot_is_gained_as_items_are_and_beside_them_unless_nobody_knew_what_there_was() {
        let of = |loot: Option<i64>| Reading {
            id: Some("a".to_owned()),
            elapsed_seconds: 600,
            tracked_seconds: 600,
            worth: 0.0,
            hourly: None,
            items: Vec::new(),
            loot: loot.map(|quantity| {
                vec![crate::data::Gathered {
                    key: "1".to_owned(),
                    quantity,
                    worth: None,
                }]
            }),
        };
        let mut gathering = Gathering::default();
        for (second, loot, expected) in [
            (0, None, None),
            (10, Some(4), None),
            (20, Some(5), Some((1, 20))),
            // A session that was asked for doesn't say.
            (30, None, Some((1, 20))),
            (40, Some(7), Some((3, 40))),
        ] {
            let now = START + second * 1_000;
            gathering.read(Some(of(loot)), false, now);
            let view = gathering.view(&Catalogue::default(), now).unwrap();
            let gain = view.loot.first().and_then(|item| item.last_gain);
            let gain = gain.map(|gain| (gain.quantity, (gain.at_ms - START) / 1_000));
            assert_eq!(gain, expected, "after {second} seconds");
            assert!(view.items.is_empty() && view.worth == Some(0.0));
        }
        assert_eq!(gathering.gained_at("1"), Some(START + 40_000));
    }

    #[test]
    fn a_session_that_keeps_what_was_gathered_goes_on_from_it() {
        let mut gathering = Gathering::default();
        read(&mut gathering, "", &[("1", 6)], START);
        let zero = gathering.began_at();
        // The screens tell by its beginning that it is the same.
        read_of(&mut gathering, "a", &[("1", 9)], true, START + 3_000);
        assert_eq!(gathering.began_at(), zero);
        assert_eq!(gain(&gathering), Some((3, 3)));
    }

    #[test]
    fn a_session_from_zero_begins_anew_however_soon_after_the_first_gather() {
        let mut gathering = Gathering::default();
        read(&mut gathering, "", &[("1", 6)], START);
        let zero = gathering.began_at();
        read(&mut gathering, "a", &[("1", 9)], START + 3_000);
        assert_ne!(gathering.began_at(), zero);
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
