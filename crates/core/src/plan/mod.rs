//! The craft plan that the player pinned: which it is, how the site costs it, and how the server says that its items stand
//! now. What is shown of it, the screens reckon.

pub mod change;
mod costing;
mod made;
mod pin;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde::{Serialize, Serializer};
use serde_json::Value;

pub use self::costing::{PlanRead, With, for_its_luck, variables};
pub use self::made::{Made, Making, Target, Wish, forget, mended as mended_made, remember};
pub use self::pin::{Pin, is_filter, mended, pin};

use self::costing::{Need, is_tried, needs};
use crate::catalogue::Catalogue;
use crate::data::{Craft, PlanTold};
use crate::gathering::Gathering;
use crate::jobs::Ticket;
use crate::polls::{Poll, Random};
use crate::reads::ReadFailure;
use crate::view::{ItemView, PinnedPlan, PlanCount, PlanState, PlanView};

const SECOND: i64 = 1_000;
/// The server costs all of the plan each time.
const EVERY: i64 = 60 * SECOND;
/// While it says how the items stand, which is all that changes by itself but for the prices.
const TOLD_EVERY: i64 = 10 * 60 * SECOND;
/// After a failure, however many there were: the player follows it as they play.
const AFTER_A_FAILURE: i64 = 50 * SECOND;
/// Not over and over at each failure, or as a connection comes and goes.
const APART: i64 = 10 * SECOND;
/// What came as the item got enough counts as gathered, or as crafted, for so long.
const LATELY: i64 = 2 * 60 * SECOND;
/// The session counts a gain about 12 s after the plan does.
const SESSION_LAG: i64 = 30 * SECOND;
/// How often to ask what a plan takes from nothing: the server may not cost it at all.
const SCRATCH_TRIES: u32 = 3;
/// The server sums fractions.
const NEXT_TO_NOTHING: f64 = 1e-6;

/// There is enough of something that was gathered, or crafted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enough {
    pub item: String,
    pub quantity: i64,
    pub is_crafted: bool,
}

/// An item that the plan has yet to have enough of.
#[derive(Debug, Clone, Copy, Default)]
struct Lack {
    /// When some of it was last in crafts of the player's.
    crafted_at: Option<i64>,
}

#[derive(Debug)]
struct Figures {
    read: PlanRead,
    needs: Vec<Need>,
    items: Vec<ItemView>,
}

/// The plan costed with nothing held. It is read once for each revision, not at each turn.
#[derive(Debug)]
struct Scratch {
    revision: Value,
    costing: Option<Arc<Value>>,
    asked: Option<Ticket>,
    tries: u32,
}

/// What goes to the pages. Two are the same if their views are: a new costing has a new number there.
#[derive(Debug, Clone)]
pub struct Pinned {
    pub view: PlanView,
    figures: Option<Arc<Figures>>,
    scratch: Option<Arc<Value>>,
}

impl PartialEq for Pinned {
    fn eq(&self, other: &Self) -> bool {
        self.view == other.view
    }
}

/// Without the figures.
impl Serialize for Pinned {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.view.serialize(serializer)
    }
}

impl Pinned {
    /// With all that was read of it, which is large.
    pub fn whole(&self) -> PinnedPlan<'_> {
        let figures = self.figures.as_deref();
        PinnedPlan {
            plan: &self.view,
            saved: figures.map(|it| &it.read.saved),
            costing: figures.map(|it| &it.read.costing),
            scratch: self.scratch.as_deref(),
            items: figures.map_or(&[], |it| &it.items),
        }
    }
}

/// The plan that is followed, if there is one.
#[derive(Debug, Default)]
pub struct Plan {
    slug: Option<String>,
    is_gone: bool,
    /// Asking again soon won't help.
    is_hopeless: bool,
    read_at: Option<i64>,
    figures: Option<Arc<Figures>>,
    scratch: Option<Scratch>,
    /// Another number each time the figures are others, for as long as the program runs.
    number: u32,
    poll: Poll,
    /// When it was last asked for.
    asked_at: Option<i64>,
    /// How its items stand, by the server's last word. After a loss it stays until the plan is read again. None: there was none,
    /// and what was read is all there is.
    counts: Option<BTreeMap<String, PlanCount>>,
    /// The server tells of it on this connection.
    is_told: bool,
    /// When a connection that told of it was lost: the counts were right until then.
    lost_at: Option<i64>,
    /// The revision that the counts are of, and the last that the plan was read for.
    told_revision: i64,
    read_for: i64,
    /// What there wasn't enough of when last looked.
    lacking: HashMap<String, Lack>,
    /// What there is enough of since then, if the session has yet to say that it was gathered.
    pending: HashMap<String, i64>,
    /// By craft, the output of it that the plan needs.
    settled: HashMap<String, String>,
}

