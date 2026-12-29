//! Creates and opens our windows.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rumterm_core::{EngineHandle, Input, OVERLAY_SIZE, SettingsEvent};
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent, PermissionResponse};
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, Runtime, Url, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent, Wry,
};

use crate::game::{GameWatch, Monitor, Monitors};
use crate::platform::{Bounds, WindowId};
use crate::{logging, lookup, pages, platform, startup};

pub const OVERLAY: &str = "overlay";
pub const LOOKUP: &str = "lookup";
pub const SETTINGS: &str = "settings";

/// The ids of our own pages' windows, for as long as each is there: a window tells its own only by way of the main thread,
/// and the watching thread asks many times a second.
#[derive(Default)]
pub struct Ids(Mutex<HashMap<&'static str, WindowId>>);

fn ids<R: Runtime>(app: &AppHandle<R>) -> MutexGuard<'_, HashMap<&'static str, WindowId>> {
    let ids = app.state::<Ids>().inner();
    ids.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// None while there is no such window.
pub fn id<R: Runtime>(app: &AppHandle<R>, label: &str) -> Option<WindowId> {
    ids(app).get(label).copied()
}

/// A window has just been made.
fn keep_id(window: &WebviewWindow, label: &'static str) {
    match platform::id_of(window) {
        Ok(id) => {
            ids(window.app_handle()).insert(label, id);
        }
        Err(error) => tracing::error!(%error, label, "a window without an id"),
    }
}

/// Width and height, in logical pixels.
pub const LOOKUP_SIZE: (f64, f64) = (480.0, 420.0);
const SETTINGS_SIZE: (f64, f64) = (660.0, 480.0);

/// Created hidden. From here on only `platform::apply_overlay` shows, moves or restyles it.
pub fn create_overlay(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let overlay = bundled(app, OVERLAY)
        .title("RumTerm Overlay")
        .inner_size(OVERLAY_SIZE.0, OVERLAY_SIZE.1)
        .visible(false)
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false);
    let overlay = create(overlay)?;
    platform::keep_out_of_switcher(&overlay)?;
    keep_id(&overlay, OVERLAY);
    pages::watch(&overlay, OVERLAY);
    let handle = app.clone();
    overlay.on_window_event(move |event| match event {
        // Alt+F4 must not destroy it.
        WindowEvent::CloseRequested { api, .. } => api.prevent_close(),
        WindowEvent::Focused(true) => handle.state::<Arc<GameWatch>>().overlay_focused(),
        _ => {}
    });
    Ok(overlay)
}

/// Created hidden, before it is first asked for, so that it opens at once.
pub fn create_lookup(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let window = bundled(&app, LOOKUP)
            .title("RumTerm Overlay lookup")
            .inner_size(LOOKUP_SIZE.0, LOOKUP_SIZE.1)
            .visible(false)
            // For its round corners.
            .transparent(true)
            .decorations(false)
            .shadow(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false);
        match create(window) {
            Ok(window) => {
                if let Err(error) = platform::keep_out_of_switcher(&window) {
                    tracing::warn!(%error, "the lookup may show in Alt+Tab");
                }
                keep_id(&window, LOOKUP);
                pages::watch(&window, LOOKUP);
                window.on_window_event(move |event| lookup::on_event(&app, event));
            }
            Err(error) => tracing::error!(%error, "could not create the lookup"),
        }
    });
}

