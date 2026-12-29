//! The craft plan that the player pinned, as both the overlay's page and the search's receive it.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;

use super::ItemView;

/// What is told at each change. The rest is large: the page asks for it as `figures` changes.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlanView {
    pub slug: String,
    /// The game's ids of the skills whose steps are suggested. None: of all.
    pub skills: Vec<u32>,
    /// Of the items, 0 for those without one. None: all.
    pub tiers: Vec<u8>,
    pub state: PlanState,
    /// None: it wasn't yet.
    pub read_at: Option<i64>,
    /// Another number each time what was read is something else.
    pub figures: u32,
    /// How its items stand now, by key. None: the server doesn't tell, and what was read is all there is.
    pub counts: Option<BTreeMap<String, PlanCount>>,
}

/// One item of the plan. All may be fractions.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlanCount {
    pub needed: f64,
    /// Held, left over from other steps, or owned.
    pub covered: f64,
    /// Of what is to go, what is made or unpacked. The rest is bought.
    pub to_make: f64,
    /// In all the places the plan counts, `in_crafts` included.
    pub held: f64,
    /// In crafts that weren't collected yet, `growing` included.
    pub in_crafts: f64,
    /// What grows, or can be harvested.
    pub growing: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PlanState {
    Loading,
    Ok,
    /// It couldn't be read just now. What was read before stays.
    Failed,
    /// Deleted, or no longer shared.
    Gone,
}

/// All of it.
#[derive(Debug, Serialize)]
pub struct PinnedPlan<'a> {
    #[serde(flatten)]
    pub plan: &'a PlanView,
    /// The site's answers, as it gave them. Of the costings' three views only the one for the plan's luck is there, under `average`.
    pub saved: Option<&'a Value>,
    pub costing: Option<&'a Value>,
    /// `costing` with nothing held. None: not read yet.
    pub scratch: Option<&'a Value>,
    /// What the costing names.
    pub items: &'a [ItemView],
}
