//! Updating the program: hands the rules (`updates`) what they go by, and writes down what they remember.

use super::State;
use crate::game::{GameMode, GameState};
use crate::input::Origin;
use crate::jobs::{Job, Ticket};
use crate::updates::{Around, Notes, UpdateNews};
use crate::view::{Section, UpdateWish};

impl State {
    pub(super) fn around(&self) -> Around {
        // Without the game the desktop may stand in for it.
        let no_game = matches!(
            self.game,
            GameState::NotRunning
                | GameState::InFront {
                    mode: GameMode::Desktop
                }
        );
        Around {
            game_runs: !no_game,
            out_of_date: self.out_of_date,
            settings_open: self.settings_open,
            about_open: self.settings_open && self.section == Section::About,
            bell_shown: self.online && self.is_visible(),
        }
    }

    pub(super) fn update_asked(&mut self, wish: UpdateWish, now: i64) {
        self.updates.wish(wish, now);
        if wish == UpdateWish::Cancel {
            self.jobs.add(Job::DropUpdate);
        }
    }

    pub(super) fn update_news(&mut self, ticket: Ticket, news: UpdateNews, now: i64) {
        let mut notes = self.settings.updates.clone();
        self.updates
            .hear(ticket, news, &mut notes, now, &mut self.random);
        self.note(notes);
    }

    pub(super) fn update(&mut self, now: i64) {
        let around = self.around();
        let mut notes = self.settings.updates.clone();
        self.updates
            .go_on(now, around, &mut notes, |job| self.jobs.add(job));
        self.note(notes);
    }

    /// Once all is written.
    pub(super) fn install_update(&mut self) {
        if self.saving.is_empty()
            && let Some(job) = self.updates.noted(self.around())
        {
            self.jobs.add(job);
        }
    }

    /// The player finds what the mark or the tray's item is about.
    pub(super) fn comes_from(&mut self, origin: Origin) {
        let has_news = self.out_of_date || self.updates.is_marked(&self.settings.updates);
        if origin == Origin::Update || has_news {
            self.send_to(Section::About);
        }
    }

    /// They hold at once, written or not.
    fn note(&mut self, notes: Notes) {
        if notes == self.settings.updates {
            return;
        }
        for saving in &mut self.saving {
            saving.settings.updates = notes.clone();
        }
        self.settings.updates = notes;
        self.save(self.newest_settings().clone(), None);
    }
}
