//! What the player's characters craft, with a session or without one, and the XP of it, as the server tells it.
//!
//! Its times are by the server's clock, and the PC's may be wrong: what changes while we listen happened now.

use std::collections::HashMap;

use crate::catalogue::Catalogue;
use crate::data::{Craft, CraftXp, Progress};
use crate::freshness::STALE_AFTER;
use crate::view::overlay::{CraftView, CraftXpView, CrafterView, SkillView};

/// As many characters as have a row of stamina, whatever a server sends.
const MOST: usize = 6;

#[derive(Debug, Default)]
pub struct Crafting {
    rows: Vec<Row>,
    /// Since when nothing tells of it: the connection is gone, or there was none yet.
    cut_off_at: Option<i64>,
    has_heard: bool,
}

#[derive(Debug)]
struct Row {
    progress: Progress,
    /// Each of the server's times by our clock.
    xp_at: Option<i64>,
    step_at: i64,
    finished_at: Option<i64>,
}

impl Crafting {
    /// A whole message.
    pub fn read(&mut self, message: Vec<Progress>, now: i64) {
        // Of the first after a connection was opened nobody can say when it happened.
        let listened = self.has_heard && self.cut_off_at.is_none();
        self.has_heard = true;
        self.cut_off_at = None;
        let before: HashMap<String, Row> = std::mem::take(&mut self.rows)
            .into_iter()
            .map(|row| (row.progress.account.clone(), row))
            .collect();
        for progress in message.into_iter().take(MOST) {
            let last = before.get(&progress.account);
            self.rows.push(row_of(progress, last, listened, now));
        }
    }

    /// The XP gained before then. What is being crafted goes on.
    pub fn forget_xp_before(&mut self, then: i64) {
        for row in &mut self.rows {
            if row.xp_at.is_some_and(|at| at < then) {
                row.progress.skill = None;
            }
        }
    }

    pub fn connection_lost(&mut self, now: i64) {
        self.cut_off_at.get_or_insert(now);
    }

    /// The clock may have been set back: nothing happened later than now.
    pub fn clock_changed(&mut self, now: i64) {
        self.cut_off_at = self.cut_off_at.map(|at| at.min(now));
        for row in &mut self.rows {
            row.xp_at = row.xp_at.map(|at| at.min(now));
            row.step_at = row.step_at.min(now);
            row.finished_at = row.finished_at.map(|at| at.min(now));
        }
    }

    /// When it is too old to show.
    pub fn deadline(&self, now: i64) -> Option<i64> {
        let goes = self.cut_off_at.filter(|_| !self.rows.is_empty())? + STALE_AFTER;
        (goes > now).then_some(goes)
    }

    pub fn crafts(&self) -> impl Iterator<Item = &Craft> {
        self.rows
            .iter()
            .filter_map(|row| row.progress.craft.as_ref())
    }

    /// `name_of` tells a character's name, and `made_by` what a craft gives, and how much.
    pub fn view(
        &self,
        catalogue: &Catalogue,
        name_of: impl Fn(&str) -> String,
        made_by: impl Fn(&Craft) -> (String, i64),
        now: i64,
    ) -> Vec<CrafterView> {
        if self.cut_off_at.is_some_and(|at| now - at >= STALE_AFTER) {
            return Vec::new();
        }
        self.rows
            .iter()
            .map(|row| row.view(catalogue, &name_of, &made_by))
            .collect()
    }
}

fn row_of(mut progress: Progress, last: Option<&Row>, listened: bool, now: i64) -> Row {
    let ours = |server: i64, had: Option<(i64, i64)>| match had {
        Some((before, at)) if before == server => at,
        _ if listened => now,
        _ => server.min(now),
    };
    let last_craft = last.and_then(|last| Some((last, last.progress.craft.as_ref()?)));
    // The server says no more of it once it is finished, and not that it gave any: its line is to stay.
    if let (Some(craft), Some((_, had))) = (&mut progress.craft, last_craft)
        && craft.finished_at_ms.is_some()
        && craft.id == had.id
        && had.xp.is_some()
    {
        craft.xp = Some(CraftXp::default());
    }
    let craft = progress.craft.as_ref();
    let xp = progress.skill.as_ref().map(|skill| skill.at_ms);
    let last_xp = last.and_then(|last| Some((last.progress.skill.as_ref()?.at_ms, last.xp_at?)));
    Row {
        xp_at: xp.map(|at| ours(at, last_xp)),
        step_at: craft.map_or(0, |craft| {
            ours(
                craft.step_at_ms,
                last_craft.map(|(last, had)| (had.step_at_ms, last.step_at)),
            )
        }),
        finished_at: craft.and_then(|craft| craft.finished_at_ms).map(|at| {
            let had =
                last_craft.and_then(|(last, had)| Some((had.finished_at_ms?, last.finished_at?)));
            ours(at, had)
        }),
        progress,
    }
}

