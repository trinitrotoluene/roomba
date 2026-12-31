//! One sign-in, from the click to the session: the player approves it in the browser, which brings a code here. The secret
//! never leaves this file but to the server.

use std::sync::PoisonError;
use std::time::Duration;

use serde_json::json;
use tokio::sync::oneshot::{self, error::TryRecvError};
use tokio::sync::watch;
use tokio::time::{Instant, sleep};

use super::keys::{Challenge, new_secret};
use super::listener::Listener;
use super::{BANNED, BANNED_HERE, Secret, Tokens};
use crate::api::{documents, types};
use crate::cut;
use crate::input::Auth;
use crate::jobs::{Failure, Ticket};

const NOT_STARTED: &str = "The sign-in couldn't start. Try again.";
const NOT_APPROVED: &str = "You didn't approve it within 15 minutes.";
const FAILED: &str = "Sign-in failed. Try again.";
const UNREACHABLE: &str = "The sign-in service can't be reached. Try again.";
const OUTDATED: &str = "Update the overlay to sign in.";

/// What the server says when it refuses a sign-in, and how the player reads it: they have two sign-ins to tell apart, this one
/// and that of the browser. Settings shows no other words of the server's.
const REFUSALS: [(&str, &str); 3] = [
    (
        "This sign-in is no longer valid. Try again.",
        "This sign-in is no longer valid. Try again.",
    ),
    (
        "Your sign-in has ended. Sign in again.",
        "Your sign-in in the browser has ended. Try again.",
    ),
    (BANNED, BANNED_HERE),
];

/// The waits in seconds before each question for an answer that was lost.
const ASK_AGAIN_AFTER: [u64; 7] = [1, 2, 5, 10, 20, 20, 20];
/// Since the code was sent. The server gives the same pair again for two minutes, and one question can take 15 seconds.
const ASK_AGAIN_WITHIN: Duration = Duration::from_secs(100);
/// The waits in seconds before each try to end a session that nobody has.
const END_AFTER: [u64; 3] = [0, 5, 30];

/// A sign-in under way, for whoever ends it.
pub(super) struct UnderWay {
    ticket: Ticket,
    /// Dropping it cancels the sign-in.
    cancel: watch::Sender<()>,
    /// Closes once the sign-in is over, and has left no session that nobody has.
    over: oneshot::Receiver<()>,
}

/// The same, for whoever does it.
pub(crate) struct Attempt {
    ticket: Ticket,
    cancelled: watch::Receiver<()>,
    _over: oneshot::Sender<()>,
}

impl Attempt {
    /// Returns once it is cancelled.
    async fn cancelled(&mut self) {
        while self.cancelled.changed().await.is_ok() {}
    }
}

/// Why there is no session: for the player, or None if the player ended it.
type Ended = Option<&'static str>;

impl Tokens {
    /// Notes the sign-in at once, so that an end that comes right after finds it.
    pub fn begin(&self, ticket: Ticket) -> Attempt {
        let (cancel, cancelled) = watch::channel(());
        let (over, is_over) = oneshot::channel();
        let mut under_way = self
            .under_way
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // Those that are over by themselves. One that was cancelled stays for its own end, which waits for it.
        under_way.retain_mut(|it| it.over.try_recv() != Err(TryRecvError::Closed));
        under_way.push(UnderWay {
            ticket,
            cancel,
            over: is_over,
        });
        Attempt {
            ticket,
            cancelled,
            _over: over,
        }
    }

    /// Cancels the sign-in with that ticket, and returns once it is over. It may have become a session.
    pub(super) async fn cancel(&self, ticket: Ticket) {
        let under_way = self
            .under_way
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extract_if(.., |it| it.ticket == ticket)
            .next();
        if let Some(UnderWay { cancel, over, .. }) = under_way {
            drop(cancel);
            // It fails: nothing is ever sent.
            let _ = over.await;
        }
    }

    pub async fn sign_in(&self, mut attempt: Attempt) {
        if let Err(reason) = self.wait_and_exchange(&mut attempt).await {
            tracing::info!(reason, "nobody signed in");
            let reason = reason.map(str::to_owned);
            self.tell(attempt.ticket, Auth::SignedOut { reason }).await;
        }
    }

