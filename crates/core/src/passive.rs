//! The passive crafts of the player's characters, and what they have placed and grows: both need time, and then wait to be
//! collected.
//!
//! Whether one is done is the server's word, never the clock's. Its times are by the server's clock.

use std::collections::{BTreeMap, HashMap};

use crate::catalogue::Catalogue;
use crate::data::{Growing, PassiveCrafts};
use crate::freshness::STALE_AFTER;
use crate::view::overlay::{BuildingView, GrowingNeedView, GrowingView, PassiveView};

/// Far more than anybody has, whatever a server sends.
const MOST: usize = 200;

/// A building by its id, or a kind of thing that was placed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spot {
    Building(String),
    Placed(i32),
}

/// Since when, by our clock, all of its things have been ready. None: they aren't.
type Placed = (Growing, Option<i64>);

#[derive(Debug, Default)]
pub struct Passive {
    /// As of the last message.
    rows: Vec<PassiveCrafts>,
    placed: Vec<Placed>,
    /// When the newest craft of a character at a building was done, that was told or needn't be. By both ids.
    told: HashMap<(String, String), i64>,
    /// Since when nothing tells of them: the connection is gone.
    cut_off_at: Option<i64>,
    has_heard: bool,
}

/// All of a character's crafts at a building are done, or all they placed of a kind are ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllDone {
    pub account: String,
    pub place: Option<u32>,
    pub spot: Spot,
    /// Empty for what was placed.
    pub building_name: String,
    /// None: they give several.
    pub item: Option<String>,
    /// Of the item, or else how many crafts there are. Of what was placed, how many things.
    pub quantity: i64,
}

impl AllDone {
    pub fn is_grown(&self) -> bool {
        matches!(self.spot, Spot::Placed(_))
    }

    /// Whether both are crafts of one item, or both things of one item that grew.
    pub fn is_same(&self, other: &Self) -> bool {
        self.item.is_some() && self.item == other.item && self.is_grown() == other.is_grown()
    }
}

impl Passive {
    /// A whole message. Returns where all is done since the one before. What was done before we listened is no news.
    pub fn read(
        &mut self,
        mut message: Vec<PassiveCrafts>,
        placed: Vec<Growing>,
        now: i64,
    ) -> Vec<AllDone> {
        let listened = self.has_heard && self.cut_off_at.is_none();
        self.has_heard = true;
        self.cut_off_at = None;
        message.truncate(MOST);
        message.sort_by_cached_key(|it| {
            let place = it.place.unwrap_or(u32::MAX);
            (place, it.account.clone(), it.building.clone(), it.recipe)
        });
        self.rows = message;
        let mut spots: BTreeMap<_, Vec<&PassiveCrafts>> = BTreeMap::new();
        for row in &self.rows {
            let spot = (row.account.clone(), row.building.clone());
            spots.entry(spot).or_default().push(row);
        }
        if self.told.len() > MOST {
            self.told.retain(|spot, _| spots.contains_key(spot));
        }
        let mut news = Vec::new();
        for (spot, rows) in spots {
            let Some(done_at) = rows.iter().filter_map(|it| it.done_at_ms).max() else {
                continue;
            };
            let is_newer = self.told.get(&spot).is_none_or(|told| *told < done_at);
            let all_done = all_done(&rows);
            // What one that still runs left behind before is told of with it.
            if is_newer && (!listened || all_done.is_some()) {
                self.told.insert(spot, done_at);
                news.extend(all_done.filter(|_| listened));
            }
        }
        let ready = self.read_placed(placed, now);
        news.extend(ready.into_iter().filter(|_| listened));
        news
    }

