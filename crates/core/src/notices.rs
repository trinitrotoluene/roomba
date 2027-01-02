//! The list of notices: what is news to the player, and when it no longer is. Which of them are out, and for how
//! long, is the page's to decide.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use crate::catalogue::Catalogue;
use crate::data::{Account, OrderSide, SiteAlert, Stamina, Trade};
use crate::input::Seen;
use crate::passive::{AllDone, Passive};
use crate::plan::Enough;
use crate::stamina::{StaminaChange, StaminaNews, has_recovered, is_nearly_full};
use crate::view::overlay::{CardKind, CardLink, NoticeView, Rarity};
use crate::view::{AlertOptions, format};

const KEPT: usize = 20;
/// Trades of one listing go in one notice for this long after the first.
const MERGES: i64 = 30_000;
/// Crafts of one item, or things of one item that grew, go in one notice for this long after the first.
const GATHERS: i64 = 60_000;
/// An account that is missing for longer has logged out, and isn't out of stamina. A change of region is shorter.
const ABSENT_LASTS: i64 = 5 * 60_000;
/// A meal puts off starving by more than two readings of the same hunger differ.
const MEAL: i64 = 5 * 60_000;
/// Who is hungry starves within this.
const HUNGER_LASTS: i64 = 15 * 60_000;
/// How many past events are remembered, so that nothing is told twice.
const REMEMBERED: usize = 200;

#[derive(Debug, Default)]
pub struct Notices {
    /// Newest first.
    list: Vec<Notice>,
    /// Oldest first.
    told: VecDeque<String>,
    /// The last one of each account, by id.
    hungers: HashMap<String, Hunger>,
    next_id: u64,
}

/// One that was told of. It lasts until the character has eaten.
#[derive(Debug)]
struct Hunger {
    /// When it runs out, or was last seen to have.
    at: i64,
    is_out: bool,
    /// Since when the server hasn't told of it: the character has eaten, or it isn't known for a moment.
    fed_at: Option<i64>,
}

#[derive(Debug)]
struct Notice {
    id: u64,
    raised_at: i64,
    /// Raised, or last added to. Passive crafts are added without a word: this is what brings it out and rings.
    at: i64,
    what: What,
}

/// What the player wants to be told of.
#[derive(Debug, Clone, Copy)]
pub struct Wanted<'a> {
    pub alerts: AlertOptions,
    /// Whose stamina and hunger they don't.
    pub quiet: &'a [String],
}

/// An account whose stamina or satiation changed.
#[derive(Debug)]
struct Character {
    account: Account,
    place: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lack {
    Stamina,
    /// Its satiation runs out soon.
    Hungry,
    /// It has run out.
    Starving,
}

#[derive(Debug)]
enum What {
    Full(Character),
    /// It is without something, until it isn't any more.
    Out {
        lack: Lack,
        character: Character,
        absent_since: Option<i64>,
        /// It was absent for too long: not in the list, unless it comes back and is still out.
        left: bool,
    },
    Trade {
        trade: Trade,
        /// The owner's name, unless it is the signed-in account.
        account: Option<String>,
    },
    Enough(Enough),
    /// Of several spots they all are the same. Never empty.
    Passive(Vec<Ready>),
    Site(SiteAlert),
}

#[derive(Debug)]
struct Ready {
    /// The character's name, if it is known.
    account: Option<String>,
    done: AllDone,
}

impl Notices {
    /// A whole message about stamina, and what was news in it.
    pub fn stamina(
        &mut self,
        message: &[Stamina],
        news: Vec<StaminaNews>,
        wanted: Wanted<'_>,
        now: i64,
    ) {
        for news in news {
            self.stamina_news(news, wanted, now);
        }
        for stamina in message {
            self.hunger(stamina, wanted, now);
        }
        self.list.retain_mut(|notice| {
            let seen = |character: &Character| {
                let mut message = message.iter();
                message.find(|stamina| stamina.account.id == character.account.id)
            };
            match &mut notice.what {
                What::Full(character) => seen(character).is_none_or(is_nearly_full),
                What::Out {
                    lack,
                    character,
                    absent_since,
                    left,
                } => match seen(character) {
                    Some(stamina) => {
                        *absent_since = None;
                        *left = false;
                        lack.lasts(stamina)
                    }
                    None => {
                        absent_since.get_or_insert(now);
                        true
                    }
                },
                What::Trade { .. } | What::Enough(_) | What::Passive(_) | What::Site(_) => true,
            }
        });
        self.trim();
    }

