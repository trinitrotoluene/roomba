//! All state, and what each input does to it. Never reads the clock or the network: it is given the time, and
//! returns the jobs to start.

mod answers;
#[cfg(test)]
mod tests;
mod updating;
mod views;

use std::collections::VecDeque;

use tokio::sync::oneshot;

use crate::accounts::Accounts;
use crate::auth::SignInPage;
use crate::bell::Bell;
use crate::catalogue::Catalogue;
use crate::crafting::Crafting;
use crate::data::Account;
use crate::freshness::Freshness;
use crate::game::GameState;
use crate::gathering::Gathering;
use crate::input::{
    Command, HotkeyStates, Input, ItemsReply, LinkReply, PlanReply, Reply, SettingsEvent,
};
use crate::jobs::{Job, SocketJob, Ticket};
use crate::links::Link;
use crate::notices::{Notices, SiteList, Wanted};
use crate::orders::OwnItems;
use crate::passive::Passive;
use crate::plan::change::{Done, NotChanged};
use crate::plan::{self, Made, Making, Pin, Plan, Wish};
use crate::polls::{Polls, Random};
use crate::reads::{May, ReadFailure};
use crate::reconnect::Reconnect;
use crate::session::{Change, Control};
use crate::settings::{Hotkeys, Settings};
use crate::stamina::StaminaList;
use crate::updates::{Setup, Updates};
use crate::view::{
    BuildInfo, HotkeyName, HotkeyState, PartChoice, Place, ScreensView, Section, UiError,
};

const NOT_SAVED: &str = "The settings couldn't be saved.";
const NOT_PINNED: &str = "The plan couldn't be saved. Sign in, and try again.";
/// How long the game may be gone before we stop asking. It may only be restarting.
const GONE_FOR: i64 = 60_000;
/// Someone away from the game for longer than this may have started or ended a session on the site. We ask as soon as
/// they are back.
const AWAY_FOR: i64 = 2_000;
/// The server takes no more of them in a message.
const MOST_SOUNDS: usize = 50;

/// Jobs to start, each with a ticket of its own.
#[derive(Default)]
struct Jobs {
    last_ticket: u64,
    new: Vec<(Ticket, Job)>,
}

impl Jobs {
    fn ticket(&mut self) -> Ticket {
        self.last_ticket += 1;
        Ticket(self.last_ticket)
    }

    fn add(&mut self, job: Job) -> Ticket {
        let ticket = self.ticket();
        self.new.push((ticket, job));
        ticket
    }
}

struct Saving {
    settings: Settings,
    /// None: nobody waits to hear how it went, and what changed is in use already.
    reply: Option<Reply>,
}

enum SignInState {
    Out {
        /// Why, if the player didn't ask for it.
        reason: Option<String>,
    },
    /// The browser is to bring the player's approval. An end always comes: at the latest when the time for it is up.
    Approving {
        /// None until we listen for the browser.
        page: Option<SignInPage>,
        /// Whoever clicked, and opens the page as soon as there is one.
        opens: Option<LinkReply>,
        no_browser: bool,
    },
    /// The server is asked for the session. An answer always comes: at the latest a failure, after two minutes.
    SigningIn,
    In {
        saved: bool,
    },
}

/// A session that the player started here.
struct Started {
    at: i64,
    /// It has what was gathered without one.
    is_kept: bool,
}

pub struct State {
    build: BuildInfo,
    settings: Settings,
    /// What the overlay's page said that it has.
    parts: Vec<PartChoice>,
    screens: ScreensView,
    /// Changes being written to the file, oldest first. Each applies once it is written.
    saving: VecDeque<Saving>,
    settings_open: bool,
    /// Which part of it the player looked at last.
    section: Section,
    /// How often the program itself chose it while the window may be open.
    sent_there: u32,
    log_folder: String,
    starts_with_windows: bool,
    lookup_open: bool,
    /// How often it has been opened.
    lookup_opening: u32,
    /// It opened with the card of the pinned plan.
    lookup_at_plan: bool,
    log_writable: bool,
    keys: Hotkeys,
    hotkeys: HotkeyStates,

    game: GameState,
    /// When it was last there.
    game_at: Option<i64>,
    /// When it was last in front.
    front_at: Option<i64>,
    /// By the player.
    hidden: bool,
    /// The overlay's page crashed, and isn't back yet.
    page_away: bool,
    interact: bool,