    /// Returns the kinds of which some weren't ready in the message before, and all are now.
    fn read_placed(&mut self, mut message: Vec<Growing>, now: i64) -> Vec<AllDone> {
        message.retain(|it| it.growing > 0 || it.waiting > 0 || it.ready > 0);
        message.truncate(MOST);
        message
            .sort_by_cached_key(|it| (it.place.unwrap_or(u32::MAX), it.account.clone(), it.placed));
        let before = std::mem::take(&mut self.placed);
        let mut news = Vec::new();
        for row in message {
            let mut before = before.iter();
            let before =
                before.find(|(it, _)| it.account == row.account && it.placed == row.placed);
            let since = before.and_then(|(_, since)| *since);
            let is_ready = row.growing == 0 && row.waiting == 0;
            if is_ready && before.is_some() && since.is_none() {
                news.push(all_ready(&row));
            }
            let since = is_ready.then(|| since.unwrap_or(now));
            self.placed.push((row, since));
        }
        news
    }

    /// What waits to be collected, if that is all that this character has there.
    pub fn waiting(&self, account: &str, spot: &Spot) -> Option<AllDone> {
        match spot {
            Spot::Building(id) => {
                let rows = self.rows.iter();
                let rows: Vec<_> = rows
                    .filter(|it| it.account == account && it.building == *id)
                    .collect();
                all_done(&rows)
            }
            Spot::Placed(kind) => {
                let mut placed = self.placed.iter();
                let (row, _) = placed.find(|(it, since)| {
                    it.account == account && it.placed == *kind && since.is_some()
                })?;
                Some(all_ready(row))
            }
        }
    }

    pub fn connection_lost(&mut self, now: i64) {
        self.cut_off_at.get_or_insert(now);
    }

    /// The clock may have been set back: nothing happened later than now.
    pub fn clock_changed(&mut self, now: i64) {
        self.cut_off_at = self.cut_off_at.map(|at| at.min(now));
        for (_, since) in &mut self.placed {
            *since = since.map(|at| at.min(now));
        }
    }

    /// When they are too old to show.
    pub fn deadline(&self, now: i64) -> Option<i64> {
        let is_empty = self.rows.is_empty() && self.placed.is_empty();
        let goes = self.cut_off_at.filter(|_| !is_empty)? + STALE_AFTER;
        (goes > now).then_some(goes)
    }

    /// `name_of` tells a character's name.
    pub fn view(
        &self,
        catalogue: &Catalogue,
        name_of: impl Fn(&str) -> String,
        now: i64,
    ) -> Vec<PassiveView> {
        if self.is_stale(now) {
            return Vec::new();
        }
        let views = self.rows.iter().map(|row| PassiveView {
            id: row.account.clone(),
            name: name_of(&row.account),
            place: row.place,
            building: BuildingView {
                id: row.building.clone(),
                name: row.building_name.clone(),
            },
            recipe: row.recipe,
            item: catalogue.item(&row.item),
            quantity: row.quantity,
            queued: row.queued,
            running: row.running,
            done: row.done,
            next_at_ms: row.next_at_ms,
            last_at_ms: row.last_at_ms,
            done_at_ms: row.done_at_ms,
        });
        views.collect()
    }

    pub fn growing_view(
        &self,
        catalogue: &Catalogue,
        name_of: impl Fn(&str) -> String,
        now: i64,
    ) -> Vec<GrowingView> {
        if self.is_stale(now) {
            return Vec::new();
        }
        let views = self.placed.iter().map(|(row, since)| GrowingView {
            id: row.account.clone(),
            name: name_of(&row.account),
            place: row.place,
            placed: row.placed,
            item: catalogue.item(&row.item),
            growing: row.growing,
            waiting: row.waiting,
            ready: row.ready,
            needs: row.needs.as_ref().map(|item| catalogue.item(item)),
            needs_each: (row.needs_each.iter().map(|need| GrowingNeedView {
                item: catalogue.item(&need.item),
                count: need.count,
            }))
            .collect(),
            next_at_ms: row.next_at_ms,
            last_at_ms: row.last_at_ms,
            ready_since_ms: *since,
        });
        views.collect()
    }

