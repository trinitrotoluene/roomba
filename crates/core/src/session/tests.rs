//! On the network: against an API on this computer. When a click counts is tested with the state.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc};

use super::Change;
use super::change::run;
use crate::api::fake::{FakeApi, Respond};
use crate::auth::{MemoryStore, Tokens};
use crate::jobs::Ticket;
use crate::view::FailureReason;

const SIGN_IN: Ticket = Ticket(1);

async fn signed_in(answers: impl IntoIterator<Item = Respond>) -> (FakeApi, Arc<Tokens>) {
    let api = FakeApi::start(answers).await;
    let (inputs, _) = mpsc::channel(8);
    let store = Arc::new(MemoryStore::default());
    let tokens = Arc::new(Tokens::new(api.client(), store, inputs, None));
    tokens.hold_in(SIGN_IN, "first").await;
    (api, tokens)
}

fn operations(api: &FakeApi) -> Vec<String> {
    api.asked()
        .into_iter()
        .map(|asked| asked.operation)
        .collect()
}

#[tokio::test]
async fn a_failed_write_is_never_repeated_but_checked() {
    let words = "Wait a moment.";
    let refusal = json!({ "errors": [{
        "message": words, "extensions": { "code": "GATHERING_REFUSED" }
    }] });
    let refused = || Respond::With(refusal.clone());
    let runs = || Respond::With(json!({ "data": { "myRunningGathering": { "id": "g" } } }));
    let ended = || Respond::With(json!({ "data": { "myRunningGathering": null } }));
    let in_its_words = || {
        Err(FailureReason::Refused {
            text: words.to_owned(),
        })
    };
    let rows = [
        (refused(), ended(), Ok(())),
        (Respond::Nothing, ended(), Ok(())),
        (refused(), runs(), in_its_words()),
        (Respond::Nothing, runs(), Err(FailureReason::Unreachable)),
        (refused(), Respond::Nothing, in_its_words()),
        (
            Respond::Nothing,
            Respond::Nothing,
            Err(FailureReason::Unsure),
        ),
    ];
    for (write, check, expected) in rows {
        let (api, tokens) = signed_in([write, check]).await;
        let result = run(&api.client(), &tokens, SIGN_IN, Change::End).await;
        assert_eq!(result, expected);
        assert_eq!(operations(&api), ["StopGathering", "GetMyRunningGathering"]);
    }
}

#[tokio::test]
async fn only_a_start_that_was_to_keep_something_says_that_it_kept_nothing() {
    let rows = [
        (Change::Keep, false, Err(FailureReason::NothingKept)),
        (Change::Keep, true, Ok(())),
        (Change::Start, true, Ok(())),
    ];
    for (change, answer, expected) in rows {
        let page = json!({ "data": { "myGathering": {
            "runningId": null,
            "report": null,
            "accounts": [{ "entityId": "1", "name": "Wrenna", "included": true }]
        } } });
        let done = json!({ "data": { "startGathering": answer } });
        let (api, tokens) = signed_in([Respond::With(page), Respond::With(done)]).await;
        let result = run(&api.client(), &tokens, SIGN_IN, change).await;
        assert_eq!(result, expected);
    }
}

/// It would start a session for whoever signed in meanwhile.
#[tokio::test]
async fn a_start_from_before_a_sign_out_is_not_sent_as_another() {
    let page: Value = json!({ "data": { "myGathering": {
        "runningId": null,
        "report": null,
        "accounts": [{ "entityId": "1", "name": "Wrenna", "included": true }]
    } } });
    let allowed = Arc::new(Notify::new());
    let (api, tokens) = signed_in([Respond::Once(allowed.clone(), page)]).await;

    let (client, asking) = (api.client(), tokens.clone());
    let start = tokio::spawn(async move { run(&client, &asking, SIGN_IN, Change::Start).await });
    while api.asked().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    tokens.hold_in(Ticket(2), "another's").await;
    allowed.notify_one();

    assert!(start.await.unwrap().is_err());
    assert_eq!(operations(&api), ["GetMyGathering"]);
}
