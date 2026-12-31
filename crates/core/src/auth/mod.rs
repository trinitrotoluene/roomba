//! The signed-in session: the only holder of its tokens, and the only one who renews them.

mod claims;
mod keys;
mod listener;
mod page;
mod request;
mod secret;
mod sign_in;
mod store;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::sync::{Mutex, mpsc, watch};

use crate::api::{Client, documents, types};
use crate::input::{Answer, Auth, Input};
use crate::jobs::{Failure, Ticket};
use crate::{cut, now_ms};

pub use page::SignInPage;
#[cfg(test)]
pub(crate) use page::test_page;
pub use secret::Secret;
pub use store::{MemoryStore, StoreError, TokenStore};

/// A token is renewed this long before it ends, so that no request leaves with one about to end.
const RENEW_BEFORE: i64 = 60_000;
/// The wait in seconds after each refresh in a row that got no answer. The last one repeats.
const RETRY_AFTER: [i64; 5] = [5, 10, 20, 40, 60];

/// Between tries to end the session that an older version left.
const END_OLD_EVERY: Duration = Duration::from_secs(10 * 60);

const SIGNED_OUT: &str = "You've been signed out. Sign in again.";
/// As the server says it. The player reads which account it is.
const BANNED: &str = "Your account has been banned.";
const BANNED_HERE: &str = "Your RumTerm account has been banned.";

pub(crate) struct Tokens {
    client: Arc<Client>,
    store: Arc<dyn TokenStore>,
    inputs: mpsc::Sender<Input>,
    // Held during a refresh, so that there is one at a time and the store is written in order.
    session: Mutex<Option<Session>>,
    access: watch::Sender<Option<Secret>>,
    /// The sign-ins that wait for the browser or for the server: more than one if the player cancels one and begins the
    /// next before the end of the first is heard. Never held during anything that takes time.
    under_way: std::sync::Mutex<Vec<sign_in::UnderWay>>,
}

struct Session {
    /// The ticket of the job that began the session. Everything we tell about the session carries it.
    ticket: Ticket,
    refresh: Secret,
    access: Option<Access>,
    /// Refreshes in a row without an answer.
    failures: usize,
    retry_at: i64,
}

struct Access {
    token: Secret,
    expires_at: i64,
}

impl Tokens {
    /// `stored` is the session of the last run: its refresh token, and a ticket for it.
    pub fn new(
        client: Arc<Client>,
        store: Arc<dyn TokenStore>,
        inputs: mpsc::Sender<Input>,
        stored: Option<(Ticket, Secret)>,
    ) -> Self {
        let session = stored.map(|(ticket, refresh)| Session {
            ticket,
            refresh,
            access: None,
            failures: 0,
            retry_at: 0,
        });
        Self {
            client,
            store,
            inputs,
            session: Mutex::new(session),
            access: watch::Sender::new(None),
            under_way: std::sync::Mutex::default(),
        }
    }

    /// Receives the access token each time it is renewed.
    pub fn renewals(&self) -> watch::Receiver<Option<Secret>> {
        self.access.subscribe()
    }

    /// A token to send, renewed first if it is about to end or is the one that was `rejected`.
    pub async fn access(self: &Arc<Self>, rejected: Option<&Secret>) -> Result<Secret, Failure> {
        self.access_in(None, rejected).await
    }

    /// The same, but with `sign_in` only of the session that began with that ticket.
    pub async fn access_in(
        self: &Arc<Self>,
        sign_in: Option<Ticket>,
        rejected: Option<&Secret>,
    ) -> Result<Secret, Failure> {
        // In a task of its own: whoever asks may be stopped, as the socket is when it closes. A renewal must then still
        // run to its end, or nobody would hear that the session was refused.
        let (this, rejected) = (self.clone(), rejected.cloned());
        let access =
            tokio::spawn(async move { this.held_or_renewed(sign_in, rejected.as_ref()).await });
        access.await.unwrap_or(Err(Failure::Unreachable))
    }

