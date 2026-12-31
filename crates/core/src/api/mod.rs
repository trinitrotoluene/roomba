//! GraphQL over HTTPS. Knows no session: whoever sends brings the token.

pub mod documents;
mod endpoints;
#[cfg(test)]
pub mod fake;
pub mod types;

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use reqwest::header::{CONTENT_TYPE, HeaderMap};
use reqwest::redirect;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use url::Url;

use crate::auth::Secret;
use crate::cut;
use crate::jobs::Failure;
use crate::plan::change::NotChanged;
use crate::reads::{self, ReadFailure};
use documents::Document;

pub use endpoints::Endpoints;

const TIMEOUT: Duration = Duration::from_secs(15);
const LARGEST: usize = 32 * 1024 * 1024;
/// The most that a screen's read may bring.
const LARGEST_READ: usize = 8 * 1024 * 1024;
const GATHERING_REFUSED: &str = "GATHERING_REFUSED";
/// What the server says when something broke in it. That isn't for the player, and what it did isn't known.
const BROKE: &str = "Unexpected Execution Error";
/// As much of a refusal as the player reads.
const REFUSAL: usize = 200;

pub(crate) struct Client {
    http: reqwest::Client,
    endpoints: Endpoints,
    /// How each operation went the last time: only a change is worth a line in the log.
    outcomes: Mutex<HashMap<String, String>>,
}

#[derive(Deserialize)]
struct Envelope<T> {
    data: Option<T>,
    #[serde(default)]
    errors: Option<Vec<GraphqlError>>,
}

#[derive(Deserialize)]
struct GraphqlError {
    #[serde(default)]
    message: String,
    #[serde(default)]
    extensions: Extensions,
}

#[derive(Default, Deserialize)]
struct Extensions {
    #[serde(default)]
    code: String,
}

/// How a request went wrong, for the log. Never holds an address or a body. What the server says of it is cut when it
/// is described.
enum Problem {
    Code {
        code: String,
        words: String,
    },
    /// With the server's words for the player.
    Refused(String),
    Status(u16),
    NotTheApi {
        status: u16,
        kind: String,
        blocked: Option<String>,
    },
    Transport(&'static str),
    TooLarge,
    NoData,
}

impl Client {
    pub fn new(endpoints: Endpoints) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .redirect(redirect::Policy::none())
            .user_agent(concat!("RumTermOverlay/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self {
            http,
            endpoints,
            outcomes: Mutex::default(),
        })
    }

    pub fn site(&self) -> &Url {
        &self.endpoints.site
    }

    pub async fn send<T: DeserializeOwned>(
        &self,
        document: &Document,
        variables: &Value,
        token: Option<&Secret>,
    ) -> Result<T, Failure> {
        let answer = self.post(document, variables, token).await;
        answer.map_err(|problem| problem.failure())
    }

    /// The same for a change to a craft plan, whose refusal the player reads.
    pub async fn change<T: DeserializeOwned>(
        &self,
        document: &Document,
        variables: &Value,
        token: &Secret,
    ) -> Result<T, NotChanged> {
        let answer = self.post(document, variables, Some(token)).await;
        answer.map_err(|problem| problem.not_changed())
    }

    async fn post<T: DeserializeOwned>(
        &self,
        document: &Document,
        variables: &Value,
        token: Option<&Secret>,
    ) -> Result<T, Problem> {
        let body = json!({
            "operationName": document.name,
            "query": document.text,
            "variables": variables,
        });
        let mut request = self.http.post(self.endpoints.graphql.clone()).json(&body);
        if let Some(token) = token {
            request = request.bearer_auth(token.expose());
        }
        let started = Instant::now();
        let answer = answer(request, LARGEST).await;
        self.log(document.name, started, answer.as_ref().err());
        answer
    }

    /// Sends a query that a screen brought.
    pub async fn read(
        &self,
        name: &str,
        text: &str,
        variables: &Value,
        token: &Secret,
    ) -> Result<Value, ReadFailure> {
        let body = json!({ "query": text, "variables": variables });
        let request = self.http.post(self.endpoints.graphql.clone()).json(&body);
        let request = request
            .timeout(reads::within(name))
            .bearer_auth(token.expose());
        let started = Instant::now();
        let answer = answer(request, LARGEST_READ).await;
        self.log(&format!("read {name}"), started, answer.as_ref().err());
        answer.map_err(|problem| problem.read_failure())
    }

    /// The icons' names and hashes.
    pub async fn icon_index(&self) -> Result<types::IconIndex, Failure> {
        let started = Instant::now();
        let index = async {
            let request = self.http.get(self.endpoints.icon_index.clone());
            let (status, headers, body) = fetch(request, LARGEST).await?;
            serde_json::from_slice(&body).map_err(|_| not_the_api(status, &headers))
        }
        .await;
        self.log("icon index", started, index.as_ref().err());
        index.map_err(|problem| problem.failure())
    }

    fn log(&self, name: &str, started: Instant, problem: Option<&Problem>) {
        let outcome = problem.map_or_else(|| "ok".to_owned(), Problem::describe);
        let mut outcomes = self.outcomes.lock().unwrap_or_else(PoisonError::into_inner);
        let millis = started.elapsed().as_millis();
        if outcomes.get(name) == Some(&outcome) {
            tracing::debug!(name, millis, outcome, "request");
        } else if problem.is_some() {
            tracing::warn!(name, millis, outcome, "request");
        } else {
            tracing::info!(name, millis, outcome, "request");
        }
        outcomes.insert(name.to_owned(), outcome);
    }
}