impl Plan {
    /// Follows this plan from now on, or none. Nothing of another stays. Returns whether there was another.
    pub fn follow(&mut self, slug: Option<&str>, now: i64) -> bool {
        if self.slug.as_deref() == slug {
            return false;
        }
        *self = Self {
            slug: slug.map(str::to_owned),
            number: self.number.wrapping_add(1),
            ..Self::default()
        };
        self.restart(now);
        true
    }

    /// The answer on its way is dropped, and it is asked for again.
    pub fn restart(&mut self, now: i64) {
        if self.slug.is_some() {
            self.poll.restart(now);
        }
    }

    pub fn retry_failed(&mut self, now: i64) {
        if self.poll.has_failed() {
            self.hasten_after(APART, now);
        }
    }

    /// Sooner than planned, as something happened. Not a plan that is gone.
    fn hasten(&mut self, at: i64) {
        if !self.is_hopeless {
            self.poll.hasten(at);
        }
    }

    /// The same, but not so soon after the last time.
    fn hasten_after(&mut self, wait: i64, now: i64) {
        self.hasten(self.asked_at.map_or(now, |at| (at + wait).max(now)));
    }

    pub fn clock_changed(&mut self, now: i64) {
        self.read_at = self.read_at.map(|at| at.min(now));
        self.lost_at = self.lost_at.map(|at| at.min(now));
        self.asked_at = self.asked_at.map(|at| at.min(now));
        let crafted = self.lacking.values_mut();
        let crafted = crafted.filter_map(|it| it.crafted_at.as_mut());
        for at in self.pending.values_mut().chain(crafted) {
            *at = (*at).min(now);
        }
        self.restart(now);
    }

    /// When to ask next.
    pub fn deadline(&self) -> Option<i64> {
        self.poll.deadline()
    }

    /// The plan to ask for, if it is time. `ticket` is the one that the answer will carry.
    pub fn ask(&mut self, now: i64, ticket: impl FnOnce(String) -> Ticket) {
        if let Some(slug) = self.slug.clone().filter(|_| self.poll.is_due(now)) {
            self.asked_at = Some(now);
            self.poll.ask(ticket(slug));
        }
    }

    pub fn slug(&self) -> Option<&str> {
        self.slug.as_deref()
    }

    pub fn is_gone(&self) -> bool {
        self.is_gone
    }

    /// The server says how the items stand, or that there is no such plan for this player any more.
    pub fn told(&mut self, told: PlanTold, now: i64) {
        if self.slug.as_deref() != Some(&told.slug) {
            return;
        }
        let is_first = !std::mem::replace(&mut self.is_told, true);
        if told.gone {
            self.lose();
            return;
        }
        if std::mem::take(&mut self.is_gone) {
            self.is_hopeless = false;
            self.hasten(now);
        }
        self.counts = Some(told.counts);
        self.told_revision = told.revision;
        if let Some(read_at) = self.read_at
            && is_first
            && !self.poll.is_asked()
            && !self.poll.has_failed()
        {
            self.poll.restart(read_at + TOLD_EVERY);
        }
        self.catch_up(now);
    }

    /// The plan was changed since it was read, or what is to be made of it has no step there.
    fn catch_up(&mut self, now: i64) {
        let Some(figures) = self.figures.clone().filter(|_| self.is_told) else {
            return;
        };
        let read = figures.read.saved.get("revision").and_then(Value::as_i64);
        if read.is_some_and(|read| read < self.told_revision) {
            if self.read_for == self.told_revision {
                self.hasten_after(EVERY, now);
            } else {
                self.read_for = self.told_revision;
                self.hasten(now);
            }
        }
        let has_step = |item: &str| {
            let need = figures.needs.iter().find(|need| need.item == item);
            need.is_some_and(|need| need.has_step)
        };
        let mut counts = self.counts.iter().flatten();
        if counts.any(|(item, count)| count.to_make > NEXT_TO_NOTHING && !has_step(item)) {
            self.hasten_after(EVERY, now);
        }
    }

    fn lose(&mut self) {
        self.is_gone = true;
        self.counts = None;
        self.lacking.clear();
        self.pending.clear();
        self.settled.clear();
    }

    /// Nothing is told until the next connection, so it is read as often as without.
    pub fn connection_lost(&mut self, now: i64) {
        if std::mem::take(&mut self.is_told) {
            self.lost_at = Some(now);
            self.hasten_after(EVERY, now + APART);
        }
    }

