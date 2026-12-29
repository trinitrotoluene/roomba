//! Where the API is.

use url::Url;

#[derive(Debug, Clone)]
pub struct Endpoints {
    pub graphql: Url,
    pub socket: Url,
    /// Opened in the sign-in window.
    pub login: Url,
    pub icon_index: Url,
    /// A made-up API on this computer, which has no TLS.
    pub is_local: bool,
}

impl Endpoints {
    pub fn new() -> Result<Self, url::ParseError> {
        #[cfg(debug_assertions)]
        if let Some(local) = Self::local()? {
            return Ok(local);
        }
        Ok(Self {
            graphql: Url::parse("https://api.rumbagh.app/graphql")?,
            socket: Url::parse("wss://api.rumbagh.app/ws")?,
            login: Url::parse("https://api.rumbagh.app/auth/login")?,
            icon_index: Url::parse("https://cdn.rumbagh.app/icons/index.json")?,
            is_local: false,
        })
    }

    /// `pnpm fake-api`, for development. A release doesn't know of it.
    #[cfg(debug_assertions)]
    fn local() -> Result<Option<Self>, url::ParseError> {
        let Ok(address) = std::env::var("RUMTERM_API_URL") else {
            return Ok(None);
        };
        let base = Url::parse(&address)?;
        if base.scheme() != "http" || base.host_str() != Some("localhost") {
            return Err(url::ParseError::InvalidDomainCharacter);
        }
        let mut socket = base.join("/ws")?;
        if socket.set_scheme("ws").is_err() {
            return Err(url::ParseError::RelativeUrlWithoutBase);
        }
        Ok(Some(Self {
            graphql: base.join("/graphql")?,
            socket,
            login: base.join("/auth/login")?,
            icon_index: base.join("/icons/index.json")?,
            is_local: true,
        }))
    }
}
