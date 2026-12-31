//! What the jobs found, and what the socket tells.

use super::{SignInState, Started, State, answer};
use crate::catalogue::CatalogueRead;
use crate::cut;
use crate::data::{OwnOrders, Reading, SiteAlert, Trade};
use crate::input::{Answer, Auth, SocketEvent};
use crate::jobs::{Failure, Job, SocketJob, Ticket};
use crate::links::Link;
use crate::notices::Wanted;
use crate::polls;
use crate::session::Change;
use crate::view::{FailureReason, Section};

const HOUR: i64 = 60 * 60 * 1000;
const CATALOGUE_EVERY: i64 = 24 * HOUR;
/// An order that ended tells of itself more than once.
const ORDERS_AFTER_CLOSED: i64 = 5_000;

/// Whether it is of a running session.
fn runs(reading: Option<&Reading>) -> bool {
    reading.is_some_and(|reading| reading.id.is_some())
}

impl State {
    pub(super) fn answer(&mut self, ticket: Ticket, answer: Answer, now: i64) {
        match answer {
            Answer::Auth(auth) => {
                if self.sign_in_ticket == Some(ticket) {
                    self.auth(auth);
                }
            }
            Answer::Ended => self.ended(ticket),
            Answer::SessionChanged(result) => self.session_changed(ticket, result, now),
            Answer::Running(answer) => self.running(ticket, answer, now),
            Answer::Reading(answer) => self.reading(ticket, answer, now),
            Answer::Accounts(answer) => {
                if self.polls.accounts.answered(ticket) {
                    let succeeded = self.reached(&answer, now);
                    if let Ok(linked) = answer {
                        self.meet(linked.iter(), false);
                        self.accounts.link(linked);
                    }
                    self.polls.accounts.plan(
                        now,
                        polls::ACCOUNTS_EVERY,
                        succeeded,
                        &mut self.random,
                    );
                }
            }
            Answer::Orders(answer) => {
                if self.polls.orders.answered(ticket) {
                    let succeeded = self.reached(&answer, now);
                    if let Ok(orders) = answer {
                        self.orders(orders);
                    }
                    self.polls
                        .orders
                        .plan(now, polls::ORDERS_EVERY, succeeded, &mut self.random);
                }
            }
            Answer::SiteAlerts(answer) => {
                if self.polls.site_alerts.answered(ticket) {
                    let succeeded = self.reached(&answer, now);
                    if let Ok(list) = answer {
                        self.site_alerts(list, now);
                    }
                    let every = polls::SITE_ALERTS_EVERY;
                    self.polls
                        .site_alerts
                        .plan(now, every, succeeded, &mut self.random);
                }
            }
            Answer::Plan(answer) => {
                let catalogue = &self.catalogue;
                let random = &mut self.random;
                if self.plan.answered(ticket, answer, catalogue, random, now) {
                    self.plan
                        .ask_scratch(|saved| self.jobs.add(Job::PlanScratch { saved }));
                    self.look_at_plan(now);
                }
            }
            Answer::PlanChanged(result) => self.plan_changed(ticket, result, now),
            Answer::PlanScratch(answer) => self.plan.scratch_answered(ticket, answer),
            Answer::StoredCatalogue(stored) => {
                self.disk_read = true;
                match stored {
                    Some(read) => self.items(read, now),
                    None => self.polls.catalogue.hasten(now),
                }
            }
            Answer::Catalogue(answer) => {
                if self.polls.catalogue.answered(ticket) {
                    let failed = answer.is_err();
                    if self.reached(&answer, now)
                        && let Ok(read) = answer
                    {
                        self.items(read, now);
                    }
                    if failed {
                        self.polls
                            .catalogue
                            .plan(now, CATALOGUE_EVERY, false, &mut self.random);
                    }
                }
            }
            Answer::SettingsSaved(saved) => self.settings_saved(saved),
            Answer::Update(news) => self.update_news(ticket, news, now),
            Answer::Socket(event) => {
                if self.socket.is_current(ticket) {
                    self.socket(event, now);
                }
            }
        }
    }

    /// Notes whether the API could be reached, and returns it. An answer that says "not now" came from the API
    /// all the same.
    fn reached<T>(&mut self, answer: &Result<T, Failure>, now: i64) -> bool {
        match answer {
            Ok(_) | Err(Failure::NotKnown) => {
                self.freshness.succeeded(now);
                self.socket.server_answered(now, &mut self.random);
                true
            }
            Err(failure) => {
                if *failure == Failure::OutOfDate && !self.out_of_date {
                    tracing::error!("the API no longer takes what this version asks");
                    self.out_of_date = true;
                }
                if *failure == Failure::Unreachable {
                    self.socket.server_unreachable();
                }
                self.freshness.failed();
                false
            }
        }
    }

