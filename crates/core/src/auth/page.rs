//! The pages of the site that take part in a sign-in. Their addresses are made here, and of nothing that was received.

use std::fmt;

use url::Url;

use super::keys::Challenge;

const ASKS: &str = "/overlay/sign-in";
const APPROVED: &str = "/overlay/sign-in/approved";
const FAILED: &str = "/overlay/sign-in/failed";

/// Where the player approves one sign-in, in their browser.
#[derive(Clone, PartialEq)]
pub struct SignInPage {
    site: Url,
    challenge: Challenge,
    port: u16,
}

impl SignInPage {
    pub(super) fn new(site: &Url, challenge: Challenge, port: u16) -> Self {
        Self {
            site: site.clone(),
            challenge,
            port,
        }
    }

    /// What comes after the `#` stays in the browser: the site's server never sees it.
    pub fn address(&self) -> String {
        let mut address = page_of(&self.site, ASKS);
        address.set_fragment(Some(&format!("{}.{}", self.challenge.as_str(), self.port)));
        address.into()
    }
}

/// Not in the log by accident.
impl fmt::Debug for SignInPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[sign-in page]")
    }
}

/// Where the browser goes in the end.
pub(super) fn end_of(site: &Url, signed_in: bool) -> String {
    page_of(site, if signed_in { APPROVED } else { FAILED }).into()
}

fn page_of(site: &Url, path: &str) -> Url {
    let mut address = site.clone();
    address.set_path(path);
    address
}

/// Of a sign-in that nobody waits for.
#[cfg(test)]
pub(crate) fn test_page() -> SignInPage {
    let site = Url::parse("https://rumbagh.app").unwrap();
    let secret = super::Secret::new("secret".to_owned());
    SignInPage::new(&site, Challenge::of(&secret), 49731)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::keys::new_secret;
    use crate::links::{Link, page_to_open};

    #[test]
    fn the_address_has_the_challenge_and_the_port_and_never_the_secret() {
        let site = Url::parse("https://rumbagh.app").unwrap();
        let secret = new_secret().unwrap();
        let challenge = Challenge::of(&secret);
        let page = SignInPage::new(&site, challenge.clone(), 49731);

        let address = Link::SignIn(page).address().unwrap();
        let expected = format!(
            "https://rumbagh.app/overlay/sign-in#{}.49731",
            challenge.as_str()
        );
        assert_eq!(address, expected);
        assert!(!address.contains(secret.expose()));
        assert_eq!(page_to_open(&address).unwrap().as_str(), expected);
    }

    #[test]
    fn the_browser_ends_on_a_page_of_the_site() {
        let site = Url::parse("https://rumbagh.app").unwrap();
        for (signed_in, address) in [
            (true, "https://rumbagh.app/overlay/sign-in/approved"),
            (false, "https://rumbagh.app/overlay/sign-in/failed"),
        ] {
            assert_eq!(end_of(&site, signed_in), address);
        }
    }
}
