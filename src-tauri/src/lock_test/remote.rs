//! A window that shows a page from outside, which the real program never does. It is built and locked by the same code as the
//! program's own, but may ask whom it likes: so it tries the locks that no policy of a page stands before.

use tauri::{AppHandle, Url, WebviewUrl, WebviewWindow, WindowEvent};
use tokio::sync::oneshot;

use crate::{app_windows, logging, platform};

pub const REMOTE: &str = "remote";
/// The word of this window's own first lock. What it refuses, it does as the program's own windows do.
pub const LEAVE: &str = "leaving the web";

/// The window begins empty and goes to the page only once it is locked. `closed` hears when it is gone.
pub async fn create(
    app: &AppHandle,
    page: Url,
    closed: impl Fn() + Send + 'static,
) -> tauri::Result<WebviewWindow> {
    let empty = Url::parse("about:blank").map_err(tauri::Error::InvalidUrl)?;
    let window = app_windows::builder(app, REMOTE, WebviewUrl::External(empty))
        .title("Hostile page")
        .inner_size(520.0, 720.0)
        .incognito(true)
        .on_navigation(|address| {
            let is_web = matches!(address.scheme(), "http" | "https" | "about");
            if !is_web {
                logging::refused(REMOTE, LEAVE, address.as_str());
            }
            is_web
        })
        .build()?;
    window.on_window_event(move |event| {
        if let WindowEvent::Destroyed = event {
            closed();
        }
    });
    let (tell, told) = oneshot::channel();
    platform::lock_page(&window, None::<fn(&str) -> bool>, |locked| {
        let _ = tell.send(locked);
    })?;
    told.await.map_err(std::io::Error::other)??;
    window.navigate(page)?;
    Ok(window)
}
