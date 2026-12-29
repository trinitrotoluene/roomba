//! The sign-in window: the only remote page we open. It has no access to the program, and all we take from it is the
//! address it wants to end at.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rumterm_core::auth::Secret;
use rumterm_core::view::AccountView;
use rumterm_core::{Endpoints, EngineHandle, Input, SignInEvent};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WindowEvent};
use tokio::sync::oneshot;

use crate::logging::{self, Few};
use crate::{app_windows, pages, platform};

pub const SIGN_IN: &str = "signin";
/// Never loaded: the site would spend the code itself.
const SITE: &str = "rumbagh.app";
/// Of a host, in the title: what the window has room for.
const HOST_LENGTH: usize = 40;

/// What a navigation means.
#[derive(Debug, PartialEq)]
enum Step {
    Allow,
    Refuse,
    Failed,
    Code(Secret),
}

/// The window is being created: until it is there, nothing else would tell a second click.
static OPENING: AtomicBool = AtomicBool::new(false);

/// Opens the window, or brings the open one to the front. Nothing while the last one's code is being exchanged.
pub fn open(app: &AppHandle) {
    let account = app
        .state::<EngineHandle>()
        .settings
        .borrow()
        .account
        .clone();
    if matches!(account, AccountView::SigningIn { exchanging: true }) {
        tracing::info!("already signing in");
        return;
    }
    if let Some(window) = app.get_webview_window(SIGN_IN) {
        if let Err(error) = window.unminimize().and_then(|()| platform::focus(&window)) {
            tracing::warn!(%error, "could not bring the sign-in window to the front");
        }
        return;
    }
    if OPENING.swap(true, Ordering::Relaxed) {
        return;
    }
    let Endpoints {
        login, is_local, ..
    } = app.state::<Endpoints>().inner().clone();
    let app = app.clone();
    // On Windows, creating a window inside an event handler deadlocks.
    tauri::async_runtime::spawn(async move {
        let handle = app.clone();
        let tell = move |event| app_windows::tell(&handle, Input::SignIn(event));
        tell(SignInEvent::Opened);
        match create(&app, login, is_local, tell.clone()).await {
            Ok(window) => {
                pages::watch(&window, SIGN_IN);
                tracing::info!("opened the sign-in window");
            }
            Err(NotOpened::Unlocked(error)) => {
                tracing::error!(%error, "could not lock the sign-in window");
                tell(SignInEvent::Outdated);
            }
            Err(NotOpened::Failed(error)) => {
                tracing::error!(%error, "could not open the sign-in window");
                tell(SignInEvent::Failed);
            }
        }
        OPENING.store(false, Ordering::Relaxed);
    });
}

#[derive(Debug, thiserror::Error)]
pub enum NotOpened {
    /// The locks can't be put on: the web view is too old for them.
    #[error("it can't be locked: {0}")]
    Unlocked(tauri::Error),
    #[error(transparent)]
    Failed(#[from] tauri::Error),
}

/// The window begins empty and goes to the site only once it is locked: without the locks it isn't used. `tell` hears once
/// how it ended, unless this fails.
pub async fn create(
    app: &AppHandle,
    login: Url,
    is_local: bool,
    tell: impl Fn(SignInEvent) + Clone + Send + 'static,
) -> Result<WebviewWindow, NotOpened> {
    static VISITED: Few = Few::new("sign-in goes to", 100);
    // The outcome is told once: a page may try to go on more than once, and closing follows it.
    let done = Arc::new(AtomicBool::new(false));

    let handle = app.clone();
    let ended = done.clone();
    let told = tell.clone();
    let navigate = move |address: &Url| {
        VISITED.log(|| {
            tracing::info!(
                host = address.host_str().map(logging::name),
                "sign-in goes to"
            );
        });
        let event = match step(address, is_local) {
            Step::Allow => return true,
            Step::Refuse => {
                logging::refused(SIGN_IN, "going there to sign in", address.as_str());
                return false;
            }
            Step::Failed => SignInEvent::Failed,
            Step::Code(code) => SignInEvent::Code(code),
        };
        if !ended.swap(true, Ordering::Relaxed) {
            let failed = matches!(event, SignInEvent::Failed);
            tracing::info!(failed, "sign-in has ended");
            told(event);
            close(&handle);
        }
        false
    };

    let empty = WebviewUrl::External(Url::parse("about:blank").map_err(tauri::Error::InvalidUrl)?);
    let window = app_windows::builder(app, SIGN_IN, empty)
        .title("Sign in")
        .inner_size(520.0, 720.0)
        // Nothing of it is kept.
        .incognito(true)
        .on_navigation(navigate)
        // Not as a visit begins: it may bring no page, and the one before it stays.
        .on_page_load(|window, load| {
            if let PageLoadEvent::Started = load.event() {
                set_title(window.app_handle(), load.url());
            }
        })
        .build()?;

    let closed = done.clone();
    let handle = app.clone();
    window.on_window_event(move |event| {
        let WindowEvent::Destroyed = event else {
            return;
        };
        if let Err(error) = platform::empty_refused_downloads(&handle) {
            tracing::warn!(%error, "could not empty the folder for refused downloads");
        }
        if !closed.swap(true, Ordering::Relaxed) {
            tracing::info!("the sign-in window was closed");
            tell(SignInEvent::Closed);
        }
    });

    let locked = lock(&window).await;
    if let Err(error) = go_if_locked(locked, || window.navigate(login)) {
        // Not if the player closed it meanwhile, which was told.
        if !done.swap(true, Ordering::Relaxed) {
            if let Err(error) = window.destroy() {
                tracing::warn!(%error, "could not close the sign-in window");
            }
            return Err(error);
        }
    }
    Ok(window)
}

fn go_if_locked(
    locked: tauri::Result<()>,
    go: impl FnOnce() -> tauri::Result<()>,
) -> Result<(), NotOpened> {
    locked.map_err(NotOpened::Unlocked)?;
    Ok(go()?)
}

/// Returns once all locks are there.
async fn lock(window: &WebviewWindow) -> tauri::Result<()> {
    let (tell, told) = oneshot::channel();
    // Its pages may ask whom they like: that is signing in.
    platform::lock_page(window, None::<fn(&str) -> bool>, |locked| {
        let _ = tell.send(locked);
    })?;
    let locked = told.await.map_err(std::io::Error::other)?;
    Ok(locked?)
}

fn step(address: &Url, is_local: bool) -> Step {
    // With a dot at its end it is the same host.
    let host = address.host_str().unwrap_or_default();
    let host = host.strip_suffix('.').unwrap_or(host);
    let has = |name: &str| address.query_pairs().any(|(key, _)| key == name);
    if host == SITE {
        if address.path() == "/auth/callback" {
            let code = address.query_pairs().find(|(key, _)| key == "code");
            return match code {
                Some((_, code)) if address.scheme() == "https" => {
                    Step::Code(Secret::new(code.into_owned()))
                }
                _ => Step::Failed,
            };
        }
        return if has("signin") {
            Step::Failed
        } else {
            Step::Refuse
        };
    }
    let is_allowed = address.scheme() == "https"
        || address.as_str() == "about:blank"
        || (is_local && address.scheme() == "http" && host == "localhost");
    if is_allowed {
        Step::Allow
    } else {
        Step::Refuse
    }
}

/// There is no address bar: the title says whose page it is.
fn set_title(app: &AppHandle, address: &Url) {
    let Some(title) = address.host_str().map(title_of) else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(window) = app.get_webview_window(SIGN_IN) {
            let _ = window.set_title(&title);
        }
    });
}

