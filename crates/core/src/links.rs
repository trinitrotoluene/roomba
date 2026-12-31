//! The pages that a click can open: the site's, and the source this program was built from. A window names one; only this
//! knows its address.

use serde::Deserialize;
use url::Url;

#[cfg(debug_assertions)]
use crate::api::Endpoints;
use crate::auth::SignInPage;
use crate::catalogue::{is_cargo, number};

const SITE: &str = "https://rumbagh.app";
const HOST: &str = "rumbagh.app";
/// Where the source is. The documents name it too.
pub(crate) const REPOSITORY: &str = "https://github.com/trinitrotoluene/roomba";
/// Its newest release, with what is new in it and the installer.
const RELEASE: &str = "https://github.com/trinitrotoluene/roomba/releases/latest";
/// The digits of a commit's full hash.
const COMMIT_LENGTH: usize = 40;
/// The digits of the largest number an id can be.
const LONGEST_NUMBER: usize = 20;
const LONGEST_SLUG: usize = 64;
/// In characters: no more can be typed.
const LONGEST_TEXT: usize = 200;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Link {
    Orders,
    Notifications,
    /// What the search opens. No window can name it as a link: it has a command of its own.
    #[serde(skip_deserializing)]
    Page(Page),
    /// The site's first page. Only settings links to it, as to a commit.
    #[serde(skip_deserializing)]
    Site,
    /// A commit's page, by its full hash.
    #[serde(skip_deserializing)]
    Commit(String),
    /// The page of the newest release.
    #[serde(skip_deserializing)]
    Release,
    /// Where the player approves a sign-in.
    #[serde(skip_deserializing)]
    SignIn(SignInPage),
}

/// What settings links to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AboutLink {
    Site,
    /// The one this program was built from.
    Commit,
    Release,
}

/// Something that has a page of its own, by its id.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Page {
    pub kind: PageKind,
    pub id: String,
}

/// Each with what its id is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PageKind {
    /// As the catalogue has it: `123`, or `cargo:123`.
    Item,
    /// An entity's number, as for a claim.
    Player,
    Claim,
    /// Letters, digits and dashes, as for a plan.
    Store,
    Plan,
    /// The order's number.
    SellOrder,
    BuyOrder,
    /// The text looked for.
    Search,
    /// These have none: it is empty.
    Orders,
    Plans,
    Gathering,
}

impl Link {
    /// Returns None if the id isn't one of its kind.
    pub fn address(&self) -> Option<String> {
        match self {
            Self::Page(page) => page.address(),
            Self::Orders => Some(format!("{SITE}/orders")),
            Self::Notifications => Some(format!("{SITE}/notifications")),
            Self::Site => Some(format!("{SITE}/")),
            Self::Release => Some(RELEASE.to_owned()),
            Self::SignIn(page) => Some(page.address()),
            Self::Commit(hash) => is_commit(hash).then(|| format!("{REPOSITORY}/commit/{hash}")),
        }
    }
}

impl Page {
    fn address(&self) -> Option<String> {
        let id = self.id.as_str();
        let path = match self.kind {
            PageKind::Item => {
                let cargo = if is_cargo(id) { "?cargo=1" } else { "" };
                format!("item/{}{cargo}", digits(number(id))?)
            }
            PageKind::Player => format!("player/{}", digits(id)?),
            PageKind::Claim => format!("claim/{}", digits(id)?),
            PageKind::Store => format!("store/{}", slug(id)?),
            PageKind::Plan => format!("craft/p/{}", slug(id)?),
            PageKind::SellOrder => format!("orders?order={}", digits(id)?),
            PageKind::BuyOrder => format!("orders?tab=buy&order={}", digits(id)?),
            PageKind::Search if id.chars().count() <= LONGEST_TEXT => {
                let mut address = Url::parse(SITE).ok()?.join("search").ok()?;
                address.query_pairs_mut().append_pair("q", id);
                return Some(address.into());
            }
            PageKind::Orders if id.is_empty() => "orders".to_owned(),
            PageKind::Plans if id.is_empty() => "craft".to_owned(),
            PageKind::Gathering if id.is_empty() => "gathering".to_owned(),
            PageKind::Search | PageKind::Orders | PageKind::Plans | PageKind::Gathering => {
                return None;
            }
        };
        Some(format!("{SITE}/{path}"))
    }
}

fn digits(id: &str) -> Option<&str> {
    let is_number =
        (1..=LONGEST_NUMBER).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then_some(id)
}

fn slug(id: &str) -> Option<&str> {
    is_slug(id).then_some(id)
}

/// Whether the site may name a plan or a store so.
pub fn is_slug(id: &str) -> bool {
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
    (1..=LONGEST_SLUG).contains(&id.len()) && id.bytes().all(is_plain)
}

pub fn is_digits(id: &str) -> bool {
    digits(id).is_some()
}

