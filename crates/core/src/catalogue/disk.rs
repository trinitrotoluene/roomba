//! The copy of the items on disk, so that a start needn't wait for them.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{Catalogue, CatalogueRead, Item};
use crate::files;

const VERSION: u32 = 2;
/// Several times what the game has. More isn't worth the memory.
pub const MOST_ITEMS: usize = 20_000;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stored {
    version: u32,
    pub read_at: i64,
    /// Their pictures were known when it was read.
    pub has_icons: bool,
    pub items: Vec<Item>,
}

impl Stored {
    pub fn new(mut items: Vec<Item>, has_icons: bool, read_at: i64) -> Self {
        if items.len() > MOST_ITEMS {
            tracing::warn!(items = items.len(), "too many items: leaving some out");
            items.truncate(MOST_ITEMS);
        }
        Self {
            version: VERSION,
            read_at,
            has_icons,
            items,
        }
    }

    /// Returns None if there is no copy, or it can't be used.
    pub fn load(path: &Path) -> Option<Self> {
        match files::read::<Self>(path) {
            Ok(stored) => stored.filter(|stored| stored.version == VERSION),
            Err(error) => {
                tracing::warn!(%error, "could not read the stored items");
                None
            }
        }
    }

    pub fn save(&self, path: &Path) {
        if let Err(error) = files::write(path, self) {
            tracing::warn!(%error, "could not store the items");
        }
    }

    pub fn into_read(self) -> CatalogueRead {
        CatalogueRead {
            catalogue: Catalogue::new(self.items),
            read_at: self.read_at,
            has_icons: self.has_icons,
        }
    }
}