    fn stamina_news(&mut self, news: StaminaNews, wanted: Wanted<'_>, now: i64) {
        if !self.is_news(format!("{} {:?} {}", news.account, news.what, news.at_ms)) {
            return;
        }
        // At most one about stamina for an account.
        self.list.retain(|notice| match &notice.what {
            What::Full(character)
            | What::Out {
                lack: Lack::Stamina,
                character,
                ..
            } => character.account.id != news.account,
            _ => true,
        });
        let character = Character {
            account: Account {
                id: news.account,
                name: news.name,
            },
            place: news.place,
        };
        let what = match news.what {
            StaminaChange::Refilled => What::Full(character),
            StaminaChange::Stuck => What::out(Lack::Stamina, character),
        };
        self.raise(what, wanted, now);
    }

    /// Tells of a character's hunger twice at most: as it begins, and as it starves.
    fn hunger(&mut self, stamina: &Stamina, wanted: Wanted<'_>, now: i64) {
        let id = &stamina.account.id;
        let last = self.hungers.get_mut(id);
        let Some(starving_at) = stamina.starving_at_ms else {
            if let Some(last) = last {
                last.fed_at.get_or_insert(now);
            }
            return;
        };
        let is_out = starving_at <= 0;
        let at = if is_out { now } else { starving_at };
        let last = last.filter(|last| last.is_same(at, is_out));
        let is_news = last.as_ref().is_none_or(|last| is_out && !last.is_out);
        let hunger = Hunger {
            at,
            is_out,
            fed_at: None,
        };
        self.hungers.insert(id.clone(), hunger);
        if !is_news {
            return;
        }
        self.list.retain(|notice| {
            !matches!(&notice.what, What::Out { lack: Lack::Hungry | Lack::Starving, character, .. }
                if character.account.id == *id)
        });
        let character = Character {
            account: stamina.account.clone(),
            place: stamina.place,
        };
        let lack = if is_out { Lack::Starving } else { Lack::Hungry };
        self.raise(What::out(lack, character), wanted, now);
    }

    /// A trade that filled an order of `owner`, who is one of the player's accounts.
    pub fn trade(
        &mut self,
        trade: Trade,
        owner: &Account,
        own: Option<&str>,
        wanted: Wanted<'_>,
        now: i64,
    ) {
        if !self.is_news(format!("{} {}", trade.listing, trade.at_ms)) || self.merge(&trade, now) {
            return;
        }
        let account = (own != Some(owner.id.as_str())).then(|| owner.name.clone());
        self.raise(What::Trade { trade, account }, wanted, now);
    }

    pub fn site(&mut self, entry: SiteAlert, wanted: Wanted<'_>, now: i64) {
        if self.is_news(entry.id.clone()) {
            self.raise(What::Site(entry), wanted, now);
        }
    }

    /// What was news in a message about passive crafts and what grows: `passive` has all of it. Each spot counts until it
    /// is collected, or others are placed there.
    pub fn passive(
        &mut self,
        news: Vec<AllDone>,
        passive: &Passive,
        name_of: impl Fn(&str) -> String,
        wanted: Wanted<'_>,
        now: i64,
    ) {
        let is_news = |done: &AllDone| {
            let mut news = news.iter();
            news.any(|it| it.account == done.account && it.spot == done.spot)
        };
        self.list.retain_mut(|notice| {
            let What::Passive(ready) = &mut notice.what else {
                return true;
            };
            ready.retain_mut(|Ready { done, .. }| {
                let waiting = passive.waiting(&done.account, &done.spot);
                let Some(left) = waiting.filter(|_| !is_news(done)) else {
                    return false;
                };
                // One item left of several would need more room than the page made: that one stays as it came.
                if left.item == done.item {
                    *done = left;
                }
                true
            });
            !ready.is_empty()
        });
        for done in news {
            let account = Some(name_of(&done.account)).filter(|name| !name.is_empty());
            let same = self
                .list
                .iter_mut()
                .find_map(|notice| match &mut notice.what {
                    What::Passive(ready) if now - notice.raised_at < GATHERS => {
                        let is_same = ready.first().is_some_and(|it| it.done.is_same(&done));
                        is_same.then_some(ready)
                    }
                    _ => None,
                });
            let new = Ready { account, done };
            match same {
                Some(ready) => ready.push(new),
                None => self.raise(What::Passive(vec![new]), wanted, now),
            }
        }
    }