fn is_commit(hash: &str) -> bool {
    hash.len() == COMMIT_LENGTH && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// The address as it may be given to Windows, which would also start a program or open a file by one. Returns None
/// unless it is a page of the site, of one commit of ours, or of our newest release.
pub fn page_to_open(address: &str) -> Option<Url> {
    #[cfg(debug_assertions)]
    if let Some(page) = page_of_fake_api(address) {
        return Some(page);
    }
    page_of_site(address)
        .or_else(|| page_of_commit(address))
        .or_else(|| (address == RELEASE).then(|| Url::parse(address).ok())?)
}

/// `pnpm fake-api` has a page of its own to approve a sign-in, and only a build for development knows of it.
#[cfg(debug_assertions)]
fn page_of_fake_api(address: &str) -> Option<Url> {
    let site = Endpoints::new().ok().filter(|it| it.is_local)?.site;
    let url = Url::parse(address).ok()?;
    (url.origin() == site.origin()).then_some(url)
}

fn page_of_commit(address: &str) -> Option<Url> {
    let hash = address.strip_prefix(REPOSITORY)?.strip_prefix("/commit/")?;
    is_commit(hash).then(|| Url::parse(address).ok())?
}

fn page_of_site(address: &str) -> Option<Url> {
    let url = Url::parse(address).ok()?;
    let is_page = url.scheme() == "https"
        && url.host_str() == Some(HOST)
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none();
    is_page.then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_page_of_the_site_a_commit_or_the_release_may_be_opened() {
        for address in [Link::Orders, Link::Notifications, Link::Site, Link::Release]
            .iter()
            .filter_map(Link::address)
        {
            assert_eq!(page_to_open(&address).unwrap().as_str(), address);
        }
        for address in [
            "http://rumbagh.app/orders",
            "https://rumbagh.app.attacker.example/",
            "https://cdn.rumbagh.app/",
            "https://rumbagh.app@attacker.example/",
            "https://someone@rumbagh.app/",
            "https://:word@rumbagh.app/",
            "https://rumbagh.app:8443/",
            "file:///C:/Windows/System32/calc.exe",
            "file://rumbagh.app/share/x.exe",
            r"\\rumbagh.app\x.exe",
            r"C:\Windows\System32\calc.exe",
            "calc.exe",
            "search-ms:query=x&crumb=location:https://rumbagh.app",
            REPOSITORY,
            "https://github.com/trinitrotoluene/roomba/releases/download/v1/x.exe",
            "https://github.com/trinitrotoluene/roomba/releases/latest/download/x.exe",
            "https://github.com/trinitrotoluene/roomba/commit/../releases/download/v1/x.exe",
            "https://github.com/someone/else/commit/0123456789abcdef0123456789abcdef01234567",
            "",
        ] {
            assert_eq!(page_to_open(address), None, "{address}");
        }
    }

    #[test]
    fn a_commit_opens_by_its_full_hash_alone() {
        let hash = "0123456789abcdef0123456789abcdef01234567";
        let address = Link::Commit(hash.to_owned()).address().unwrap();
        assert_eq!(address, format!("{REPOSITORY}/commit/{hash}"));
        assert_eq!(page_to_open(&address).unwrap().as_str(), address);
        for unknown in [
            "",
            "0123456",
            "../../../../orders",
            &"g".repeat(COMMIT_LENGTH),
        ] {
            assert_eq!(
                Link::Commit(unknown.to_owned()).address(),
                None,
                "{unknown}"
            );
        }
    }

    fn page(kind: PageKind, id: &str) -> Option<String> {
        let id = id.to_owned();
        Link::Page(Page { kind, id }).address()
    }

    #[test]
    fn each_kind_has_its_page() {
        for (kind, id, path) in [
            (PageKind::Item, "cargo:123", "item/123?cargo=1"),
            (PageKind::Item, "123", "item/123"),
            (
                PageKind::Player,
                "9107199254740993001",
                "player/9107199254740993001",
            ),
            (PageKind::Claim, "7", "claim/7"),
            (PageKind::Store, "ropes-and-more", "store/ropes-and-more"),
            (PageKind::Plan, "PlankPlan1", "craft/p/PlankPlan1"),
            (PageKind::SellOrder, "7", "orders?order=7"),
            (PageKind::BuyOrder, "7", "orders?tab=buy&order=7"),
            (
                PageKind::Search,
                "a b&c=#/../é",
                "search?q=a+b%26c%3D%23%2F..%2F%C3%A9",
            ),
            (PageKind::Orders, "", "orders"),
            (PageKind::Plans, "", "craft"),
            (PageKind::Gathering, "", "gathering"),
        ] {
            let address = page(kind, id).unwrap();
            assert_eq!(address, format!("{SITE}/{path}"));
            assert_eq!(page_to_open(&address).unwrap().as_str(), address);
        }
    }

    #[test]
    fn an_id_that_is_none_opens_nothing() {
        let long = "1".repeat(LONGEST_TEXT + 1);
        for id in [
            "",
            "../orders",
            "1/../../x",
            "1?x",
            "1#x",
            "1&x",
            "1%2F",
            " 1",
            "١",
            "@",
            &long,
        ] {
            for kind in [
                PageKind::Item,
                PageKind::Player,
                PageKind::Claim,
                PageKind::Store,
                PageKind::Plan,
                PageKind::SellOrder,
                PageKind::BuyOrder,
            ] {
                assert_eq!(page(kind, id), None, "{kind:?} {id}");
            }
        }
        for id in ["+1", "-1", "cargo:", "cargo:cargo:1"] {
            assert_eq!(page(PageKind::Item, id), None, "{id}");
        }
        assert_eq!(page(PageKind::Search, &long), None);
        assert_eq!(page(PageKind::Orders, "1"), None);
    }

    /// The overlay's page may name a link, and must not get at the search's pages by it.
    #[test]
    fn a_page_is_no_link_that_a_window_can_name() {
        let named = |json| serde_json::from_str::<Link>(json).ok();
        assert_eq!(named(r#"{ "kind": "orders" }"#), Some(Link::Orders));
        assert_eq!(named(r#"{ "kind": "page", "id": "1" }"#), None);
        assert_eq!(named(r#"{ "kind": "site" }"#), None);
    }
}