    sign_in: SignInState,
    /// How often somebody signed in or out.
    sign_in_changes: u32,
    /// The ticket of the job that began this sign-in. News of any other is dropped.
    sign_in_ticket: Option<Ticket>,
    /// The tickets of those that ended here, and maybe not yet on the server.
    ending: Vec<Ticket>,
    /// The program ends once there is none of them.
    leaving: Option<Reply>,
    refresh_at: Option<i64>,
    /// The clock was changed, so the next refresh can't go by the times that are known.
    refresh_anyway: bool,
    /// The API no longer takes what this version asks.
    out_of_date: bool,
    /// The player is signed in and the game is there, so we ask and listen.
    online: bool,
    freshness: Freshness,
    polls: Polls,
    socket: Reconnect,
    random: Random,

    accounts: Accounts,
    own_items: OwnItems,
    /// Whether a gathering session runs, and starting and ending it.
    session: Control,
    /// The overlay's view can't wait: the player clicked, or waits for what came of it.
    urgent: bool,
    /// The next reading is the first since a start or an end.
    awaits_reading: bool,
    /// When a start succeeded, until the session's first reading.
    started: Option<Started>,
    gathering: Gathering,
    /// The server tells of the session on this connection. An older one never does, and is asked as before.
    is_told_session: bool,
    crafting: Crafting,
    passive: Passive,
    plan: Plan,
    /// Making, changing and deleting craft plans.
    making: Making,
    stamina: StaminaList,
    notices: Notices,
    bell: Bell,
    /// The page couldn't play the last sound. It tries again with each.
    is_mute: bool,
    /// Stamina was told of since we began to read. What the first message has isn't news of now.
    knows_stamina: bool,
    /// The characters in this connection's latest message about stamina, by id.
    told_of: Vec<String>,
    /// Those the server was told that we sound for.
    claimed: Vec<String>,
    site_list: SiteList,
    catalogue: Catalogue,
    /// How often the items were others than before.
    catalogue_changes: u32,
    /// The copy on disk was looked for.
    disk_read: bool,
    /// Whoever asked for the items before there were any.
    awaiting_items: Vec<ItemsReply>,
    updates: Updates,
    jobs: Jobs,
}

impl State {
    /// `keys` are the hotkeys in use. `stored` says whether the last run left a sign-in.
    pub fn new(
        build: BuildInfo,
        mut settings: Settings,
        keys: Hotkeys,
        log_folder: String,
        stored: bool,
        updates: Setup,
        now: i64,
    ) -> Self {
        let before = settings.updates.clone();
        let comes_back = settings.after_update() == Some(true);
        let updates = Updates::new(
            updates,
            &build.version,
            &mut settings.updates,
            settings.try_release.as_deref(),
            now,
        );
        let is_noted = settings.updates == before;
        let mut jobs = Jobs::default();
        let sign_in_ticket = stored.then(|| jobs.ticket());
        jobs.add(Job::StoredCatalogue);
        jobs.add(Job::EndOldSession);
        let mut state = Self {
            build,
            settings,
            saving: VecDeque::new(),
            settings_open: false,
            section: if comes_back {
                Section::About
            } else if stored {
                Section::default()
            } else {
                Section::Account
            },
            sent_there: 0,
            log_folder,
            starts_with_windows: false,
            lookup_open: false,
            lookup_opening: 0,
            lookup_at_plan: false,
            log_writable: true,
            keys,
            hotkeys: HotkeyStates {
                lookup: HotkeyState::Off,
                interact: HotkeyState::Off,
                hide: HotkeyState::Off,
            },
            game: GameState::default(),
            game_at: None,
            front_at: None,
            hidden: false,
            page_away: false,
            interact: false,
            sign_in: if stored {
                SignInState::In { saved: true }
            } else {
                SignInState::Out { reason: None }
            },
            sign_in_changes: 0,
            sign_in_ticket,
            ending: Vec::new(),
            leaving: None,
            refresh_at: stored.then_some(now),
            refresh_anyway: false,
            out_of_date: false,
            online: false,
            freshness: Freshness::new(now),
            polls: Polls::default(),
            socket: Reconnect::default(),
            random: Random::new(now),
            accounts: Accounts::default(),
            own_items: OwnItems::default(),
            session: Control::default(),
            urgent: false,
            awaits_reading: false,
            started: None,
            gathering: Gathering::default(),
            is_told_session: false,
            crafting: Crafting::default(),
            passive: Passive::default(),
            plan: Plan::default(),
            making: Making::default(),
            stamina: StaminaList::default(),
            parts: Vec::new(),
            screens: ScreensView::default(),
            notices: Notices::default(),
            bell: Bell::default(),
            is_mute: false,
            knows_stamina: false,
            told_of: Vec::new(),
            claimed: Vec::new(),
            site_list: SiteList::default(),
            catalogue: Catalogue::default(),
            catalogue_changes: 0,
            disk_read: false,
            awaiting_items: Vec::new(),
            updates,
            jobs,
        };
        if !is_noted {
            state.save(state.settings.clone(), None);
        }
        state
    }