    async fn held_or_renewed(
        &self,
        sign_in: Option<Ticket>,
        rejected: Option<&Secret>,
    ) -> Result<Secret, Failure> {
        let mut current = self.session.lock().await;
        let Some(session) = current.as_mut() else {
            return Err(Failure::NotAllowed);
        };
        if sign_in.is_some_and(|ticket| ticket != session.ticket) {
            return Err(Failure::NotAllowed);
        }
        let now = now_ms();
        let usable = session
            .access
            .as_ref()
            .filter(|access| now < access.expires_at && rejected != Some(&access.token));
        let fresh = usable.is_some_and(|access| now < access.expires_at - RENEW_BEFORE);
        let usable = usable.map(|access| access.token.clone());
        if fresh || now < session.retry_at {
            return usable.ok_or(Failure::Unreachable);
        }
        match self.renew(&mut current).await {
            Err(Failure::Unreachable) => usable.ok_or(Failure::Unreachable),
            renewed => renewed,
        }
    }

    /// Renews the token even if it isn't time yet. The computer's clock was changed, so the times we keep mean nothing.
    pub async fn refresh_now(self: &Arc<Self>) {
        if let Some(session) = self.session.lock().await.as_mut() {
            session.retry_at = 0;
            if let Some(access) = &mut session.access {
                access.expires_at = access.expires_at.min(now_ms() + RENEW_BEFORE);
            }
        }
        let _ = self.access(None).await;
    }

    /// Holds this token, good for five minutes.
    #[cfg(test)]
    pub async fn hold(&self, token: &str) {
        self.hold_in(Ticket(1), token).await;
    }

    #[cfg(test)]
    pub async fn hold_in(&self, ticket: Ticket, token: &str) {
        let token = Secret::new(token.to_owned());
        *self.session.lock().await = Some(Session {
            ticket,
            refresh: Secret::new(String::new()),
            access: Some(Access {
                token: token.clone(),
                expires_at: now_ms() + 5 * RENEW_BEFORE,
            }),
            failures: 0,
            retry_at: 0,
        });
        self.access.send_replace(Some(token));
    }

    async fn renew(&self, current: &mut Option<Session>) -> Result<Secret, Failure> {
        let Some(session) = current.as_mut() else {
            return Err(Failure::NotAllowed);
        };
        let variables = json!({ "refreshToken": session.refresh.expose() });
        let answer = self
            .client
            .send::<types::RefreshData>(&documents::REFRESH, &variables, None)
            .await;
        let answer = match answer {
            Ok(types::RefreshData {
                answer: Some(answer),
            }) => answer,
            Ok(_) => return Err(self.unanswered(session).await),
            Err(Failure::OutOfDate) => return Err(Failure::OutOfDate),
            Err(_) => return Err(self.unanswered(session).await),
        };
        if !answer.success {
            let reason = match answer.error.as_deref() {
                Some(BANNED) => BANNED_HERE,
                _ => SIGNED_OUT,
            };
            let error = answer.error.as_deref().map(cut);
            tracing::warn!(error, "the session was refused: signed out");
            let ticket = session.ticket;
            *current = None;
            self.access.send_replace(None);
            self.forget_stored().await;
            let reason = Some(reason.to_owned());
            self.tell(ticket, Auth::SignedOut { reason }).await;
            return Err(Failure::NotAllowed);
        }
        let ticket = session.ticket;
        match self.adopt(ticket, answer.tokens).await {
            Some((adopted, token)) => {
                *current = Some(adopted);
                Ok(token)
            }
            None => Err(self.unanswered(session).await),
        }
    }

    async fn unanswered(&self, session: &mut Session) -> Failure {
        let last = RETRY_AFTER.len() - 1;
        let seconds = RETRY_AFTER.get(session.failures.min(last)).unwrap_or(&60);
        session.failures += 1;
        session.retry_at = now_ms() + seconds * 1000;
        tracing::info!(seconds, "could not renew the session: trying again later");
        let retry_at = session.retry_at;
        self.tell(session.ticket, Auth::Unreachable { retry_at })
            .await;
        Failure::Unreachable
    }

