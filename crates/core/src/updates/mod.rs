//! Updating the program itself: when to look for a new version, what the player reads of it, and when it may be put in
//! place of this one. Only the player's click does that, and never while the game runs, unless this version no longer works.
//!
//! `fetch` brings the files, and the shell's [`Installer`] checks who signed them.

mod fetch;
mod news;
#[cfg(test)]
mod tests;

use semver::Version;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::input::Seen;
use crate::jobs::{Job, Ticket};
use crate::polls::Random;
use crate::view::overlay::{CardKind, NoticeView};
use crate::view::{
    NewsView, UpdateFailure, UpdateReason, UpdateState, UpdateView, UpdateWish, WayOut,
};

pub(crate) use fetch::Fetcher;
pub use fetch::Releases;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// Not at the start itself, when there is enough to do.
const FIRST_LOOK: i64 = MINUTE;
/// So that not everyone asks at once.
const SPREAD: i64 = 2 * HOUR;
/// The id of the one notification there may be.
const NOTICE: &str = "update";

/// A version that can be downloaded.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: Version,
    /// Of its installer.
    pub address: Url,
    /// The installer's, which only the maintainer's key can make. It names the version too.
    pub signature: String,
    /// It closes a hole in the program.
    pub important: bool,
}

/// The shell's part: it knows the public key, and how a program is installed.
pub trait Installer: Send + Sync {
    /// Whether the maintainer signed this very file as this very version. The error is for the log.
    fn check(&self, release: &Release, file: &[u8]) -> Result<(), String>;
    /// Checks it again, starts it and ends the program. So it returns only if that failed. `quietly`: without a window.
    fn install(&self, release: &Release, file: &[u8], quietly: bool) -> Result<(), String>;
}

/// What a program needs to update itself.
#[derive(Clone)]
pub struct Updater {
    pub releases: Releases,
    pub installer: std::sync::Arc<dyn Installer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setup {
    /// This program was built without a public key.
    NoKey,
    On,
}

/// What is remembered of updates, in the settings' file. A version that isn't known is empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Notes {
    /// The version whose news the player has read. At the first start of all that is the one they installed.
    pub read: String,
    /// The new version that they have seen in About.
    pub seen: String,
    /// The one that a notification told of.
    pub told: String,
    /// Written just before the installer starts, for the next start to know how it went.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trying: Option<Trying>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trying {
    pub version: String,
    /// Settings was open, so it opens again.
    pub reopen: bool,
}

/// What the rules go by, besides the time.
#[derive(Debug, Clone, Copy)]
pub struct Around {
    pub game_runs: bool,
    /// The API no longer takes what this version asks.
    pub out_of_date: bool,
    pub settings_open: bool,
    pub about_open: bool,
    /// The player sees the overlay, bell and all.
    pub bell_shown: bool,
}

