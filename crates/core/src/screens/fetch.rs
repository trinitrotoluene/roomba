//! Asks the site for its newest screens. One address, built in, by HTTPS, without going where an answer sends us. The
//! request says nothing of the player: no token, no cookie, and nothing the site gave us before.

use std::time::Duration;

use reqwest::redirect;
use url::Url;

use super::{CONTRACT, Manifest, Pack, Problem};

/// Below it, a folder for each contract.
const SITE: &str = "https://rumbagh.app/overlay-screens/";
const MANIFEST: &str = "manifest.json";

/// Where the screens are.
#[derive(Debug, Clone)]
pub struct Site {
    folder: Url,
    /// A server on this computer, which has no TLS.
    is_local: bool,
    limits: Limits,
}

#[derive(Debug, Clone, Copy)]
struct Limits {
    manifest: usize,
    /// For each file.
    within: Duration,
    /// Without a word from the server.
    silence: Duration,
}

const LIMITS: Limits = Limits {
    manifest: 4 * 1024,
    within: Duration::from_mins(2),
    silence: Duration::from_secs(20),
};

impl Site {
    pub fn new() -> Result<Self, url::ParseError> {
        #[cfg(debug_assertions)]
        if let Ok(address) = std::env::var("RUMTERM_SCREENS_URL") {
            return Self::local(&address);
        }
        Ok(Self {
            folder: Url::parse(&format!("{SITE}{CONTRACT}/"))?,
            is_local: false,
            limits: LIMITS,
        })
    }

    /// For development, laid out as the site. A release doesn't know of it.
    #[cfg(debug_assertions)]
    pub fn local(address: &str) -> Result<Self, url::ParseError> {
        let base = Url::parse(address)?;
        if base.scheme() != "http" || base.host_str() != Some("localhost") {
            return Err(url::ParseError::InvalidDomainCharacter);
        }
        Ok(Self {
            folder: base.join(&format!("/overlay-screens/{CONTRACT}/"))?,
            is_local: true,
            limits: LIMITS,
        })
    }
}

/// What a look brought.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    New(Pack),
    /// Nothing that we don't know.
    Known,
    /// The site has screens for a newer program alone.
    ForNewer,
}

pub struct Fetcher {
    http: reqwest::Client,
    site: Site,
}