    /// The ticket of the current sign-in. At the start that is the one the last run left.
    pub fn sign_in_ticket(&self) -> Option<Ticket> {
        self.sign_in_ticket
    }

    /// Whether a screen may read, and as whom.
    pub fn may_read(&self, now: i64) -> May {
        match self.sign_in_ticket.filter(|_| self.is_signed_in()) {
            None => May::SignedOut,
            Some(ticket) if self.has_game(now) => May::Read(ticket),
            Some(_) => May::NoGame,
        }
    }

    /// Takes the jobs that the last inputs asked for.
    pub fn take_jobs(&mut self) -> Vec<(Ticket, Job)> {
        std::mem::take(&mut self.jobs.new)
    }

    pub fn apply(&mut self, input: Input, now: i64) {
        match input {
            Input::Woke => self.woke(now),
            Input::Game(game) => self.game(game, now),
            Input::Hidden(hidden) => self.hidden = hidden,
            Input::PageAway(away) => self.page_away = away,
            Input::Interact(interact) => self.interact = interact,
            Input::Placed(place) => self.placed(place),
            Input::Arranged(parts) => self.arranged(parts),
            Input::Parts(parts) => self.parts = parts,
            Input::Screens(screens) => self.screens = screens,
            Input::Sounds(sounds) => self.is_mute = !sounds,
            Input::Lookup(open) => self.lookup_changed(open, false),
            Input::PlanGone(slug) => self.plan_gone(&slug, now),
            Input::LookupAtPlan => self.lookup_changed(true, true),
            Input::Hotkeys(hotkeys) => self.hotkeys = hotkeys,
            Input::Settings(SettingsEvent::Opened) => self.settings_open = true,
            Input::Settings(SettingsEvent::Closed) => self.settings_open = false,
            Input::Settings(SettingsEvent::Section(section)) => self.section = section,
            Input::Settings(SettingsEvent::ComesFrom(origin)) => self.comes_from(origin),
            Input::StartsWithWindows(starts) => self.starts_with_windows = starts,
            Input::BrowserOpened(opened) => self.browser_opened(opened),
            Input::LogWritable(writable) => self.log_writable = writable,
            Input::StartSession { keep } => {
                let change = if keep { Change::Keep } else { Change::Start };
                self.change_session(change, now);
            }
            Input::EndSession => self.change_session(Change::End, now),
            Input::Command(command) => self.command(command, now),
            Input::Update(wish) => self.update_asked(wish, now),
            Input::DismissNotices(seen) => {
                self.notices.dismiss(&seen);
                self.updates.dismiss(&seen);
            }
            Input::Answer(ticket, answer) => self.answer(ticket, answer, now),
        }
        self.tick(now);
    }

    /// The settings window, if it is open, shows that section now.
    fn send_to(&mut self, section: Section) {
        self.section = section;
        self.sent_there = self.sent_there.wrapping_add(1);
    }

    fn lookup_changed(&mut self, open: bool, at_plan: bool) {
        self.lookup_open = open;
        self.lookup_at_plan = at_plan;
        if open {
            self.lookup_opening = self.lookup_opening.wrapping_add(1);
        }
    }

    /// Whether the overlay's view must go out at once. Says so once.
    pub fn take_urgent(&mut self) -> bool {
        std::mem::take(&mut self.urgent)
    }

    /// The player clicked "Start" or "End". What is under way or done already needs nothing.
    fn change_session(&mut self, change: Change, now: i64) {
        let can_click = self.online && self.interact && self.is_visible();
        if !can_click || !self.session.may(change, now) {
            return;
        }
        let Some(sign_in) = self.sign_in_ticket else {
            return;
        };
        let ticket = self.jobs.add(Job::ChangeSession { change, sign_in });
        self.session.begin(ticket, change);
        self.urgent = true;
    }

