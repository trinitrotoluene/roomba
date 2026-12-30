//! Makes, changes and deletes the player's own craft plans on the network. What may be changed at all, `state` decides before.

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::Mutex;

use super::costing::document;
use super::made::{Target, Wish};
use crate::api::Client;
use crate::api::documents::{self, Document};
use crate::auth::Tokens;
use crate::jobs::{Failure, Ticket};
use crate::links;

const MINE: Document = Document {
    name: "MySavedCraftPlans",
    text: include_str!("../../../../contract/reads/MySavedCraftPlans.graphql"),
};
const SAVED: Document = Document {
    name: "SavedCraftPlan",
    text: include_str!("../../../../contract/reads/SavedCraftPlan.graphql"),
};
/// The site takes no longer name.
const LONGEST_NAME: usize = 80;
/// How often a plan is read again because somebody changed it meanwhile.
const TRIES: u32 = 3;

/// Why a plan wasn't changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotChanged {
    /// There is no such plan any more.
    Gone,
    /// The server doesn't do it. Its words are for the player, and never for the log.
    Refused(String),
    ChangedMeanwhile,
    SignedOut,
    OutOfDate,
    /// The server didn't say what became of it.
    Unanswered,
    /// The same of a new plan, which may be there: whether it is couldn't be asked either.
    Unsure,
}

impl NotChanged {
    pub fn words(self) -> String {
        let words = match self {
            Self::Refused(words) => return words,
            Self::Gone => "This plan is gone.",
            Self::ChangedMeanwhile => "The plan was just changed on the site. Try again.",
            Self::SignedOut => "Sign in, and try again.",
            Self::OutOfDate => "This version is out of date.",
            Self::Unanswered => "No answer from the server. Try again.",
            Self::Unsure => "No answer from the server. The plan may be there: look under Plans.",
        };
        words.to_owned()
    }
}

/// The plan that a wish was about, by its slug.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Done {
    /// The server said so.
    Told(String),
    /// After a creation without an answer there is just such a new plan. The player can have made it on the site meanwhile,
    /// so it isn't one of ours.
    Found(String),
}

/// Sends the changes, one at a time.
pub struct Changer {
    client: Arc<Client>,
    tokens: Arc<Tokens>,
    /// The last plan that was sent and of which nobody knows whether it was made.
    lost: Mutex<Option<Lost>>,
}

struct Lost {
    sign_in: Ticket,
    target: Target,
    /// The plans there were before it.
    before: HashSet<String>,
}

impl Changer {
    pub fn new(client: Arc<Client>, tokens: Arc<Tokens>) -> Self {
        Self {
            client,
            tokens,
            lost: Mutex::default(),
        }
    }

    /// It is sent as the sign-in that began with that ticket, or not at all. `name` is the item's.
    pub async fn run(&self, sign_in: Ticket, wish: Wish, name: &str) -> Result<Done, NotChanged> {
        match wish {
            Wish::Make(target) => self.make(sign_in, target, name).await,
            Wish::Set { slug, target } => self.set(sign_in, slug, &target).await.map(Done::Told),
            Wish::Delete { slug } => self.delete(sign_in, slug).await.map(Done::Told),
        }
    }

    async fn make(&self, sign_in: Ticket, target: Target, name: &str) -> Result<Done, NotChanged> {
        let name: String = name.chars().take(LONGEST_NAME).collect();
        let name = name.trim();
        // Held to the end: a second one must know of the first.
        let mut lost = self.lost.lock().await;
        let plans = self.mine(sign_in).await?;
        let same = |lost: &Lost| lost.sign_in == sign_in && lost.target == target;
        let before = match lost.take().filter(same) {
            Some(last) => match new_one(&plans, &last.before, name, &target) {
                // The last try may have made it after all.
                Some(slug) => return Ok(Done::Found(slug)),
                None => last.before,
            },
            None => plans.iter().filter_map(slug).map(str::to_owned).collect(),
        };
        let plan = json!({
            "version": 1,
            "targets": [{ "item": target.item, "quantity": target.quantity }],
            "sourcing": "MAKE",
        });
        // Without places: those that the player's own default has.
        let input = json!({ "name": name, "plan": plan, "countHeld": true });
        let made = self
            .ask(sign_in, &documents::CREATE_PLAN, json!({ "input": input }))
            .await;
        match made {
            Ok(made) => {
                let slug = made.pointer("/createSavedCraftPlan/plan/slug");
                if let Some(slug) = slug.and_then(Value::as_str).filter(|it| links::is_slug(it)) {
                    return Ok(Done::Told(slug.to_owned()));
                }
            }
            Err(NotChanged::Unanswered) => {}
            Err(refused) => return Err(refused),
        }
        let last = lost.insert(Lost {
            sign_in,
            target,
            before,
        });
        let Ok(plans) = self.mine(sign_in).await else {
            return Err(NotChanged::Unsure);
        };
        let found = new_one(&plans, &last.before, name, &last.target);
        if found.is_some() {
            *lost = None;
        }
        found.map(Done::Found).ok_or(NotChanged::Unanswered)
    }