    /// The pinned plan has enough of something. That is news until the next is.
    pub fn enough(&mut self, enough: Enough, wanted: Wanted<'_>, now: i64) {
        self.forget_plan();
        self.raise(What::Enough(enough), wanted, now);
    }

    /// It isn't pinned any more, or no news.
    pub fn forget_plan(&mut self) {
        self.list
            .retain(|notice| !matches!(notice.what, What::Enough(_)));
    }

    /// Returns whether this wasn't told before, and remembers it.
    fn is_news(&mut self, key: String) -> bool {
        if self.told.contains(&key) {
            return false;
        }
        if self.told.len() == REMEMBERED {
            self.told.pop_front();
        }
        self.told.push_back(key);
        true
    }

    /// Adds a trade to the notice of its listing, if there is one, which is then the newest.
    fn merge(&mut self, new: &Trade, now: i64) -> bool {
        let same = self.list.iter().position(|notice| {
            matches!(&notice.what, What::Trade { trade, .. }
                if trade.listing == new.listing && trade.order == new.order)
                && now - notice.raised_at < MERGES
        });
        let Some(index) = same else {
            return false;
        };
        let mut notice = self.list.remove(index);
        if let What::Trade { trade, .. } = &mut notice.what {
            trade.quantity = trade.quantity.saturating_add(new.quantity);
            trade.coins = trade.coins.saturating_add(new.coins);
        }
        notice.at = now;
        tracing::info!(id = notice.id, "notice added to");
        self.list.insert(0, notice);
        true
    }

    fn raise(&mut self, what: What, wanted: Wanted<'_>, now: i64) {
        let kind = what.kind();
        if !what.is_wanted(wanted) {
            return;
        }
        self.next_id += 1;
        tracing::info!(id = self.next_id, ?kind, "notice");
        let notice = Notice {
            id: self.next_id,
            raised_at: now,
            at: now,
            what,
        };
        self.list.insert(0, notice);
        self.trim();
    }

    /// The oldest goes first, but "out of stamina" last. Those that left don't count, and are as many at most.
    fn trim(&mut self) {
        for left in [false, true] {
            let of_these = |notice: &Notice| notice.has_left() == left;
            while self.list.iter().filter(|notice| of_these(notice)).count() > KEPT {
                let is_out = |notice: &Notice| {
                    matches!(
                        notice.what,
                        What::Out {
                            lack: Lack::Stamina,
                            ..
                        }
                    )
                };
                let oldest = self
                    .list
                    .iter()
                    .rposition(|notice| of_these(notice) && !is_out(notice))
                    .or_else(|| self.list.iter().rposition(of_these));
                if let Some(index) = oldest {
                    self.list.remove(index);
                }
            }
        }
    }

    /// Drops what the player has seen, unless it is news again since.
    pub fn dismiss(&mut self, seen: &[Seen]) {
        self.list.retain(|notice| {
            !seen
                .iter()
                .any(|seen| seen.at_ms == notice.at && seen.id == notice.id.to_string())
        });
    }

    /// What time alone changes.
    pub fn tick(&mut self, now: i64) {
        for notice in &mut self.list {
            if let What::Out {
                absent_since: Some(since),
                left,
                ..
            } = &mut notice.what
            {
                *left |= now - *since >= ABSENT_LASTS;
            }
        }
        self.trim();
    }

    /// When something changes by itself.
    pub fn deadline(&self) -> Option<i64> {
        let leaves = self.list.iter().filter_map(|notice| match notice.what {
            What::Out {
                absent_since: Some(since),
                left: false,
                ..
            } => Some(since + ABSENT_LASTS),
            _ => None,
        });
        leaves.min()
    }

    /// Our own connection is gone: who is absent can't be told until the next message.
    pub fn connection_lost(&mut self) {
        for notice in &mut self.list {
            if let What::Out { absent_since, .. } = &mut notice.what {
                *absent_since = None;
            }
        }
    }

    /// The player turned some off: those already here go too.
    pub fn keep_wanted(&mut self, wanted: Wanted<'_>) {
        self.list.retain(|notice| notice.what.is_wanted(wanted));
    }

    /// The clock may have been set back: nothing happened later than now.
    pub fn clock_changed(&mut self, now: i64) {
        for hunger in self.hungers.values_mut() {
            hunger.at = hunger.at.min(now + HUNGER_LASTS);
            hunger.fed_at = hunger.fed_at.map(|at| at.min(now));
        }
        for notice in &mut self.list {
            notice.raised_at = notice.raised_at.min(now);
            notice.at = notice.at.min(now);
            if let What::Out { absent_since, .. } = &mut notice.what {
                *absent_since = absent_since.map(|at| at.min(now));
            }
        }
    }

