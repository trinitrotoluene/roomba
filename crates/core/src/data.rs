//! What the API tells us, as the engine knows it. The network and the rules share these types.

use std::collections::BTreeMap;

use crate::view::{PlanCount, Rarity};

/// One of the player's own.
#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub id: String,
    pub name: String,
}

/// A gathering session as it stands, or what is gathered without one.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    /// The session's. None: none runs.
    pub id: Option<String>,
    pub elapsed_seconds: i64,
    /// Without what wasn't tracked: what an hourly figure is over.
    pub tracked_seconds: i64,
    pub worth: f64,
    /// Not known in its first minutes.
    pub hourly: Option<f64>,
    pub items: Vec<Gathered>,
    /// What monsters gave, in none of the figures. None: it doesn't say.
    pub loot: Option<Vec<Gathered>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gathered {
    pub key: String,
    pub quantity: i64,
    /// Of the whole quantity.
    pub worth: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stamina {
    pub account: Account,
    pub now: i32,
    pub max: i32,
    pub empty_in_seconds: Option<i32>,
    /// These two come in one message only.
    pub refilled_at_ms: Option<i64>,
    pub stuck_at_ms: Option<i64>,
    pub in_session: bool,
    /// Its place among the player's accounts, which its colour goes by. An older server doesn't say.
    pub place: Option<u32>,
    /// It is hungry: when it starves, and 0 once it does. None: it is fed, or the server doesn't say.
    pub starving_at_ms: Option<i64>,
}

/// What one of the player's characters did, but for what it gathered. While nothing is gathered only its craft.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    pub account: String,
    pub place: Option<u32>,
    pub skill: Option<Skill>,
    /// The one it works on, or worked on last.
    pub craft: Option<Craft>,
}

/// The skill that gained XP last.
#[derive(Debug, Clone, PartialEq)]
pub struct Skill {
    /// The game's.
    pub id: i32,
    pub name: String,
    /// In the session, or since the gathering without one began.
    pub xp: i64,
    /// Lately. None: too early to say.
    pub hourly: Option<i64>,
    pub at_ms: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Craft {
    pub id: String,
    /// Its main output.
    pub item: String,
    /// What all of it gives of that.
    pub quantity: i64,
    /// All that it gives, and how much of each, the main output first. Empty: only that, or the server doesn't say.
    pub outputs: Vec<(String, i64)>,
    /// None: it gives none, or the server doesn't say.
    pub xp: Option<CraftXp>,
    pub progress: i32,
    pub total: i32,
    pub seconds_left: Option<i32>,
    /// None: their own.
    pub owner: Option<String>,
    pub step_at_ms: i64,
    pub finished_at_ms: Option<i64>,
}

/// What the account gains if it does all the rest.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CraftXp {
    pub left: i64,
    /// The level now and then, if that brings a new one.
    pub level: Option<i32>,
    pub level_after: Option<i32>,
    /// Else the part it is of the present one: 0.18 for 18%. None at the last level.
    pub level_part: Option<f64>,
}

/// Somebody filled somebody's order.
#[derive(Debug, Clone, PartialEq)]
pub struct Trade {
    pub listing: String,
    pub key: String,
    /// As the message has them, for an item the catalogue doesn't know.
    pub name: String,
    pub rarity: Rarity,
    pub quantity: i64,
    pub coins: i64,
    pub module: String,
    pub order: OrderSide,
    pub seller: String,
    pub buyer: String,
    pub at_ms: i64,
}

/// Which kind of order was filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderSide {
    Sell,
    Buy,
}

/// An entry of the site's list of alerts.
#[derive(Debug, Clone, PartialEq)]
pub struct SiteAlert {
    pub id: String,
    pub title: String,
    pub body: String,
    /// It tells that one of the player's orders was filled, as our own notice of the trade does.
    pub is_own_trade: bool,
}

/// The keys of the items that the player has open orders for, or None while that isn't known.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OwnOrders {
    pub sell: Option<Vec<String>>,
    pub buy: Option<Vec<String>>,
}

/// Passive crafts of one recipe that an account has at one building.
#[derive(Debug, Clone, PartialEq)]
pub struct PassiveCrafts {
    pub account: String,
    pub place: Option<u32>,
    pub building: String,
    pub building_name: String,
    /// The game's.
    pub recipe: i32,
    /// Its main output.
    pub item: String,
    /// What one craft gives.
    pub quantity: i32,
    pub queued: i32,
    pub running: i32,
    /// Not collected yet.
    pub done: i32,
    pub next_at_ms: Option<i64>,
    pub last_at_ms: Option<i64>,
    pub done_at_ms: Option<i64>,
}

/// How the items of the followed plan stand.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanTold {
    pub slug: String,
    pub revision: i64,
    /// Deleted, or no longer shared.
    pub gone: bool,
    /// By item.
    pub counts: BTreeMap<String, PlanCount>,
}

/// Things of one kind that an account has placed: how many, not how much they give.
#[derive(Debug, Clone, PartialEq)]
pub struct Growing {
    pub account: String,
    pub place: Option<u32>,
    /// The kind: the game's id of what was placed.
    pub placed: i32,
    /// What it mainly gives.
    pub item: String,
    pub growing: i32,
    /// For something to be done.
    pub waiting: i32,
    /// Not harvested yet.
    pub ready: i32,
    /// What most of the waiting ones need, when that is known. An older server: what all of them need.
    pub needs: Option<String>,
    /// How many need what, in a steady order. Those of which it isn't known are in `waiting` alone. Empty from an older server.
    pub needs_each: Vec<GrowingNeed>,
    pub next_at_ms: Option<i64>,
    pub last_at_ms: Option<i64>,
}

/// So many things need an item before they go on.
#[derive(Debug, Clone, PartialEq)]
pub struct GrowingNeed {
    pub item: String,
    pub count: i32,
}