    /// What came of it: the answers, none if there is no such plan, or why there is no answer. Returns whether it was
    /// waited for.
    pub fn answered(
        &mut self,
        ticket: Ticket,
        answer: Result<Option<PlanRead>, ReadFailure>,
        catalogue: &Catalogue,
        random: &mut Random,
        now: i64,
    ) -> bool {
        if !self.poll.answered(ticket) {
            return false;
        }
        self.is_hopeless = matches!(answer, Ok(None) | Err(ReadFailure::OutOfDate));
        let mut worked = false;
        match answer {
            Ok(Some(read)) if !self.is_worse(&read) => {
                worked = true;
                self.is_gone = false;
                self.read_at = Some(now);
                let needs = needs(&read);
                if !self.is_told {
                    self.counts = None;
                }
                self.number = self.number.wrapping_add(1);
                self.figures = Some(Arc::new(Figures {
                    items: items(&needs, catalogue),
                    needs,
                    read,
                }));
            }
            Ok(None) => self.lose(),
            Ok(Some(_)) | Err(_) => {}
        }
        let every = if self.is_told { TOLD_EVERY } else { EVERY };
        self.poll.plan(now, every, worked, random);
        if !worked {
            let soonest = now + AFTER_A_FAILURE;
            self.hasten(soonest + random.up_to(5 * SECOND));
        }
        self.catch_up(now);
        true
    }

    /// The plan to cost with nothing held, once for each of its revisions. After the plan itself: one at a time.
    pub fn ask_scratch(&mut self, ticket: impl FnOnce(Value) -> Ticket) {
        let Some(figures) = &self.figures else { return };
        let revision = figures.read.saved.get("revision").unwrap_or(&Value::Null);
        if self
            .scratch
            .as_ref()
            .is_none_or(|it| it.revision != *revision)
        {
            self.scratch = Some(Scratch {
                revision: revision.clone(),
                costing: None,
                asked: None,
                tries: 0,
            });
        }
        if let Some(scratch) = &mut self.scratch
            && scratch.costing.is_none()
            && scratch.asked.is_none()
            && scratch.tries < SCRATCH_TRIES
        {
            scratch.tries += 1;
            scratch.asked = Some(ticket(figures.read.saved.clone()));
        }
    }

    pub fn scratch_answered(&mut self, ticket: Ticket, answer: Result<Value, ReadFailure>) {
        if let Some(scratch) = self.scratch.as_mut().filter(|it| it.asked == Some(ticket)) {
            scratch.asked = None;
            if let Ok(costing) = answer {
                scratch.costing = Some(Arc::new(costing));
                self.number = self.number.wrapping_add(1);
            }
        }
    }

    /// An answer may come without what the player holds, and says so in a notice: what we have is better.
    fn is_worse(&self, new: &PlanRead) -> bool {
        let is_empty = |read: &PlanRead, field: &str| {
            let list = read.costing.get(field).and_then(Value::as_array);
            list.is_none_or(Vec::is_empty)
        };
        self.figures.as_ref().is_some_and(|last| {
            is_empty(new, "sources")
                && !is_empty(new, "notices")
                && !is_empty(&last.read, "sources")
        })
    }

    /// Looks how the items stand, and returns what there is enough of now that there wasn't before: what was crafted as it is
    /// collected, and what was gathered as the session has it.
    pub fn look(&mut self, gathering: &Gathering, now: i64) -> Vec<Enough> {
        let before = std::mem::take(&mut self.lacking);
        let is_lately = |at: i64| now - at < LATELY;
        let mut enough = Vec::new();
        for (item, count) in self.stand() {
            let lacked = before.get(&item).copied();
            let is_growing = count.growing > NEXT_TO_NOTHING;
            let is_crafting = count.in_crafts > NEXT_TO_NOTHING;
            let crafted_at = lacked.and_then(|it| it.crafted_at);
            if count.needed <= NEXT_TO_NOTHING {
                self.pending.remove(&item);
            } else if !is_there(&count) {
                self.pending.remove(&item);
                // What may come of a harvest wasn't crafted.
                let crafted_at = match (is_growing, is_crafting) {
                    (true, _) => None,
                    (false, true) => Some(now),
                    (false, false) => crafted_at,
                };
                self.lacking.insert(item, Lack { crafted_at });
            } else {
                if lacked.is_some() {
                    self.pending.insert(item.clone(), now);
                }
                let is_crafted = crafted_at.is_some_and(is_lately);
                let is_gathered = gathering.gained_at(&item).is_some_and(is_lately);
                if self.pending.contains_key(&item) && (is_crafted || is_gathered) {
                    self.pending.remove(&item);
                    enough.push(Enough {
                        item,
                        quantity: whole(count.needed),
                        is_crafted,
                    });
                }
            }
        }
        self.pending.retain(|_, at| now - *at < SESSION_LAG);
        enough
    }

