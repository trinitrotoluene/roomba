//! The items of the player's own open orders, whose trades we want to hear of.

use std::collections::HashSet;

use crate::data::OwnOrders;

/// The server takes no more.
const MOST_FOLLOWED: usize = 500;

/// The items whose trades to hear of: those of own orders, sell orders first.
#[derive(Debug, Default)]
pub struct OwnItems {
    sell: Vec<String>,
    buy: Vec<String>,
    followed: Vec<String>,
}

impl OwnItems {
    /// Takes a new reading of the orders, and returns whether other items are to be followed now. A list that isn't known
    /// now stays as it was.
    pub fn read(&mut self, orders: OwnOrders) -> bool {
        self.sell = orders.sell.unwrap_or(std::mem::take(&mut self.sell));
        self.buy = orders.buy.unwrap_or(std::mem::take(&mut self.buy));
        let mut seen = HashSet::new();
        let all = self.sell.iter().chain(&self.buy);
        let mut items: Vec<String> = all.filter(|&key| seen.insert(key)).cloned().collect();
        let left_out = items.len().saturating_sub(MOST_FOLLOWED);
        items.truncate(MOST_FOLLOWED);
        let changed = items != self.followed;
        if changed {
            tracing::info!(followed = items.len(), left_out, "items of own orders");
        }
        self.followed = items;
        changed
    }

    pub fn followed(&self) -> &[String] {
        &self.followed
    }
}
