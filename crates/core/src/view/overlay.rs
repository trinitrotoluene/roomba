//! What the overlay's page receives: plain numbers and ids, which the page puts in words.
//!
//! All times are Unix time in milliseconds. A 64-bit integer becomes a JavaScript `number`, which can't hold an
//! entity id: send ids as `String`.

use serde::Serialize;
use ts_rs::TS;

pub use super::{
    CardKind, CardLink, Corner, ItemView, Look, Movement, Notice, PartChoice, Place, Rarity,
    SessionView, SoundOptions,
};

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OverlayView {
    /// The player can see the overlay: the page must not judge that by itself.
    pub visible: bool,
    /// The player hid it: only notifications come out. With `visible` false not even those, and what comes is for the bell.
    pub hidden: bool,
    /// The overlay takes the mouse.
    pub interact: bool,
    pub corner: Corner,
    /// Where it lies, that corner included, and how it gets elsewhere.
    pub place: Place,
    pub movement: Movement,
    pub look: Look,
    /// The panel's parts in the player's order. None: nothing was changed.
    pub parts: Option<Vec<PartChoice>>,
    /// One line in place of the figures.
    pub notice: Option<Notice>,
    pub session: SessionView,
    /// What gathering gave in the running session, or gives while none runs. None: nothing is gathered, or none was read yet.
    pub gathering: Option<GatheringView>,
    /// Those of the player's characters that crafted or gained XP in the running session, or since the gathering without one
    /// began. Else those that craft, until some minutes after their last step. None if the server doesn't tell.
    pub crafting: Vec<CrafterView>,
    /// The passive crafts of the player's characters, with a session or without one, by `place`.
    pub passive: Vec<PassiveView>,
    /// What the player's characters have placed, as `passive`.
    pub growing: Vec<GrowingView>,
    /// With a session or without one. None: no character is in the game.
    pub stamina: Option<StaminaListView>,
    /// Newest first, at most 20.
    pub notices: Vec<NoticeView>,
    /// Another number each time a sound is to be played.
    pub rings: u32,
    pub sound: SoundOptions,
    /// Settings has something new: its button has a mark.
    pub news: bool,
    /// The key that lets the mouse use the overlay, as the player reads it.
    pub interact_keys: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NoticeView {
    pub id: String,
    /// Raised, or last added to. Passive crafts are added without a change of it.
    pub at_ms: i64,
    pub kind: CardKind,
    /// The account's name, for stamina and hunger, and for a trade of another account than the signed-in one.
    pub account: Option<String>,
    /// That account's, for stamina, hunger and passive crafts: see `StaminaView`.
    pub place: Option<u32>,
    /// Where passive crafts are done.
    pub building: Option<String>,
    /// For the kind `PassiveDone`: things that grew are ready, not crafts done. `quantity` is how many.
    pub grown: bool,
    pub item: Option<ItemView>,
    pub quantity: Option<i64>,
    pub coins: Option<i64>,
    pub region: Option<String>,
    /// The site's own words, for the kind "site" alone.
    pub title: Option<String>,
    pub body: Option<String>,
    pub link: Option<CardLink>,
}

/// The figures of a session of gathering, or of gathering without one.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GatheringView {
    /// None runs: it comes and goes by itself, and nothing of it is kept.
    pub no_session: bool,
    /// The clock shows the time since then.
    pub clock_zero_ms: i64,
    /// At its longest: 12 hours.
    pub clock_stopped: bool,
    /// None: there are items, and none has a price.
    pub worth: Option<f64>,
    /// None: too early to say, or `worth` is none.
    pub hourly: Option<f64>,
    /// What anything an hour is over: the session's time without what wasn't tracked.
    pub tracked_seconds: i64,
    /// Those gained in the last minute, and the two most gathered of the others.
    pub items: Vec<GatheredView>,
    /// In the same way what monsters gave, in none of the figures above.
    pub loot: Vec<GatheredView>,
    pub read_at_ms: i64,
    /// Its figures are old: it says when they were read.
    pub stale: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GatheredView {
    pub item: ItemView,
    /// In the session.
    pub total: i64,
    /// None: no reading showed a gain yet.
    pub last_gain: Option<GainView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GainView {
    /// Adds up, until a reading showed no more and a minute has passed since the last. At most the total.
    pub quantity: i64,
    /// The last of them.
    pub at_ms: i64,
}

/// What a character did in the session, but for what it gathered. While nothing is gathered only its craft.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CrafterView {
    pub id: String,
    pub name: String,
    /// As in `StaminaView`.
    pub place: Option<u32>,
    /// None: it gained no XP yet, or nothing is gathered.
    pub skill: Option<SkillView>,
    /// None: it crafted nothing yet.
    pub craft: Option<CraftView>,
}

/// The skill that gained XP last.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SkillView {
    /// The game's.
    pub id: i32,
    pub name: String,
    /// In the session, or since the gathering without one began.
    pub xp: i64,
    /// Lately. None: too early to say.
    pub hourly: Option<i64>,
    /// When it last gained.
    pub at_ms: i64,
}

