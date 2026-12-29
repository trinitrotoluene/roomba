//! Asks GitHub for the newest release, and brings its installer. Whoever answers is taken for an attacker: a page of ours
//! can't change where we ask, the installer must lie in our own releases, all of it comes by HTTPS, and it has a limit in
//! time and in size.

use std::time::Duration;

use reqwest::{StatusCode, redirect};
use semver::Version;
use serde::Deserialize;
use std::collections::HashMap;
use url::Url;

use super::{Release, Unreachable};
use crate::links::REPOSITORY;
use crate::view::UpdateFailure;

const LIST: &str = "latest.json";
/// As the release's list names what this program runs on.
const PLATFORM: &str = if cfg!(windows) {
    "windows-x86_64"
} else {
    "linux-x86_64"
};
/// GitHub sends us to where its files are.
const REDIRECTS: usize = 5;
/// Far longer than any of ours, as the player reads it.
const LONGEST_VERSION: usize = 40;

/// Where the releases are.
#[derive(Debug, Clone)]
pub struct Releases {
    latest: Url,
    /// Each release's files are below it, in a folder with the name of its tag.
    files: Url,
    /// A server on this computer, which has no TLS.
    is_local: bool,
    limits: Limits,
}

#[derive(Debug, Clone, Copy)]
struct Limits {
    look: Duration,
    download: Duration,
    /// Without a word from the server.
    silence: Duration,
    list: usize,
    installer: usize,
}

const LIMITS: Limits = Limits {
    look: Duration::from_secs(30),
    download: Duration::from_mins(10),
    silence: Duration::from_secs(30),
    list: 64 * 1024,
    installer: 50 * 1024 * 1024,
};

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
enum Problem {
    #[error("status {0}")]
    Status(u16),
    #[error("{0}")]
    Transport(&'static str),
    #[error("too large")]
    TooLarge,
    #[error("not a list of ours")]
    NotAList,
    #[error("an installer that isn't in our releases")]
    Elsewhere,
}

#[derive(Deserialize)]
struct List {
    version: String,
    #[serde(default)]
    important: bool,
    platforms: HashMap<String, File>,
}

#[derive(Deserialize)]
struct File {
    url: String,
    signature: String,
}

impl Releases {
    pub fn new() -> Result<Self, url::ParseError> {
        #[cfg(debug_assertions)]
        if let Ok(address) = std::env::var("RUMTERM_UPDATES_URL") {
            return Self::local(&address);
        }
        Ok(Self {
            latest: Url::parse(&format!("{REPOSITORY}/releases/latest/download/{LIST}"))?,
            files: Url::parse(&format!("{REPOSITORY}/releases/download/"))?,
            is_local: false,
            limits: LIMITS,
        })
    }

    /// For development, laid out as GitHub's. A release doesn't know of it.
    #[cfg(debug_assertions)]
    pub fn local(address: &str) -> Result<Self, url::ParseError> {
        let base = Url::parse(address)?;
        if base.scheme() != "http" || base.host_str() != Some("localhost") {
            return Err(url::ParseError::InvalidDomainCharacter);
        }
        Ok(Self {
            latest: base.join(&format!("/releases/latest/download/{LIST}"))?,
            files: base.join("/releases/download/")?,
            is_local: true,
            limits: LIMITS,
        })
    }

    fn list_of(&self, version: Option<&Version>) -> Option<Url> {
        match version {
            Some(version) => self.files.join(&format!("v{version}/{LIST}")).ok(),
            None => Some(self.latest.clone()),
        }
    }
}

pub struct Fetcher {
    http: reqwest::Client,
    releases: Releases,
}

impl Fetcher {
    pub fn new(releases: Releases) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            .https_only(!releases.is_local)
            .redirect(redirect::Policy::limited(REDIRECTS))
            .read_timeout(releases.limits.silence)
            // Which version a player has is nobody's business.
            .user_agent("RumTermOverlay")
            .build()?;
        Ok(Self { http, releases })
    }

