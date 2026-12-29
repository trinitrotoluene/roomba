//! Every item of the game by its key: `123`, or `cargo:123` for a cargo, as the same number can be both.

pub mod disk;

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::view::{CatalogueItem, ItemView, Rarity};

const CARGO: &str = "cargo:";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub key: String,
    pub name: String,
    pub tier: Option<u8>,
    pub rarity: Rarity,
    /// The address of its picture.
    pub icon: Option<String>,
    /// A cargo has none, whatever this says.
    pub has_compendium_entry: bool,
    /// The game takes no market order for it.
    pub cannot_list_on_marketplace: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Catalogue {
    items: HashMap<String, Item>,
}

/// The items, and when they were read.
#[derive(Debug)]
pub struct CatalogueRead {
    pub catalogue: Catalogue,
    pub read_at: i64,
    /// Their pictures were known then.
    pub has_icons: bool,
}

impl Catalogue {
    pub fn new(items: Vec<Item>) -> Self {
        Self {
            items: items
                .into_iter()
                .map(|item| (item.key.clone(), item))
                .collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// All of them, in no order, for a page that searches them itself.
    pub fn list(&self) -> Vec<CatalogueItem> {
        self.items.values().map(CatalogueItem::from).collect()
    }

    pub fn get(&self, key: &str) -> Option<&Item> {
        self.items.get(key)
    }

    /// An item to show. One we don't know, or not yet, goes by its number.
    pub fn item(&self, key: &str) -> ItemView {
        self.item_or(key, || (format!("Item {}", number(key)), Rarity::default()))
    }

    /// `other` tells name and rarity of an item we don't know.
    pub fn item_or(&self, key: &str, other: impl FnOnce() -> (String, Rarity)) -> ItemView {
        let cargo = is_cargo(key);
        match self.get(key) {
            Some(item) => ItemView {
                key: item.key.clone(),
                name: item.name.clone(),
                tier: item.tier,
                rarity: item.rarity,
                cargo,
                icon: item.icon.clone(),
            },
            None => {
                let (name, rarity) = other();
                ItemView {
                    key: key.to_owned(),
                    name,
                    tier: None,
                    rarity,
                    cargo,
                    icon: None,
                }
            }
        }
    }
}

/// The number in a key.
pub fn number(key: &str) -> &str {
    key.strip_prefix(CARGO).unwrap_or(key)
}

pub fn is_cargo(key: &str) -> bool {
    key.starts_with(CARGO)
}

pub fn key(number: i64, is_cargo: bool) -> String {
    if is_cargo {
        format!("{CARGO}{number}")
    } else {
        number.to_string()
    }
}
