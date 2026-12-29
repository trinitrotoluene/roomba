//! Which craft plan each account has pinned, and by what it filters its steps.

use serde::{Deserialize, Serialize};

use crate::links;

/// Of how many accounts the file keeps what they pinned.
const ACCOUNTS: usize = 10;
const MOST_CHOSEN: usize = 32;

/// What an account pinned, as the settings file has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pin {
    pub account: String,
    pub slug: String,
    #[serde(default)]
    pub skills: Vec<u32>,
    #[serde(default)]
    pub tiers: Vec<u8>,
}

impl Pin {
    pub fn new(account: String, slug: String) -> Self {
        Self {
            account,
            slug,
            skills: Vec::new(),
            tiers: Vec::new(),
        }
    }

    fn is_sound(&self) -> bool {
        links::is_slug(&self.slug)
            && links::is_digits(&self.account)
            && is_filter(&self.skills, &self.tiers)
    }
}

/// Whether a page can have chosen these.
pub fn is_filter(skills: &[u32], tiers: &[u8]) -> bool {
    skills.len() <= MOST_CHOSEN && tiers.len() <= MOST_CHOSEN
}

/// Puts this one in place of what the account had, or takes that away.
pub fn pin(pins: &mut Vec<Pin>, account: &str, new: Option<Pin>) {
    pins.retain(|pin| pin.account != account);
    if let Some(new) = new {
        pins.insert(0, new);
        pins.truncate(ACCOUNTS);
    }
}

/// Drops what can't be in the file.
pub fn mended(pins: Vec<Pin>) -> Vec<Pin> {
    pins.into_iter()
        .filter(Pin::is_sound)
        .take(ACCOUNTS)
        .collect()
}
