//! Keeps the refresh token in Windows Credential Manager. Elsewhere it is forgotten when the program ends.

use std::sync::Arc;

use rumterm_core::auth::TokenStore;

#[cfg(windows)]
pub fn store() -> Arc<dyn TokenStore> {
    Arc::new(windows::CredentialManager)
}

#[cfg(not(windows))]
pub fn store() -> Arc<dyn TokenStore> {
    Arc::new(rumterm_core::auth::MemoryStore::default())
}

#[cfg(windows)]
mod windows {
    use keyring::{Entry, Error};
    use rumterm_core::auth::{Secret, StoreError, TokenStore};

    /// The same as the identifier in `tauri.conf.json`. Neither may ever change: settings and sign-ins would be lost.
    const SERVICE: &str = "app.rumbagh.overlay";
    /// The API whose token it is.
    const USER: &str = "api.rumbagh.app";

    pub struct CredentialManager;

    impl TokenStore for CredentialManager {
        fn load(&self) -> Result<Option<Secret>, StoreError> {
            match entry()?.get_password() {
                Ok(token) => Ok(Some(Secret::new(token))),
                Err(Error::NoEntry) => Ok(None),
                Err(error) => Err(failed(&error)),
            }
        }

        fn save(&self, token: &Secret) -> Result<(), StoreError> {
            let saved = entry()?.set_password(token.expose());
            saved.map_err(|error| failed(&error))
        }

        fn delete(&self) -> Result<(), StoreError> {
            match entry()?.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => Ok(()),
                Err(error) => Err(failed(&error)),
            }
        }
    }

    fn entry() -> Result<Entry, StoreError> {
        Entry::new(SERVICE, USER).map_err(|error| failed(&error))
    }

    /// Some errors hold what was stored: only those that tell of Windows are passed on in their own words.
    fn failed(error: &Error) -> StoreError {
        StoreError(match error {
            Error::PlatformFailure(cause) | Error::NoStorageAccess(cause) => cause.to_string(),
            Error::TooLong(..) => "the token is too long".to_owned(),
            _ => "it holds something else".to_owned(),
        })
    }
}
