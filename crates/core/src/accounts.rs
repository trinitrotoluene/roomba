//! The player's accounts, and which trades filled their orders.

use crate::data::{Account, OrderSide, Trade};

/// The signed-in account and those linked to it.
#[derive(Debug, Default)]
pub struct Accounts {
    own: Option<Account>,
    linked: Vec<Account>,
}

impl Accounts {
    pub fn sign_in(&mut self, own: Account) {
        self.own = Some(own);
    }

    pub fn link(&mut self, linked: Vec<Account>) {
        self.linked = linked;
    }

    pub fn own(&self) -> Option<&Account> {
        self.own.as_ref()
    }

    pub fn own_id(&self) -> Option<&str> {
        self.own().map(|account| account.id.as_str())
    }

    /// Whose order this trade filled, if one of the player's. In every other trade they took part in they
    /// filled somebody's order by hand, and know it.
    pub fn owner(&self, trade: &Trade) -> Option<&Account> {
        let owner = match trade.order {
            OrderSide::Sell => &trade.seller,
            OrderSide::Buy => &trade.buyer,
        };
        self.own
            .iter()
            .chain(&self.linked)
            .find(|account| account.id == *owner)
    }
}
