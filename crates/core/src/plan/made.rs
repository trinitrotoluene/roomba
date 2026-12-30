//! The craft plans that this program made. The server doesn't tell them from others, so it is noted here which they are, and
//! no other plan is ever changed or deleted.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::input::PlanReply;
use crate::jobs::Ticket;
use crate::links;

/// An account can have 50 plans on the site.
const MOST: usize = 200;
/// The site takes no larger number.
const LARGEST_QUANTITY: u32 = 1_000_000;
/// So many changes may begin within a minute: far more than a player makes.
const A_MINUTE: usize = 10;
const MINUTE: i64 = 60_000;

/// One of them, as the settings file has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Made {
    pub account: String,
    pub slug: String,
}

/// So many of an item, in all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub item: String,
    pub quantity: u32,
}

/// What the search may have done to craft plans, and all of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wish {
    /// A new plan with this one target, which is made and not bought. It is pinned.
    Make(Target),
    /// This target in a plan made here, beside its others or in place of the item's own.
    Set {
        slug: String,
        target: Target,
    },
    Delete {
        slug: String,
    },
}

impl Target {
    /// The site could take it. Whether there is such an item, the catalogue knows.
    pub fn is_sound(&self) -> bool {
        (1..=LARGEST_QUANTITY).contains(&self.quantity)
    }
}

impl Wish {
    pub fn target(&self) -> Option<&Target> {
        match self {
            Self::Make(target) | Self::Set { target, .. } => Some(target),
            Self::Delete { .. } => None,
        }
    }

    /// The plan that it changes, which must have been made here.
    pub fn changes(&self) -> Option<&str> {
        match self {
            Self::Make(_) => None,
            Self::Set { slug, .. } | Self::Delete { slug } => Some(slug),
        }
    }
}

pub fn remember(all: &mut Vec<Made>, new: &Made) {
    forget(all, &new.slug);
    all.insert(0, new.clone());
    all.truncate(MOST);
}

/// Whoever made it: no two plans have the same slug.
pub fn forget(all: &mut Vec<Made>, slug: &str) {
    all.retain(|made| made.slug != slug);
}

/// Drops what can't be in the file.
pub fn mended(all: Vec<Made>) -> Vec<Made> {
    all.into_iter()
        .filter(|made| links::is_slug(&made.slug) && links::is_digits(&made.account))
        .take(MOST)
        .collect()
}

/// The change that is on its way, one at a time.
#[derive(Debug, Default)]
pub struct Making {
    asked: Option<Asked>,
    /// When those of the last minute began, oldest first.
    begun: VecDeque<i64>,
}

#[derive(Debug)]
pub struct Asked {
    ticket: Ticket,
    /// Whose plan it is, whoever is signed in by the time of the answer.
    pub account: String,
    pub wish: Wish,
    pub reply: PlanReply,
}

impl Making {
    /// Whether another may begin. If not, why.
    pub fn may_begin(&mut self, now: i64) -> Result<(), &'static str> {
        if self.asked.is_some() {
            return Err("The last change isn't saved yet. Try again in a moment.");
        }
        // One in the future comes from a clock that was wrong.
        self.begun
            .retain(|at| (now - MINUTE + 1..=now).contains(at));
        if self.begun.len() >= A_MINUTE {
            return Err("Too many changes at once. Try again in a minute.");
        }
        Ok(())
    }

    pub fn begin(
        &mut self,
        ticket: Ticket,
        account: String,
        wish: Wish,
        reply: PlanReply,
        now: i64,
    ) {
        self.begun.push_back(now);
        self.asked = Some(Asked {
            ticket,
            account,
            wish,
            reply,
        });
    }

    pub fn answered(&mut self, ticket: Ticket) -> Option<Asked> {
        self.asked.take_if(|asked| asked.ticket == ticket)
    }
}