async fn answer<T: DeserializeOwned>(
    request: reqwest::RequestBuilder,
    largest: usize,
) -> Result<T, Problem> {
    let (status, headers, body) = fetch(request, largest).await?;
    // Errors come with other statuses too, and count before them.
    let envelope: Envelope<T> =
        serde_json::from_slice(&body).map_err(|_| not_the_api(status, &headers))?;
    if let Some(error) = envelope.errors.into_iter().flatten().next() {
        return Err(match error.extensions.code {
            code if code == GATHERING_REFUSED => Problem::Refused(error.message),
            code => Problem::Code {
                code,
                words: error.message,
            },
        });
    }
    if !(200..300).contains(&status) {
        return Err(Problem::Status(status));
    }
    envelope.data.ok_or(Problem::NoData)
}

async fn fetch(
    request: reqwest::RequestBuilder,
    largest: usize,
) -> Result<(u16, HeaderMap, Vec<u8>), Problem> {
    let mut response = request.send().await.map_err(transport)?;
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(transport)? {
        if body.len() + chunk.len() > largest {
            return Err(Problem::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok((status, headers, body))
}

// The error itself may name the address.
#[expect(clippy::needless_pass_by_value, reason = "for map_err")]
fn transport(error: reqwest::Error) -> Problem {
    Problem::Transport(if error.is_timeout() {
        "timeout"
    } else if error.is_connect() {
        "no connection"
    } else {
        "connection broke"
    })
}

fn not_the_api(status: u16, headers: &HeaderMap) -> Problem {
    let header = |name: &str| headers.get(name)?.to_str().ok().map(str::to_owned);
    Problem::NotTheApi {
        status,
        kind: header(CONTENT_TYPE.as_str()).unwrap_or_default(),
        blocked: header("cf-mitigated"),
    }
}

impl Problem {
    fn failure(&self) -> Failure {
        let code = match self {
            Self::Code { code, .. } => code,
            Self::Refused(words) => {
                return plain(words).map_or(Failure::NotKnown, Failure::Refused);
            }
            _ => return Failure::Unreachable,
        };
        match code.as_str() {
            "AUTH_NOT_AUTHENTICATED" | "AUTH_NOT_AUTHORIZED" => Failure::NotAllowed,
            "UNTRUSTED_DOCUMENT" => Failure::OutOfDate,
            _ => Failure::Unreachable,
        }
    }

    /// The same for a screen's read, where the server's "no" is about that read alone.
    fn read_failure(&self) -> ReadFailure {
        match self {
            Self::Code { code, .. } => match code.as_str() {
                "AUTH_NOT_AUTHENTICATED" => ReadFailure::SignedOut,
                "UNTRUSTED_DOCUMENT" => ReadFailure::OutOfDate,
                _ => ReadFailure::Refused,
            },
            Self::Refused(_) | Self::TooLarge => ReadFailure::Refused,
            Self::Status(_) | Self::NotTheApi { .. } | Self::Transport(_) | Self::NoData => {
                ReadFailure::Unreachable
            }
        }
    }

    fn not_changed(&self) -> NotChanged {
        match self {
            Self::Code { code, words } => match code.as_str() {
                "AUTH_NOT_AUTHENTICATED" | "AUTH_NOT_AUTHORIZED" => NotChanged::SignedOut,
                "UNTRUSTED_DOCUMENT" => NotChanged::OutOfDate,
                "PLAN_CHANGED" => NotChanged::ChangedMeanwhile,
                _ if words == BROKE => NotChanged::Unanswered,
                _ => plain(words).map_or(NotChanged::Unanswered, NotChanged::Refused),
            },
            Self::Refused(words) => {
                plain(words).map_or(NotChanged::Unanswered, NotChanged::Refused)
            }
            Self::Status(_)
            | Self::NotTheApi { .. }
            | Self::Transport(_)
            | Self::TooLarge
            | Self::NoData => NotChanged::Unanswered,
        }
    }

    fn describe(&self) -> String {
        match self {
            Self::Code { code, .. } if code.is_empty() => "an error without a code".to_owned(),
            Self::Code { code, .. } => cut(code),
            Self::Refused(_) => GATHERING_REFUSED.to_owned(),
            Self::Status(status) => format!("status {status}"),
            Self::NotTheApi {
                status,
                kind,
                blocked,
            } => {
                let kind = cut(kind);
                let blocked = cut(blocked.as_deref().unwrap_or("no"));
                format!("not the API's answer: status {status}, {kind}, blocked: {blocked}")
            }
            Self::Transport(what) => (*what).to_owned(),
            Self::TooLarge => "too large".to_owned(),
            Self::NoData => "no data".to_owned(),
        }
    }
}

/// One plain line of the server's words. None: it has none.
fn plain(words: &str) -> Option<String> {
    let plain: String = words
        .split(|letter: char| letter.is_control() || letter.is_whitespace())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(REFUSAL)
        .collect();
    (!plain.is_empty()).then_some(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_servers_text_is_cut_in_the_log() {
        let long = "x".repeat(1_000_000);
        let problems = [
            Problem::Code {
                code: long.clone(),
                words: long.clone(),
            },
            Problem::NotTheApi {
                status: 200,
                kind: long.clone(),
                blocked: Some(long),
            },
        ];
        for problem in problems {
            assert!(problem.describe().len() < 300);
        }
    }
}