    fn auth(&mut self, auth: Auth) {
        match auth {
            Auth::Waits(at) => {
                if let SignInState::Approving { page, opens, .. } = &mut self.sign_in {
                    if let Some(reply) = opens.take() {
                        answer(reply, Ok(Some(Link::SignIn(at.clone()))));
                    }
                    *page = Some(at);
                }
            }
            Auth::Exchanging => self.sign_in = SignInState::SigningIn,
            Auth::SignedIn {
                account,
                saved,
                refresh_at,
            } => {
                if !self.is_signed_in() {
                    self.sign_in_changes = self.sign_in_changes.wrapping_add(1);
                    self.show_keys_at_first();
                }
                self.sign_in = SignInState::In { saved };
                self.refresh_at = refresh_at;
                self.refresh_anyway = false;
                // The characters in settings are those of whoever was signed in last.
                let characters = &self.settings.characters;
                if !characters.is_empty() && characters.iter().all(|it| it.id != account.id) {
                    self.settings.characters.clear();
                    for saving in &mut self.saving {
                        saving.settings.characters.clear();
                    }
                }
                self.meet(std::iter::once(&account), false);
                self.accounts.sign_in(account);
            }
            Auth::Unreachable { retry_at } => {
                self.refresh_at = Some(retry_at);
                self.freshness.failed();
            }
            Auth::SignedOut { reason } => self.signed_out(reason),
        }
    }

    /// Nothing else tells a new player of them. Whoever signed in on this computer before left a character in settings.
    fn show_keys_at_first(&mut self) {
        let settings = self.newest_settings();
        let is_first = settings.characters.is_empty() && !settings.is_unread;
        if is_first && self.settings_open && self.section == Section::Account {
            self.send_to(Section::Keys);
        }
    }

    fn session_changed(&mut self, ticket: Ticket, result: Result<(), FailureReason>, now: i64) {
        if !self.session.is_changing(ticket) {
            return;
        }
        let is_kept = result.is_ok();
        match self.session.finish(ticket, result, now) {
            Some(Change::End) => {
                self.gathering.read(None, false, now);
                self.started = None;
            }
            Some(change) => {
                let is_kept = change == Change::Keep && is_kept;
                self.started = Some(Started { at: now, is_kept });
            }
            None => {}
        }
        self.polls.gathering.restart(now);
        self.urgent = true;
        self.awaits_reading = true;
    }

    /// Whether this answer about the gathering session counts. During a start or an end none does: it may be from before.
    fn about_gathering(&mut self, ticket: Ticket) -> bool {
        if self.session.is_busy() || !self.polls.gathering.answered(ticket) {
            return false;
        }
        self.urgent |= std::mem::take(&mut self.awaits_reading);
        true
    }

    fn running(&mut self, ticket: Ticket, answer: Result<Option<String>, Failure>, now: i64) {
        if !self.about_gathering(ticket) {
            return;
        }
        let succeeded = self.reached(&answer, now);
        if let Ok(session) = &answer {
            self.session.learned(session.is_some(), now);
        }
        if let Ok(Some(_)) = answer {
            self.polls.gathering.restart(now);
        } else {
            let every = self.session_every(now);
            self.polls
                .gathering
                .plan(now, every, succeeded, &mut self.random);
        }
    }

    fn reading(&mut self, ticket: Ticket, answer: Result<Option<Reading>, Failure>, now: i64) {
        if !self.about_gathering(ticket) {
            return;
        }
        let succeeded = self.reached(&answer, now);
        // A failure isn't "none": the last figures stay.
        if let Ok(reading) = answer {
            self.session_is(reading, now, false);
        } else {
            self.gathering.missed();
        }
        let every = self.session_every(now);
        self.polls
            .gathering
            .plan(now, every, succeeded, &mut self.random);
    }

    /// The server told of it unasked. During a start or an end it may be from before, and it is asked for after that.
    fn told_session(&mut self, reading: Option<Reading>, now: i64) {
        let is_first = !std::mem::replace(&mut self.is_told_session, true);
        let runs = runs(reading.as_ref());
        // Nor does one count that crossed the answer to a start or an end: the first reading after it is on its way.
        if self.session.is_busy() || (self.awaits_reading && runs != self.session.runs()) {
            return;
        }
        self.awaits_reading = false;
        self.session_is(reading, now, is_first);
        // An answer still on its way is older.
        let every = self.session_every(now);
        self.polls.gathering.restart(now + every);
    }

    /// When to ask about the session again.
    fn session_every(&self, now: i64) -> i64 {
        let in_front = self.game.in_front();
        if self.is_told_session {
            polls::TOLD_SESSION_EVERY
        } else if self.session.runs() {
            polls::reading_every(self.gathering.elapsed(now), in_front)
        } else {
            polls::running_every(in_front)
        }
    }

