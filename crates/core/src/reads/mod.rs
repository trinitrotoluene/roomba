//! The queries that a screen may ask: those of `contract/reads`, and no other. The screen names one and gives variables;
//! the player's token is added here and never reaches it. How a read goes is told to the screen alone: it changes nothing
//! in the state, so a query that the server refuses doesn't stop our own.

#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::{Semaphore, watch};
use tokio::time::{Instant, sleep, timeout};

use crate::api::Client;
use crate::auth::{Secret, Tokens};
use crate::jobs::{Failure, Ticket};
use crate::plan::{self, PlanRead, With};

macro_rules! reads {
    ($($name:literal)*) => {
        &[$(($name, include_str!(concat!("../../../../contract/reads/", $name, ".graphql")))),*]
    };
}

/// All that a screen can have asked, by name. Screens come from the site while the program runs (`screens/`), so what they
/// may read is part of the program.
const READS: &[(&str, &str)] = reads! {
    "CraftPlan" "CraftRecipes" "GetClaim" "GetItemMarketSummaries" "GetItemRegionalPricing" "GetMyBuyOrders" "GetMyClosedListings"
    "GetMyCrafts" "GetMyGathering" "GetMyItemHoldings" "GetMyLinkedAccounts" "GetMyOrders" "GetMyOrdersAtMarkets"
    "GetPlayer" "GetPlayerNetWorth" "GetPlayerSkills" "MySavedCraftPlans" "SavedCraftPlan" "SearchClaims"
    "SearchPlayers" "SearchStores" "SharedCraftPlans"
};
const AT_ONCE: usize = 8;
const A_MINUTE: usize = 120;
const MINUTE: Duration = Duration::from_secs(60);
const LARGEST_VARIABLES: usize = 16 * 1024;
/// With renewing the token, should it be refused.
const WITHIN: Duration = Duration::from_secs(15);
const SAVED: &str = "SavedCraftPlan";
const COSTING: &str = "CraftPlan";
/// This one takes longer than the others.
const COSTING_WITHIN: Duration = Duration::from_secs(25);
/// The site's page may have asked for the same player's at that moment: again after so long, once.
const COSTING_AGAIN: Duration = Duration::from_millis(1500);

/// Why a read has no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ReadFailure {
    /// Nobody is signed in, or the player signed out meanwhile.
    SignedOut,
    /// Too many at once, or within a minute.
    Busy,
    /// Asking again won't help: there is no such read, or the server doesn't answer it.
    Refused,
    /// The server no longer takes this query.
    OutOfDate,
    Unreachable,
}

/// Whether anything may be read now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum May {
    SignedOut,
    NoGame,
    /// In the sign-in that began with this ticket.
    Read(Ticket),
}

pub(crate) struct Reads {
    client: Arc<Client>,
    tokens: Arc<Tokens>,
    may: watch::Sender<May>,
    running: Semaphore,
    /// When those of the last minute began, oldest first.
    begun: Mutex<VecDeque<Instant>>,
}

impl Reads {
    pub fn new(client: Arc<Client>, tokens: Arc<Tokens>) -> Self {
        Self {
            client,
            tokens,
            may: watch::Sender::new(May::SignedOut),
            running: Semaphore::new(AT_ONCE),
            begun: Mutex::default(),
        }
    }

    /// Whatever runs ends at once if it no longer may.
    pub fn allow(&self, may: May) {
        self.may.send_if_modified(|last| {
            let changed = *last != may;
            *last = may;
            changed
        });
    }

    pub async fn read(&self, name: &str, variables: Value) -> Result<Value, ReadFailure> {
        let variables = match variables {
            Value::Null => json!({}),
            Value::Object(_) if variables.to_string().len() <= LARGEST_VARIABLES => variables,
            _ => return Err(ReadFailure::Refused),
        };
        let mut allowed = self.may.subscribe();
        let may = *allowed.borrow_and_update();
        let sign_in = may.sign_in()?;
        let (name, text) = READS
            .iter()
            .find(|(known, _)| *known == name)
            .ok_or(ReadFailure::Refused)?;
        let _running = self.running.try_acquire().map_err(|_| ReadFailure::Busy)?;
        self.count()?;

        let ended = async {
            // The sender is ours, so this can't fail.
            let now = allowed.wait_for(|now| *now != may).await;
            now.map_or(May::SignedOut, |now| *now)
        };
        tokio::select! {
            biased;
            // Another sign-in may have begun already.
            now = ended => Err(now.sign_in().err().unwrap_or(ReadFailure::SignedOut)),
            answer = timeout(within(name), self.ask(sign_in, name, text, &variables)) => {
                answer.unwrap_or(Err(ReadFailure::Unreachable))
            }
        }
    }