    /// Empties the list, but still knows what was told.
    pub fn clear(&mut self) {
        self.list.clear();
    }

    /// Another account may sign in: also forgets what was told.
    pub fn forget(&mut self) {
        self.clear();
        self.told.clear();
        self.hungers.clear();
    }

    /// When the last one came, or was added to.
    pub fn newest(&self) -> Option<i64> {
        let here = self.list.iter().filter(|notice| !notice.has_left());
        here.map(|notice| notice.at).max()
    }

    pub fn view(&self, catalogue: &Catalogue) -> Vec<NoticeView> {
        self.list
            .iter()
            .filter(|notice| !notice.has_left())
            .map(|notice| notice.view(catalogue))
            .collect()
    }
}

impl Hunger {
    /// Whether what is seen now is still this one, though it wasn't seen for a while. In doubt it is.
    fn is_same(&self, at: i64, is_out: bool) -> bool {
        match self.fed_at {
            Some(fed_at) => at <= self.at.max(fed_at) + MEAL,
            // Without a connection nobody sees them eat. Nothing tells whether who starves has eaten since.
            None => self.is_out || is_out || at <= self.at + HUNGER_LASTS,
        }
    }
}

impl Lack {
    fn lasts(self, stamina: &Stamina) -> bool {
        match self {
            Self::Stamina => !has_recovered(stamina),
            Self::Hungry => stamina.starving_at_ms.is_some(),
            Self::Starving => stamina.starving_at_ms.is_some_and(|at| at <= 0),
        }
    }
}

impl What {
    fn out(lack: Lack, character: Character) -> Self {
        Self::Out {
            lack,
            character,
            absent_since: None,
            left: false,
        }
    }

    fn kind(&self) -> CardKind {
        match self {
            Self::Full(_) => CardKind::StaminaFull,
            Self::Out { lack, .. } => match lack {
                Lack::Stamina => CardKind::StaminaOut,
                Lack::Hungry => CardKind::Hungry,
                Lack::Starving => CardKind::Starving,
            },
            Self::Trade { trade, .. } => match trade.order {
                OrderSide::Sell => CardKind::Sold,
                OrderSide::Buy => CardKind::Bought,
            },
            Self::Enough(enough) if enough.is_crafted => CardKind::PlanCrafted,
            Self::Enough(_) => CardKind::PlanEnough,
            Self::Passive(_) => CardKind::PassiveDone,
            Self::Site(_) => CardKind::Site,
        }
    }

    fn is_wanted(&self, Wanted { alerts, quiet }: Wanted<'_>) -> bool {
        match self {
            Self::Out {
                lack: Lack::Hungry | Lack::Starving,
                character,
                ..
            } => alerts.hunger && !quiet.contains(&character.account.id),
            Self::Full(character) | Self::Out { character, .. } => {
                alerts.stamina && !quiet.contains(&character.account.id)
            }
            Self::Trade { .. } => alerts.sales,
            Self::Enough(_) => alerts.plans,
            Self::Passive(_) => alerts.passive,
            Self::Site(_) => alerts.site,
        }
    }
}

impl Notice {
    fn has_left(&self) -> bool {
        matches!(self.what, What::Out { left: true, .. })
    }