/// What a job brought.
pub enum UpdateNews {
    /// None: there is no release at all.
    Looked(Result<Option<Release>, Unreachable>),
    /// So much of it has come.
    Percent(u8),
    /// It is here and the maintainer's.
    Downloaded(Result<(), UpdateFailure>),
    /// The installer couldn't be started. If it could, the program has ended.
    NotInstalled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unreachable;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Doing {
    Nothing,
    Looking(Ticket),
    Downloading {
        ticket: Ticket,
        percent: u8,
    },
    /// The file is here, and is the maintainer's.
    Ready,
    /// The notes are being written.
    Noting,
    Installing,
}

#[derive(Debug, Clone, PartialEq)]
enum Failed {
    ToLook,
    /// To bring this version.
    With(UpdateFailure, String),
}

pub struct Updates {
    setup: Setup,
    own: String,
    /// Look at this release rather than the latest: the maintainer tries one before everybody has it.
    try_release: Option<Version>,
    doing: Doing,
    /// When to look next.
    due: i64,
    /// Asked last, answered or not.
    tried_at: Option<i64>,
    /// Answered last.
    looked_at: Option<i64>,
    found: Option<Release>,
    /// The player waits for the look.
    asked: bool,
    /// They want the update, and don't have it yet.
    wanted: bool,
    failed: Option<Failed>,
    /// They haven't seen it.
    failure_is_news: bool,
    news: Vec<String>,
    /// When the notification was raised, while there is one.
    notice: Option<i64>,
}

impl Updates {
    /// Also brings the notes up to date.
    pub fn new(
        setup: Setup,
        own: &str,
        notes: &mut Notes,
        try_release: Option<&str>,
        now: i64,
    ) -> Self {
        let news = news::of(own);
        let mut failed = None;
        if notes.read.is_empty() || news.is_empty() {
            own.clone_into(&mut notes.read);
        }
        if let Some(Trying { version, .. }) = notes.trying.take()
            && version != own
        {
            tracing::warn!(version, "the update didn't work");
            failed = Some(Failed::With(UpdateFailure::NotInstalled, version));
        }
        Self {
            setup,
            own: own.to_owned(),
            try_release: try_release.and_then(|version| Version::parse(version).ok()),
            doing: Doing::Nothing,
            due: now + FIRST_LOOK,
            tried_at: None,
            looked_at: None,
            found: None,
            asked: false,
            wanted: false,
            failure_is_news: failed.is_some(),
            failed,
            news,
            notice: None,
        }
    }

    /// What the player asks for in About.
    pub fn wish(&mut self, wish: UpdateWish, now: i64) {
        if self.setup != Setup::On || matches!(self.doing, Doing::Noting | Doing::Installing) {
            return;
        }
        tracing::info!(?wish, "the player asks about updates");
        match wish {
            UpdateWish::Look => {
                self.failed = None;
                self.look_now(now);
            }
            UpdateWish::Install => {
                self.failed = None;
                self.wanted = true;
                if self.found.is_none() {
                    self.look_now(now);
                }
            }
            UpdateWish::Cancel => {
                self.wanted = false;
                if matches!(self.doing, Doing::Downloading { .. } | Doing::Ready) {
                    // Its answers are dropped, as nobody waits for their ticket.
                    self.doing = Doing::Nothing;
                }
            }
        }
    }

    fn look_now(&mut self, now: i64) {
        self.asked = true;
        self.due = now;
    }

    /// Starts what may be done now. `start` gives the ticket that the answer will carry.
    pub fn go_on(
        &mut self,
        now: i64,
        around: Around,
        notes: &mut Notes,
        start: impl FnOnce(Job) -> Ticket,
    ) {
        if around.about_open {
            self.seen(notes);
        }
        if self.setup == Setup::NoKey {
            return;
        }
        if around.bell_shown && !around.about_open {
            self.tell(notes, now);
        }
        match self.doing {
            Doing::Nothing => {
                if around.out_of_date && self.found.is_none() {
                    // At once, and then every hour.
                    self.due = self.due.min(self.tried_at.map_or(now, |at| at + HOUR));
                }
                if self.wanted
                    && around.may_replace()
                    && let Some(release) = &self.found
                {
                    tracing::info!(version = %release.version, "downloading the update");
                    self.doing = Doing::Downloading {
                        ticket: start(Job::DownloadUpdate(release.clone())),
                        percent: 0,
                    };
                } else if self.due <= now {
                    self.tried_at = Some(now);
                    let own = Version::parse(&self.own).ok();
                    // Once that one runs, the latest is of interest again.
                    let other = self
                        .try_release
                        .clone()
                        .filter(|it| Some(it) > own.as_ref());
                    self.doing = Doing::Looking(start(Job::LookForUpdate(other)));
                }
            }
            Doing::Ready if around.may_replace() => {
                if let Some(release) = &self.found {
                    notes.trying = Some(Trying {
                        version: release.version.to_string(),
                        reopen: around.settings_open && !around.game_runs,
                    });
                    self.doing = Doing::Noting;
                }
            }
            _ => {}
        }
    }

