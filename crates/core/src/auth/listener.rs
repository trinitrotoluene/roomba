//! Waits on this computer for the browser to bring the code of a sign-in. It takes bytes from anyone who can reach the port,
//! and gives out nothing but a code of the right form. It is there only while a sign-in waits: dropping it closes the port
//! and every connection. No other file opens a port.

use std::collections::VecDeque;
use std::io;
use std::net::Ipv4Addr;
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{AbortHandle, JoinSet, yield_now};
use tokio::time::{Instant, sleep, sleep_until, timeout};
use url::Url;

use super::Secret;
use super::keys::Challenge;
use super::page::{SignInPage, end_of};
use super::request::{Expected, Reading, read};

/// How long a player has: also to sign in on the site first.
const WAIT: Duration = Duration::from_secs(15 * 60);
/// For a whole request, and for an answer. The browser is on this computer.
const PATIENCE: Duration = Duration::from_secs(5);
/// Connections at a time. A page can open many that say nothing, so one more ends the oldest: the browser that has
/// something to say is always heard.
const CONNECTIONS: usize = 32;
/// After a failure to accept, which may come again at once.
const PAUSE: Duration = Duration::from_millis(50);

const REFUSED: &str = "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";

pub struct Listener {
    socket: TcpListener,
    expected: Expected,
    site: Url,
    until: Instant,
    readers: JoinSet<Option<Approval>>,
    oldest_first: VecDeque<AbortHandle>,
}

/// A code, and the browser that still waits for an answer.
pub struct Approval {
    pub code: Secret,
    browser: TcpStream,
    site: Url,
}

impl Listener {
    /// Hears only the pages of `site`.
    pub async fn start(challenge: Challenge, site: &Url) -> io::Result<Self> {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = socket.local_addr()?.port();
        Ok(Self {
            socket,
            expected: Expected {
                challenge,
                port,
                origin: site.origin().ascii_serialization(),
            },
            site: site.clone(),
            until: Instant::now() + WAIT,
            readers: JoinSet::new(),
            oldest_first: VecDeque::new(),
        })
    }

    pub fn page(&self) -> SignInPage {
        let Expected {
            challenge, port, ..
        } = &self.expected;
        SignInPage::new(&self.site, challenge.clone(), *port)
    }

    /// The first code that comes, or None when the time is over. A request that isn't right changes nothing. After this
    /// nobody is heard any more.
    pub async fn approval(mut self) -> Option<Approval> {
        loop {
            tokio::select! {
                // The time first: after a sleep a request may be there as well, too late.
                biased;
                () = sleep_until(self.until) => return None,
                Some(read) = self.readers.join_next() => {
                    if let Ok(Some(approval)) = read {
                        return Some(approval);
                    }
                }
                accepted = self.socket.accept() => match accepted {
                    Ok((browser, _)) => {
                        self.hear(browser);
                        // It is read now: in a burst, the ones behind it would end it unread, as the oldest.
                        yield_now().await;
                    }
                    Err(error) => {
                        tracing::debug!(%error, "could not accept a connection");
                        sleep(PAUSE).await;
                    }
                },
            }
        }
    }

    fn hear(&mut self, browser: TcpStream) {
        self.oldest_first.retain(|reader| !reader.is_finished());
        if self.oldest_first.len() >= CONNECTIONS
            && let Some(oldest) = self.oldest_first.pop_front()
        {
            oldest.abort();
        }
        let (expected, site) = (self.expected.clone(), self.site.clone());
        let reader = self.readers.spawn(async move {
            let heard = timeout(PATIENCE, code_from(browser, &expected)).await;
            let (code, browser) = heard.ok().flatten()?;
            Some(Approval {
                code,
                browser,
                site,
            })
        });
        self.oldest_first.push_back(reader);
    }
}

/// Returns None after a refusal, or if the connection ends first.
async fn code_from(mut browser: TcpStream, expected: &Expected) -> Option<(Secret, TcpStream)> {
    let mut bytes = Vec::new();
    loop {
        // It stops at the first bytes past the limit of `read`.
        let mut more = [0; 2048];
        let count = browser
            .read(&mut more)
            .await
            .ok()
            .filter(|count| *count > 0)?;
        bytes.extend_from_slice(more.get(..count)?);
        match read(&bytes, expected) {
            Reading::More => {}
            Reading::Code(code) => return Some((code, browser)),
            Reading::Refused(reason) => {
                tracing::debug!(reason, "refused a request");
                answer(browser, REFUSED).await;
                return None;
            }
        }
    }
}

impl Approval {
    /// Sends the browser to the page of the site that says how it went.
    pub async fn end(self, signed_in: bool) {
        // 303, so that the browser asks for the page with a GET and doesn't send the form on.
        let redirect = format!(
            "HTTP/1.1 303 See Other\r\nLocation: {}\r\nContent-Length: 0\r\nCache-Control: no-store\r\n\
             Connection: close\r\n\r\n",
            end_of(&self.site, signed_in)
        );
        answer(self.browser, &redirect).await;
    }
}

async fn answer(mut browser: TcpStream, text: &str) {
    let sent = async {
        browser.write_all(text.as_bytes()).await?;
        browser.shutdown().await
    };
    // A browser that has gone misses nothing.
    let _ = timeout(PATIENCE, sent).await;
}

#[cfg(test)]
#[path = "listener_tests.rs"]
mod tests;