    fn game(&mut self, game: GameState, now: i64) {
        if game.in_front() && !self.game.in_front() {
            let away = self.front_at.is_none_or(|at| now - at > AWAY_FOR);
            if self.online && away && !self.is_told_session {
                self.polls.gathering.hasten(now);
            }
            self.plan.retry_failed(now);
        }
        if self.game.in_front() {
            self.front_at = Some(now);
        }
        if self.game != GameState::NotRunning {
            self.game_at = Some(now);
        }
        self.game = game;
    }

    /// The page to open is told once it is known. A second click opens the same one again: another would be a second sign-in.
    fn begin_sign_in(&mut self, reply: LinkReply) {
        match &self.sign_in {
            SignInState::Out { .. } => {
                self.sign_in = SignInState::Approving {
                    page: None,
                    opens: Some(reply),
                    no_browser: false,
                };
                self.sign_in_ticket = Some(self.jobs.add(Job::SignIn));
            }
            SignInState::Approving { page, .. } => {
                answer(reply, Ok(page.clone().map(Link::SignIn)));
            }
            SignInState::SigningIn | SignInState::In { .. } => answer(reply, Ok(None)),
        }
    }

    fn browser_opened(&mut self, opened: bool) {
        if let SignInState::Approving { no_browser, .. } = &mut self.sign_in {
            *no_browser = !opened;
        }
    }

    fn end_session(&mut self) {
        if let Some(ticket) = self.sign_in_ticket {
            self.jobs.new.push((ticket, Job::EndSession));
            self.ending.push(ticket);
        }
        self.signed_out(None);
    }

    fn ended(&mut self, ticket: Ticket) {
        self.ending.retain(|&it| it != ticket);
        self.leave_if_done();
    }

    /// The player stays signed in for the next start. Only a sign-in that isn't finished ends.
    fn leave(&mut self, reply: Reply) {
        self.leaving = Some(reply);
        if let SignInState::Approving { .. } | SignInState::SigningIn = self.sign_in {
            self.end_session();
        }
        self.leave_if_done();
    }

    fn leave_if_done(&mut self) {
        if self.ending.is_empty()
            && let Some(reply) = self.leaving.take()
        {
            answer(reply, Ok(()));
        }
    }

    fn command(&mut self, command: Command, now: i64) {
        match command {
            Command::Items { reply } => {
                if self.catalogue.is_empty() && self.online {
                    self.polls.catalogue.hasten(now);
                }
                self.awaiting_items.push(reply);
            }
            Command::SaveSettings { options, reply } => {
                let settings = self.newest_settings().with(options);
                self.save(settings, Some(reply));
            }
            Command::SaveCharacter { id, alerts, reply } => {
                let mut settings = self.newest_settings().clone();
                if let Some(character) = settings.characters.iter_mut().find(|it| it.id == id) {
                    character.alerts = alerts;
                }
                self.save(settings, Some(reply));
            }
            Command::PinPlan { slug, reply } => self.change_pin(reply, |account, _| {
                Some(slug.map(|slug| Pin::new(account.to_owned(), slug)))
            }),
            Command::FilterPlan {
                skills,
                tiers,
                reply,
            } => self.change_pin(reply, |_, pin| {
                Some(Some(Pin {
                    skills,
                    tiers,
                    ..pin?.clone()
                }))
            }),
            Command::ChangePlan { wish, reply } => self.change_plan(wish, reply, now),
            Command::SaveKey { name, keys, reply } => {
                let mut settings = self.newest_settings().clone();
                settings.hotkeys = settings.hotkeys.with(name, keys);
                self.save(settings, Some(reply));
            }
            Command::SignIn { reply } => self.begin_sign_in(reply),
            Command::SignOut { reply } => {
                self.end_session();
                answer(reply, Ok(()));
            }
            Command::Leave { reply } => self.leave(reply),
        }
    }

    /// Saves what the signed-in account has pinned from now on. `change` gives none if there is nothing to change.
    fn change_pin(
        &mut self,
        reply: Reply,
        change: impl FnOnce(&str, Option<&Pin>) -> Option<Option<Pin>>,
    ) {
        let mut settings = self.newest_settings().clone();
        let account = self.accounts.own_id();
        let changed = account.and_then(|own| Some((own, change(own, settings.pin_of(own))?)));
        let Some((account, pin)) = changed else {
            answer(reply, Err(UiError::new(NOT_PINNED)));
            return;
        };
        plan::pin(&mut settings.pins, account, pin);
        self.save(settings, Some(reply));
    }

