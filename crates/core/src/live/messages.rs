//! The parts of `contract/live.proto` that we read. Numbers left out are fields we don't.

use prost::Message;

pub const TRADE_EXECUTED: i32 = 1;
pub const PONG: i32 = 5;
pub const CLOSED_LISTING: i32 = 6;
pub const GATHERING_STAMINA: i32 = 8;
pub const GATHERING_PROGRESS: i32 = 9;
pub const PLAN_COUNTS: i32 = 10;
pub const GATHERING_SESSION: i32 = 11;
pub const PASSIVE_CRAFTS: i32 = 12;

/// The one message of every binary frame.
#[derive(Clone, PartialEq, Message)]
pub struct MarketUpdate {
    #[prost(int32, tag = "1")]
    pub kind: i32,
    #[prost(message, optional, tag = "3")]
    pub trade: Option<TradeExecuted>,
    #[prost(message, optional, tag = "9")]
    pub stamina: Option<GatheringStamina>,
    #[prost(message, optional, tag = "10")]
    pub progress: Option<GatheringProgress>,
    #[prost(message, optional, tag = "11")]
    pub plan: Option<PlanCounts>,
    #[prost(message, optional, tag = "12")]
    pub session: Option<GatheringSession>,
    #[prost(message, optional, tag = "13")]
    pub passive: Option<PassiveCraftsMessage>,
}

