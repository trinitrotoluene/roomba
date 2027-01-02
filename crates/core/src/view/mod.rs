//! What the windows receive. `pnpm bindings` writes each type to `ui/src/bindings`.
//!
//! A 64-bit integer becomes a TypeScript `number`, which can't hold an entity id: send ids as `String`.
//! Text is ready to show; a time that counts up or down is Unix time in milliseconds, for the page to count.

pub mod format;
pub mod overlay;
mod plan;
mod session;

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;

use crate::catalogue::Item;
use crate::game::GameState;

pub use crate::look::Look;
pub use crate::moving::{Movement, Place};
pub use crate::parts::PartChoice;
pub use plan::{PinnedPlan, PlanCount, PlanState, PlanView};
pub use session::{FailureReason, SessionFailure, SessionState, SessionView};

/// The whole of what one window shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum View {
    Overlay(overlay::OverlayView),
    Lookup(LookupView),
    Settings(SettingsView),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum Notice {
    SignedOut,
    OutOfDate { way: WayOut },
    Offline { since_ms: i64 },
}

/// How a version that no longer works gets another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum WayOut {
    /// It can't update itself.
    None,
    /// Settings has the button.
    Settings,
    /// The player has clicked it.
    UnderWay,
}

/// The corner of the game's window that the overlay is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Corner {
    /// The game keeps nothing there by default.
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// The keys that are the overlay's while the player uses it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum MoveKey {
    Left,
    Right,
    Up,
    Down,
    Enter,
    Esc,
}

/// One of them went down, or up again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KeyPress {
    pub key: MoveKey,
    pub down: bool,
    /// Shift was down with it: the arrows then move the overlay finely.
    pub fine: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ItemView {
    /// `123`, or `cargo:123`.
    pub key: String,
    pub name: String,
    /// 1 to 10.
    pub tier: Option<u8>,
    pub rarity: Rarity,
    pub cargo: bool,
    /// The address of its picture.
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Rarity {
    Basic,
    /// Also what an unknown one is taken for.
    #[default]
    Common,
    Uncommon,
    Rare,
    Epic,
    Legendary,
    Mythic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CardKind {
    StaminaFull,
    StaminaOut,
    /// It has little satiation left.
    Hungry,
    /// It has none, and loses health.
    Starving,
    Sold,
    Bought,
    /// There is enough of a gathered item for the pinned plan.
    PlanEnough,
    /// The same of an item that was crafted.
    PlanCrafted,
    /// Passive crafts of an item are done and wait, or things that were placed are ready.
    PassiveDone,
    Site,
}

/// A page of the site.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CardLink {
    Orders,
    Notifications,
}

/// What the program tells the search. What it finds, its page asks for by commands.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LookupView {
    pub open: bool,
    /// Another number each time it is opened, and only then: the focus may come and go while it is open.
    pub opening: u32,
    /// Another number at each sign-in and sign-out: the page keeps nothing from before.
    pub sign_in: u32,
    /// Another number each time the items change. 0: none were read yet.
    pub items: u32,
    pub look: Look,
    /// The slug of the plan whose card it opened with.
    pub plan: Option<String>,
    /// The slugs of the player's craft plans that were made here, the last one first. Only these can be changed or deleted.
    pub made: Vec<String>,
    /// Of the characters in the game, while it is open.
    pub stamina: Vec<overlay::StaminaView>,
    /// None while it is closed.
    pub doing: Option<DoingView>,
}

/// What the player's characters do and what goes on by itself, as `OverlayView` has it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DoingView {
    pub gathering: Option<overlay::GatheringView>,
    pub crafting: Vec<overlay::CrafterView>,
    pub passive: Vec<overlay::PassiveView>,
    pub growing: Vec<overlay::GrowingView>,
}

/// An item as the search takes it, with the names that the API gives its fields.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CatalogueItem {
    /// `123`, or `cargo:123`.
    pub id: String,
    pub name: String,
    /// 0: none.
    pub tier: u8,
    pub rarity: Rarity,
    /// The address of its picture.
    pub icon: Option<String>,
    pub has_compendium_entry: bool,
    pub cannot_list_on_marketplace: bool,
}