/// Opens the settings window, or brings it to the front. Call it only in answer to the player.
pub fn open_settings(app: &AppHandle) {
    startup::look(app);
    if let Some(window) = app.get_webview_window(SETTINGS) {
        if let Err(error) = window.unminimize().and_then(|()| to_front(&window)) {
            tracing::warn!(%error, "could not bring settings to the front");
        }
        return;
    }
    let app = app.clone();
    // On Windows, creating a window inside an event handler deadlocks.
    tauri::async_runtime::spawn(async move {
        let window = bundled(&app, SETTINGS)
            .title("RumTerm Overlay settings")
            .inner_size(SETTINGS_SIZE.0, SETTINGS_SIZE.1)
            .min_inner_size(480.0, 320.0)
            // Until it is in its place.
            .visible(false);
        match create(window) {
            Ok(window) => {
                keep_id(&window, SETTINGS);
                pages::watch(&window, SETTINGS);
                tell(&app, Input::Settings(SettingsEvent::Opened));
                let handle = app.clone();
                window.on_window_event(move |event| match event {
                    WindowEvent::CloseRequested { .. } => give_focus_back(&handle),
                    WindowEvent::Destroyed => {
                        // Windows may give it to another window.
                        ids(&handle).remove(SETTINGS);
                        handle.state::<Arc<GameWatch>>().set_listening(false);
                        tell(&handle, Input::Settings(SettingsEvent::Closed));
                    }
                    _ => {}
                });
                if let Err(error) = place_settings(&app, &window) {
                    tracing::warn!(%error, "could not place settings");
                }
                if let Err(error) = window.show().and_then(|()| to_front(&window)) {
                    tracing::warn!(%error, "could not show settings");
                }
            }
            Err(error) => tracing::error!(%error, "could not open settings"),
        }
    });
}

/// Gives an ordinary window of ours the keyboard. If Windows refuses, the player at least sees it.
fn to_front(window: &WebviewWindow) -> tauri::Result<()> {
    if platform::focus(window)? {
        platform::focus_page(window)
    } else {
        platform::raise(window)
    }
}

/// As its × does.
pub fn close_settings(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(SETTINGS)
        && let Err(error) = window.close()
    {
        tracing::warn!(%error, "could not close settings");
    }
}

/// Settings is about to close, or to go with the program for an update. The game gets the keyboard back if settings had
/// it over the game: before it closes, as Windows picks a window itself afterwards, and may refuse us.
pub fn give_focus_back<R: Runtime>(app: &AppHandle<R>) {
    let settings = id(app, SETTINGS);
    let has_focus = settings.is_some() && platform::foreground() == settings;
    let game = app.state::<Arc<GameWatch>>().game_in_front();
    let granted = game.filter(|_| has_focus).map(platform::focus_window);
    tracing::info!(focus_back = granted, "closing settings");
}

/// Over the game, beside the overlay if there is room, for its changes to be seen. Always on a monitor that there is.
fn place_settings(app: &AppHandle, window: &WebviewWindow) -> tauri::Result<()> {
    let Some((place, overlay)) = app.state::<Arc<GameWatch>>().at_rest() else {
        return window.center();
    };
    let Some(Monitor { area, scale }) = Monitors::read(app).nearest(place.area) else {
        return window.center();
    };
    // In this order: crossing to a monitor of another scale resizes it.
    window.set_position(PhysicalPosition::new(area.x, area.y))?;
    let physical = |logical: f64| (logical * scale).round() as u32;
    let page = PhysicalSize::new(physical(SETTINGS_SIZE.0), physical(SETTINGS_SIZE.1));
    window.set_size(page)?;
    // With its frame. Not every system knows that before the window shows.
    let whole = window.outer_size()?;
    let size = (
        whole.width.max(page.width) as i32,
        whole.height.max(page.height) as i32,
    );
    let (x, y) = beside(area, overlay, size);
    window.set_position(PhysicalPosition::new(x, y))
}

/// Where a window of this size covers as little as can be of the overlay: in the middle of the area, else to one side.
fn beside(area: Bounds, overlay: Bounds, (width, height): (i32, i32)) -> (i32, i32) {
    let within = |x: i32| x.min(area.x + area.width - width).max(area.x);
    let y = (area.y + (area.height - height) / 2).max(area.y);
    let covers = |x: i32| {
        let wide = (x + width).min(overlay.x + overlay.width) - x.max(overlay.x);
        let high = (y + height).min(overlay.y + overlay.height) - y.max(overlay.y);
        i64::from(wide.max(0)) * i64::from(high.max(0))
    };
    let middle = area.x + (area.width - width) / 2;
    [
        middle,
        overlay.x + overlay.width,
        overlay.x - width,
        area.x,
        area.x + area.width - width,
    ]
    .map(within)
    .into_iter()
    // The first of those that cover the same.
    .min_by_key(|x| covers(*x))
    .map_or((area.x, y), |x| (x, y))
}

