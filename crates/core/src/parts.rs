//! The parts of the overlay's panel, which only its page understands: the program keeps which are on, and in which order.
//! Settings lists those it has a name for itself: nothing it shows is the page's.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The page is a site's, and must fill neither the file nor the window.
const MOST: usize = 64;
const LONGEST_ID: usize = 32;

/// One part, as the player has it, or as it comes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PartChoice {
    pub id: String,
    pub on: bool,
}

fn are_ids<'a>(ids: impl ExactSizeIterator<Item = &'a String> + Clone) -> bool {
    let is_id = |id: &String| {
        (1..=LONGEST_ID).contains(&id.len())
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    ids.len() <= MOST
        && ids
            .clone()
            .enumerate()
            .all(|(i, id)| is_id(id) && !ids.clone().take(i).any(|other| other == id))
}

impl PartChoice {
    pub fn are_sound(parts: &[Self]) -> bool {
        are_ids(parts.iter().map(|part| &part.id))
    }
}