    async fn wait_and_exchange(&self, attempt: &mut Attempt) -> Result<(), Ended> {
        let secret = new_secret().map_err(|error| {
            tracing::error!(%error, "Windows gave no random bytes");
            NOT_STARTED
        })?;
        let listener = Listener::start(Challenge::of(&secret), self.client.site()).await;
        let listener = listener.map_err(|error| {
            tracing::error!(%error, "could not wait for the browser");
            NOT_STARTED
        })?;
        self.tell(attempt.ticket, Auth::Waits(listener.page()))
            .await;
        let approval = tokio::select! {
            approval = listener.approval() => approval.ok_or(NOT_APPROVED)?,
            () = attempt.cancelled() => return Err(None),
        };
        self.tell(attempt.ticket, Auth::Exchanging).await;
        let result = self.exchange(attempt, &approval.code, &secret).await;
        approval.end(result.is_ok()).await;
        result
    }

    /// Begins a session with the code. If it fails, or isn't wanted any more, no session stays behind.
    async fn exchange(
        &self,
        attempt: &mut Attempt,
        code: &Secret,
        secret: &Secret,
    ) -> Result<(), Ended> {
        let sent = Instant::now();
        let variables = json!({ "code": code.expose(), "secret": secret.expose() });
        let answer =
            self.client
                .send::<types::ExchangeData>(&documents::EXCHANGE, &variables, None);
        tokio::pin!(answer);
        let answer = tokio::select! {
            answer = &mut answer => answer,
            () = attempt.cancelled() => {
                // Not before the server is done with the code: it would find no session yet, and make one after that.
                let answer = answer.await;
                self.end_surely(secret, is_lost(&answer)).await;
                return Err(None);
            }
        };
        let tokens = match answer {
            Ok(types::ExchangeData {
                answer: Some(answer),
            }) => given(answer)?,
            Err(Failure::OutOfDate) => return Err(Some(OUTDATED)),
            _ => {
                let given = tokio::select! {
                    given = self.ask_again(secret, sent) => given,
                    () = attempt.cancelled() => Err(None),
                };
                if given.is_err() {
                    self.end_surely(secret, true).await;
                }
                given?
            }
        };
        let mut current = self.session.lock().await;
        if let Some((session, _)) = self.adopt(attempt.ticket, tokens).await {
            *current = Some(session);
            return Ok(());
        }
        drop(current);
        self.end_surely(secret, false).await;
        Err(Some(FAILED))
    }

    /// The answer was lost, and the session may be there. The secret is also its first refresh token: for a while it
    /// brings the same pair again.
    async fn ask_again(&self, secret: &Secret, sent: Instant) -> Result<types::TokenPair, Ended> {
        tracing::warn!("the answer to the sign-in was lost: asking for it again");
        let variables = json!({ "refreshToken": secret.expose() });
        for seconds in ASK_AGAIN_AFTER {
            sleep(Duration::from_secs(seconds)).await;
            if sent.elapsed() > ASK_AGAIN_WITHIN {
                break;
            }
            let answer = self
                .client
                .send::<types::RefreshData>(&documents::REFRESH, &variables, None)
                .await;
            if let Ok(types::RefreshData {
                answer: Some(answer),
            }) = answer
            {
                return given(answer);
            }
        }
        Err(Some(UNREACHABLE))
    }

    /// Ends the session that this token belongs to, if there is one. Nobody has it, so it is tried more than once. If the
    /// answer to the code was lost, the server may begin the session only after it has heard an end: then every try is made.
    async fn end_surely(&self, token: &Secret, was_lost: bool) {
        for seconds in END_AFTER {
            sleep(Duration::from_secs(seconds)).await;
            if self.tell_end(token).await && !was_lost {
                return;
            }
        }
    }
}

/// Whether nobody knows what the server did with the code.
fn is_lost(answer: &Result<types::ExchangeData, Failure>) -> bool {
    !matches!(
        answer,
        Ok(types::ExchangeData { answer: Some(_) }) | Err(Failure::OutOfDate)
    )
}

fn given(answer: types::AuthAnswer) -> Result<types::TokenPair, Ended> {
    if answer.success {
        return Ok(answer.tokens);
    }
    let error = answer.error.as_deref().unwrap_or_default();
    tracing::warn!(error = cut(error), "the server refused the sign-in");
    let known = REFUSALS.iter().find(|(theirs, _)| *theirs == error);
    Err(Some(known.map_or(FAILED, |(_, ours)| ours)))
}

#[cfg(test)]
#[path = "sign_in_tests.rs"]
mod tests;