    /// The newest release, or this one. None: there is none.
    pub async fn look(&self, version: Option<&Version>) -> Result<Option<Release>, Unreachable> {
        let release = self.list(version).await;
        match &release {
            Ok(Some(release)) => tracing::info!(version = %release.version, "the newest release"),
            Ok(None) => tracing::info!("there is no release"),
            Err(problem) => tracing::warn!(%problem, "could not look for a new version"),
        }
        release.map_err(|_| Unreachable)
    }

    async fn list(&self, version: Option<&Version>) -> Result<Option<Release>, Problem> {
        let limits = self.releases.limits;
        let address = self.releases.list_of(version).ok_or(Problem::NotAList)?;
        let list = match self.get(address, limits.look, limits.list, |_| {}).await {
            Err(Problem::Status(status)) if status == StatusCode::NOT_FOUND => return Ok(None),
            list => list?,
        };
        let mut list: List = serde_json::from_slice(&list).map_err(|_| Problem::NotAList)?;
        let file = list.platforms.remove(PLATFORM).ok_or(Problem::NotAList)?;
        let version = Version::parse(&list.version)
            .ok()
            .filter(|_| list.version.len() <= LONGEST_VERSION)
            .ok_or(Problem::NotAList)?;
        // This also takes out any `..`.
        let address = Url::parse(&file.url).map_err(|_| Problem::NotAList)?;
        // Whoever changed the list learns no player's address by it.
        if !address.as_str().starts_with(self.releases.files.as_str()) {
            return Err(Problem::Elsewhere);
        }
        Ok(Some(Release {
            version,
            address,
            signature: file.signature,
            important: list.important,
        }))
    }

    /// Nobody has checked yet whose it is.
    pub async fn download(
        &self,
        release: &Release,
        on_percent: impl FnMut(u8),
    ) -> Result<Vec<u8>, UpdateFailure> {
        let limits = self.releases.limits;
        let address = release.address.clone();
        self.get(address, limits.download, limits.installer, on_percent)
            .await
            .map_err(|problem| {
                tracing::warn!(%problem, "could not download the update");
                UpdateFailure::NotDownloaded
            })
    }

    async fn get(
        &self,
        address: Url,
        within: Duration,
        largest: usize,
        mut on_percent: impl FnMut(u8),
    ) -> Result<Vec<u8>, Problem> {
        let request = self.http.get(address).timeout(within);
        let mut response = request.send().await.map_err(transport)?;
        if !response.status().is_success() {
            return Err(Problem::Status(response.status().as_u16()));
        }
        let length = response.content_length();
        if length.is_some_and(|length| length > largest as u64) {
            return Err(Problem::TooLarge);
        }
        let mut body = Vec::new();
        let mut last = 0;
        while let Some(chunk) = response.chunk().await.map_err(transport)? {
            // The length it gave needn't be true.
            if body.len() + chunk.len() > largest {
                return Err(Problem::TooLarge);
            }
            body.extend_from_slice(&chunk);
            let percent = length.map_or(0, |all| 100 * body.len() as u64 / all.max(1));
            let percent = u8::try_from(percent).unwrap_or(100).min(100);
            if percent > last {
                last = percent;
                on_percent(percent);
            }
        }
        Ok(body)
    }
}