    /// Takes a new pair of tokens into use. It is stored first, so that the stored one still works if the program ends
    /// in between. Returns None if the answer holds no pair.
    async fn adopt(&self, ticket: Ticket, tokens: types::TokenPair) -> Option<(Session, Secret)> {
        let (access, refresh) = (tokens.access?, tokens.refresh?);
        let Some(claims) = claims::read(&access, now_ms()) else {
            tracing::warn!("got a token that can't be read");
            return None;
        };
        let saved = self.save(refresh.clone()).await;
        let session = Session {
            ticket,
            refresh,
            access: Some(Access {
                token: access.clone(),
                expires_at: claims.expires_at,
            }),
            failures: 0,
            retry_at: 0,
        };
        tracing::info!(
            seconds = (claims.expires_at - now_ms()) / 1000,
            saved,
            "the session has a new token"
        );
        self.access.send_replace(Some(access.clone()));
        let signed_in = Auth::SignedIn {
            account: claims.account,
            saved,
            refresh_at: Some(claims.expires_at - RENEW_BEFORE),
        };
        self.tell(ticket, signed_in).await;
        Some((session, access))
    }

    /// The player signed out, or cancelled the sign-in. This waits for what is under way, a sign-in or a refresh, or the
    /// pair that it brings would outlive the session.
    pub async fn end(&self, ticket: Ticket) {
        self.cancel(ticket).await;
        let mut current = self.session.lock().await;
        let Some(session) = current.take_if(|session| session.ticket == ticket) else {
            return;
        };
        self.access.send_replace(None);
        self.forget_stored().await;
        // The next sign-in needn't wait for this.
        drop(current);
        self.tell_end(&session.refresh).await;
    }

    /// Has the server end the session of this refresh token. Returns whether it has heard.
    async fn tell_end(&self, token: &Secret) -> bool {
        let variables = json!({ "refreshToken": token.expose() });
        let ended = self
            .client
            .send::<types::EndData>(&documents::END, &variables, None)
            .await;
        // It wouldn't take it the next time either.
        let told = matches!(ended, Ok(_) | Err(Failure::OutOfDate));
        tracing::info!(told, "signed out");
        told
    }

    /// Ends the session that a version before 0.9.5 left in `old`, and then forgets it. Nobody is signed in with it. Until
    /// the server has heard, it stays there and is tried again, also at the next start.
    pub async fn end_old(&self, old: Arc<dyn TokenStore>) {
        let store = old.clone();
        let token = match tokio::task::spawn_blocking(move || store.load()).await {
            Ok(Ok(Some(token))) => token,
            Ok(Err(error)) => {
                tracing::warn!(%error, "could not read the session of an older version");
                return;
            }
            _ => return,
        };
        tracing::info!("an older version left a session: ending it");
        while !self.tell_end(&token).await {
            tokio::time::sleep(END_OLD_EVERY).await;
        }
        if let Ok(Err(error)) = tokio::task::spawn_blocking(move || old.delete()).await {
            tracing::warn!(%error, "could not delete the session of an older version");
        }
    }

    async fn save(&self, token: Secret) -> bool {
        let store = self.store.clone();
        let save = move || {
            store.save(&token).inspect_err(|_| {
                // The old token is spent. Starting with it the next time would sign the player out.
                let _ = store.delete();
            })
        };
        match tokio::task::spawn_blocking(save).await {
            Ok(Ok(())) => true,
            Ok(Err(error)) => {
                tracing::warn!(%error, "could not store the session");
                false
            }
            Err(_) => false,
        }
    }

    async fn forget_stored(&self) {
        let store = self.store.clone();
        if let Ok(Err(error)) = tokio::task::spawn_blocking(move || store.delete()).await {
            tracing::warn!(%error, "could not delete the stored session");
        }
    }

    async fn tell(&self, ticket: Ticket, auth: Auth) {
        // This fails only when the program is ending.
        let _ = self
            .inputs
            .send(Input::Answer(ticket, Answer::Auth(auth)))
            .await;
    }
}
