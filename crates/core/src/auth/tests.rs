//! With an API on this computer, and the real clock: a session from before has no access token, so the first who asks
//! for one makes it renew.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use tokio::time::timeout;

use super::*;
use crate::api::fake::{Asked, FakeApi, Respond};

const SESSION: Ticket = Ticket(1);

struct Fixture {
    api: FakeApi,
    store: Arc<Store>,
    tokens: Arc<Tokens>,
    told: mpsc::Receiver<Input>,
}

/// Signed in before, with "refresh 1" in the store.
async fn signed_in(answers: impl IntoIterator<Item = Respond>) -> Fixture {
    let api = FakeApi::start(answers).await;
    let first = Secret::new("refresh 1".to_owned());
    let store = Arc::new(Store::default());
    store.kept.save(&first).unwrap();
    let (inputs, told) = mpsc::channel(8);
    let stored = Some((SESSION, first));
    let tokens = Arc::new(Tokens::new(api.client(), store.clone(), inputs, stored));
    store.renewals.set(tokens.renewals()).unwrap();
    Fixture {
        api,
        store,
        tokens,
        told,
    }
}

impl Fixture {
    fn stored(&self) -> Option<String> {
        let stored = self.store.load().unwrap();
        stored.map(|token| token.expose().to_owned())
    }

    fn told(&mut self) -> Auth {
        match self.told.try_recv() {
            Ok(Input::Answer(SESSION, Answer::Auth(auth))) => auth,
            _ => panic!("nothing was told of the session"),
        }
    }
}

#[derive(Default)]
struct Store {
    kept: MemoryStore,
    renewals: OnceLock<watch::Receiver<Option<Secret>>>,
    /// The new access token was out before the new pair was kept.
    too_late: AtomicBool,
}

impl TokenStore for Store {
    fn load(&self) -> Result<Option<Secret>, StoreError> {
        self.kept.load()
    }

    fn save(&self, token: &Secret) -> Result<(), StoreError> {
        let is_out = self.renewals.get().unwrap().has_changed().unwrap();
        self.too_late.store(is_out, Ordering::Relaxed);
        self.kept.save(token)
    }

    fn delete(&self) -> Result<(), StoreError> {
        self.kept.delete()
    }
}

/// An access token that lasts five minutes.
pub(super) fn access(name: &str) -> String {
    let exp = now_ms() / 1000 + 300;
    let payload = json!({ "sub": "1", "name": "Wrenna", "exp": exp }).to_string();
    format!("{name}.{}.", URL_SAFE_NO_PAD.encode(payload))
}

fn refreshed(access: &str, refresh: &str) -> Respond {
    Respond::With(json!({ "data": { "refreshAccessToken": {
        "success": true, "accessToken": access, "refreshToken": refresh, "error": null
    } } }))
}

fn refused() -> Respond {
    Respond::With(json!({ "data": { "refreshAccessToken": {
        "success": false, "accessToken": null, "refreshToken": null, "error": "Token has been revoked."
    } } }))
}

/// The question that renews the session with this token.
fn renewal(refresh: &str) -> Asked {
    Asked {
        operation: "RefreshAccessToken".to_owned(),
        variables: json!({ "refreshToken": refresh }),
        signed: false,
    }
}

/// The old entry has the site's own session, with all its rights. If the server can't be told, the next start tries again.
#[tokio::test]
async fn the_session_of_an_older_version_is_ended_and_only_then_forgotten() {
    let ended = Respond::With(json!({ "data": { "endSession": true } }));
    for (respond, is_kept) in [(Respond::Nothing, true), (ended, false)] {
        let api = FakeApi::start([respond]).await;
        let (inputs, mut told) = mpsc::channel(8);
        let store = Arc::new(MemoryStore::default());
        let tokens = Tokens::new(api.client(), store.clone(), inputs, None);
        let old = Arc::new(MemoryStore::default());
        old.save(&Secret::new("old".to_owned())).unwrap();

        // Without an answer it goes on trying.
        let _ = timeout(Duration::from_secs(1), tokens.end_old(old.clone())).await;
        assert_eq!(old.load().unwrap().is_some(), is_kept);
        let asked = api.asked();
        assert_eq!(asked[0].operation, "EndSession");
        assert_eq!(asked[0].variables, json!({ "refreshToken": "old" }));
        // Nobody is signed in with it.
        assert_eq!(asked.len(), 1);
        assert!(told.try_recv().is_err());
        assert!(store.load().unwrap().is_none());
    }
}

