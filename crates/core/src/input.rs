//! What reaches the engine. Everything here is already understood: no JSON, no protobuf.

use serde::Deserialize;
use serde_json::Value;
use tokio::sync::oneshot;

use crate::auth::SignInPage;
use crate::catalogue::CatalogueRead;
use crate::data::{
    Account, Growing, OwnOrders, PassiveCrafts, PlanTold, Progress, Reading, SiteAlert, Stamina,
    Trade,
};
use crate::game::GameState;
use crate::jobs::{Failure, Ticket};
use crate::links::Link;
use crate::plan::change::{Done, NotChanged};
use crate::plan::{PlanRead, Wish};
use crate::reads::ReadFailure;
use crate::updates::UpdateNews;
use crate::view::{
    CatalogueItem, FailureReason, HotkeyName, HotkeyState, OptionsView, PartChoice, Place,
    ScreensView, Section, UiError, UpdateWish,
};

pub enum Input {
    /// The computer slept, or its clock was changed.
    Woke,
    Game(GameState),
    /// The overlay takes the mouse, or no longer does.
    Interact(bool),
    /// The player moved the overlay there.
    Placed(Place),
    /// The player put the parts of its panel in this order. None: in its own again.
    Arranged(Option<Vec<PartChoice>>),
    /// The parts its page has.
    Parts(Vec<PartChoice>),
    /// How the overlay's and the search's screens stand.
    Screens(ScreensView),
    /// Whether its last sound could be played.
    Sounds(bool),
    /// The lookup opened, or closed.
    Lookup(bool),
    /// It opened with the card of the pinned plan.
    LookupAtPlan,
    /// It read a craft plan, and there is none any more.
    PlanGone(String),
    /// The player hid the overlay, or shows it again.
    Hidden(bool),
    /// The overlay's page crashed, or is back.
    PageAway(bool),
    Hotkeys(HotkeyStates),
    Settings(SettingsEvent),
    /// Whether Windows starts the program, as Windows itself has it.
    StartsWithWindows(bool),
    /// Whether the browser could be opened for the sign-in.
    BrowserOpened(bool),
    /// Whether the log could be written, told when that changes.
    LogWritable(bool),
    /// The player clicked "Start" for a gathering session. How it goes is in the view.
    StartSession {
        /// With what is gathered without one.
        keep: bool,
    },
    EndSession,
    Command(Command),
    /// What the player asks for about a new version. How it goes is in the view.
    Update(UpdateWish),
    /// The player has seen these, or closed them.
    DismissNotices(Vec<Seen>),
    /// What came of a job, or was sent by the socket.
    Answer(Ticket, Answer),
}

/// A notice as the page saw it: one that was added to since stays.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    pub id: String,
    pub at_ms: i64,
}

/// What a player asked for in one of our windows.
pub enum Command {
    /// Every item, as soon as they are there.
    Items {
        reply: ItemsReply,
    },
    /// The answer is the page to open in the browser, or none if there is nothing to open: why is in the view.
    SignIn {
        reply: LinkReply,
    },
    /// Also cancels a sign-in.
    SignOut {
        reply: Reply,
    },
    /// The program is about to end. The answer comes once no session is left that nobody has.
    Leave {
        reply: Reply,
    },
    SaveSettings {
        options: OptionsView,
        reply: Reply,
    },
    /// The stamina alerts of one character.
    SaveCharacter {
        id: String,
        alerts: bool,
        reply: Reply,
    },
    /// Another craft plan to follow, or none.
    PinPlan {
        slug: Option<String>,
        reply: Reply,
    },
    /// Which of its steps are suggested.
    FilterPlan {
        skills: Vec<u32>,
        tiers: Vec<u8>,
        reply: Reply,
    },
    /// Make a craft plan, or change or delete one that was made here. The answer is its slug.
    ChangePlan {
        wish: Wish,
        reply: PlanReply,
    },
    /// Another key, that the shell knows to be one and to be free.
    SaveKey {
        name: HotkeyName,
        keys: String,
        reply: Reply,
    },
}

/// Whether each hotkey is ours at the moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyStates {
    pub lookup: HotkeyState,
    pub interact: HotkeyState,
    pub hide: HotkeyState,
}

pub type Reply = oneshot::Sender<Result<(), UiError>>;
pub type PlanReply = oneshot::Sender<Result<String, UiError>>;
pub type LinkReply = oneshot::Sender<Result<Option<Link>, UiError>>;
pub type ItemsReply = oneshot::Sender<Result<Vec<CatalogueItem>, ReadFailure>>;