    /// By the server's word, or else as it was read.
    fn stand(&self) -> BTreeMap<String, PlanCount> {
        if let Some(counts) = &self.counts {
            return counts.clone();
        }
        let needs = self.figures.iter().flat_map(|figures| &figures.needs);
        let counts = needs.map(|need| {
            let count = PlanCount {
                needed: need.needed,
                covered: need.had,
                to_make: 0.0,
                held: need.had,
                in_crafts: 0.0,
                growing: 0.0,
            };
            (need.item.clone(), count)
        });
        counts.collect()
    }

    /// Settles which of its outputs each craft is of, once the plan needs one: what it lacks most, or else one that it has
    /// enough of. That stays for as long as the craft is told of, however the counts change.
    pub fn settle<'a>(&mut self, crafts: impl Iterator<Item = &'a Craft>) {
        let settled = crafts.filter_map(|craft| {
            let of = self.settled.get(&craft.id).cloned();
            Some((craft.id.clone(), of.or_else(|| self.needed_of(craft))?))
        });
        self.settled = settled.collect();
    }

    fn needed_of(&self, craft: &Craft) -> Option<String> {
        let main = std::iter::once(&craft.item);
        let others = craft.outputs.iter().map(|(item, _)| item);
        let needed = main
            .chain(others)
            .filter_map(|item| Some((item, self.lacks(item)?)));
        // Of several that are as good, the first: the main output.
        let most = needed.reduce(|most, it| if it.1 > most.1 { it } else { most });
        most.map(|(item, _)| item.clone())
    }

    /// How much is missing of an item. None: the plan doesn't need it.
    fn lacks(&self, item: &str) -> Option<f64> {
        let figures = self.figures.as_ref().filter(|_| !self.is_gone)?;
        let (needed, covered) = if let Some(counts) = &self.counts {
            counts.get(item).map(|it| (it.needed, it.covered))
        } else {
            let need = figures.needs.iter().find(|need| need.item == item);
            need.map(|it| (it.needed, it.had))
        }
        .unwrap_or_default();
        if needed > NEXT_TO_NOTHING {
            return Some((needed - covered).max(0.0));
        }
        // Of a target of so many attempts nobody counts how many it is.
        is_tried(&figures.read, item).then_some(0.0)
    }

    /// What a craft is of, and how much it gives of that: its main output, unless the plan needs another.
    pub fn made_by(&self, craft: &Craft) -> (String, i64) {
        let settled = self.settled.get(&craft.id);
        let output = settled.and_then(|of| craft.outputs.iter().find(|(item, _)| item == of));
        output
            .cloned()
            .unwrap_or_else(|| (craft.item.clone(), craft.quantity))
    }

    /// Other items are known than before.
    pub fn name(&mut self, catalogue: &Catalogue) {
        if let Some(figures) = &self.figures {
            self.number = self.number.wrapping_add(1);
            self.figures = Some(Arc::new(Figures {
                read: figures.read.clone(),
                needs: figures.needs.clone(),
                items: items(&figures.needs, catalogue),
            }));
        }
    }

    /// As the pages have it, with what its account chose.
    pub fn view(&self, pin: Option<&Pin>) -> Option<Pinned> {
        let pin = pin.filter(|pin| self.slug.as_deref() == Some(&pin.slug))?;
        let state = if self.is_gone {
            PlanState::Gone
        } else if self.poll.has_failed() && !(self.is_told && self.figures.is_some()) {
            PlanState::Failed
        } else if self.figures.is_none() {
            PlanState::Loading
        } else {
            PlanState::Ok
        };
        Some(Pinned {
            view: PlanView {
                slug: pin.slug.clone(),
                skills: pin.skills.clone(),
                tiers: pin.tiers.clone(),
                state,
                read_at: self.read_at.max(self.lost_at),
                figures: self.number,
                counts: self.counts.clone(),
            },
            figures: self.figures.clone(),
            scratch: self.scratch.as_ref().and_then(|it| it.costing.clone()),
        })
    }
}

fn items(needs: &[Need], catalogue: &Catalogue) -> Vec<ItemView> {
    needs
        .iter()
        .map(|need| catalogue.item(&need.item))
        .collect()
}

/// There is as much as the plan needs, and not only in crafts that weren't collected yet.
fn is_there(count: &PlanCount) -> bool {
    let is_covered = count.covered + NEXT_TO_NOTHING >= count.needed;
    let without = count.held - count.in_crafts;
    is_covered && (count.in_crafts <= NEXT_TO_NOTHING || without + NEXT_TO_NOTHING >= count.needed)
}

/// As a player counts them.
#[expect(
    clippy::cast_possible_truncation,
    reason = "it is cut off at what fits"
)]
fn whole(amount: f64) -> i64 {
    (amount - NEXT_TO_NOTHING).ceil() as i64
}
