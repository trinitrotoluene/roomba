//! From the click to the session, with a browser and an API on this computer.

use std::net::Ipv4Addr;
use std::sync::Arc;

use serde_json::Value;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::*;
use crate::api::fake::{FakeApi, Respond};
use crate::auth::tests::access;
use crate::auth::{MemoryStore, SignInPage, TokenStore as _};
use crate::input::{Answer, Input};

const TICKET: Ticket = Ticket(7);
const CODE: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJ-_01234";
const SOON: Duration = Duration::from_secs(5);

struct Fixture {
    api: FakeApi,
    store: Arc<MemoryStore>,
    tokens: Arc<Tokens>,
    told: mpsc::Receiver<Input>,
}

/// The player has clicked "Sign in".
async fn clicked(answers: impl IntoIterator<Item = Respond>) -> (Fixture, SignInPage) {
    let api = FakeApi::start(answers).await;
    let store = Arc::new(MemoryStore::default());
    let (inputs, told) = mpsc::channel(8);
    let tokens = Arc::new(Tokens::new(api.client(), store.clone(), inputs, None));
    let mut this = Fixture {
        api,
        store,
        tokens: tokens.clone(),
        told,
    };
    let attempt = tokens.begin(TICKET);
    tokio::spawn(async move { tokens.sign_in(attempt).await });
    let Some(Auth::Waits(page)) = this.told().await else {
        panic!("it doesn't wait");
    };
    (this, page)
}

impl Fixture {
    async fn told(&mut self) -> Option<Auth> {
        match timeout(SOON, self.told.recv()).await.unwrap()? {
            Input::Answer(TICKET, Answer::Auth(auth)) => Some(auth),
            _ => panic!("something else was told"),
        }
    }

    fn stored(&self) -> Option<String> {
        let stored = self.store.load().unwrap();
        stored.map(|token| token.expose().to_owned())
    }

    fn asked(&self) -> Vec<String> {
        let asked = self.api.asked().into_iter();
        asked.map(|it| it.operation).collect()
    }
}

/// The challenge and the port, as the site's page reads them.
fn parts(page: &SignInPage) -> (String, u16) {
    let address = page.address();
    let (_, parts) = address.split_once('#').unwrap();
    let (challenge, port) = parts.split_once('.').unwrap();
    (challenge.to_owned(), port.parse().unwrap())
}

/// The player clicks "Approve": the page sends the form. Returns the program's answer to the browser.
fn approve(this: &Fixture, page: &SignInPage) -> JoinHandle<String> {
    let (challenge, port) = parts(page);
    let origin = this.tokens.client.site().origin().ascii_serialization();
    tokio::spawn(async move {
        let mut browser = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
        let form = format!(
            "POST /{challenge} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {origin}\r\nContent-Length: 48\r\n\
             Content-Type: application/x-www-form-urlencoded\r\n\r\ncode={CODE}"
        );
        browser.write_all(form.as_bytes()).await.unwrap();
        let mut answer = String::new();
        browser.read_to_string(&mut answer).await.unwrap();
        answer
    })
}

fn pair(operation: &str) -> Value {
    json!({ "data": { operation: {
        "success": true, "accessToken": access("new"), "refreshToken": "refresh 1", "error": null
    } } })
}

fn ended() -> Respond {
    Respond::With(json!({ "data": { "endSession": true } }))
}

#[tokio::test]
async fn the_code_and_the_secret_of_the_challenge_give_the_session() {
    let (mut this, page) = clicked([Respond::With(pair("exchangeOverlayCode"))]).await;
    let browser = approve(&this, &page);

    assert!(matches!(this.told().await, Some(Auth::Exchanging)));
    let signed_in = this.told().await;
    assert!(matches!(
        signed_in,
        Some(Auth::SignedIn { saved: true, .. })
    ));
    assert!(browser.await.unwrap().contains("/overlay/sign-in/approved"));
    assert_eq!(this.stored().as_deref(), Some("refresh 1"));

    let asked = this.api.asked();
    let [asked] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert_eq!(asked.operation, "ExchangeOverlayCode");
    assert_eq!(asked.variables["code"], CODE);
    let secret = asked.variables["secret"].as_str().unwrap().to_owned();
    assert_eq!(Challenge::of(&Secret::new(secret)).as_str(), parts(&page).0);
}

/// Settings shows why, but players are told to trust it: whoever holds the site has no word of their own there.
#[tokio::test]
async fn a_refused_code_says_why_in_words_of_ours() {
    for (theirs, ours) in [
        (
            "This sign-in is no longer valid. Try again.",
            "This sign-in is no longer valid. Try again.",
        ),
        (
            "Your sign-in has ended. Sign in again.",
            "Your sign-in in the browser has ended. Try again.",
        ),
        ("Call this number", FAILED),
    ] {
        let answer = json!({ "success": false, "error": theirs });
        let answer = json!({ "data": { "exchangeOverlayCode": answer } });
        let (mut this, page) = clicked([Respond::With(answer)]).await;
        let browser = approve(&this, &page);

        assert!(matches!(this.told().await, Some(Auth::Exchanging)));
        let Some(Auth::SignedOut { reason }) = this.told().await else {
            panic!("signed in");
        };
        assert_eq!(reason.as_deref(), Some(ours));
        assert!(browser.await.unwrap().contains("/overlay/sign-in/failed"));
        assert_eq!(this.stored(), None);
    }
}