pub enum SettingsEvent {
    Opened,
    Closed,
    /// The player went to that section.
    Section(Section),
    /// It is about to open from the overlay, or from the tray for the update.
    ComesFrom(Origin),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Overlay,
    /// The tray's item for the update.
    Update,
}

pub enum Answer {
    Auth(Auth),
    /// The session or the sign-in with that ticket is over, on the server too if it could be told.
    Ended,
    Accounts(Result<Vec<Account>, Failure>),
    /// How starting or ending the gathering session went.
    SessionChanged(Result<(), FailureReason>),
    /// The id of the running session, or none.
    Running(Result<Option<String>, Failure>),
    /// The running session, or none.
    Reading(Result<Option<Reading>, Failure>),
    SiteAlerts(Result<Vec<SiteAlert>, Failure>),
    Orders(Result<OwnOrders, Failure>),
    /// None: there is no such plan, or no longer for this player.
    Plan(Result<Option<PlanRead>, ReadFailure>),
    PlanScratch(Result<Value, ReadFailure>),
    /// What came of a change to a craft plan of the player's.
    PlanChanged(Result<Done, NotChanged>),
    /// What the disk had.
    StoredCatalogue(Option<CatalogueRead>),
    Catalogue(Result<CatalogueRead, Failure>),
    SettingsSaved(bool),
    Update(UpdateNews),
    Socket(SocketEvent),
}

/// News of the session that began with this ticket.
pub enum Auth {
    /// The browser is to open this page, and the player to approve it there.
    Waits(SignInPage),
    /// The player has. The server is asked for the session.
    Exchanging,
    /// Signed in, or its token was renewed.
    SignedIn {
        account: Account,
        /// It will still be there at the next start.
        saved: bool,
        /// When to renew its token.
        refresh_at: Option<i64>,
    },
    /// The token couldn't be renewed yet.
    Unreachable { retry_at: i64 },
    SignedOut {
        /// For the player.
        reason: Option<String>,
    },
}

pub enum SocketEvent {
    Open,
    /// Something came, if only an answer to our ping.
    Heard,
    Lost(Loss),
    Stamina(Vec<Stamina>),
    /// What is crafted, and the XP of it.
    Progress(Vec<Progress>),
    /// The running session, or what is gathered without one, or none.
    Session(Option<Reading>),
    /// How the followed plan stands.
    Plan(PlanTold),
    /// All passive crafts of the player's characters, and all they have placed.
    Passive(Vec<PassiveCrafts>, Vec<Growing>),
    Trade(Trade),
    /// An own order ended.
    ClosedListing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loss {
    Network,
    /// The server wants another token.
    Verify,
    /// There are too many connections.
    Busy,
}

impl Input {
    /// For the log, which never gets the content.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::Woke => "woke",
            Self::Game(_) => "game",
            Self::Interact(_) => "interact",
            Self::Placed(_) => "placed",
            Self::Arranged(_) => "arranged",
            Self::Parts(_) => "parts",
            Self::Sounds(_) => "sounds",
            Self::Screens(_) => "screens",
            Self::Lookup(_) | Self::LookupAtPlan => "lookup",
            Self::PlanGone(_) => "plan gone",
            Self::Hidden(_) => "hidden",
            Self::PageAway(_) => "page away",
            Self::Hotkeys(_) => "hotkeys",
            Self::Settings(_) => "settings",
            Self::StartsWithWindows(_) => "starts with Windows",
            Self::BrowserOpened(_) => "browser opened",
            Self::LogWritable(_) => "log",
            Self::StartSession { .. } => "start",
            Self::EndSession => "end",
            Self::Command(_) => "command",
            Self::Update(_) => "update asked",
            Self::DismissNotices(_) => "dismiss notices",
            Self::Answer(_, answer) => match answer {
                Answer::Auth(_) => "auth",
                Answer::Ended => "ended",
                Answer::Accounts(_) => "accounts",
                Answer::SessionChanged(_) => "session changed",
                Answer::Running(_) => "running",
                Answer::Orders(_) => "orders",
                Answer::Plan(_) | Answer::PlanScratch(_) => "plan",
                Answer::PlanChanged(_) => "plan changed",
                Answer::StoredCatalogue(_) => "stored catalogue",
                Answer::Reading(_) => "reading",
                Answer::SiteAlerts(_) => "site alerts",
                Answer::Catalogue(_) => "catalogue",
                Answer::SettingsSaved(_) => "settings saved",
                Answer::Update(_) => "update",
                Answer::Socket(_) => "socket",
            },
        }
    }
}