/// The craft that a character works on. A finished one stays until the first step of the next.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CraftView {
    pub id: String,
    pub item: ItemView,
    /// What all of it gives.
    pub quantity: i64,
    /// Of the whole craft, whoever worked on it.
    pub progress: i32,
    pub total: i32,
    /// At the character's own pace. None: too early to say.
    pub seconds_left: Option<i32>,
    /// Whose it is, if somebody else's.
    pub owner: Option<String>,
    /// The character's own last step.
    pub step_at_ms: i64,
    pub finished_at_ms: Option<i64>,
    /// None: it gives none, nobody knows, or the player doesn't want to see it.
    pub xp: Option<CraftXpView>,
}

/// What the character gains if it does all the rest: an estimate. As the server has it, but 0 once the craft is finished.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CraftXpView {
    pub left: i64,
    /// The skill's level now and then, if that brings a new one.
    pub level: Option<i32>,
    pub level_after: Option<i32>,
    /// Else the part it is of the present one: 0.18 for 18%. None at the last level.
    pub level_part: Option<f64>,
}

/// Passive crafts of one recipe that a character has at one building.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PassiveView {
    /// The character's.
    pub id: String,
    pub name: String,
    /// As in `StaminaView`.
    pub place: Option<u32>,
    pub building: BuildingView,
    /// The game's.
    pub recipe: i32,
    /// Its main output.
    pub item: ItemView,
    /// What one craft gives.
    pub quantity: i32,
    /// How many crafts wait for a slot, are under way, and are done but not collected.
    pub queued: i32,
    pub running: i32,
    pub done: i32,
    /// When the next one will be done, and the last.
    pub next_at_ms: Option<i64>,
    pub last_at_ms: Option<i64>,
    /// When the newest of those done was.
    pub done_at_ms: Option<i64>,
}

/// Things of one kind that a character has placed.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GrowingView {
    /// The character's.
    pub id: String,
    pub name: String,
    /// As in `StaminaView`.
    pub place: Option<u32>,
    /// The kind: the game's id of what was placed.
    pub placed: i32,
    /// What it mainly gives.
    pub item: ItemView,
    /// How many of them grow, wait for something, and are ready: things, not items.
    pub growing: i32,
    pub waiting: i32,
    pub ready: i32,
    /// What most of the waiting ones need, when that is known.
    pub needs: Option<ItemView>,
    /// How many of the waiting ones need what, in a steady order.
    pub needs_each: Vec<GrowingNeedView>,
    /// When the next one's growth ends, and the last's.
    pub next_at_ms: Option<i64>,
    pub last_at_ms: Option<i64>,
    /// When we first saw all of them ready, by this PC's clock. None: they aren't.
    pub ready_since_ms: Option<i64>,
}

/// So many things need an item before they go on.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GrowingNeedView {
    pub item: ItemView,
    pub count: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BuildingView {
    pub id: String,
    pub name: String,
}

/// The stamina of the player's characters that are in the game.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StaminaListView {
    /// At most 6, those in the session first. One who joins comes last. One who logs off from a session stays, unless one
    /// that is here needs the row; without one its row goes.
    pub characters: Vec<StaminaView>,
    /// Those left out of `characters`.
    pub more: usize,
    /// Reason enough to show it when nothing else is: somebody isn't full. It changes slowly, so that nothing flickers.
    pub worth_showing: bool,
    /// The figures are old: since when.
    pub stale_since_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StaminaView {
    pub id: String,
    pub name: String,
    /// Among the player's accounts, from 0: its colour goes by it. None: the server doesn't say.
    pub place: Option<u32>,
    pub in_session: bool,
    pub now: i32,
    pub max: i32,
    pub state: StaminaState,
    /// It is hungry: when it starves, and 0 once it does. None: it is fed, or that isn't known.
    pub starving_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum StaminaState {
    Full,
    Out,
    Draining {
        empty_at_ms: i64,
    },
    Idle,
    /// Logged off, for now: its figures are old.
    Offline,
}