/// Tells the engine something, from any thread. It never waits: while the main thread does, every window hangs.
pub fn tell(app: &AppHandle, input: Input) {
    if !app.state::<EngineHandle>().tell(input) {
        tracing::warn!("the engine has ended, and hears nothing more");
    }
}

/// Takes from every page, and from every frame in one, the ways to ask for a place to save a file or for files to read.
const NO_FILE_PICKERS: &str = r#"
for (const name of ["showSaveFilePicker", "showOpenFilePicker", "showDirectoryPicker"]) {
  delete Window.prototype[name];
  delete window[name];
  Object.defineProperty(window, name, { value: undefined, writable: false, configurable: false });
}
"#;

/// Takes more from our own pages, whose screens are the site's: what needs no permission and that no policy of a page
/// forbids. Reaching another computer directly, windows of the system's that take text or print to a file, storing without end,
/// putting something in the clipboard, and reading a colour anywhere on the screen. And no drag begins in a page: dropped on
/// the desktop, one can become a file there, of a name and content that the page chose. Beginning the document anew would take
/// that listener away. It isn't a wall: that is what the
/// other locks are.
const NOTHING_MORE: &str = r#"
for (const [owner, names] of [
  [window, ["RTCPeerConnection", "webkitRTCPeerConnection", "alert", "confirm", "prompt", "print", "indexedDB", "caches", "EyeDropper", "documentPictureInPicture", "webkitRequestFileSystem", "webkitResolveLocalFileSystemURL"]],
  [document, ["execCommand", "open", "write", "writeln"]],
  [navigator, ["clipboard", "storage", "storageBuckets", "webkitTemporaryStorage", "webkitPersistentStorage", "serviceWorker"]],
]) {
  for (const name of names) {
    for (let holder = owner; holder; holder = Object.getPrototypeOf(holder)) delete holder[name];
    Object.defineProperty(owner, name, { value: undefined, writable: false, configurable: false });
  }
}
{
  // Taken now, as the page may put its own in their place.
  const { apply } = Reflect;
  const { preventDefault, stopImmediatePropagation } = Event.prototype;
  const refuse = (event) => {
    apply(preventDefault, event, []);
    apply(stopImmediatePropagation, event, []);
  };
  window.addEventListener("dragstart", refuse, true);
}
"#;

/// Keeps our own pages from even beginning to go elsewhere. Refused later, in the web view's own event, a visit's request may
/// have been sent by then, which Microsoft's description of that event allows. What the program itself loads, this doesn't see.
/// Only a first hurdle: a page that fills the stack before it goes leaves no room for this to run.
const NO_LEAVING: &str = r#"
if (window.navigation) {
  // Taken now, as the page may put its own in their place.
  const { apply } = Reflect;
  const { preventDefault, stopImmediatePropagation } = Event.prototype;
  const reads = (of, name) => Object.getOwnPropertyDescriptor(of.prototype, name).get;
  const destination = reads(NavigateEvent, "destination");
  const sameDocument = reads(NavigationDestination, "sameDocument");
  window.navigation.addEventListener("navigate", (event) => {
    if (apply(sameDocument, apply(destination, event, []), [])) return;
    /* the lock test */
    apply(preventDefault, event, []);
    apply(stopImmediatePropagation, event, []);
  });
}
"#;

/// The lock test alone has a way past, to try the locks behind this one.
fn no_leaving() -> String {
    let past = if cfg!(feature = "lock-test") {
        "if (window.pastTheFirstLock) return;"
    } else {
        ""
    };
    NO_LEAVING.replace("/* the lock test */", past)
}