impl From<&Item> for CatalogueItem {
    fn from(item: &Item) -> Self {
        Self {
            id: item.key.clone(),
            name: item.name.clone(),
            tier: item.tier.unwrap_or(0),
            rarity: item.rarity,
            icon: item.icon.clone(),
            has_compendium_entry: item.has_compendium_entry,
            cannot_list_on_marketplace: item.cannot_list_on_marketplace,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SettingsView {
    pub account: AccountView,
    pub options: OptionsView,
    /// Those of the overlay's panel, in its own order. None until its page has said.
    pub parts: Vec<PartChoice>,
    /// Whose stamina alerts can be turned off one by one. None while nobody is signed in.
    pub characters: Vec<CharacterView>,
    pub hotkeys: HotkeysView,
    /// Windows starts the program as the player signs in to it.
    pub starts_with_windows: bool,
    pub game: GameState,
    pub build: BuildInfo,
    /// The section to open with.
    pub section: Section,
    /// Another number each time an open window has to go to `section` by itself.
    pub sent_there: u32,
    pub update: UpdateView,
    pub screens: ScreensView,
    /// Where the log is kept.
    pub log_folder: String,
    /// One line at the top, about the program itself.
    pub notice: Option<String>,
}

/// What the overlay and the search are drawn by, which the site makes.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ScreensView {
    /// None: there are none yet.
    pub id: Option<String>,
    /// The day they were built.
    pub built: Option<String>,
    pub from: ScreensFrom,
    /// How getting the newest goes.
    pub state: ScreensState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ScreensFrom {
    #[default]
    Site,
    /// They are part of this program, which was built to try them out. No release has any.
    Trial,
    /// Of this computer, for development.
    Folder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ScreensState {
    #[default]
    Getting,
    Newest,
    /// The site couldn't be reached, or didn't have them whole.
    Unreachable,
    /// The newest doesn't work.
    Failed,
    /// The site has them for a newer version of the program alone.
    ForNewer,
}

/// A part of the settings window. The one that was open last is remembered until the program ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Section {
    #[default]
    General,
    Overlay,
    Look,
    Notifications,
    Keys,
    Account,
    About,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "state", rename_all = "camelCase")]
#[ts(export)]
pub enum AccountView {
    SignedOut {
        /// Why, if the player didn't ask for it.
        reason: Option<String>,
    },
    /// The player has to approve the sign-in in the browser.
    Approving {
        /// The page to open by hand, as no browser could be opened.
        address: Option<String>,
    },
    /// The player has. The server is asked for the session.
    SigningIn,
    SignedIn {
        /// None until the site has told us.
        name: Option<String>,
        /// If false, the player has to sign in again after the program ends.
        saved: bool,
    },
}

/// What the player can change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct OptionsView {
    pub place: Place,
    pub movement: Movement,
    pub look: Look,
    /// The overlay's parts in the player's order, also those its page doesn't know. None: nothing was changed.
    pub parts: Option<Vec<PartChoice>>,
    /// The overlay says how much XP a craft under way will give.
    pub craft_xp: bool,
    pub alerts: AlertOptions,
    pub sound: SoundOptions,
    /// Whether a log is kept.
    pub log: bool,
}

/// Which alerts the player wants.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct AlertOptions {
    pub stamina: bool,
    /// A character is hungry or starving.
    pub hunger: bool,
    pub sales: bool,
    pub plans: bool,
    /// Passive crafts that are done.
    pub passive: bool,
    pub site: bool,
    /// All of these also while the player has hidden the overlay.
    pub while_hidden: bool,
}

impl Default for AlertOptions {
    fn default() -> Self {
        Self {
            stamina: true,
            hunger: true,
            sales: true,
            plans: true,
            passive: true,
            site: true,
            while_hidden: true,
        }
    }
}

/// What plays as a notification comes out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct SoundOptions {
    /// None: nothing does.
    pub chime: Option<Chime>,
    /// In parts of a hundred.
    pub volume: u8,
}