impl Row {
    fn view(
        &self,
        catalogue: &Catalogue,
        name_of: impl Fn(&str) -> String,
        made_by: impl Fn(&Craft) -> (String, i64),
    ) -> CrafterView {
        let Progress {
            account,
            place,
            skill,
            craft,
        } = &self.progress;
        let craft_view = |craft: &Craft| {
            let (item, quantity) = made_by(craft);
            CraftView {
                id: craft.id.clone(),
                item: catalogue.item(&item),
                quantity,
                progress: craft.progress,
                total: craft.total,
                seconds_left: craft.seconds_left,
                owner: craft.owner.clone(),
                step_at_ms: self.step_at,
                finished_at_ms: self.finished_at,
                xp: craft.xp.map(|xp| CraftXpView {
                    left: xp.left,
                    level: xp.level,
                    level_after: xp.level_after,
                    level_part: xp.level_part,
                }),
            }
        };
        CrafterView {
            id: account.clone(),
            name: name_of(account),
            place: *place,
            skill: skill.as_ref().map(|skill| SkillView {
                id: skill.id,
                name: skill.name.clone(),
                xp: skill.xp,
                hourly: skill.hourly,
                at_ms: self.xp_at.unwrap_or_default(),
            }),
            craft: craft.as_ref().map(craft_view),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: i64 = 1_800_000_000_000;
    /// The server's clock is an hour ahead.
    const AHEAD: i64 = 3_600_000;

    fn craft(id: &str, step: i64, finished: bool) -> Vec<Progress> {
        vec![Progress {
            account: "1".to_owned(),
            place: Some(0),
            skill: None,
            craft: Some(Craft {
                id: id.to_owned(),
                item: "7".to_owned(),
                quantity: 20,
                outputs: Vec::new(),
                xp: (!finished).then_some(CraftXp {
                    left: 4_200,
                    ..CraftXp::default()
                }),
                progress: 1,
                total: 10,
                seconds_left: None,
                owner: None,
                step_at_ms: START + AHEAD + step,
                finished_at_ms: finished.then_some(START + AHEAD + step),
            }),
        }]
    }

    fn times(crafting: &Crafting, now: i64) -> Vec<(i64, Option<i64>)> {
        let view = crafting.view(
            &Catalogue::default(),
            str::to_owned,
            |it| (it.item.clone(), it.quantity),
            now,
        );
        let crafts = view.into_iter().filter_map(|it| it.craft);
        crafts
            .map(|it| {
                (
                    it.step_at_ms - START,
                    it.finished_at_ms.map(|at| at - START),
                )
            })
            .collect()
    }

    #[test]
    fn the_times_of_a_craft_are_ours() {
        let mut crafting = Crafting::default();
        // It was under way already.
        crafting.read(craft("a", 0, false), START);
        assert_eq!(times(&crafting, START), [(0, None)]);
        crafting.read(craft("a", 5_000, true), START + 5_100);
        assert_eq!(times(&crafting, START + 6_000), [(5_100, Some(5_100))]);
        // Told again, as something else changed.
        crafting.read(craft("a", 5_000, true), START + 7_000);
        assert_eq!(times(&crafting, START + 7_000), [(5_100, Some(5_100))]);
    }

    #[test]
    fn a_craft_that_gave_xp_still_says_so_once_it_is_finished() {
        let mut crafting = Crafting::default();
        let mut left = |message| {
            crafting.read(message, START);
            crafting.crafts().next().unwrap().xp.map(|xp| xp.left)
        };
        assert_eq!(left(craft("a", 0, false)), Some(4_200));
        assert_eq!(left(craft("a", 1, true)), Some(0));
        assert_eq!(left(craft("a", 1, true)), Some(0));
        assert_eq!(left(craft("b", 2, true)), None);
    }

    #[test]
    fn nothing_old_stays_after_the_connection_is_lost() {
        let mut crafting = Crafting::default();
        crafting.read(craft("a", 0, false), START);
        crafting.connection_lost(START + 1_000);
        crafting.connection_lost(START + 9_000);
        assert_eq!(crafting.deadline(START + 9_000), Some(START + 16_000));
        assert_eq!(times(&crafting, START + 15_999).len(), 1);
        assert_eq!(times(&crafting, START + 16_000).len(), 0);
        assert_eq!(crafting.deadline(START + 16_000), None);
        // The next was begun while nobody listened, who knows when.
        crafting.read(craft("b", 9_000, false), START + 20_000);
        assert_eq!(times(&crafting, START + 20_000).len(), 1);
    }
}