    fn view(&self, catalogue: &Catalogue) -> NoticeView {
        let given = |text: &str| Some(text.to_owned()).filter(|text| !text.is_empty());
        let empty = NoticeView {
            id: self.id.to_string(),
            at_ms: self.at,
            kind: self.what.kind(),
            account: None,
            place: None,
            building: None,
            grown: false,
            item: None,
            quantity: None,
            coins: None,
            region: None,
            title: None,
            body: None,
            link: None,
        };
        match &self.what {
            What::Full(character) | What::Out { character, .. } => NoticeView {
                account: Some(character.account.name.clone()),
                place: character.place,
                ..empty
            },
            What::Trade { trade, account } => {
                // The message has them, for an item the catalogue doesn't know.
                let known = || -> (String, Rarity) { (trade.name.clone(), trade.rarity) };
                NoticeView {
                    account: account.clone(),
                    item: Some(catalogue.item_or(&trade.key, known)),
                    quantity: Some(trade.quantity),
                    coins: Some(trade.coins),
                    region: given(&format::region(&trade.module)),
                    link: Some(CardLink::Orders),
                    ..empty
                }
            }
            What::Enough(Enough { item, quantity, .. }) => NoticeView {
                item: Some(catalogue.item(item)),
                quantity: Some(*quantity),
                ..empty
            },
            What::Passive(ready) => {
                let Some(Ready { done, .. }) = ready.first() else {
                    return empty;
                };
                let at_one = ready.iter().all(|it| it.done.spot == done.spot);
                // Everybody's, or none.
                let names = ready
                    .iter()
                    .map(|it| (&it.done.account, it.account.as_deref()));
                let names: BTreeMap<_, _> = names.collect();
                let named: Option<Vec<&str>> = names.values().copied().collect();
                let each = ready.iter().map(|it| it.done.quantity);
                NoticeView {
                    account: named.map(|names| names.join(", ")),
                    place: done.place.filter(|_| names.len() == 1),
                    building: given(&done.building_name).filter(|_| at_one),
                    grown: done.is_grown(),
                    item: done.item.as_ref().map(|item| catalogue.item(item)),
                    quantity: Some(each.fold(0, i64::saturating_add)),
                    ..empty
                }
            }
            What::Site(entry) => NoticeView {
                title: Some(entry.title.clone()),
                body: given(&entry.body),
                link: Some(CardLink::Notifications),
                ..empty
            },
        }
    }
}

/// Which entries of the site's list are new. The first list is what was there before we looked.
#[derive(Debug, Default)]
pub struct SiteList {
    last: Option<HashSet<String>>,
}

impl SiteList {
    /// `list` is newest first; the new ones come back oldest first.
    pub fn news(&mut self, list: Vec<SiteAlert>) -> Vec<SiteAlert> {
        let ids = list.iter().map(|entry| entry.id.clone()).collect();
        let Some(last) = self.last.replace(ids) else {
            return Vec::new();
        };
        let mut new: Vec<SiteAlert> = list
            .into_iter()
            .filter(|entry| !last.contains(&entry.id))
            .collect();
        new.reverse();
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Any time will do.
    const START: i64 = 1_800_000_000_000;
    const MINUTE: i64 = 60_000;
    const ALL: Wanted<'_> = Wanted {
        alerts: AlertOptions {
            stamina: true,
            hunger: true,
            sales: true,
            plans: true,
            passive: true,
            site: true,
            while_hidden: true,
        },
        quiet: &[],
    };

    fn message(who: &str, now: i32, stuck_at_ms: Option<i64>) -> Vec<Stamina> {
        vec![Stamina {
            account: Account {
                id: who.to_owned(),
                name: who.to_owned(),
            },
            now,
            max: 200,
            empty_in_seconds: None,
            refilled_at_ms: None,
            stuck_at_ms,
            in_session: false,
            place: None,
            starving_at_ms: None,
        }]
    }

    fn told(notices: &mut Notices, message: &[Stamina], now: i64) {
        let news = message.iter().flat_map(crate::stamina::news_in).collect();
        notices.stamina(message, news, ALL, now);
        notices.tick(now);
    }

    fn list(notices: &Notices) -> Vec<Seen> {
        let view = notices.view(&Catalogue::default()).into_iter();
        view.map(|notice| Seen {
            id: notice.id,
            at_ms: notice.at_ms,
        })
        .collect()
    }

    /// "Wrenna" ran out at the start, and is absent from a second later on.
    fn out_then_absent() -> Notices {
        let mut notices = Notices::default();
        told(&mut notices, &message("Wrenna", 0, Some(START)), START);
        told(&mut notices, &message("Miri", 150, None), START + 1_000);
        notices
    }

    #[test]
    fn trades_of_one_listing_add_up_and_only_what_was_seen_is_dismissed() {
        let mut notices = Notices::default();
        let owner = Account {
            id: "1".to_owned(),
            name: "Wrenna".to_owned(),
        };
        let sell = |notices: &mut Notices, now: i64| {
            let trade = Trade {
                listing: "7".to_owned(),
                key: "1".to_owned(),
                name: "Rope".to_owned(),
                rarity: Rarity::Common,
                quantity: 2,
                coins: 10,
                module: "idc-14".to_owned(),
                order: OrderSide::Sell,
                seller: "1".to_owned(),
                buyer: "9".to_owned(),
                at_ms: now,
            };
            notices.trade(trade, &owner, Some("1"), ALL, now);
        };
        sell(&mut notices, START);
        let first = list(&notices);
        // The same again is no news.
        sell(&mut notices, START);
        sell(&mut notices, START + 20_000);
        let both = list(&notices);
        assert_eq!((both.len(), &both[0].id), (1, &first[0].id));
        assert_eq!(both[0].at_ms, START + 20_000);
        let view = notices.view(&Catalogue::default());
        assert_eq!((view[0].quantity, view[0].coins), (Some(4), Some(20)));

        notices.dismiss(&first);
        assert_eq!(list(&notices), both);
        // 30 seconds after the first, not after the last.
        sell(&mut notices, START + 30_000);
        assert_eq!(list(&notices).len(), 2);
        notices.dismiss(&both);
        assert_eq!(list(&notices).len(), 1);
    }