/// Every window begins here. Whatever its page, it opens no other window, downloads nothing and is given no permission.
/// The library's own arguments for the web view turn SmartScreen off: one more reason to refuse every download.
pub fn builder<'a>(
    app: &'a AppHandle,
    label: &'static str,
    page: WebviewUrl,
) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    WebviewWindowBuilder::new(app, label, page)
        .on_new_window(move |address, _| {
            logging::refused(label, "a new window", address.as_str());
            NewWindowResponse::Deny
        })
        .on_download(move |_, event| {
            if let DownloadEvent::Requested { url, .. } = event {
                logging::refused(label, "a download", url.as_str());
            }
            false
        })
        .on_permission_request(move |_, _| {
            logging::refused(label, "a permission", "");
            PermissionResponse::Deny
        })
        .initialization_script_for_all_frames(NO_FILE_PICKERS)
}

/// Creates and locks a window with a page of ours.
fn create(window: WebviewWindowBuilder<'_, Wry, AppHandle>) -> tauri::Result<WebviewWindow> {
    let window = window.build()?;
    tracing::info!(label = window.label(), "created a window");
    let told = window.clone();
    let dev_url = window.config().build.dev_url.clone();
    let dev_url = dev_url.filter(|_| tauri::is_dev());
    let reach = move |address: &str| may_reach(address, dev_url.as_ref());
    let asked = platform::lock_page(&window, Some(reach), move |locked| locks(&told, locked));
    if let Err(error) = asked {
        locks(&window, Err(std::io::Error::other(error)));
    }
    Ok(window)
}

/// The page's process is a new one, after a crash.
pub fn lock_again(window: &WebviewWindow) {
    let told = window.clone();
    let asked = platform::lock_files(window, move |locked| locks(&told, locked));
    if let Err(error) = asked {
        locks(window, Err(std::io::Error::other(error)));
    }
}

/// Our own page is there without its locks too, but gets no screens of the site's until it has them (`screens::load`).
fn locks(window: &WebviewWindow, locked: std::io::Result<()>) {
    if let Err(error) = &locked {
        tracing::warn!(%error, label = window.label(), "could not lock a page");
    }
    pages::locked(window.app_handle(), window.label(), locked.is_ok());
}

/// A window showing our own page `ui/<label>.html`, which it can't leave.
fn bundled<'a>(
    app: &'a AppHandle,
    label: &'static str,
) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    let page = WebviewUrl::App(format!("{label}.html").into());
    let dev_url = app.config().build.dev_url.clone();
    let page = builder(app, label, page).initialization_script_for_all_frames(NOTHING_MORE);
    let page = page.initialization_script_for_all_frames(no_leaving());
    let page = page.on_page_load(move |window, load| {
        if let PageLoadEvent::Started = load.event() {
            pages::loaded(window.app_handle(), label);
        }
    });
    page.on_navigation(move |url| {
        let dev_url = dev_url.as_ref().filter(|_| tauri::is_dev());
        let ours = is_our_page(url, label, dev_url, cfg!(windows));
        if !ours {
            logging::refused(label, "leaving the app's pages", url.as_str());
        }
        ours
    })
}

/// Loads the window's own page anew, by its address. A page can call itself by another without going there
/// (`history.replaceState`): reloading that would be refused, and so leave a hostile page where it is.
pub fn load(window: &WebviewWindow, label: &str) -> tauri::Result<()> {
    let dev_url = window.config().build.dev_url.clone();
    let dev_url = dev_url.as_ref().filter(|_| tauri::is_dev());
    window.navigate(address_of(label, dev_url, cfg!(windows))?)
}

fn address_of(label: &str, dev_url: Option<&Url>, on_windows: bool) -> tauri::Result<Url> {
    let origin = match dev_url {
        Some(dev_url) => dev_url.as_str(),
        None if on_windows => "http://tauri.localhost/",
        None => "tauri://localhost/",
    };
    let address = Url::parse(origin).and_then(|origin| origin.join(&format!("/{label}.html")));
    address.map_err(tauri::Error::InvalidUrl)
}