// The error itself may name the address, which GitHub fills with passes of its own.
#[expect(clippy::needless_pass_by_value, reason = "for map_err")]
fn transport(error: reqwest::Error) -> Problem {
    Problem::Transport(if error.is_timeout() {
        "timeout"
    } else if error.is_redirect() {
        "sent elsewhere too often"
    } else if error.is_connect() {
        "no connection"
    } else if error.is_builder() {
        "not by HTTPS"
    } else {
        "connection broke"
    })
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    /// A server that gives this answer, over and over, and with `drip` never comes to its end.
    async fn server(head: String, body: Vec<u8>, drip: bool) -> Releases {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let (head, body) = (head.clone(), body.clone());
                tokio::spawn(async move {
                    let _ = stream.read(&mut [0; 4096]).await;
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(&body).await;
                    while drip && stream.write_all(b" ").await.is_ok() {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                });
            }
        });
        let mut releases = Releases::local(&format!("http://localhost:{port}")).unwrap();
        releases.limits = Limits {
            look: Duration::from_millis(300),
            download: Duration::from_millis(300),
            silence: Duration::from_millis(200),
            list: 2_000,
            installer: 1_000,
        };
        releases
    }

    async fn answers(status: &str, body: &[u8]) -> Fetcher {
        let mut head = format!("HTTP/1.1 {status}\r\nconnection: close\r\n");
        write!(head, "content-length: {}\r\n\r\n", body.len()).unwrap();
        Fetcher::new(server(head, body.to_vec(), false).await).unwrap()
    }

    fn list(url: &str) -> Vec<u8> {
        format!(
            r#"{{ "version": "9.0.0", "important": true, "notes": "Free coins",
                "platforms": {{ "{PLATFORM}": {{ "url": "{url}", "signature": "made up" }} }} }}"#
        )
        .into_bytes()
    }

    #[tokio::test]
    async fn no_release_yet_is_no_failure_and_any_other_bad_answer_is_one() {
        let look = async |status, body: &[u8]| answers(status, body).await.list(None).await;
        assert_eq!(look("404 Not Found", b"Not Found").await, Ok(None));
        assert_eq!(look("503 Busy", b"").await, Err(Problem::Status(503)));
        for body in ["", "<html>", r#"{ "version": "latest", "platforms": {} }"#] {
            let answer = look("200 OK", body.as_bytes()).await;
            assert_eq!(answer, Err(Problem::NotAList), "{body}");
        }
    }

    #[tokio::test]
    async fn an_installer_that_is_not_in_our_releases_is_not_asked_for() {
        for url in [
            "https://github.com/someone/else/releases/download/v9.0.0/x.exe",
            "http://localhost:1/x.exe",
            "file:///C:/Windows/System32/calc.exe",
        ] {
            let fetcher = answers("200 OK", &list(url)).await;
            assert_eq!(fetcher.list(None).await, Err(Problem::Elsewhere), "{url}");
        }
        let releases = Releases::new().unwrap();
        let ours = "https://github.com/trinitrotoluene/roomba/releases/download/";
        assert_eq!(releases.files.as_str(), ours);
        let out = Url::parse(&format!("{ours}../%2e%2e/x.exe")).unwrap();
        assert!(!out.as_str().starts_with(ours), "{out}");
    }

    /// The address of a download may still send us elsewhere, and that by HTTPS alone.
    #[tokio::test]
    async fn nothing_is_asked_without_tls() {
        let mut releases = server(String::new(), Vec::new(), false).await;
        releases.is_local = false;
        let answer = Fetcher::new(releases).unwrap().list(None).await;
        assert_eq!(answer, Err(Problem::Transport("not by HTTPS")));
        assert!(Releases::local("http://example.com").is_err());
    }

    #[tokio::test]
    async fn too_large_or_too_slow_is_given_up() {
        let release = |fetcher: &Fetcher| Release {
            version: Version::new(9, 0, 0),
            address: fetcher.releases.files.clone(),
            signature: String::new(),
            important: false,
        };
        let get = async |fetcher: Fetcher| {
            let address = release(&fetcher).address;
            let limits = fetcher.releases.limits;
            fetcher
                .get(address, limits.download, limits.installer, |_| {})
                .await
        };
        assert_eq!(
            get(answers("200 OK", &[1; 1_000]).await)
                .await
                .unwrap()
                .len(),
            1_000
        );
        let declared = get(answers("200 OK", &[1; 1_001]).await).await;
        assert_eq!(declared, Err(Problem::TooLarge));

        let endless = || "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n".to_owned();
        let undeclared = server(endless(), vec![1; 5_000], true).await;
        let undeclared = get(Fetcher::new(undeclared).unwrap()).await;
        assert_eq!(undeclared, Err(Problem::TooLarge));
        let slow = server(endless(), Vec::new(), true).await;
        let slow = get(Fetcher::new(slow).unwrap()).await;
        assert_eq!(slow, Err(Problem::Transport("timeout")));
        let silent = server(String::new(), Vec::new(), false).await;
        assert!(Fetcher::new(silent).unwrap().look(None).await.is_err());
    }
}