    #[test]
    fn out_of_stamina_leaves_after_five_minutes_away_and_comes_back_as_it_was() {
        let mut notices = out_then_absent();
        let was = list(&notices);
        let leaves = START + 1_000 + 5 * MINUTE;
        assert_eq!(notices.deadline(), Some(leaves));
        notices.tick(leaves - MINUTE);
        assert_eq!(list(&notices), was);
        notices.tick(leaves);
        assert!(list(&notices).is_empty());
        assert_eq!(notices.deadline(), None);

        told(&mut notices, &message("Wrenna", 0, None), leaves + MINUTE);
        assert_eq!(list(&notices), was);

        notices.dismiss(&was);
        told(&mut notices, &message("Miri", 150, None), leaves + MINUTE);
        notices.tick(leaves + 10 * MINUTE);
        told(
            &mut notices,
            &message("Wrenna", 0, None),
            leaves + 11 * MINUTE,
        );
        assert!(list(&notices).is_empty());
    }

    /// What is told in turn, as "Wrenna" starves so many minutes after the start, at so many minutes after it. 0: she does.
    fn hunger(steps: &[(i64, Option<i64>, &str)]) {
        let mut notices = Notices::default();
        let mut newest = 0;
        for &(minute, starving_at, expected) in steps {
            let now = START + minute * MINUTE;
            let mut message = message("Wrenna", 150, None);
            message[0].starving_at_ms = starving_at.map(|at| match at {
                0 => 0,
                at => START + at * MINUTE,
            });
            told(&mut notices, &message, now);
            let view = notices.view(&Catalogue::default()).into_iter();
            let shown: Vec<String> = view
                .map(|notice| {
                    let id = notice.id.parse().unwrap();
                    let is_new = id > newest;
                    newest = newest.max(id);
                    format!("{}{:?}", if is_new { "new " } else { "" }, notice.kind)
                })
                .collect();
            assert_eq!(shown.join(", "), expected, "after {minute} minutes");
        }
    }

    #[test]
    fn a_hunger_is_told_as_it_begins_and_as_it_runs_out_and_again_only_after_a_meal() {
        hunger(&[
            (0, Some(15), "new Hungry"),
            (5, Some(16), "Hungry"),
            // The server doesn't know for a moment, as after a restart of its own.
            (6, None, ""),
            (7, Some(15), ""),
            (15, Some(0), "new Starving"),
            (30, None, ""),
            (31, Some(0), ""),
            // A bite: it starves again.
            (32, Some(40), ""),
            (40, Some(0), "new Starving"),
            // A meal, and the next hunger.
            (41, None, ""),
            (100, Some(115), "new Hungry"),
            // Without a connection: still the same, and then another one.
            (110, Some(116), "Hungry"),
            (200, Some(214), "new Hungry"),
            (400, Some(0), "new Starving"),
            (600, Some(0), "Starving"),
        ]);
    }

    #[test]
    fn our_own_lost_connection_is_no_absence() {
        let mut notices = out_then_absent();
        notices.connection_lost();
        notices.tick(START + 10 * MINUTE);
        assert_eq!(list(&notices).len(), 1);
        // The next message without the account begins it anew.
        let back = START + 11 * MINUTE;
        told(&mut notices, &message("Miri", 150, None), back);
        assert_eq!(notices.deadline(), Some(back + 5 * MINUTE));
    }

    #[test]
    fn out_of_stamina_is_over_once_recovered() {
        for (stamina, stays) in [(20, 1), (21, 0)] {
            let mut notices = out_then_absent();
            let message = message("Wrenna", stamina, None);
            told(&mut notices, &message, START + MINUTE);
            assert_eq!(list(&notices).len(), stays, "{stamina}");
        }
    }
}