    fn is_stale(&self, now: i64) -> bool {
        self.cut_off_at.is_some_and(|at| now - at >= STALE_AFTER)
    }
}

/// `rows` are those of one character at one building.
fn all_done(rows: &[&PassiveCrafts]) -> Option<AllDone> {
    let first = rows.first()?;
    if rows.iter().any(|it| it.queued > 0 || it.running > 0) {
        return None;
    }
    let is_one = rows.iter().all(|it| it.item == first.item);
    let quantity = rows.iter().fold(0_i64, |sum, it| {
        let each = if is_one { it.quantity } else { 1 };
        sum.saturating_add(i64::from(it.done) * i64::from(each))
    });
    (quantity > 0).then(|| AllDone {
        account: first.account.clone(),
        place: first.place,
        spot: Spot::Building(first.building.clone()),
        building_name: first.building_name.clone(),
        item: is_one.then(|| first.item.clone()),
        quantity,
    })
}

/// Of one kind, of which all are ready.
fn all_ready(row: &Growing) -> AllDone {
    AllDone {
        account: row.account.clone(),
        place: row.place,
        spot: Spot::Placed(row.placed),
        building_name: String::new(),
        item: Some(row.item.clone()),
        quantity: row.ready.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The server's clock, whatever ours says.
    const START: i64 = 1_800_000_000_000;

    fn row(recipe: i32, queued: i32, running: i32, done: i32, done_at: i64) -> PassiveCrafts {
        PassiveCrafts {
            account: "1".to_owned(),
            place: Some(0),
            building: "80".to_owned(),
            building_name: "Kiln".to_owned(),
            recipe,
            item: recipe.to_string(),
            quantity: 3,
            queued,
            running,
            done,
            next_at_ms: None,
            last_at_ms: None,
            done_at_ms: (done > 0).then_some(START + done_at),
        }
    }

    #[test]
    fn a_batch_is_told_of_once_as_all_of_it_is_done() {
        let mut passive = Passive::default();
        let mut told = |rows: &[PassiveCrafts]| {
            let news = passive.read(rows.to_vec(), Vec::new(), START).into_iter();
            news.map(|it| (it.item, it.quantity)).collect::<Vec<_>>()
        };
        let bricks = |quantity| (Some("5".to_owned()), quantity);
        assert_eq!(told(&[]), []);
        assert_eq!(told(&[row(5, 2, 1, 0, 0)]), []);
        assert_eq!(told(&[row(5, 0, 1, 2, 20)]), []);
        assert_eq!(told(&[row(5, 0, 0, 3, 30)]), [bricks(9)]);
        // The same again, and as some are collected, the newest first.
        assert_eq!(told(&[row(5, 0, 0, 3, 30)]), []);
        assert_eq!(told(&[row(5, 0, 0, 1, 10)]), []);
        // More are placed before the last is collected, and then of another kind.
        assert_eq!(told(&[row(5, 0, 1, 1, 10)]), []);
        assert_eq!(told(&[row(5, 0, 0, 2, 50)]), [bricks(6)]);
        assert_eq!(told(&[row(5, 0, 0, 2, 50), row(6, 1, 0, 0, 0)]), []);
        // It is cancelled.
        assert_eq!(told(&[row(5, 0, 0, 2, 50)]), []);
        let both = [row(5, 0, 0, 2, 50), row(6, 0, 0, 1, 90)];
        assert_eq!(told(&both), [(None, 3)]);
    }

    #[test]
    fn what_was_done_before_we_listened_is_no_news_and_what_follows_is() {
        let mut passive = Passive::default();
        let read = |passive: &mut Passive, row| passive.read(vec![row], Vec::new(), START);
        assert_eq!(read(&mut passive, row(5, 0, 0, 3, 30)), []);
        assert_eq!(read(&mut passive, row(5, 0, 1, 3, 30)), []);
        passive.connection_lost(START);
        assert_eq!(read(&mut passive, row(5, 0, 0, 4, 60)), []);
        assert_eq!(read(&mut passive, row(5, 0, 1, 4, 60)), []);
        assert_eq!(read(&mut passive, row(5, 0, 0, 5, 70)).len(), 1);
        let waiting = |id: &str| passive.waiting("1", &Spot::Building(id.to_owned()));
        assert!(waiting("80").is_some());
        assert!(waiting("81").is_none());
    }

    /// One kind that a character placed.
    enum Told {
        /// So many grow, wait and are ready.
        Has(i32, i32, i32),
        Lost,
        /// The program starts anew.
        Restart,
    }
    use Told::{Has, Lost, Restart};

    /// What it is, and what is told, with how many news and since which second all are ready.
    type Story = (&'static str, &'static [(Told, usize, Option<i64>)]);

    #[test]
    fn what_grew_is_told_of_once_as_all_of_it_is_ready() {
        let stories: &[Story] = &[
            (
                "grows, wants water, is ready and harvested in parts",
                &[
                    (Has(0, 0, 0), 0, None),
                    (Has(4, 0, 0), 0, None),
                    (Has(0, 4, 0), 0, None),
                    (Has(2, 0, 2), 0, None),
                    (Has(0, 0, 4), 1, Some(4)),
                    (Has(0, 0, 4), 0, Some(4)),
                    (Has(0, 0, 1), 0, Some(4)),
                    (Has(0, 0, 0), 0, None),
                    (Has(1, 0, 0), 0, None),
                    (Has(0, 0, 1), 1, Some(9)),
                ],
            ),
            (
                "all harvested or lost at once",
                &[
                    (Has(3, 0, 1), 0, None),
                    (Has(0, 0, 0), 0, None),
                    (Has(0, 0, 2), 0, Some(2)),
                ],
            ),
            (
                "ready before we listened",
                &[
                    (Has(0, 0, 4), 0, Some(0)),
                    (Lost, 0, Some(0)),
                    (Has(0, 0, 4), 0, Some(0)),
                    (Restart, 0, None),
                    (Has(0, 0, 4), 0, Some(4)),
                    (Has(1, 0, 4), 0, None),
                    (Has(0, 0, 5), 1, Some(6)),
                ],
            ),
            (
                "ready while the connection was gone",
                &[
                    (Has(4, 0, 0), 0, None),
                    (Lost, 0, None),
                    (Has(0, 0, 4), 0, Some(2)),
                    (Has(0, 0, 3), 0, Some(2)),
                ],
            ),
        ];
        for (name, story) in stories {
            let mut passive = Passive::default();
            for (second, (told, news, since)) in (0..).zip(*story) {
                let now = START + second * 1_000;
                let told = match *told {
                    Has(growing, waiting, ready) => {
                        let row = Growing {
                            account: "1".to_owned(),
                            place: Some(0),
                            placed: 9,
                            item: "5".to_owned(),
                            growing,
                            waiting,
                            ready,
                            needs: None,
                            needs_each: Vec::new(),
                            next_at_ms: None,
                            last_at_ms: None,
                        };
                        let told = passive.read(Vec::new(), vec![row], now);
                        assert!(told.iter().all(|it| it.quantity == i64::from(ready)));
                        told.len()
                    }
                    Lost => {
                        passive.connection_lost(now);
                        0
                    }
                    Restart => {
                        passive = Passive::default();
                        0
                    }
                };
                let view = passive.growing_view(&Catalogue::default(), str::to_owned, now);
                let ready_since = view.first().and_then(|it| it.ready_since_ms);
                let since = since.map(|second| START + second * 1_000);
                assert_eq!((told, ready_since), (*news, since), "{name}: {second}");
                let waiting = passive.waiting("1", &Spot::Placed(9));
                assert_eq!(waiting.is_some(), since.is_some());
            }
        }
    }
}