    /// `is_xp_new`: on a new connection the XP is all new, or on its way. Whether that comes before the session isn't certain.
    fn session_is(&mut self, reading: Option<Reading>, now: i64, is_xp_new: bool) {
        let before = self.gathering.session().map(str::to_owned);
        let had_begun = self.gathering.began_at();
        self.session.learned(runs(reading.as_ref()), now);
        let is_kept = self.started.as_ref().is_some_and(|it| it.is_kept);
        self.gathering.read(reading, is_kept, now);
        self.look_at_plan(now);
        let session = self.gathering.session();
        if session != before.as_deref() {
            self.urgent = true;
            self.stamina.session_changed();
            // XP is of one session and what it kept, or of the gathering before it. After a start it can come sooner than the session does.
            let started_at = self.started.take().map_or(i64::MAX, |it| it.at);
            if let Some(began_at) = self.gathering.began_at()
                && had_begun.is_some_and(|at| at != began_at)
                && !is_xp_new
            {
                self.crafting.forget_xp_before(began_at.min(started_at));
            }
            tracing::info!(
                session = session.map(cut),
                ended = before.as_deref().map(cut),
                "the gathering session changed"
            );
        }
    }

    fn orders(&mut self, orders: OwnOrders) {
        if self.own_items.read(orders) && self.socket.is_open() {
            let items = self.own_items.followed().to_vec();
            self.jobs.add(Job::Socket(SocketJob::Items(items)));
        }
    }

    fn site_alerts(&mut self, list: Vec<SiteAlert>, now: i64) {
        let wanted = self.settings.wanted();
        for entry in self.site_list.news(list) {
            // Our own notice tells of it, while the socket brings the trades. Left out here, it is no news later either.
            let is_told = wanted.alerts.sales && self.socket.is_open();
            if !(entry.is_own_trade && is_told) {
                self.notices.site(entry, wanted, now);
            }
        }
    }

    fn items(&mut self, read: CatalogueRead, now: i64) {
        tracing::info!(items = read.catalogue.len(), "items read");
        if self.catalogue != read.catalogue {
            self.catalogue = read.catalogue;
            self.plan.name(&self.catalogue);
            self.catalogue_changes = self.catalogue_changes.wrapping_add(1);
        }
        let every = if read.has_icons {
            CATALOGUE_EVERY
        } else {
            HOUR
        };
        // A time in the future comes from a clock that was wrong.
        self.polls.catalogue.restart(read.read_at.min(now) + every);
    }

    fn socket(&mut self, event: SocketEvent, now: i64) {
        if let SocketEvent::Lost(loss) = event {
            self.freshness.failed();
            self.notices.connection_lost();
            self.gathering.connection_lost();
            self.stamina.connection_lost(now);
            self.crafting.connection_lost(now);
            self.passive.connection_lost(now);
            self.plan.connection_lost(now);
            self.socket.lost(loss, now, &mut self.random);
            if std::mem::take(&mut self.is_told_session) {
                let every = self.session_every(now);
                self.polls.gathering.hasten(now + every);
            }
            return;
        }
        self.freshness.succeeded(now);
        self.stamina.heard(now);
        match event {
            SocketEvent::Lost(_) => {}
            SocketEvent::Open => {
                self.gathering.connection_opened();
                self.polls.retry_failed(now);
                self.plan.retry_failed(now);
            }
            SocketEvent::Heard => self.socket.heard(),
            SocketEvent::Stamina(message) => {
                self.socket.heard();
                self.meet(message.iter().map(|stamina| &stamina.account), true);
                let ids = message.iter().map(|stamina| stamina.account.id.clone());
                self.told_of = ids.collect();
                let own = self.accounts.own_id();
                let news = self.stamina.read(message.clone(), own, now);
                let quiet = self.settings.quiet();
                let wanted = Wanted {
                    alerts: self.settings.alerts,
                    quiet: &quiet,
                };
                self.notices.stamina(&message, news, wanted, now);
                if !std::mem::replace(&mut self.knows_stamina, true) {
                    self.bell.hush(now);
                }
            }
            SocketEvent::Progress(message) => {
                self.socket.heard();
                self.crafting.read(message, now);
                self.plan.settle(self.crafting.crafts());
            }
            SocketEvent::Session(reading) => {
                self.socket.heard();
                self.told_session(reading, now);
            }
            SocketEvent::Plan(told) => {
                self.socket.heard();
                self.plan.told(told, now);
                self.look_at_plan(now);
            }
            SocketEvent::Passive(crafts, growing) => {
                self.socket.heard();
                let news = self.passive.read(crafts, growing, now);
                let wanted = self.settings.wanted();
                let name_of = |id: &str| self.settings.name_of(id);
                self.notices
                    .passive(news, &self.passive, name_of, wanted, now);
            }
            SocketEvent::Trade(trade) => self.trade(trade, now),
            SocketEvent::ClosedListing => self.polls.orders.hasten(now + ORDERS_AFTER_CLOSED),
        }
    }

    fn trade(&mut self, trade: Trade, now: i64) {
        // Strangers' trades of the same items come all the time.
        let Some(owner) = self.accounts.owner(&trade).cloned() else {
            return;
        };
        let own = self.accounts.own_id();
        let wanted = self.settings.wanted();
        self.notices.trade(trade, &owner, own, wanted, now);
    }
}