/// What a page of ours may ask of anyone: itself and the program, by the names that Windows' web view has for them, and the
/// icon server. As its CSP says, but held by the program, and for visits too.
fn may_reach(address: &str, dev_url: Option<&Url>) -> bool {
    let Ok(url) = Url::parse(address) else {
        return false;
    };
    if dev_url.is_some_and(|dev_url| dev_url.origin() == url.origin()) {
        return true;
    }
    let is_plain = url.port().is_none() && url.username().is_empty() && url.password().is_none();
    let hosts: &[&str] = match url.scheme() {
        "http" => &["tauri.localhost", "ipc.localhost"],
        "https" => &["cdn.rumbagh.app"],
        _ => &[],
    };
    is_plain && url.host_str().is_some_and(|host| hosts.contains(&host))
}

/// The window's own page, and no other of ours: the overlay's screen must not pass settings off as its own.
fn is_our_page(url: &Url, label: &str, dev_url: Option<&Url>, on_windows: bool) -> bool {
    let is_own = url.path() == format!("/{label}.html");
    let is_here = match dev_url {
        Some(dev_url) => url.origin() == dev_url.origin(),
        None if on_windows => {
            matches!(url.scheme(), "http" | "https")
                && url.host_str() == Some("tauri.localhost")
                && url.port().is_none()
        }
        None => url.scheme() == "tauri",
    };
    is_own && is_here
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_opens_beside_the_overlay_where_there_is_room() {
        let area = Bounds {
            x: 100,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let size = (676, 519);
        let overlay = |x, y| Bounds {
            x,
            y,
            width: 360,
            height: 480,
        };
        // In a corner it leaves the middle free.
        assert_eq!(beside(area, overlay(108, 8), size), (722, 280));
        for x in [700, 900, 1200] {
            let (left, _) = beside(area, overlay(x, 300), size);
            assert!(left >= area.x && left + size.0 <= area.x + area.width);
            assert!(left + size.0 <= x || left >= x + 360, "{x}: {left}");
        }
        // Without room it is still within the monitor.
        let small = Bounds { width: 700, ..area };
        let (left, _) = beside(small, overlay(300, 300), size);
        assert!((100..=124).contains(&left));
    }

    #[test]
    fn our_pages_reach_only_us_and_the_icons() {
        for address in [
            "http://tauri.localhost/overlay.html",
            "http://ipc.localhost/get_view",
            "https://cdn.rumbagh.app/icons/1.webp",
        ] {
            assert!(may_reach(address, None), "{address}");
        }
        for address in [
            "http://localhost:8787/arrived",
            "https://cdn.rumbagh.app.attacker.example/",
            "https://cdn.rumbagh.app:8443/",
            "https://x@cdn.rumbagh.app/",
            "http://cdn.rumbagh.app/",
            "https://rumbagh.app/",
            "http://192.168.0.1/",
            "https://xn--a.attacker.example/",
            "file:///C:/Windows/win.ini",
            "",
        ] {
            assert!(!may_reach(address, None), "{address}");
        }
        let dev_url = Url::parse("http://localhost:1420").unwrap();
        assert!(may_reach("http://localhost:1420/src/a.ts", Some(&dev_url)));
    }

    #[test]
    fn our_windows_show_only_our_pages() {
        let ours = |address: &str, on_windows| {
            Url::parse(address).is_ok_and(|url| is_our_page(&url, "overlay", None, on_windows))
        };
        for (address, on_windows) in [
            ("http://tauri.localhost/overlay.html", true),
            ("tauri://localhost/overlay.html", false),
        ] {
            assert!(ours(address, on_windows));
            let to_load = address_of("overlay", None, on_windows).unwrap();
            assert_eq!(to_load.as_str(), address);
        }
        for address in [
            "http://tauri.localhost/settings.html",
            "tauri://localhost/settings.html",
            "https://rumbagh.app/overlay.html",
            "https://tauri.localhost.attacker.example/overlay.html",
            "http://tauri.localhost:8787/overlay.html",
            "http://localhost:1420/overlay.html",
            "http://localhost:8787/hostile.exe",
            "about:blank",
            "file:///C:/Windows/System32/calc.exe",
            "file://attacker.example/share/x.exe",
            "ms-calculator:",
            "search-ms:query=x",
        ] {
            assert!(!ours(address, true), "{address}");
            assert!(!ours(address, false), "{address}");
        }
    }
}