    /// The notes are written, or can't be: what is left is to install.
    pub fn noted(&mut self, around: Around) -> Option<Job> {
        let release = self.found.clone().filter(|_| self.doing == Doing::Noting)?;
        self.doing = Doing::Installing;
        Some(Job::InstallUpdate {
            release,
            quietly: around.game_runs,
        })
    }

    pub fn hear(
        &mut self,
        ticket: Ticket,
        news: UpdateNews,
        notes: &mut Notes,
        now: i64,
        random: &mut Random,
    ) {
        match (self.doing, news) {
            (Doing::Looking(awaited), UpdateNews::Looked(answer)) if awaited == ticket => {
                self.doing = Doing::Nothing;
                self.looked(answer, now, random);
            }
            (
                Doing::Downloading {
                    ticket: awaited, ..
                },
                news,
            ) if awaited == ticket => match news {
                UpdateNews::Percent(percent) => {
                    self.doing = Doing::Downloading { ticket, percent };
                }
                UpdateNews::Downloaded(Ok(())) => self.doing = Doing::Ready,
                UpdateNews::Downloaded(Err(why)) => self.fail(why),
                UpdateNews::Looked(_) | UpdateNews::NotInstalled => {}
            },
            (Doing::Installing, UpdateNews::NotInstalled) => {
                notes.trying = None;
                self.fail(UpdateFailure::NotInstalled);
            }
            _ => {}
        }
    }

    fn looked(
        &mut self,
        answer: Result<Option<Release>, Unreachable>,
        now: i64,
        random: &mut Random,
    ) {
        let asked = std::mem::take(&mut self.asked);
        let Ok(latest) = answer else {
            // The network may not be there yet, as the computer has just started.
            self.due = now + HOUR;
            if asked {
                self.failed = Some(Failed::ToLook);
                self.wanted = false;
            }
            return;
        };
        self.looked_at = Some(now);
        self.due = now + DAY - SPREAD + random.up_to(2 * SPREAD);
        if self.failed == Some(Failed::ToLook) {
            self.failed = None;
        }
        // Never an older one, whatever we are told.
        let own = Version::parse(&self.own).ok();
        self.found = latest.filter(|release| Some(&release.version) > own.as_ref());
        self.wanted &= self.found.is_some();
        if self.notice.is_some() && !self.found.as_ref().is_some_and(|found| found.important) {
            self.notice = None;
        }
        if let Some(release) = &self.found {
            tracing::info!(version = %release.version, important = release.important, "there is an update");
            // About another version it says nothing.
            if matches!(&self.failed, Some(Failed::With(_, version)) if *version != release.version.to_string())
            {
                self.failed = None;
            }
        }
    }

    fn fail(&mut self, why: UpdateFailure) {
        self.doing = Doing::Nothing;
        self.wanted = false;
        self.failure_is_news = true;
        let version = self.found.as_ref().map(|found| found.version.to_string());
        self.failed = version.map(|version| Failed::With(why, version));
    }

    /// The player has About before them.
    fn seen(&mut self, notes: &mut Notes) {
        self.failure_is_news = false;
        self.notice = None;
        self.own.clone_into(&mut notes.read);
        if let Some(found) = &self.found {
            notes.seen = found.version.to_string();
        }
    }

    /// One notification for a version, and only if it closes a hole.
    fn tell(&mut self, notes: &mut Notes, now: i64) {
        let Some(found) = self.found.as_ref().filter(|found| found.important) else {
            return;
        };
        let version = found.version.to_string();
        if !self.wanted && notes.told != version && notes.seen != version {
            tracing::info!(version, "telling of a security update");
            notes.told = version;
            self.notice = Some(now);
        }
    }