/// Whose a host is stands at its end, so a long one loses its beginning.
fn title_of(host: &str) -> String {
    let more = host.chars().count().saturating_sub(HOST_LENGTH);
    if more == 0 {
        return format!("Sign in: {host}");
    }
    let end: String = host.chars().skip(more).collect();
    format!("Sign in: …{end}")
}

/// Not inside the window's own event.
fn close(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(window) = app.get_webview_window(SIGN_IN)
            && let Err(error) = window.destroy()
        {
            tracing::warn!(%error, "could not close the sign-in window");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(address: &str) -> Step {
        Url::parse(address).map_or(Step::Refuse, |address| step(&address, false))
    }

    #[test]
    fn signing_in_stays_on_the_web_and_never_loads_the_site() {
        assert_eq!(at("about:blank"), Step::Allow);
        assert_eq!(at("https://api.rumbagh.app/auth/login"), Step::Allow);
        assert_eq!(at("https://identity.example/login?code=1"), Step::Allow);

        for address in [
            "https://rumbagh.app/orders",
            "https://rumbagh.app./orders",
            "https://rumbagh.app:9/",
            "http://localhost:8787/",
            "http://identity.example/login",
            "file:///C:/Windows/System32/calc.exe",
            "file://attacker.example/share/x.exe",
            "ms-calculator:",
            "search-ms:query=x",
            "data:text/html,x",
            "about:srcdoc",
        ] {
            assert_eq!(at(address), Step::Refuse, "{address}");
        }
    }

    #[test]
    fn signing_in_ends_with_the_code_or_a_failure() {
        let code = Step::Code(Secret::new("a+/=".to_owned()));
        for host in ["rumbagh.app", "rumbagh.app."] {
            assert_eq!(
                at(&format!("https://{host}/auth/callback?code=a%2B%2F%3D")),
                code
            );
        }
        for address in [
            "https://rumbagh.app/auth/callback?error=auth_failed",
            // Read on its way by whoever is in between.
            "http://rumbagh.app/auth/callback?code=a",
            "https://rumbagh.app/?signin=expired",
        ] {
            assert_eq!(at(address), Step::Failed, "{address}");
        }
        // Another site can't give us one.
        assert_eq!(
            at("https://attacker.example/auth/callback?code=a"),
            Step::Allow
        );
    }

    #[test]
    fn the_title_keeps_the_end_of_a_long_host() {
        assert_eq!(title_of("identity.example"), "Sign in: identity.example");
        let host = format!("identity.example.{}.attacker.example", "a".repeat(60));
        let title = title_of(&host);
        assert!(title.starts_with("Sign in: …a") && title.ends_with("a.attacker.example"));
    }

    #[test]
    fn an_unlocked_window_goes_nowhere() {
        let mut went = false;
        let refused = go_if_locked(Err(tauri::Error::WindowNotFound), || {
            went = true;
            Ok(())
        });
        assert!(matches!(refused, Err(NotOpened::Unlocked(_))));
        assert!(!went);

        let failed = go_if_locked(Ok(()), || Err(tauri::Error::WindowNotFound));
        assert!(matches!(failed, Err(NotOpened::Failed(_))));
    }
}
