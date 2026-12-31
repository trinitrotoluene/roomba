//! The secret of one sign-in, and the challenge that the browser may know.

use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest as _, Sha256};

use super::Secret;

/// 32 random bytes, as text.
pub fn new_secret() -> Result<Secret, getrandom::Error> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)?;
    Ok(Secret::new(URL_SAFE_NO_PAD.encode(bytes)))
}

/// The SHA-256 of the secret's text, as 64 hex digits. It isn't secret, but only the page that approves it is to know it.
#[derive(Clone, PartialEq, Eq)]
pub struct Challenge(String);

impl Challenge {
    pub fn of(secret: &Secret) -> Self {
        let hash = Sha256::digest(secret.expose());
        Self(hash.iter().map(|byte| format!("{byte:02x}")).collect())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Not in the log by accident.
impl fmt::Debug for Challenge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[challenge]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The server and the page must get the same from the same text.
    #[test]
    fn a_challenge_is_the_hash_of_the_text() {
        let challenge = Challenge::of(&Secret::new("abc".to_owned()));
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(challenge.as_str(), hash);
    }

    #[test]
    fn a_secret_is_43_plain_letters_and_no_two_are_the_same() {
        let secret = new_secret().unwrap();
        let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
        assert_eq!(secret.expose().len(), 43);
        assert!(secret.expose().bytes().all(is_plain));
        assert!(secret != new_secret().unwrap());
    }
}