/// An order was filled, in whole or in part.
#[derive(Clone, PartialEq, Message)]
pub struct TradeExecuted {
    #[prost(string, tag = "1")]
    pub listing_id: String,
    #[prost(int32, tag = "2")]
    pub item_id: i32,
    #[prost(string, tag = "3")]
    pub module: String,
    #[prost(int32, tag = "5")]
    pub quantity: i32,
    #[prost(int64, tag = "6")]
    pub total_value: i64,
    /// "buy" or "sell": what the other side did.
    #[prost(string, tag = "7")]
    pub event_type: String,
    #[prost(int64, tag = "8")]
    pub timestamp_ms: i64,
    #[prost(string, tag = "11")]
    pub item_name: String,
    #[prost(bool, tag = "12")]
    pub is_cargo_item: bool,
    #[prost(string, tag = "13")]
    pub item_rarity: String,
    #[prost(string, tag = "16")]
    pub buyer_id: String,
    #[prost(string, tag = "17")]
    pub seller_id: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct GatheringStamina {
    #[prost(message, repeated, tag = "1")]
    pub accounts: Vec<StaminaAccount>,
}

#[derive(Clone, PartialEq, Message)]
pub struct StaminaAccount {
    #[prost(string, tag = "1")]
    pub entity_id: String,
    #[prost(string, tag = "2")]
    pub username: String,
    #[prost(int32, tag = "3")]
    pub stamina: i32,
    #[prost(int32, tag = "4")]
    pub max_stamina: i32,
    #[prost(int32, optional, tag = "5")]
    pub empty_in_seconds: Option<i32>,
    #[prost(int64, optional, tag = "6")]
    pub refilled_at_ms: Option<i64>,
    #[prost(int64, optional, tag = "7")]
    pub stuck_at_ms: Option<i64>,
    #[prost(bool, tag = "8")]
    pub in_session: bool,
    #[prost(int32, optional, tag = "9")]
    pub place: Option<i32>,
    #[prost(int64, optional, tag = "11")]
    pub starving_at_ms: Option<i64>,
}

#[derive(Clone, PartialEq, Message)]
pub struct GatheringProgress {
    #[prost(message, repeated, tag = "1")]
    pub accounts: Vec<ProgressAccount>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProgressAccount {
    #[prost(string, tag = "1")]
    pub entity_id: String,
    #[prost(int32, optional, tag = "2")]
    pub place: Option<i32>,
    #[prost(int32, optional, tag = "3")]
    pub skill: Option<i32>,
    #[prost(string, tag = "4")]
    pub skill_name: String,
    #[prost(int64, tag = "5")]
    pub xp: i64,
    #[prost(int64, optional, tag = "6")]
    pub xp_per_hour: Option<i64>,
    #[prost(int64, optional, tag = "7")]
    pub xp_at_ms: Option<i64>,
    #[prost(message, optional, tag = "8")]
    pub craft: Option<ProgressCraft>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProgressCraft {
    #[prost(string, tag = "1")]
    pub craft_id: String,
    #[prost(int32, tag = "3")]
    pub item_id: i32,
    #[prost(bool, tag = "4")]
    pub is_cargo: bool,
    #[prost(int32, tag = "5")]
    pub quantity: i32,
    #[prost(int32, tag = "6")]
    pub progress: i32,
    #[prost(int32, tag = "7")]
    pub total: i32,
    #[prost(int32, optional, tag = "8")]
    pub seconds_left: Option<i32>,
    #[prost(string, optional, tag = "9")]
    pub owner_name: Option<String>,
    #[prost(int64, tag = "10")]
    pub step_at_ms: i64,
    #[prost(int64, optional, tag = "11")]
    pub finished_at_ms: Option<i64>,
    #[prost(int64, optional, tag = "12")]
    pub xp_left: Option<i64>,
    #[prost(int32, optional, tag = "13")]
    pub level: Option<i32>,
    #[prost(int32, optional, tag = "14")]
    pub level_after: Option<i32>,
    #[prost(double, optional, tag = "15")]
    pub level_part: Option<f64>,
    #[prost(message, repeated, tag = "16")]
    pub outputs: Vec<ProgressOutput>,
}

#[derive(Clone, PartialEq, Message)]
pub struct ProgressOutput {
    #[prost(int32, tag = "1")]
    pub item_id: i32,
    #[prost(bool, tag = "2")]
    pub is_cargo: bool,
    #[prost(int32, tag = "3")]
    pub quantity: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct GatheringSession {
    /// None: none runs.
    #[prost(string, optional, tag = "1")]
    pub id: Option<String>,
    #[prost(int64, tag = "2")]
    pub elapsed_seconds: i64,
    #[prost(int64, tag = "3")]
    pub tracked_seconds: i64,
    #[prost(double, optional, tag = "4")]
    pub worth: Option<f64>,
    #[prost(double, optional, tag = "5")]
    pub hourly: Option<f64>,
    #[prost(message, repeated, tag = "6")]
    pub items: Vec<SessionItem>,
    #[prost(message, optional, tag = "7")]
    pub now: Option<GatheringNow>,
    #[prost(message, repeated, tag = "8")]
    pub loot: Vec<LootItem>,
}

/// What is gathered while no session runs.
#[derive(Clone, PartialEq, Message)]
pub struct GatheringNow {
    #[prost(int64, tag = "1")]
    pub elapsed_seconds: i64,
    #[prost(double, optional, tag = "2")]
    pub worth: Option<f64>,
    #[prost(double, optional, tag = "3")]
    pub hourly: Option<f64>,
    #[prost(message, repeated, tag = "4")]
    pub items: Vec<SessionItem>,
    #[prost(message, repeated, tag = "5")]
    pub loot: Vec<LootItem>,
}

/// What monsters gave.
#[derive(Clone, PartialEq, Message)]
pub struct LootItem {
    #[prost(int32, tag = "1")]
    pub item_id: i32,
    #[prost(bool, tag = "2")]
    pub is_cargo: bool,
    #[prost(int64, tag = "3")]
    pub quantity: i64,
}

#[derive(Clone, PartialEq, Message)]
pub struct SessionItem {
    #[prost(int32, tag = "1")]
    pub item_id: i32,
    #[prost(bool, tag = "2")]
    pub is_cargo: bool,
    #[prost(int64, tag = "3")]
    pub quantity: i64,
    #[prost(double, optional, tag = "4")]
    pub worth: Option<f64>,
}

#[derive(Clone, PartialEq, Message)]
pub struct PassiveCraftsMessage {
    #[prost(message, repeated, tag = "1")]
    pub crafts: Vec<PassiveCrafts>,
    #[prost(message, repeated, tag = "2")]
    pub growing: Vec<Growing>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Growing {
    #[prost(string, tag = "1")]
    pub entity_id: String,
    #[prost(int32, optional, tag = "2")]
    pub place: Option<i32>,
    #[prost(int32, tag = "3")]
    pub placed_id: i32,
    #[prost(int32, tag = "4")]
    pub item_id: i32,
    #[prost(bool, tag = "5")]
    pub is_cargo: bool,
    #[prost(int32, tag = "6")]
    pub growing: i32,
    #[prost(int32, tag = "7")]
    pub waiting: i32,
    #[prost(int32, tag = "8")]
    pub ready: i32,
    #[prost(int32, optional, tag = "9")]
    pub needs_item_id: Option<i32>,
    #[prost(bool, tag = "10")]
    pub needs_is_cargo: bool,
    #[prost(int64, optional, tag = "11")]
    pub next_at_ms: Option<i64>,
    #[prost(int64, optional, tag = "12")]
    pub last_at_ms: Option<i64>,
    #[prost(message, repeated, tag = "13")]
    pub needs: Vec<GrowingNeed>,
}

#[derive(Clone, PartialEq, Message)]
pub struct GrowingNeed {
    #[prost(int32, tag = "1")]
    pub item_id: i32,
    #[prost(bool, tag = "2")]
    pub is_cargo: bool,
    #[prost(int32, tag = "3")]
    pub count: i32,
}

#[derive(Clone, PartialEq, Message)]
pub struct PassiveCrafts {
    #[prost(string, tag = "1")]
    pub entity_id: String,
    #[prost(int32, optional, tag = "2")]
    pub place: Option<i32>,
    #[prost(string, tag = "3")]
    pub building_id: String,
    #[prost(string, tag = "4")]
    pub building_name: String,
    #[prost(int32, tag = "5")]
    pub recipe_id: i32,
    #[prost(int32, tag = "6")]
    pub item_id: i32,
    #[prost(bool, tag = "7")]
    pub is_cargo: bool,
    #[prost(int32, tag = "8")]
    pub quantity: i32,
    #[prost(int32, tag = "9")]
    pub queued: i32,
    #[prost(int32, tag = "10")]
    pub running: i32,
    #[prost(int32, tag = "11")]
    pub done: i32,
    #[prost(int64, optional, tag = "12")]
    pub next_at_ms: Option<i64>,
    #[prost(int64, optional, tag = "13")]
    pub last_at_ms: Option<i64>,
    #[prost(int64, optional, tag = "14")]
    pub done_at_ms: Option<i64>,
}

#[derive(Clone, PartialEq, Message)]
pub struct PlanCounts {
    #[prost(string, tag = "1")]
    pub slug: String,
    #[prost(int32, tag = "2")]
    pub revision: i32,
    #[prost(bool, tag = "3")]
    pub gone: bool,
    #[prost(message, repeated, tag = "4")]
    pub items: Vec<PlanCount>,
}

#[derive(Clone, PartialEq, Message)]
pub struct PlanCount {
    /// The key of the costing's row.
    #[prost(string, tag = "1")]
    pub item: String,
    #[prost(double, tag = "2")]
    pub needed: f64,
    #[prost(double, tag = "3")]
    pub covered: f64,
    #[prost(double, tag = "4")]
    pub to_make: f64,
    #[prost(double, tag = "5")]
    pub held: f64,
    #[prost(double, tag = "6")]
    pub in_crafts: f64,
    #[prost(double, tag = "7")]
    pub growing: f64,
}