    /// How a saved craft plan stands, by the queries that the screens have. None: there is none for this player.
    pub async fn plan(&self, slug: &str) -> Result<Option<PlanRead>, ReadFailure> {
        let saved = self.read(SAVED, json!({ "slug": slug })).await?;
        let saved = field(saved, "savedCraftPlan");
        if saved.is_null() {
            return Ok(None);
        }
        let costing = self.costing(&saved, With::Holdings).await?;
        Ok(Some(PlanRead::new(saved, costing)))
    }

    /// What a saved craft plan still takes, by its owner's luck alone.
    pub async fn costing(&self, saved: &Value, has: With) -> Result<Value, ReadFailure> {
        let variables = plan::variables(saved, has).ok_or(ReadFailure::Refused)?;
        let costing = match self.read(COSTING, variables.clone()).await {
            Err(ReadFailure::Refused) => {
                sleep(COSTING_AGAIN).await;
                self.read(COSTING, variables).await?
            }
            answer => answer?,
        };
        let costing = field(costing, "craftPlan");
        if costing.is_null() {
            return Err(ReadFailure::Refused);
        }
        Ok(plan::for_its_luck(saved, costing))
    }

    /// Notes that a read begins, if one may.
    fn count(&self) -> Result<(), ReadFailure> {
        let now = Instant::now();
        let mut begun = self.begun.lock().unwrap_or_else(PoisonError::into_inner);
        while begun
            .pop_front_if(|at| now.duration_since(*at) >= MINUTE)
            .is_some()
        {}
        if begun.len() >= A_MINUTE {
            return Err(ReadFailure::Busy);
        }
        begun.push_back(now);
        Ok(())
    }

    async fn ask(
        &self,
        sign_in: Ticket,
        name: &str,
        text: &str,
        variables: &Value,
    ) -> Result<Value, ReadFailure> {
        let Self { client, tokens, .. } = self;
        let token = token(tokens, sign_in, None).await?;
        match client.read(name, text, variables, &token).await {
            Err(ReadFailure::SignedOut) => {
                let token = self::token(tokens, sign_in, Some(&token)).await?;
                client.read(name, text, variables, &token).await
            }
            answer => answer,
        }
    }
}

impl May {
    fn sign_in(self) -> Result<Ticket, ReadFailure> {
        match self {
            Self::Read(ticket) => Ok(ticket),
            Self::SignedOut => Err(ReadFailure::SignedOut),
            Self::NoGame => Err(ReadFailure::Unreachable),
        }
    }
}

/// The slug of the craft plan that is read, if one is.
pub(crate) fn saved_slug(name: &str, variables: &Value) -> Option<String> {
    let slug = variables.get("slug").filter(|_| name == SAVED)?;
    slug.as_str().map(str::to_owned)
}

/// Whether the answer to that is that there is none.
pub(crate) fn is_no_plan(answer: &Value) -> bool {
    answer.get("savedCraftPlan").is_some_and(Value::is_null)
}

/// None is null.
fn field(mut data: Value, name: &str) -> Value {
    data.get_mut(name).map(Value::take).unwrap_or_default()
}

/// How long a read may take in all.
pub(crate) fn within(name: &str) -> Duration {
    if name == COSTING {
        COSTING_WITHIN
    } else {
        WITHIN
    }
}

async fn token(
    tokens: &Arc<Tokens>,
    sign_in: Ticket,
    rejected: Option<&Secret>,
) -> Result<Secret, ReadFailure> {
    let token = tokens.access_in(Some(sign_in), rejected).await;
    token.map_err(|failure| match failure {
        Failure::NotAllowed => ReadFailure::SignedOut,
        Failure::OutOfDate => ReadFailure::OutOfDate,
        Failure::Unreachable | Failure::NotKnown | Failure::Refused(_) => ReadFailure::Unreachable,
    })
}
