//! Against an API on this computer.

use tokio::sync::{Notify, mpsc};
use tokio::time::{advance, pause, resume};

use super::*;
use crate::api::fake::{FakeApi, Respond};
use crate::auth::MemoryStore;
use crate::input::Input;

const SIGN_IN: Ticket = Ticket(1);
const PLAYERS: &str = "SearchPlayers";
const ITEMS: &str = "GetMyOrders";

struct Fixture {
    api: FakeApi,
    reads: Arc<Reads>,
    /// What the engine would hear.
    told: mpsc::Receiver<Input>,
}

async fn signed_in(answers: impl IntoIterator<Item = Respond>) -> Fixture {
    let api = FakeApi::start(answers).await;
    let (inputs, told) = mpsc::channel(8);
    let store = Arc::new(MemoryStore::default());
    let tokens = Arc::new(Tokens::new(api.client(), store, inputs, None));
    tokens.hold_in(SIGN_IN, "first").await;
    let client = api.client();
    let reads = Reads::new(client, tokens);
    reads.allow(May::Read(SIGN_IN));
    Fixture {
        api,
        reads: Arc::new(reads),
        told,
    }
}

impl Fixture {
    async fn is_asked(&self, times: usize) {
        while self.api.asked().len() < times {
            sleep(Duration::from_millis(5)).await;
        }
    }
}

fn refusal(code: &str) -> Respond {
    Respond::With(json!({ "data": null, "errors": [{
        "message": "No.", "extensions": { "code": code }
    }] }))
}

#[tokio::test]
async fn a_read_sends_its_query_and_variables_as_the_player() {
    let data = json!({ "players": [{ "id": "1" }] });
    let this = signed_in([Respond::With(json!({ "data": data }))]).await;
    let variables = json!({ "search": "wren" });
    let answer = this.reads.read(PLAYERS, variables.clone()).await;
    assert_eq!(answer, Ok(data));
    let asked = this.api.asked();
    assert_eq!(asked.len(), 1);
    // Without a name for the operation, the fake API gives the query's text.
    let site = include_str!("../../../../contract/reads/SearchPlayers.graphql");
    assert_eq!(asked[0].operation, site);
    assert_eq!(asked[0].variables, variables);
    assert!(asked[0].signed);
}

/// Every text is one query: whoever writes the screens can change nothing by them.
#[test]
fn a_read_only_reads() {
    for (name, text) in READS {
        assert!(text.starts_with(&format!("query {name}")), "{name}");
        // No text in quotes, in which a word could hide or stand for something else.
        assert!(!text.contains(['"', '#']), "{name}");
        let words = text.split(|letter: char| !letter.is_ascii_alphanumeric());
        for word in words {
            assert!(!["mutation", "subscription"].contains(&word), "{name}");
        }
    }
}

#[tokio::test]
async fn what_the_program_does_not_have_or_is_too_large_is_never_sent() {
    let this = signed_in([]).await;
    let long = json!({ "search": "x".repeat(LARGEST_VARIABLES) });
    let refused = [
        ("StopGathering", json!({})),
        ("RefreshAccessToken", json!({})),
        ("mutation { stopGathering }", json!({})),
        ("", json!({})),
        (ITEMS, json!([])),
        (ITEMS, long),
    ];
    for (name, variables) in refused {
        let answer = this.reads.read(name, variables).await;
        assert_eq!(answer, Err(ReadFailure::Refused), "{name}");
    }
    assert!(this.api.asked().is_empty());
}

/// Our own polls stop only when the engine is told that this version is out of date.
#[tokio::test]
async fn a_refused_query_is_out_of_date_alone() {
    let mut this = signed_in([
        refusal("UNTRUSTED_DOCUMENT"),
        refusal("SOMETHING"),
        Respond::With(json!({ "data": { "items": [] } })),
    ])
    .await;
    let players = this.reads.read(PLAYERS, json!({ "search": "" })).await;
    assert_eq!(players, Err(ReadFailure::OutOfDate));
    let items = this.reads.read(ITEMS, json!({})).await;
    assert_eq!(items, Err(ReadFailure::Refused));
    let items = this.reads.read(ITEMS, Value::Null).await;
    assert_eq!(items, Ok(json!({ "items": [] })));
    assert!(this.told.try_recv().is_err());
}

#[tokio::test]
async fn signing_out_ends_what_runs() {
    let allowed = Arc::new(Notify::new());
    let data = json!({ "data": { "items": [] } });
    let this = signed_in([Respond::Once(allowed.clone(), data)]).await;
    let reads = this.reads.clone();
    let read = tokio::spawn(async move { reads.read(ITEMS, json!({})).await });
    this.is_asked(1).await;
    // Another sign-in follows before the read could notice: the answer still isn't for them.
    this.reads.allow(May::SignedOut);
    this.reads.allow(May::Read(Ticket(2)));
    allowed.notify_one();
    assert_eq!(read.await.unwrap(), Err(ReadFailure::SignedOut));

    this.reads.allow(May::SignedOut);
    let after = this.reads.read(ITEMS, json!({})).await;
    assert_eq!(after, Err(ReadFailure::SignedOut));
    assert_eq!(this.api.asked().len(), 1);
}

#[tokio::test]
async fn eight_run_at_once_and_120_begin_in_a_minute() {
    let answers = (0..121).map(|_| Respond::With(json!({ "data": { "items": [] } })));
    let Fixture { reads, .. } = signed_in(answers).await;
    let read = || reads.read(ITEMS, json!({}));
    let (a, b, c, d, more) = tokio::join!(read(), read(), read(), read(), async {
        tokio::join!(read(), read(), read(), read(), read())
    });
    let (e, f, g, h, ninth) = more;
    assert!([a, b, c, d, e, f, g, h].iter().all(Result::is_ok));
    assert_eq!(ninth, Err(ReadFailure::Busy));

    for _ in 8..120 {
        assert!(read().await.is_ok());
    }
    assert_eq!(read().await, Err(ReadFailure::Busy));
    pause();
    advance(MINUTE).await;
    resume();
    assert!(read().await.is_ok());
    let unanswered = reads.read(PLAYERS, json!({})).await;
    assert_eq!(unanswered, Err(ReadFailure::Unreachable));
}

/// The server takes up to 20 seconds to cost a plan.
#[test]
fn a_costing_outlasts_the_server_and_no_other_read_does() {
    assert_eq!(within("CraftPlan"), Duration::from_secs(25));
    assert_eq!(within("SearchPlayers"), Duration::from_secs(15));
}

#[tokio::test]
async fn an_answer_of_more_than_8_mb_is_refused() {
    let large = "x".repeat(8 * 1024 * 1024);
    let this = signed_in([Respond::With(json!({ "data": large }))]).await;
    let answer = this.reads.read(ITEMS, json!({})).await;
    assert_eq!(answer, Err(ReadFailure::Refused));
}