    pub fn dismiss(&mut self, seen: &[Seen]) {
        if let Some(at) = self.notice
            && seen
                .iter()
                .any(|seen| seen.id == NOTICE && seen.at_ms == at)
        {
            self.notice = None;
        }
    }

    pub fn clock_changed(&mut self, now: i64) {
        self.due = self.due.min(now + DAY + SPREAD);
        for at in [&mut self.tried_at, &mut self.looked_at, &mut self.notice] {
            *at = at.map(|at| at.min(now));
        }
    }

    /// When to look next, with the game or without it.
    pub fn deadline(&self) -> Option<i64> {
        (self.setup == Setup::On && self.doing == Doing::Nothing).then_some(self.due)
    }

    pub fn view(&self, around: Around, notes: &Notes) -> UpdateView {
        UpdateView {
            state: self.state(around),
            looked_at_ms: self.looked_at,
            marked: self.is_marked(notes),
            news: (!self.news.is_empty()).then(|| NewsView {
                version: self.own.clone(),
                items: self.news.clone(),
            }),
        }
    }

    fn state(&self, around: Around) -> UpdateState {
        match self.setup {
            Setup::NoKey => return UpdateState::NotSetUp,
            Setup::On => {}
        }
        let found = self.found.as_ref();
        let version = found
            .map(|found| found.version.to_string())
            .unwrap_or_default();
        match (self.doing, &self.failed, found) {
            (Doing::Downloading { percent, .. }, ..) => {
                UpdateState::Downloading { version, percent }
            }
            (Doing::Noting | Doing::Installing, ..) => UpdateState::Installing { version },
            (Doing::Ready, ..) => UpdateState::Waiting { version },
            _ if self.asked => UpdateState::Looking,
            (_, Some(Failed::ToLook), _) => UpdateState::LookFailed,
            (_, Some(Failed::With(why, version)), _) => UpdateState::Failed {
                version: version.clone(),
                why: *why,
            },
            (_, None, Some(_)) if self.wanted => UpdateState::Waiting { version },
            (_, None, Some(found)) => UpdateState::Found {
                version,
                reason: if around.out_of_date {
                    UpdateReason::Needed
                } else if found.important {
                    UpdateReason::Security
                } else {
                    UpdateReason::Ordinary
                },
                at_once: around.may_replace(),
            },
            (_, None, None) => UpdateState::Newest {
                works: !around.out_of_date,
            },
        }
    }

    /// Whether About has something that the player hasn't seen.
    pub fn is_marked(&self, notes: &Notes) -> bool {
        let is_new = |found: &Release| notes.seen != found.version.to_string();
        self.failure_is_news
            || (!self.news.is_empty() && notes.read != self.own)
            || self.found.as_ref().is_some_and(is_new)
    }

    /// For the overlay of a version that no longer works.
    pub fn way_out(&self) -> WayOut {
        match self.doing {
            _ if self.setup != Setup::On => WayOut::None,
            Doing::Downloading { .. } | Doing::Noting | Doing::Installing => WayOut::UnderWay,
            _ if self.wanted => WayOut::UnderWay,
            _ => WayOut::Settings,
        }
    }

    /// `keys` lets the mouse on the overlay, where settings opens from.
    pub fn notice(&self, keys: &str) -> Option<NoticeView> {
        let (at_ms, found) = self.notice.zip(self.found.as_ref())?;
        Some(NoticeView {
            id: NOTICE.to_owned(),
            at_ms,
            kind: CardKind::Site,
            account: None,
            place: None,
            building: None,
            grown: false,
            item: None,
            quantity: None,
            coins: None,
            region: None,
            title: Some("Security update".to_owned()),
            body: Some(format!(
                "Press {keys}, then the gear, to update to {}.",
                found.version
            )),
            link: None,
        })
    }
}

impl Around {
    /// The program goes away for some seconds. A version that no longer works is no loss.
    fn may_replace(self) -> bool {
        !self.game_runs || self.out_of_date
    }
}