    /// All else that the plan has stays as it is on the site at that moment.
    async fn set(
        &self,
        sign_in: Ticket,
        slug: String,
        target: &Target,
    ) -> Result<String, NotChanged> {
        let mut tries = 0;
        loop {
            let saved = self.saved(sign_in, &slug).await?;
            let plan = with_target(&saved, target).ok_or(NotChanged::Unanswered)?;
            let revision = saved
                .get("revision")
                .and_then(Value::as_i64)
                .ok_or(NotChanged::Unanswered)?;
            let variables =
                json!({ "slug": slug, "input": { "plan": plan }, "baseRevision": revision });
            tries += 1;
            match self.ask(sign_in, &documents::UPDATE_PLAN, variables).await {
                Ok(_) => return Ok(slug),
                Err(NotChanged::ChangedMeanwhile) if tries < TRIES => {}
                Err(failure) => return Err(self.unless_gone(sign_in, &slug, failure).await),
            }
        }
    }

    async fn delete(&self, sign_in: Ticket, slug: String) -> Result<String, NotChanged> {
        // One that is gone already is told from a refusal.
        self.saved(sign_in, &slug).await?;
        let variables = json!({ "slug": slug });
        match self.ask(sign_in, &documents::DELETE_PLAN, variables).await {
            Ok(_) => Ok(slug),
            Err(failure) => Err(self.unless_gone(sign_in, &slug, failure).await),
        }
    }

    /// The server has only words for it if the plan was deleted since it was read.
    async fn unless_gone(&self, sign_in: Ticket, slug: &str, failure: NotChanged) -> NotChanged {
        match self.saved(sign_in, slug).await {
            Err(NotChanged::Gone) => NotChanged::Gone,
            _ => failure,
        }
    }

    async fn saved(&self, sign_in: Ticket, slug: &str) -> Result<Value, NotChanged> {
        let mut data = self.ask(sign_in, &SAVED, json!({ "slug": slug })).await?;
        match data.get_mut("savedCraftPlan").map(Value::take) {
            Some(Value::Null) => Err(NotChanged::Gone),
            Some(saved) => Ok(saved),
            None => Err(NotChanged::Unanswered),
        }
    }

    async fn mine(&self, sign_in: Ticket) -> Result<Vec<Value>, NotChanged> {
        let mut data = self.ask(sign_in, &MINE, json!({})).await?;
        match data.get_mut("mySavedCraftPlans").map(Value::take) {
            Some(Value::Array(plans)) => Ok(plans),
            _ => Err(NotChanged::SignedOut),
        }
    }

    /// If the token is refused, asks once more with another.
    async fn ask(
        &self,
        sign_in: Ticket,
        document: &Document,
        variables: Value,
    ) -> Result<Value, NotChanged> {
        let Self { client, tokens, .. } = self;
        let access = async |rejected| {
            let token = tokens.access_in(Some(sign_in), rejected).await;
            token.map_err(|failure| match failure {
                Failure::NotAllowed => NotChanged::SignedOut,
                Failure::OutOfDate => NotChanged::OutOfDate,
                _ => NotChanged::Unanswered,
            })
        };
        let token = access(None).await?;
        match client.change(document, &variables, &token).await {
            Err(NotChanged::SignedOut) => {
                let token = access(Some(&token)).await?;
                client.change(document, &variables, &token).await
            }
            answer => answer,
        }
    }
}

/// One that wasn't there before, and is just what was sent.
fn new_one(
    plans: &[Value],
    before: &HashSet<String>,
    name: &str,
    target: &Target,
) -> Option<String> {
    let is_it = |plan: &&Value| {
        let targets = plan["targets"].as_array().map(Vec::as_slice);
        plan["name"] == name
            && matches!(targets, Some([one])
                if one["item"] == target.item.as_str() && one["quantity"] == target.quantity)
    };
    let mut same = plans.iter().filter(is_it).filter_map(slug);
    same.find(|slug| links::is_slug(slug) && !before.contains(*slug))
        .map(str::to_owned)
}

fn slug(plan: &Value) -> Option<&str> {
    plan["slug"].as_str()
}

/// What the plan makes and how, with this target among it.
fn with_target(saved: &Value, target: &Target) -> Option<Value> {
    let mut plan = document(saved)?;
    let new = json!({ "item": target.item, "quantity": target.quantity });
    let targets = plan.get_mut("targets")?.as_array_mut()?;
    let is_its = |it: &&mut Value| it.get("item") == new.get("item");
    match targets.iter_mut().find(is_its) {
        Some(old) => *old = new,
        None => targets.push(new),
    }
    Some(plan)
}