impl Fetcher {
    pub fn new(site: Site) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            .https_only(!site.is_local)
            .redirect(redirect::Policy::none())
            .read_timeout(site.limits.silence)
            .timeout(site.limits.within)
            // Which version a player has is nobody's business.
            .user_agent("RumTermOverlay")
            .build()?;
        Ok(Self { http, site })
    }

    /// Brings the newest pack whole, unless its id is known. The manifest is under 1 KB, so it is asked for each time: a
    /// mark of the site's to ask by would tell it who asks.
    pub async fn look(&self, is_known: impl Fn(&str) -> bool) -> Result<Found, Problem> {
        let manifest = self.get(MANIFEST, self.site.limits.manifest).await?;
        let read = Manifest::parse(&manifest)?;
        if read.contract > CONTRACT {
            return Ok(Found::ForNewer);
        }
        let mut files = Vec::new();
        if read.contract == CONTRACT {
            if is_known(&read.id()?) {
                return Ok(Found::Known);
            }
            for (name, file) in read.files()? {
                // By its hash alone: no name of the site's is part of an address.
                let kind = name.rsplit('.').next().unwrap_or_default();
                let address = format!("{}.{kind}", file.sha256);
                files.push((name, self.get(&address, file.size).await?));
            }
        }
        Pack::new(&manifest, |name| {
            let found = files.iter_mut().find(|(known, _)| *known == name);
            found.map(|(_, bytes)| std::mem::take(bytes))
        })
        .map(Found::New)
    }

    async fn get(&self, name: &str, largest: usize) -> Result<Vec<u8>, Problem> {
        let address = self.site.folder.join(name);
        let address = address.map_err(|_| Problem::NotAManifest)?;
        let mut response = self.http.get(address).send().await.map_err(transport)?;
        // A redirect is one of these.
        if response.status() != reqwest::StatusCode::OK {
            return Err(Problem::Status(response.status().as_u16()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(transport)? {
            if body.len() + chunk.len() > largest {
                return Err(Problem::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }
}

#[expect(clippy::needless_pass_by_value, reason = "for map_err")]
fn transport(error: reqwest::Error) -> Problem {
    Problem::Transport(if error.is_timeout() {
        "timeout"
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
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::super::tests::{made, pack};
    use super::*;

    const SCRIPT: &str = "export {}";

    struct Served {
        fetcher: Fetcher,
        /// The requests, whole.
        asked: Arc<Mutex<Vec<String>>>,
    }

    /// A server with these answers by path, each a head and a body. The end of the body it names may never come.
    async fn serve(answers: BTreeMap<String, (String, Vec<u8>)>) -> Served {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let list = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut one = [0; 1];
                    if stream.read_exact(&mut one).await.is_err() {
                        break;
                    }
                    request.extend(one);
                }
                let request = String::from_utf8(request).unwrap();
                let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
                list.lock().unwrap().push(request);
                // As the site does for what it doesn't have: a page, and no word of it.
                let page = ("200 OK".to_owned(), b"<!doctype html>".to_vec());
                let (head, body) = answers.get(&path).unwrap_or(&page);
                let head = format!("HTTP/1.1 {head}\r\nconnection: close\r\n");
                let length = body.len();
                let length = if head.contains("content-length") {
                    String::new()
                } else {
                    format!("content-length: {length}\r\n")
                };
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(format!("{length}\r\n").as_bytes()).await;
                let _ = stream.write_all(body).await;
            }
        });
        let mut site = Site::local(&format!("http://localhost:{port}")).unwrap();
        site.limits.silence = Duration::from_millis(300);
        Served {
            fetcher: Fetcher::new(site).unwrap(),
            asked,
        }
    }

    /// The answers of a site with this pack.
    fn site() -> BTreeMap<String, (String, Vec<u8>)> {
        let (manifest, files) = made(SCRIPT);
        let mut answers = BTreeMap::new();
        for (name, body) in files {
            let sha256 = manifest["files"][&name]["sha256"].as_str().unwrap();
            let kind = name.rsplit('.').next().unwrap();
            answers.insert(at(&format!("{sha256}.{kind}")), ("200 OK".to_owned(), body));
        }
        let manifest = manifest.to_string().into_bytes();
        answers.insert(at(MANIFEST), ("200 OK".to_owned(), manifest));
        answers
    }

    fn at(name: &str) -> String {
        format!("/overlay-screens/{CONTRACT}/{name}")
    }

    /// What comes of a site whose script, or manifest, is this.
    async fn with(name: &str, head: &str, body: &[u8]) -> Result<Found, Problem> {
        let mut answers = site();
        let path = answers
            .keys()
            .find(|path| path.ends_with(name))
            .unwrap()
            .clone();
        answers.insert(path, (head.to_owned(), body.to_vec()));
        serve(answers).await.fetcher.look(|_| false).await
    }

    #[tokio::test]
    async fn the_request_tells_nothing_of_the_player_and_a_known_pack_is_not_fetched_again() {
        let served = serve(site()).await;
        assert_eq!(
            served.fetcher.look(|_| false).await,
            Ok(Found::New(pack(SCRIPT)))
        );
        assert_eq!(
            served.fetcher.look(|id| id == pack(SCRIPT).id).await,
            Ok(Found::Known)
        );
        let asked = served.asked.lock().unwrap();
        assert_eq!(asked.len(), 6);
        for request in &*asked {
            let mut names: Vec<_> = request
                .lines()
                .skip(1)
                .filter_map(|line| line.split_once(':'))
                .map(|(name, _)| name.to_lowercase())
                .collect();
            names.sort();
            assert_eq!(names, ["accept", "accept-encoding", "host", "user-agent"]);
            assert!(request.contains("RumTermOverlay\r\n"), "{request}");
        }
    }

    #[tokio::test]
    async fn a_broken_or_hostile_answer_brings_nothing() {
        let page = b"<!doctype html>";
        assert_eq!(
            with(MANIFEST, "200 OK", page).await,
            Err(Problem::NotAManifest)
        );
        assert_eq!(with(".js", "200 OK", page).await, Err(Problem::NotWhole));
        assert_eq!(
            with(".js", "404 Not Found", b"").await,
            Err(Problem::Status(404))
        );
        let large = vec![b' '; LIMITS.manifest + 1];
        assert_eq!(
            with(MANIFEST, "200 OK", &large).await,
            Err(Problem::TooLarge)
        );
        // Larger than its manifest says, however large that is.
        assert_eq!(
            with(".css", "200 OK", &[b' '; 1000]).await,
            Err(Problem::TooLarge)
        );
        // The connection ends halfway.
        let half = with(".js", "200 OK\r\ncontent-length: 27", b"export {}").await;
        assert_eq!(half, Err(Problem::Transport("connection broke")));
        let newer = format!(r#"{{ "contract": {} }}"#, CONTRACT + 1);
        assert_eq!(
            with(MANIFEST, "200 OK", newer.as_bytes()).await,
            Ok(Found::ForNewer)
        );
        let older = with(MANIFEST, "200 OK", br#"{ "contract": 0 }"#).await;
        assert_eq!(older, Err(Problem::OtherContract));
    }

    #[tokio::test]
    async fn it_goes_nowhere_else_and_only_by_https() {
        let elsewhere = "302 Found\r\nlocation: /elsewhere";
        let mut answers = site();
        answers.insert(at(MANIFEST), (elsewhere.to_owned(), Vec::new()));
        let served = serve(answers).await;
        let answer = served.fetcher.look(|_| false).await;
        assert_eq!(answer, Err(Problem::Status(302)));
        assert_eq!(served.asked.lock().unwrap().len(), 1);

        let mut site = served.fetcher.site.clone();
        site.is_local = false;
        let answer = Fetcher::new(site).unwrap().look(|_| false).await;
        assert_eq!(answer, Err(Problem::Transport("not by HTTPS")));
        assert_eq!(
            Site::new().unwrap().folder.as_str(),
            format!("https://rumbagh.app/overlay-screens/{CONTRACT}/")
        );
        assert!(Site::local("http://example.com").is_err());
    }
}