/// Should the program end in between, the next start must find a token that still works.
#[tokio::test]
async fn a_renewed_pair_is_stored_before_its_access_token_is_given_to_anyone() {
    let new = access("new");
    let mut this = signed_in([refreshed(&new, "refresh 2")]).await;

    let given = this.tokens.access(None).await.unwrap();

    assert_eq!(given.expose(), new);
    assert_eq!(this.stored().as_deref(), Some("refresh 2"));
    assert!(!this.store.too_late.load(Ordering::Relaxed));
    assert!(matches!(this.told(), Auth::SignedIn { saved: true, .. }));
}

/// The server ends a session whose refresh token comes back after its replacement was used.
#[tokio::test]
async fn two_who_need_a_new_token_at_once_cause_one_refresh() {
    let (new, newer) = (access("new"), access("newer"));
    let answers = [refreshed(&new, "refresh 2"), refreshed(&newer, "refresh 3")];
    let this = signed_in(answers).await;

    let given = tokio::join!(this.tokens.access(None), this.tokens.access(None));
    let new = Secret::new(new);
    assert_eq!(given, (Ok(new.clone()), Ok(new.clone())));
    assert_eq!(this.api.asked(), [renewal("refresh 1")]);

    // Both sent it, and the API took it from neither.
    let given = tokio::join!(
        this.tokens.access(Some(&new)),
        this.tokens.access(Some(&new))
    );
    let newer = Secret::new(newer);
    assert_eq!(given, (Ok(newer.clone()), Ok(newer)));
    let asked = [renewal("refresh 1"), renewal("refresh 2")];
    assert_eq!(this.api.asked(), asked);
}

/// An outage must sign nobody out, and a dead token must not be tried for ever.
#[tokio::test]
async fn only_a_refusal_ends_the_session_and_anything_else_is_tried_again() {
    let error = json!({ "errors": [{ "extensions": { "code": "INTERNAL" } }] });
    let answers = [Respond::Nothing, Respond::With(error), refused()];
    let mut this = signed_in(answers).await;

    for seconds in [5, 10] {
        // As after a sleep: whatever time it waits for.
        this.tokens.refresh_now().await;
        let Auth::Unreachable { retry_at } = this.told() else {
            panic!("the session is over");
        };
        let wait = retry_at - now_ms();
        assert!((seconds * 1000 - 1000..=seconds * 1000).contains(&wait));
        assert_eq!(this.stored().as_deref(), Some("refresh 1"));
        // Too early: it doesn't even ask.
        let given = this.tokens.access(None).await;
        assert_eq!(given, Err(Failure::Unreachable));
    }
    assert_eq!(
        this.api.asked(),
        [renewal("refresh 1"), renewal("refresh 1")]
    );

    this.tokens.refresh_now().await;
    assert!(matches!(this.told(), Auth::SignedOut { reason: Some(_) }));
    assert_eq!(this.stored(), None);
    this.tokens.refresh_now().await;
    assert_eq!(this.tokens.access(None).await, Err(Failure::NotAllowed));
    assert_eq!(this.api.asked().len(), 3);
}

/// The socket's task, one of those who ask, is stopped when the socket closes. The rest must still hear how it ended, or
/// the program goes on believing that it is signed in.
#[tokio::test]
async fn a_refusal_is_told_even_if_whoever_asked_is_gone() {
    let mut this = signed_in([refused()]).await;
    // Nobody can tell anything until there is room again.
    let room = this.tokens.inputs.clone();
    let room = room.reserve_many(room.max_capacity()).await.unwrap();

    let tokens = this.tokens.clone();
    let asking = tokio::spawn(async move { tokens.access(None).await });
    while this.stored().is_some() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    asking.abort();
    assert!(asking.await.unwrap_err().is_cancelled());
    drop(room);

    let told = timeout(Duration::from_secs(5), this.told.recv()).await;
    let Ok(Some(Input::Answer(SESSION, Answer::Auth(Auth::SignedOut { .. })))) = told else {
        panic!("nobody was told");
    };
}
