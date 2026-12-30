//! Starts or ends the gathering session on the network. A write is sent once: if it fails, we ask what became of it.

use std::sync::Arc;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::time::{Instant, timeout_at};

use super::Change;
use crate::api::documents::{self, Document};
use crate::api::{Client, types};
use crate::auth::Tokens;
use crate::jobs::{Failure, Ticket};
use crate::view::FailureReason;

/// From the click, for reading and writing.
const WRITE_WITHIN: Duration = Duration::from_secs(15);
/// From the click, for asking what became of it as well.
const ALL_WITHIN: Duration = Duration::from_secs(20);

/// Asks as the signed-in player. If the token is refused, asks once more with another. With `sign_in`, only while the
/// sign-in that began with that ticket lasts.
pub async fn ask<T: DeserializeOwned>(
    client: &Client,
    tokens: &Arc<Tokens>,
    sign_in: Option<Ticket>,
    document: &Document,
    variables: Value,
) -> Result<T, Failure> {
    let token = tokens.access_in(sign_in, None).await?;
    match client.send(document, &variables, Some(&token)).await {
        Err(Failure::NotAllowed) => {
            let token = tokens.access_in(sign_in, Some(&token)).await?;
            client.send(document, &variables, Some(&token)).await
        }
        answer => answer,
    }
}

pub async fn run(
    client: &Client,
    tokens: &Arc<Tokens>,
    sign_in: Ticket,
    change: Change,
) -> Result<(), FailureReason> {
    let clicked = Instant::now();
    let write_until = clicked + WRITE_WITHIN;
    let sign_in = Some(sign_in);

    let accounts = if change.runs_after() {
        let variables = json!({ "session": null });
        let read =
            ask::<types::GatheringData>(client, tokens, sign_in, &documents::GATHERING, variables);
        let start = match timeout_at(write_until, read).await {
            Ok(Ok(data)) => data.start().map_err(reason)?,
            Ok(Err(failure)) => return Err(reason(failure)),
            Err(_) => return Err(FailureReason::Unreachable),
        };
        match start {
            types::Start::Runs => return Ok(()),
            types::Start::With(accounts) if accounts.is_empty() => {
                return Err(FailureReason::NoAccounts);
            }
            types::Start::With(accounts) => accounts,
        }
    } else {
        Vec::new()
    };

    let (document, variables) = match change {
        Change::Start => (&documents::START_GATHERING, json!({ "accounts": accounts })),
        Change::Keep => (&documents::KEEP_GATHERING, json!({ "accounts": accounts })),
        Change::End => (&documents::STOP_GATHERING, json!({})),
    };
    let write = ask::<types::Done>(client, tokens, sign_in, document, variables);
    let failure = match timeout_at(write_until, write).await {
        Ok(Ok(done)) if change == Change::Keep && done.kept_nothing() => {
            return Err(FailureReason::NothingKept);
        }
        Ok(Ok(_)) => return Ok(()),
        Ok(Err(failure)) => failure,
        Err(_) => Failure::Unreachable,
    };

    let check = ask::<types::RunningData>(
        client,
        tokens,
        sign_in,
        &documents::RUNNING_GATHERING,
        json!({}),
    );
    let check = async { check.await.map(|running| running.session().is_some()) };
    match timeout_at(clicked + ALL_WITHIN, check).await {
        Ok(Ok(runs)) if runs == change.runs_after() => Ok(()),
        Ok(Ok(_)) => Err(reason(failure)),
        _ if matches!(failure, Failure::Refused(_) | Failure::OutOfDate) => Err(reason(failure)),
        _ => Err(FailureReason::Unsure),
    }
}

fn reason(failure: Failure) -> FailureReason {
    match failure {
        Failure::Refused(text) => FailureReason::Refused { text },
        Failure::OutOfDate => FailureReason::OutOfDate,
        Failure::Unreachable | Failure::NotAllowed | Failure::NotKnown => {
            FailureReason::Unreachable
        }
    }
}