    /// The search's page asked for it, which nobody signs. So it is held to here: a new plan, or one made here by this account.
    fn change_plan(&mut self, wish: Wish, reply: PlanReply, now: i64) {
        match self.may_change_plan(&wish, now) {
            Ok((account, name, sign_in)) => {
                let job = Job::ChangePlan {
                    wish: wish.clone(),
                    name,
                    sign_in,
                };
                let ticket = self.jobs.add(job);
                self.making.begin(ticket, account, wish, reply, now);
            }
            Err(why) => answer(reply, Err(UiError::new(why))),
        }
    }

    /// The account whose plan it is, the name of the item and the sign-in. Or why not, for the player.
    fn may_change_plan(
        &mut self,
        wish: &Wish,
        now: i64,
    ) -> Result<(String, String, Ticket), &'static str> {
        let own = self.accounts.own_id().filter(|_| self.online);
        let (Some(account), Some(sign_in)) = (own, self.sign_in_ticket) else {
            return Err("Sign in, and try again.");
        };
        let account = account.to_owned();
        let name = match wish.target() {
            Some(target) if !target.is_sound() => return Err("The plan can't have that many."),
            Some(target) => match self.catalogue.get(&target.item) {
                Some(item) => item.name.clone(),
                None => return Err("This item isn't known."),
            },
            None => String::new(),
        };
        if let Some(slug) = wish.changes() {
            let is_it = |made: &Made| made.account == account && made.slug == slug;
            if !self.newest_settings().made.iter().any(is_it) {
                return Err("Change this plan on the site.");
            }
        }
        self.making.may_begin(now)?;
        Ok((account, name, sign_in))
    }

    fn plan_changed(&mut self, ticket: Ticket, result: Result<Done, NotChanged>, now: i64) {
        let Some(asked) = self.making.answered(ticket) else {
            return;
        };
        let account = asked.account;
        let result = match (result, asked.wish) {
            (Ok(done), Wish::Make(_)) => {
                let is_ours = matches!(done, Done::Told(_));
                let (Done::Told(slug) | Done::Found(slug)) = done;
                let made = Made {
                    account: account.clone(),
                    slug: slug.clone(),
                };
                let pin = Pin::new(account, slug.clone());
                self.keep(|settings| {
                    if is_ours {
                        plan::remember(&mut settings.made, &made);
                    }
                    plan::pin(&mut settings.pins, &pin.account, Some(pin.clone()));
                });
                Ok(slug)
            }
            (Ok(_), Wish::Set { slug, .. }) => {
                if self.plan.slug() == Some(slug.as_str()) {
                    self.plan.restart(now);
                }
                Ok(slug)
            }
            (Ok(_) | Err(NotChanged::Gone), Wish::Delete { slug }) => {
                self.keep(|settings| {
                    plan::forget(&mut settings.made, &slug);
                    let pinned = settings.pin_of(&account);
                    if pinned.is_some_and(|pin| pin.slug == slug) {
                        plan::pin(&mut settings.pins, &account, None);
                    }
                });
                Ok(slug)
            }
            (Err(NotChanged::Gone), Wish::Set { slug, .. }) => {
                self.plan_gone(&slug, now);
                Err(NotChanged::Gone)
            }
            (Err(why), _) => Err(why),
        };
        answer(asked.reply, result.map_err(|why| UiError::new(why.words())));
    }

    /// There is no such plan any more. It stays pinned, and the panel says so.
    fn plan_gone(&mut self, slug: &str, now: i64) {
        if self.newest_settings().made.iter().any(|it| it.slug == slug) {
            self.keep(|settings| plan::forget(&mut settings.made, slug));
        }
        if self.plan.slug() == Some(slug) && !self.plan.is_gone() {
            self.plan.restart(now);
        }
    }

    /// It is so from now on, written or not: it is done already.
    fn keep(&mut self, change: impl Fn(&mut Settings)) {
        change(&mut self.settings);
        for saving in &mut self.saving {
            change(&mut saving.settings);
        }
        self.save(self.newest_settings().clone(), None);
    }

    /// The plan that the signed-in account has pinned.
    fn pin(&self) -> Option<&Pin> {
        self.settings.pin_of(self.accounts.own_id()?)
    }

    /// What the session has now, or how the plan stands, may be news.
    fn look_at_plan(&mut self, now: i64) {
        if self.plan.is_gone()
            && let Some(slug) = self.plan.slug().map(str::to_owned)
        {
            self.plan_gone(&slug, now);
        }
        self.plan.settle(self.crafting.crafts());
        let wanted = self.settings.wanted();
        for enough in self.plan.look(&self.gathering, now) {
            self.notices.enough(enough, wanted, now);
        }
    }

    /// It lies there from now on, written or not: the player has put it there.
    fn placed(&mut self, place: Place) {
        if place == self.settings.place {
            return;
        }
        self.keep(|settings| settings.place = place);
    }

    /// As for its place.
    fn arranged(&mut self, parts: Option<Vec<PartChoice>>) {
        if parts == self.newest_settings().parts {
            return;
        }
        self.keep(|settings| settings.parts.clone_from(&parts));
    }

    /// Remembers characters of the player's, for their names and switches to be in settings.
    fn meet<'a>(&mut self, accounts: impl Iterator<Item = &'a Account>, seen: bool) {
        let mut is_new = false;
        for account in accounts {
            is_new |= self.settings.meet(account, seen);
            for saving in &mut self.saving {
                saving.settings.meet(account, seen);
            }
        }
        if is_new {
            self.save(self.newest_settings().clone(), None);
        }
    }

    /// With what is still being written.
    fn newest_settings(&self) -> &Settings {
        let newest = self.saving.back().map(|saving| &saving.settings);
        newest.unwrap_or(&self.settings)
    }

    fn save(&mut self, settings: Settings, reply: Option<Reply>) {
        if self.settings.is_unread {
            self.use_settings(settings);
            if let Some(reply) = reply {
                answer(reply, Ok(()));
            }
            self.install_update();
            return;
        }
        self.saving.push_back(Saving { settings, reply });
        if self.saving.len() == 1 {
            self.save_next();
        }
    }

    /// One write at a time, so that the last change is what the file ends with.
    fn save_next(&mut self) {
        if let Some(saving) = self.saving.front() {
            self.jobs
                .add(Job::SaveSettings(Box::new(saving.settings.clone())));
        }
    }

    fn settings_saved(&mut self, saved: bool) {
        let Some(Saving { settings, reply }) = self.saving.pop_front() else {
            return;
        };
        if saved {
            self.use_settings(settings);
            if let Some(reply) = reply {
                answer(reply, Ok(()));
            }
            self.save_next();
        } else {
            // Those that wait began with this one's change, and would bring it after all.
            let waiting = std::mem::take(&mut self.saving);
            let holds_anyway = waiting.iter().any(|saving| saving.reply.is_none());
            let replies = waiting.into_iter().filter_map(|saving| saving.reply);
            for reply in reply.into_iter().chain(replies) {
                answer(reply, Err(UiError::new(NOT_SAVED)));
            }
            if holds_anyway {
                self.save(self.settings.clone(), None);
            }
        }
        self.install_update();
    }

    fn use_settings(&mut self, settings: Settings) {
        for name in HotkeyName::ALL {
            // One that wasn't changed may be no key, and has the default in its place.
            let chosen = settings.hotkeys.get(name);
            if chosen != self.settings.hotkeys.get(name) {
                self.keys = std::mem::take(&mut self.keys).with(name, chosen.to_owned());
            }
        }
        self.settings = settings;
        let quiet = self.settings.quiet();
        self.notices.keep_wanted(Wanted {
            alerts: self.settings.alerts,
            quiet: &quiet,
        });
    }

    /// Nothing of the account stays: the next may be another's.
    fn signed_out(&mut self, reason: Option<String>) {
        self.go_offline();
        let last = std::mem::replace(&mut self.sign_in, SignInState::Out { reason });
        if let SignInState::Approving {
            opens: Some(reply), ..
        } = last
        {
            answer(reply, Ok(None));
        }
        // Nothing else is worth opening settings for now.
        self.section = Section::Account;
        self.sign_in_changes = self.sign_in_changes.wrapping_add(1);
        self.sign_in_ticket = None;
        self.refresh_at = None;
        self.refresh_anyway = false;
        self.accounts = Accounts::default();
        self.own_items = OwnItems::default();
        self.notices.forget();
    }

    fn is_signed_in(&self) -> bool {
        matches!(self.sign_in, SignInState::In { .. })
    }

    /// The player sees the overlay, or at least its notifications as they come out.
    fn is_visible(&self) -> bool {
        let shows = !self.hidden || self.settings.alerts.while_hidden;
        self.game.in_front() && !self.page_away && shows
    }

    /// The game is there, or was a moment ago.
    fn has_game(&self, now: i64) -> bool {
        self.game != GameState::NotRunning || self.game_leaves_at().is_some_and(|at| now < at)
    }

    fn game_leaves_at(&self) -> Option<i64> {
        self.game_at
            .filter(|_| self.game == GameState::NotRunning)
            .map(|at| at + GONE_FOR)
    }

    fn go_online(&mut self, now: i64) {
        tracing::info!("signed in, and the game is there: reading");
        self.online = true;
        self.freshness = Freshness::new(now);
        self.polls.restart(now);
        self.socket.start(now);
        // The catalogue keeps its own time, unless we have none at all.
        if self.catalogue.is_empty() {
            self.polls.catalogue.hasten(now);
        }
    }

    /// Stops all requests, and lets go of what would be old when we are back.
    fn go_offline(&mut self) {
        if self.online {
            tracing::info!("signed out, or the game is gone: reading nothing");
        }
        self.online = false;
        self.polls.stop();
        self.close_socket();
        self.session = Control::default();
        self.awaits_reading = false;
        self.started = None;
        self.gathering = Gathering::default();
        self.crafting = Crafting::default();
        self.passive = Passive::default();
        self.stamina = StaminaList::default();
        self.site_list = SiteList::default();
        self.knows_stamina = false;
        self.notices.clear();
    }

    fn close_socket(&mut self) {
        self.is_told_session = false;
        if self.socket.stop() {
            self.jobs.add(Job::Socket(SocketJob::Close));
        }
    }

    /// Every time we keep is by the computer's clock. After it was set back they would all come too late.
    fn woke(&mut self, now: i64) {
        self.freshness.clock_changed(now);
        self.gathering.clock_changed(now);
        self.crafting.clock_changed(now);
        self.passive.clock_changed(now);
        self.stamina.clock_changed(now);
        self.session.clock_changed(now);
        self.notices.clock_changed(now);
        self.bell.clock_changed(now);
        self.updates.clock_changed(now);
        self.plan.clock_changed(now);
        self.game_at = self.game_at.map(|at| at.min(now));
        self.front_at = self.front_at.map(|at| at.min(now));
        // Whether it was set back or it isn't time yet can't be told: one refresh too many does no harm.
        if self.refresh_at.is_some_and(|at| at > now) {
            self.refresh_at = Some(now);
            self.refresh_anyway = true;
        }
        self.freshness.failed();
        self.notices.connection_lost();
        self.gathering.connection_lost();
        self.stamina.connection_lost(now);
        self.crafting.connection_lost(now);
        self.passive.connection_lost(now);
        self.plan.connection_lost(now);
        if self.online {
            self.polls.restart(now);
            self.polls.retry_failed(now);
            self.plan.retry_failed(now);
            self.close_socket();
            self.socket.start(now);
        }
    }

    /// What time alone changes.
    pub fn tick(&mut self, now: i64) {
        let online = self.is_signed_in() && !self.out_of_date && self.has_game(now);
        match (self.online, online) {
            (false, true) => self.go_online(now),
            (true, false) => self.go_offline(),
            _ => {}
        }
        let slug = self
            .pin()
            .filter(|_| self.online)
            .map(|pin| pin.slug.clone());
        if self.plan.follow(slug.as_deref(), now) {
            self.notices.forget_plan();
            if self.socket.is_open() {
                self.jobs.add(Job::Socket(SocketJob::Plan(slug)));
            }
        }
        self.stamina.tick(self.gathering.session().is_some(), now);
        self.notices.tick(now);
        self.session.tick(now);
        self.update(now);
        self.ring(now);
        // Before another connection is opened, which knows of no claim.
        self.claim_sounds();
        self.start_due(now);
        self.hand_out_items();
    }

    fn ring(&mut self, now: i64) {
        if self.hidden && !self.settings.alerts.while_hidden {
            // Not even one that crosses a claim just withdrawn: the player wants none.
            self.bell.hush(now);
            return;
        }
        let update = self.updates.notice(&self.keys.interact);
        let newest = self.notices.newest().max(update.map(|it| it.at_ms));
        self.bell.look(newest, self.is_visible(), now);
    }

    /// The site is quiet about the stamina of these. In doubt we leave one out: twice is better than never.
    fn claim_sounds(&mut self) {
        if !self.socket.is_open() {
            self.told_of.clear();
            self.claimed.clear();
            return;
        }
        let Settings { alerts, sound, .. } = &self.settings;
        let sounds = alerts.stamina && sound.chime.is_some() && sound.volume > 0 && !self.is_mute;
        let mut claimed = Vec::new();
        if sounds && self.is_visible() {
            let quiet = self.settings.quiet();
            claimed.clone_from(&self.told_of);
            claimed.retain(|id| !quiet.contains(id));
            // The order of a message says nothing.
            claimed.sort();
            claimed.truncate(MOST_SOUNDS);
        }
        if claimed != self.claimed {
            self.claimed.clone_from(&claimed);
            self.jobs.add(Job::Socket(SocketJob::Sounds(claimed)));
        }
    }

    /// Tells whoever waits for the items, once they are there or can't be had for now.
    fn hand_out_items(&mut self) {
        if self.awaiting_items.is_empty() {
            return;
        }
        let poll = &self.polls.catalogue;
        let answer = if !self.catalogue.is_empty() {
            Ok(self.catalogue.list())
        } else if !self.disk_read {
            return;
        } else if self.out_of_date {
            Err(ReadFailure::OutOfDate)
        } else if !self.is_signed_in() {
            Err(ReadFailure::SignedOut)
        } else if poll.has_failed() && !poll.is_asked() {
            Err(ReadFailure::Unreachable)
        } else {
            return;
        };
        for reply in self.awaiting_items.drain(..) {
            // The page that asked may be gone.
            let _ = reply.send(answer.clone());
        }
    }

    fn start_due(&mut self, now: i64) {
        if self.may_refresh() && self.refresh_at.is_some_and(|at| at <= now) {
            // The answer brings the time of the next refresh.
            self.refresh_at = None;
            let anyway = std::mem::take(&mut self.refresh_anyway);
            self.jobs.add(Job::Refresh { anyway });
        }
        if !self.online {
            return;
        }
        if self.session.is_busy() {
            self.polls.gathering.stop();
        }
        if self.may_read_plan() {
            self.plan.ask(now, |slug| self.jobs.add(Job::Plan { slug }));
        }
        self.polls
            .start_due(now, self.session.runs(), |job| self.jobs.add(job));
        if self.socket.is_due(now) {
            let ticket = self.jobs.ticket();
            let open = SocketJob::Open {
                refused: self.socket.opening(ticket),
                items: self.own_items.followed().to_vec(),
                plan: self.plan.slug().map(str::to_owned),
            };
            self.jobs.new.push((ticket, Job::Socket(open)));
        }
    }

    /// Not while nobody sees it.
    fn may_read_plan(&self) -> bool {
        self.online && self.game.in_front()
    }

    /// While idle the token may end: the next request renews it. Settings needs one for the name.
    fn may_refresh(&self) -> bool {
        self.is_signed_in()
            && (self.online || (self.settings_open && self.accounts.own().is_none()))
    }

    /// When to call `tick` next, if nothing else happens. While the game isn't running that is for the program itself alone.
    pub fn deadline(&self, now: i64) -> Option<i64> {
        let refresh = self.refresh_at.filter(|_| self.may_refresh());
        let update = self.updates.deadline();
        if !self.has_game(now) {
            return refresh.into_iter().chain(update).min();
        }
        [
            refresh,
            update,
            self.game_leaves_at(),
            self.gathering.deadline(now),
            self.crafting.deadline(now),
            self.passive.deadline(now),
            self.stamina.deadline(now),
            self.session.deadline(),
            self.notices.deadline(),
            self.freshness.deadline(now).filter(|_| self.is_signed_in()),
            self.polls.deadline().filter(|_| self.online),
            self.socket.deadline().filter(|_| self.online),
            self.plan.deadline().filter(|_| self.may_read_plan()),
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

fn answer<T>(reply: oneshot::Sender<Result<T, UiError>>, result: Result<T, UiError>) {
    // The window that asked may be closed.
    let _ = reply.send(result);
}