/// The site's sounds, by the names of their files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Chime {
    Warm,
    Bowl,
    Knock,
    Ping,
}

impl Default for SoundOptions {
    fn default() -> Self {
        Self {
            chime: Some(Chime::Warm),
            volume: 100,
        }
    }
}

impl SoundOptions {
    /// One that can't be, in a file that somebody wrote, is as ever.
    pub fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let written = serde_json::Value::deserialize(deserializer)?;
        let read = serde_json::from_value::<Self>(written).unwrap_or_default();
        Ok(read.mended())
    }

    #[must_use]
    pub fn mended(self) -> Self {
        Self {
            volume: self.volume.min(100),
            ..self
        }
    }
}

/// One of the player's characters, in the game or not, as the settings know it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CharacterView {
    pub id: String,
    /// As it was last seen.
    pub name: String,
    pub alerts: bool,
}

/// One of our hotkeys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum HotkeyName {
    Lookup,
    Interact,
    /// Shows the overlay, or hides it.
    Hide,
}

impl HotkeyName {
    pub const ALL: [Self; 3] = [Self::Lookup, Self::Interact, Self::Hide];
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HotkeysView {
    pub lookup: HotkeyView,
    pub interact: HotkeyView,
    pub hide: HotkeyView,
}

impl HotkeysView {
    pub fn get(&self, name: HotkeyName) -> &HotkeyView {
        match name {
            HotkeyName::Lookup => &self.lookup,
            HotkeyName::Interact => &self.interact,
            HotkeyName::Hide => &self.hide,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HotkeyView {
    pub keys: String,
    pub state: HotkeyState,
    /// What the settings file says instead, which is no key we can use.
    pub unusable: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum HotkeyState {
    Ready,
    /// Another program holds it.
    Taken,
    /// Not ours now, as the game isn't in front.
    #[default]
    Off,
}

/// The program's own new version.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateView {
    pub state: UpdateState,
    /// When we were last told of the newest version.
    pub looked_at_ms: Option<i64>,
    /// About has something new.
    pub marked: bool,
    /// What is new in this version, if anything is worth telling.
    pub news: Option<NewsView>,
}

impl UpdateView {
    /// The version that the player could have.
    pub fn offers(&self) -> Option<&str> {
        match &self.state {
            UpdateState::Found { version, .. } | UpdateState::Failed { version, .. } => {
                Some(version)
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NewsView {
    pub version: String,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum UpdateState {
    NotSetUp,
    /// None newer is known.
    Newest {
        /// If false the site no longer takes what this version asks.
        works: bool,
    },
    /// The player asked.
    Looking,
    LookFailed,
    Found {
        version: String,
        /// Why it is worth having.
        reason: UpdateReason,
    },
    Downloading {
        version: String,
        percent: u8,
    },
    Installing {
        version: String,
    },
    Failed {
        version: String,
        why: UpdateFailure,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum UpdateReason {
    Ordinary,
    /// It closes a hole.
    Security,
    /// This version no longer works.
    Needed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum UpdateFailure {
    NotDownloaded,
    /// What came isn't what the maintainer signed.
    NotOurs,
    NotInstalled,
}

/// All that settings can ask for about a new version: never which, or where from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum UpdateWish {
    Look,
    /// At once, also while the game runs.
    Install,
    Cancel,
}

/// Which source this program was built from.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BuildInfo {
    pub version: String,
    /// The full hash, or empty when it was built outside a Git checkout.
    pub commit: String,
    /// The source had changes that no commit holds.
    pub dirty: bool,
    /// Built on someone's machine rather than by the release workflow.
    pub local: bool,
}

impl BuildInfo {
    /// The commit whose page shows the source of this very build, if there is one.
    pub fn exact_commit(&self) -> Option<&str> {
        (!self.dirty && !self.commit.is_empty()).then_some(&self.commit)
    }
}

/// Why a command failed, in words for the player.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UiError {
    pub message: String,
}

impl UiError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}
