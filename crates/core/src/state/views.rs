//! What each window shows of the state.

use super::{SignInState, State};
use crate::auth::SignInPage;
use crate::data::Craft;
use crate::plan::Pinned;
use crate::view::{
    AccountView, DoingView, HotkeyView, HotkeysView, LookupView, Notice, ScreensState, SessionView,
    SettingsView, overlay::OverlayView,
};

const NO_LOG: &str = "The log couldn't be written.";
const OLD: &str = "The overlay is out of date. Update it in About.";
const UNREAD: &str =
    "Your settings couldn't be read. What you change now is lost when the overlay closes.";

impl State {
    /// Whether a session runs, and how starting or ending it went.
    pub fn session_view(&self) -> SessionView {
        self.session.view()
    }

    fn doing(&self, now: i64) -> DoingView {
        // A version that no longer works has no figures, only the way to the next.
        let mut gathering = (!self.out_of_date)
            .then(|| self.gathering.view(&self.catalogue, now))
            .flatten();
        if let Some(gathering) = &mut gathering {
            // Without a connection it may be a while until the session itself is asked about again.
            gathering.stale |= self.freshness.is_stale(now);
        }
        let name_of = |id: &str| self.settings.name_of(id);
        let made_by = |craft: &Craft| self.plan.made_by(craft);
        let crafting =
            (!self.out_of_date).then(|| self.crafting.view(&self.catalogue, name_of, made_by, now));
        let mut crafting = crafting.unwrap_or_default();
        if gathering.is_none() {
            // What was gained is a session's, or of gathering without one, and over with it. What is being crafted isn't.
            crafting.iter_mut().for_each(|it| it.skill = None);
        }
        if !self.settings.craft_xp {
            let crafts = crafting.iter_mut().filter_map(|it| it.craft.as_mut());
            crafts.for_each(|craft| craft.xp = None);
        }
        DoingView {
            gathering,
            crafting,
            passive: self.passive.view(&self.catalogue, name_of, now),
            growing: self.passive.growing_view(&self.catalogue, name_of, now),
        }
    }

    /// What the overlay's page receives.
    pub fn overlay(&self, now: i64) -> OverlayView {
        let DoingView {
            gathering,
            crafting,
            passive,
            growing,
        } = self.doing(now);
        let notice = self.overlay_notice(now).filter(|_| gathering.is_none());
        // By itself it has no place to say how old it is.
        let is_lost = gathering.is_none() && (notice.is_some() || self.stamina.is_lost(now));
        OverlayView {
            visible: self.is_visible(),
            hidden: self.hidden,
            interact: self.interact,
            corner: self.settings.place.corner,
            place: self.settings.place,
            movement: self.settings.movement,
            look: self.settings.look.clone(),
            parts: self.settings.parts.clone(),
            notice,
            session: self.session_view(),
            gathering,
            crafting,
            passive,
            growing,
            stamina: self.stamina.view(now).filter(|_| !is_lost),
            notices: self
                .updates
                .notice(&self.keys.interact)
                .into_iter()
                .chain(self.notices.view(&self.catalogue))
                .collect(),
            rings: self.bell.rings(),
            sound: self.settings.sound,
            news: self.updates.is_marked(&self.settings.updates),
            interact_keys: self.keys.interact.clone(),
        }
    }

    fn overlay_notice(&self, now: i64) -> Option<Notice> {
        if self.out_of_date {
            return Some(Notice::OutOfDate {
                way: self.updates.way_out(),
            });
        }
        if !self.is_signed_in() {
            return Some(Notice::SignedOut);
        }
        let since_ms = self.freshness.offline_since(now)?;
        Some(Notice::Offline { since_ms })
    }

    /// What both the overlay's page and the search's receive of the pinned plan.
    pub fn plan(&self) -> Option<Pinned> {
        self.plan.view(self.pin())
    }

    pub fn lookup(&self, now: i64) -> LookupView {
        // While nobody sees it, a second's stamina isn't worth a message.
        let list = self.stamina.view(now).filter(|_| self.lookup_open);
        LookupView {
            open: self.lookup_open,
            opening: self.lookup_opening,
            sign_in: self.sign_in_changes,
            items: self.catalogue_changes,
            look: self.settings.look.clone(),
            plan: self
                .pin()
                .filter(|_| self.lookup_at_plan)
                .map(|pin| pin.slug.clone()),
            made: self.made().map(str::to_owned).collect(),
            stamina: list.map_or_else(Vec::new, |list| list.characters),
            doing: self.lookup_open.then(|| self.doing(now)),
        }
    }

    /// The slugs of the signed-in account's plans that were made here.
    fn made(&self) -> impl Iterator<Item = &str> {
        let own = self.accounts.own_id();
        let made = self.settings.made.iter();
        made.filter(move |it| Some(it.account.as_str()) == own)
            .map(|it| it.slug.as_str())
    }

    pub fn settings(&self) -> SettingsView {
        let written = &self.settings.hotkeys;
        let hotkey = |keys: &String, written: &String, state| HotkeyView {
            keys: keys.clone(),
            state,
            unusable: (written != keys).then(|| written.clone()),
        };
        SettingsView {
            account: self.account(),
            options: self.settings.options(),
            parts: self.parts.clone(),
            characters: if self.is_signed_in() {
                self.settings.characters.clone()
            } else {
                Vec::new()
            },
            hotkeys: HotkeysView {
                lookup: hotkey(&self.keys.lookup, &written.lookup, self.hotkeys.lookup),
                interact: hotkey(
                    &self.keys.interact,
                    &written.interact,
                    self.hotkeys.interact,
                ),
                hide: hotkey(&self.keys.hide, &written.hide, self.hotkeys.hide),
            },
            starts_with_windows: self.starts_with_windows,
            game: self.game,
            section: self.section,
            sent_there: self.sent_there,
            update: self.updates.view(self.around(), &self.settings.updates),
            screens: self.screens.clone(),
            log_folder: self.log_folder.clone(),
            build: self.build.clone(),
            notice: self.notice().map(str::to_owned),
        }
    }

    fn account(&self) -> AccountView {
        match &self.sign_in {
            SignInState::Out { reason } => AccountView::SignedOut {
                reason: reason.clone(),
            },
            SignInState::Approving {
                page, no_browser, ..
            } => AccountView::Approving {
                address: page
                    .as_ref()
                    .filter(|_| *no_browser)
                    .map(SignInPage::address),
            },
            SignInState::SigningIn => AccountView::SigningIn,
            SignInState::In { saved } => AccountView::SignedIn {
                name: self.accounts.own().map(|own| own.name.clone()),
                saved: *saved,
            },
        }
    }

    fn notice(&self) -> Option<&'static str> {
        if self.settings.is_unread {
            Some(UNREAD)
        } else if !self.log_writable {
            Some(NO_LOG)
        } else {
            (self.screens.state == ScreensState::ForNewer).then_some(OLD)
        }
    }
}
