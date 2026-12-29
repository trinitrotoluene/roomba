//! What an access token says of itself. It isn't verified: that is the server's part.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;

use super::Secret;
use crate::data::Account;

const MINUTE: i64 = 60_000;
/// How long the server's tokens last.
const LIFETIME: i64 = 5 * MINUTE;

#[derive(Debug, PartialEq)]
pub struct Claims {
    pub account: Account,
    /// By this computer's clock.
    pub expires_at: i64,
}

#[derive(Deserialize)]
struct Payload {
    sub: String,
    name: String,
    /// In seconds.
    exp: i64,
}

/// Returns None if it isn't a token as we know them.
pub fn read(token: &Secret, now: i64) -> Option<Claims> {
    let payload = token.expose().split('.').nth(1)?;
    let json = URL_SAFE_NO_PAD.decode(payload).ok()?;
    let Payload { sub, name, exp } = serde_json::from_slice(&json).ok()?;
    // The server can put any number there.
    let left = exp.saturating_mul(1000).saturating_sub(now);
    let expires_at = if (MINUTE..=10 * MINUTE).contains(&left) {
        now + left
    } else {
        tracing::warn!(
            seconds = left / 1000,
            "a new token ends at an odd time: is the clock wrong?"
        );
        now + LIFETIME
    };
    Some(Claims {
        account: Account { id: sub, name },
        expires_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_that_ends_at_no_real_time_lasts_as_long_as_any() {
        let now = 1_800_000_000_000;
        for exp in [i64::MIN, i64::MAX] {
            let payload = format!(r#"{{"sub":"1","name":"Wrenna","exp":{exp}}}"#);
            let token = format!(".{}.", URL_SAFE_NO_PAD.encode(payload));
            let claims = read(&Secret::new(token), now).unwrap();
            assert_eq!(claims.expires_at, now + LIFETIME);
        }
    }
}
