//! Keeps the refresh token in Windows Credential Manager. Elsewhere it is forgotten when the program ends.

use std::sync::Arc;

use rumterm_core::auth::TokenStore;

#[cfg(windows)]
pub fn store() -> Arc<dyn TokenStore> {
    Arc::new(windows::Entry::NOW)
}

/// Where versions before 0.9.5 kept the session of a sign-in to the site itself. It is only ever ended.
#[cfg(windows)]
pub fn old_store() -> Arc<dyn TokenStore> {
    Arc::new(windows::Entry::BEFORE)
}

#[cfg(not(windows))]
pub fn store() -> Arc<dyn TokenStore> {
    Arc::new(rumterm_core::auth::MemoryStore::default())
}

#[cfg(not(windows))]
pub fn old_store() -> Arc<dyn TokenStore> {
    store()
}

#[cfg(windows)]
mod windows {
    use keyring::Error;
    use rumterm_core::auth::{Secret, StoreError, TokenStore};

    /// The same as the identifier in `tauri.conf.json`, which may never change: the settings would be lost.
    const SERVICE: &str = "app.rumbagh.overlay";

    /// One entry, by its user name. With another name every player has to sign in again, and the session under the old one
    /// stays on the server for whoever reads the entry. So whoever changes `NOW` has the old name ended too, as `BEFORE` is.
    pub struct Entry(&'static str);

    impl Entry {
        /// A session of the overlay alone, which a player approves in the browser.
        pub const NOW: Self = Self("overlay.api.rumbagh.app");
        pub const BEFORE: Self = Self("api.rumbagh.app");

        fn open(&self) -> Result<keyring::Entry, StoreError> {
            keyring::Entry::new(SERVICE, self.0).map_err(|error| failed(&error))
        }
    }

    impl TokenStore for Entry {
        fn load(&self) -> Result<Option<Secret>, StoreError> {
            match self.open()?.get_password() {
                Ok(token) => Ok(Some(Secret::new(token))),
                Err(Error::NoEntry) => Ok(None),
                Err(error) => Err(failed(&error)),
            }
        }

        fn save(&self, token: &Secret) -> Result<(), StoreError> {
            let saved = self.open()?.set_password(token.expose());
            saved.map_err(|error| failed(&error))
        }

        fn delete(&self) -> Result<(), StoreError> {
            match self.open()?.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => Ok(()),
                Err(error) => Err(failed(&error)),
            }
        }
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
