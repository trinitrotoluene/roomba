//! What the engine has done outside itself, as it never waits: requests, the socket and files.

use crate::plan::Wish;
use crate::session::Change;
use crate::settings::Settings;
use crate::updates::Release;
use semver::Version;
use serde_json::Value;

/// Something to do outside the engine.
#[derive(Debug, Clone, PartialEq)]
pub enum Job {
    /// Have the player approve a sign-in in the browser.
    SignIn,
    /// Renew the session's token, if it is time.
    Refresh {
        /// The clock was changed, so that nobody can say whether it is.
        anyway: bool,
    },
    /// Sign out of the session that began with this ticket, or end the sign-in while it is under way.
    EndSession,
    /// End the session that an older version left.
    EndOldSession,
    Socket(SocketJob),
    /// Start or end the gathering session.
    ChangeSession {
        change: Change,
        /// The ticket of the sign-in it was asked in. It is sent as no other.
        sign_in: Ticket,
    },
    Running,
    Reading,
    Accounts,
    Orders,
    SiteAlerts,
    /// How this craft plan stands.
    Plan {
        slug: String,
    },
    /// What it takes with nothing held, as it was saved.
    PlanScratch {
        saved: Value,
    },
    /// Make, change or delete a craft plan of the player's.
    ChangePlan {
        wish: Wish,
        /// What a new one is called.
        name: String,
        /// The ticket of the sign-in it was asked in. It is sent as no other.
        sign_in: Ticket,
    },
    StoredCatalogue,
    Catalogue,
    SaveSettings(Box<Settings>),
    /// The newest version, or this one.
    LookForUpdate(Option<Version>),
    /// Bring its installer and check whose it is. It is kept for the next job.
    DownloadUpdate(Release),
    /// Give up what the job before is doing, or has brought.
    DropUpdate,
    /// If it works, the program ends.
    InstallUpdate {
        release: Release,
        /// Without a window.
        quietly: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum SocketJob {
    /// Its events carry this job's ticket.
    Open {
        items: Vec<String>,
        /// The craft plan to say how it stands, by its slug.
        plan: Option<String>,
        /// The server refused the last token, so get another first.
        refused: bool,
    },
    /// Follow these from now on.
    Items(Vec<String>),
    Plan(Option<String>),
    /// The characters whose stamina we sound for from now on, by id. None do as it opens.
    Sounds(Vec<String>),
    Close,
}

/// Where jobs are done.
pub trait Backend: Send + Sync {
    /// Never waits: what it finds comes back as an [`Input::Answer`](crate::input::Input::Answer) with the same ticket.
    fn start(&self, ticket: Ticket, job: Job);
}

/// Goes out with a job and comes back with its answers. An answer whose ticket is no longer awaited is dropped:
/// the player signed out, the game closed, or something newer was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Ticket(pub u64);

/// Why a job has no answer.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Failure {
    #[error("not reached")]
    Unreachable,
    /// The token was refused, or nobody is signed in.
    #[error("not allowed")]
    NotAllowed,
    /// The server is still loading. Not the same as "none".
    #[error("not known now")]
    NotKnown,
    /// The server doesn't do it. Its words are for the player, and never for the log.
    #[error("refused")]
    Refused(String),
    /// The API no longer takes what this version asks.
    #[error("this version is out of date")]
    OutOfDate,
}