/// The session is there, and the code is spent: only the secret still brings its tokens.
#[tokio::test]
async fn a_lost_answer_is_asked_for_with_the_secret() {
    let again = Respond::With(pair("refreshAccessToken"));
    let (mut this, page) = clicked([Respond::Nothing, again]).await;
    let browser = approve(&this, &page);

    assert!(matches!(this.told().await, Some(Auth::Exchanging)));
    assert!(matches!(this.told().await, Some(Auth::SignedIn { .. })));
    assert!(browser.await.unwrap().contains("/overlay/sign-in/approved"));
    let asked = this.api.asked();
    assert_eq!(this.asked(), ["ExchangeOverlayCode", "RefreshAccessToken"]);
    assert_eq!(
        asked[0].variables["secret"],
        asked[1].variables["refreshToken"]
    );
}

/// The code may be on its way to the server, which then begins a session that nobody has.
#[tokio::test]
async fn a_cancel_during_the_exchange_leaves_no_session() {
    let allowed = Arc::new(Notify::new());
    let answer = Respond::Once(allowed.clone(), pair("exchangeOverlayCode"));
    let (mut this, page) = clicked([answer, ended()]).await;
    let browser = approve(&this, &page);
    assert!(matches!(this.told().await, Some(Auth::Exchanging)));
    while this.asked().is_empty() {
        sleep(Duration::from_millis(5)).await;
    }

    // The server has the code. An end that it hears before it has answered finds no session.
    let answered = async {
        sleep(Duration::from_millis(50)).await;
        assert_eq!(this.asked(), ["ExchangeOverlayCode"]);
        allowed.notify_one();
    };
    tokio::join!(this.tokens.end(TICKET), answered);

    assert_eq!(this.asked(), ["ExchangeOverlayCode", "EndSession"]);
    let asked = this.api.asked();
    assert_eq!(
        asked[0].variables["secret"],
        asked[1].variables["refreshToken"]
    );
    assert_eq!(this.stored(), None);
    assert!(browser.await.unwrap().contains("/overlay/sign-in/failed"));
    let told = this.told().await;
    assert!(matches!(told, Some(Auth::SignedOut { reason: None })));
}

/// Without an answer nobody knows whether there is a session, or whether one is still to come after an end was heard.
#[tokio::test]
async fn a_cancelled_exchange_without_an_answer_is_ended_more_than_once() {
    let answers = [Respond::Nothing, ended(), ended(), ended()];
    let (this, page) = clicked(answers).await;
    let browser = approve(&this, &page);
    while this.asked().is_empty() {
        sleep(Duration::from_millis(5)).await;
    }
    // The waits between the tries pass at once.
    tokio::time::pause();
    this.tokens.end(TICKET).await;
    let [first, ends @ ..] = &*this.asked() else {
        panic!("nothing was asked");
    };
    assert_eq!(first, "ExchangeOverlayCode");
    assert_eq!(ends, ["EndSession"; END_AFTER.len()]);
    assert!(browser.await.unwrap().contains("/overlay/sign-in/failed"));
}

/// The player cancels and clicks "Sign in" again at once: the new sign-in can begin before the end of the last is heard.
#[tokio::test]
async fn an_end_waits_for_its_own_sign_in_also_when_the_next_has_begun() {
    let allowed = Arc::new(Notify::new());
    let answer = Respond::Once(allowed.clone(), pair("exchangeOverlayCode"));
    let (this, page) = clicked([answer, ended()]).await;
    let _browser = approve(&this, &page);
    while this.asked().is_empty() {
        sleep(Duration::from_millis(5)).await;
    }

    let mut next = this.tokens.begin(Ticket(8));
    let answered = async {
        sleep(Duration::from_millis(50)).await;
        allowed.notify_one();
    };
    tokio::join!(this.tokens.end(TICKET), answered);

    assert_eq!(this.asked(), ["ExchangeOverlayCode", "EndSession"]);
    assert_eq!(this.stored(), None);
    let next_ended = timeout(Duration::from_millis(50), next.cancelled()).await;
    assert!(next_ended.is_err());
}

#[tokio::test]
async fn a_cancel_during_the_wait_closes_the_port() {
    let (this, page) = clicked([]).await;
    this.tokens.end(TICKET).await;
    let (_, port) = parts(&page);
    let browser = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await;
    assert!(browser.is_err());

    // The end may be heard before the task has begun.
    let attempt = this.tokens.begin(TICKET);
    let tokens = this.tokens.clone();
    let end = async { tokens.end(TICKET).await };
    let both = async { tokio::join!(end, tokens.sign_in(attempt)) };
    assert!(timeout(SOON, both).await.is_ok());
    assert!(this.asked().is_empty());
}
