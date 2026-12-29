//! The only file with unsafe code and Win32 calls.
//!
//! Never call anything that sends input, hooks it, opens another process or reads the screen.
#![allow(unsafe_code)]

use std::sync::Once;

use tauri::image::Image;
use tauri::{AppHandle, Manager, WebviewWindow};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_DOCUMENT,
    ICoreWebView2, ICoreWebView2_2, ICoreWebView2_4, ICoreWebView2_13, ICoreWebView2_18,
    ICoreWebView2_19, ICoreWebView2_22,
};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, DownloadStartingEventHandler,
    LaunchingExternalUriSchemeEventHandler, NavigationStartingEventHandler,
    ProcessFailedEventHandler, WebResourceRequestedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, HWND, LPARAM, LRESULT, POINT, RECT, WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState, SetWindowSubclass,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GW_HWNDNEXT, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetCursorPos,
    GetForegroundWindow, GetSystemMetrics, GetTopWindow, GetWindow, GetWindowInfo,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, HWND_NOTOPMOST,
    HWND_TOPMOST, IsIconic, IsWindowVisible, SM_CXSMICON, STYLESTRUCT, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WINDOWINFO, WM_STYLECHANGING,
    WS_DISABLED, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT,
};
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR, w};

use super::{
    ActualOverlay, Bounds, Change, Failure, GAME_CLASS, GAME_TITLE, GameWindow, Look, NearMisses,
    OverlayState, WindowId, cancel_unreadable, empty_refused_downloads,
};
use crate::logging;

/// The longest class name Windows allows, and more than enough of a title.
const NAME_LENGTH: usize = 256;

impl From<RECT> for Bounds {
    fn from(rect: RECT) -> Self {
        Self {
            x: rect.left,
            y: rect.top,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
        }
    }
}

impl From<HWND> for WindowId {
    fn from(hwnd: HWND) -> Self {
        Self(hwnd.0 as isize)
    }
}

impl WindowId {
    fn hwnd(self) -> HWND {
        HWND(self.0 as *mut _)
    }
}

/// Keeps one of our windows out of Alt+Tab and the taskbar for as long as it lives. The window library asks for the
/// opposite each time it shows or hides one, so the style is mended while it is being set.
pub fn keep_out_of_switcher(window: &WebviewWindow) -> tauri::Result<()> {
    let id = id_of(window)?;
    let label = window.label().to_owned();
    // Only the thread of a window may take part in its messages.
    window.run_on_main_thread(move || {
        let hwnd = id.hwnd();
        // SAFETY: `hwnd` is our own window, on this thread; one that is gone makes the calls fail. The procedure lives
        // as long as the program and is given no data.
        let style = unsafe {
            if !SetWindowSubclass(hwnd, Some(mend_style), MEND_STYLE, 0).as_bool() {
                tracing::warn!(label, "it may show in Alt+Tab");
            }
            let old = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, out_of_switcher(old) as isize);
            GetWindowLongPtrW(hwnd, GWL_EXSTYLE)
        };
        tracing::info!(
            label,
            ex_style = format_args!("{style:#x}"),
            "keeps out of Alt+Tab"
        );
    })
}

fn out_of_switcher(ex_style: u32) -> u32 {
    ex_style & !WS_EX_APPWINDOW.0 | WS_EX_TOOLWINDOW.0
}

/// Our part in the messages of our own window, by this number.
const MEND_STYLE: usize = 1;

unsafe extern "system" fn mend_style(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if message == WM_STYLECHANGING && wparam.0 as i32 == GWL_EXSTYLE.0 {
        // SAFETY: with this message Windows gives a STYLESTRUCT that is ours to change until we return.
        if let Some(styles) = unsafe { (lparam.0 as *mut STYLESTRUCT).as_mut() } {
            styles.styleNew = out_of_switcher(styles.styleNew);
        }
    }
    // SAFETY: passes on what Windows gave us.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

/// The locks on whatever page the window shows, now or later. `reach` says what it may ask of anyone; without it, all. `done` hears once all are there, or why not; never, if
/// the window goes first or the web view doesn't answer.
pub fn lock_page(
    window: &WebviewWindow,
    reach: Option<impl Fn(&str) -> bool + Send + 'static>,
    done: impl FnOnce(std::io::Result<()>) + Send + 'static,
) -> tauri::Result<()> {
    let label = window.label().to_owned();
    let downloads = HSTRING::from(empty_refused_downloads(window.app_handle())?.as_path());
    window.with_webview(move |webview| {
        // SAFETY: we are on the web view's own thread, and `webview` keeps it alive.
        let page = unsafe { webview.controller().CoreWebView2() };
        let locked = page.and_then(|page| {
            refuse_downloads(&page, &downloads)?;
            if let Some(reach) = reach {
                refuse_requests(&page, label.clone(), reach)?;
            }
            refuse_unreadable(&page, label.clone())?;
            refuse_other_programs(&page, label)?;
            Ok(page)
        });
        match locked {
            Ok(page) => refuse_file_choosers(&page, done),
            Err(error) => done(Err(error.into())),
        }
    })
}

/// The last of them alone, for a page whose process is a new one: the web view should have kept it, but nobody promises that.
pub fn lock_files(
    window: &WebviewWindow,
    done: impl FnOnce(std::io::Result<()>) + Send + 'static,
) -> tauri::Result<()> {
    window.with_webview(move |webview| {
        // SAFETY: we are on the web view's own thread, and `webview` keeps it alive.
        match unsafe { webview.controller().CoreWebView2() } {
            Ok(page) => refuse_file_choosers(&page, done),
            Err(error) => done(Err(error.into())),
        }
    })
}

/// Has the web view cancel every dialog that would let the player choose a file or a folder for the page, before it shows.
/// The only use of the developer tools' protocol: `Page.enable` does nothing by itself, but without it the other is
/// taken and has no effect. A web view too old for `cancel` leaves it out, and shows no dialog either.
///
/// A frame from another site is a target of its own, which this doesn't cover. Our own pages can have none (`frame-src 'none'`);
/// a page in the sign-in window can.
fn refuse_file_choosers(
    page: &ICoreWebView2,
    done: impl FnOnce(std::io::Result<()>) + Send + 'static,
) {
    let same = page.clone();
    let enabled =
        CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |enabled, _| {
            if let Err(error) = enabled {
                done(Err(error.into()));
                return Ok(());
            }
            let refuses =
                CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|refuses, _| {
                    done(refuses.map_err(std::io::Error::from));
                    Ok(())
                }));
            let how = w!(r#"{"enabled":true,"cancel":true}"#);
            // SAFETY: `same` is alive and on this thread. The texts live for good.
            unsafe {
                same.CallDevToolsProtocolMethod(
                    w!("Page.setInterceptFileChooserDialog"),
                    how,
                    &refuses,
                )
            }
        }));
    // SAFETY: `page` is alive and on this thread. The texts live for good.
    let asked = unsafe { page.CallDevToolsProtocolMethod(w!("Page.enable"), w!("{}"), &enabled) };
    if let Err(error) = asked {
        tracing::error!(%error, "could not ask the web view to refuse file dialogs");
    }
}

/// Cancels going to an address that the window library would let through without asking us. The library sets its answer
/// for every address, so ours must come after it: Windows calls the handlers in the order they were added.
fn refuse_unreadable(page: &ICoreWebView2, label: String) -> windows::core::Result<()> {
    let handler = NavigationStartingEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        // SAFETY: `args` is alive during the event.
        let address = address(|to| unsafe { args.Uri(to) });
        // SAFETY: as above.
        if cancel_unreadable(&address, || unsafe { args.SetCancel(true) })? {
            logging::refused(&label, "an address that can't be read", &address);
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: `page` is alive and on this thread. It keeps the handler for as long as it lives.
    unsafe { page.add_NavigationStarting(&handler, &raw mut token) }
}

/// Has downloads begin in a folder of ours: what a page sends is written there before anyone is asked, and taken away once it
/// is refused. And refuses each again, as the window library's own handler doesn't if it can't read the address.
fn refuse_downloads(page: &ICoreWebView2, folder: &HSTRING) -> windows::core::Result<()> {
    let handler = DownloadStartingEventHandler::create(Box::new(|_, args| {
        let Some(args) = args else { return Ok(()) };
        // SAFETY: `args` is alive during the event.
        unsafe {
            args.SetCancel(true)?;
            args.SetHandled(true)
        }
    }));
    let mut token = 0;
    // SAFETY: `page` is alive and on this thread, and keeps the handler for as long as it lives. The text outlives the call.
    unsafe {
        let profile = page.cast::<ICoreWebView2_13>()?.Profile()?;
        profile.SetDefaultDownloadFolderPath(folder)?;
        page.cast::<ICoreWebView2_4>()?
            .add_DownloadStarting(&handler, &raw mut token)
    }
}

/// Answers every request to anywhere else itself, with nothing, instead of having it sent. A visit's too, which may be on its
/// way before the event that cancels it is over. Connecting to a server ahead of any request isn't one: this doesn't see it.
/// That stays open on purpose: `preconnect` and the look-up of names could only be closed by an argument for the web view
/// (`--host-resolver-rules`), and signing in would then need a second browser.
///
/// Microsoft's documents say that a request waits for this answer, not that an early one keeps a visit's from being sent: only
/// the lock test shows that ("past the first lock").
///
/// Not those of shared and service workers: Windows may tell every web view of them, whosever they are. Our pages can start none.
fn refuse_requests(
    page: &ICoreWebView2,
    label: String,
    reach: impl Fn(&str) -> bool + 'static,
) -> windows::core::Result<()> {
    // SAFETY: `page` is alive and on this thread.
    let web_view = unsafe { page.cast::<ICoreWebView2_2>()?.Environment() }?;
    // SAFETY: only ever called on this thread. The texts live for good.
    let refusal =
        move || unsafe { web_view.CreateWebResourceResponse(None, 403, w!("Refused"), w!("")) };
    // If it can't be made, the page isn't locked.
    refusal()?;
    let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        // SAFETY: `args` is alive during the event.
        let address = address(|to| unsafe { args.Request()?.Uri(to) });
        if reach(&address) {
            return Ok(());
        }
        // SAFETY: as above.
        unsafe { args.SetResponse(&refusal()?) }?;
        logging::refused(&label, "a request to elsewhere", &address);
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: `page` is alive and on this thread, and keeps the handler for as long as it lives. The text lives for good.
    unsafe {
        page.add_WebResourceRequested(&handler, &raw mut token)?;
        page.cast::<ICoreWebView2_22>()?
            .AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_DOCUMENT,
            )
    }
}

/// Cancels every link that Windows would start another program for, before the player is asked.
fn refuse_other_programs(page: &ICoreWebView2, label: String) -> windows::core::Result<()> {
    let handler = LaunchingExternalUriSchemeEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        // SAFETY: `args` is alive during the event.
        unsafe { args.SetCancel(true) }?;
        // SAFETY: as above.
        let address = address(|to| unsafe { args.Uri(to) });
        logging::refused(&label, "another program", &address);
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: `page` is alive and on this thread. It keeps the handler for as long as it lives.
    unsafe {
        page.cast::<ICoreWebView2_18>()?
            .add_LaunchingExternalUriScheme(&handler, &raw mut token)
    }
}

/// The address an event tells of. Empty if it doesn't, which is no address either.
fn address(read: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>) -> String {
    let mut text = PWSTR::null();
    match read(&raw mut text) {
        Ok(()) => take_pwstr(text),
        Err(_) => String::new(),
    }
}

/// Tells of each time that something of this window's page stops, in the web view's own event.
pub fn watch_page(
    window: &WebviewWindow,
    failed: impl Fn(Failure) + Send + 'static,
) -> tauri::Result<()> {
    let label = window.label().to_owned();
    window.with_webview(move |webview| {
        let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            // SAFETY: `args` is alive during the event, and `kind` outlives the call.
            unsafe { args.ProcessFailedKind(&raw mut kind) }?;
            match kind {
                COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => failed(Failure::Browser),
                COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => failed(Failure::Page),
                COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE => {
                    failed(Failure::Silent);
                }
                // The web view starts these again by itself.
                other => tracing::warn!(label, kind = other.0, "a helper of the web view ended"),
            }
            Ok(())
        }));
        let mut token = 0;
        // SAFETY: we are on the web view's own thread, and `webview` keeps it alive. It keeps the handler as long as it lives.
        let watched = unsafe {
            let page = webview.controller().CoreWebView2();
            page.and_then(|page| page.add_ProcessFailed(&handler, &raw mut token))
        };
        if let Err(error) = watched {
            tracing::warn!(%error, "would not hear of a crash of a page");
        }
    })
}

static NO_MEMORY_LEVEL: Once = Once::new();

/// Has the web view of a window hold little memory, or as much as it likes. Its page goes on either way, with its timers and
/// sounds. `saves` is asked on the main thread as it is done, so that an older wish never undoes a newer one. From there it
/// is done at once.
pub fn set_memory(
    window: &WebviewWindow,
    saves: impl FnOnce() -> bool + Send + 'static,
) -> tauri::Result<()> {
    let label = window.label().to_owned();
    window.with_webview(move |webview| {
        // SAFETY: we are on the web view's own thread, and `webview` keeps it alive.
        let page = unsafe { webview.controller().CoreWebView2() };
        let page = match page.and_then(|page| page.cast::<ICoreWebView2_19>()) {
            Ok(page) => page,
            Err(error) => {
                NO_MEMORY_LEVEL.call_once(
                    || tracing::info!(%error, "this WebView2 is too old to be told to save memory"),
                );
                return;
            }
        };
        let saves = saves();
        let level = if saves {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        };
        // SAFETY: `page` is alive and on this thread, and takes a number.
        match unsafe { page.SetMemoryUsageTargetLevel(level) } {
            Ok(()) => tracing::info!(label, saves, "told a web view whether to save memory"),
            Err(error) => {
                tracing::warn!(%error, label, saves, "a web view's memory stays as it is")
            }
        }
    })
}

/// Where the mouse is, in physical pixels of the whole desktop. It only reads a place, never buttons or keys. None while
/// Windows shows a screen of its own.
pub fn cursor(_overlay: &WebviewWindow) -> Option<(i32, i32)> {
    let mut point = POINT::default();
    // SAFETY: `point` outlives the call.
    unsafe { GetCursorPos(&raw mut point) }.ok()?;
    Some((point.x, point.y))
}

/// Shows, hides, moves and restyles the overlay without activating it, and puts it on top of everything if asked. The
/// lookup may lie above it otherwise. It touches only what differs, as each of these may show.
///
/// Clicks pass through to another program's window only with both `WS_EX_TRANSPARENT` and `WS_EX_LAYERED`: they come and go
/// together.
pub fn apply_overlay(
    window: &WebviewWindow,
    state: OverlayState,
    raise: bool,
) -> tauri::Result<Change> {
    let hwnd = window.hwnd()?;
    let bounds = state.bounds;
    let mut rect = RECT::default();
    let mut change = Change::default();
    // SAFETY: `hwnd` is our own window, alive while `window` is, and `rect` outlives the call.
    unsafe {
        let old = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
        let pass = WS_EX_TRANSPARENT | WS_EX_LAYERED;
        let mut new = old | WS_EX_NOACTIVATE;
        if state.click_through {
            new |= pass;
        } else {
            new &= !pass;
        }
        if new != old {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new.0 as isize);
            change.styles = Some((old.0, new.0));
        }
        GetWindowRect(hwnd, &raw mut rect).map_err(std::io::Error::from)?;
        change.moved = Bounds::from(rect) != bounds;
        change.raised = raise;
        if change.moved || raise {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                if raise {
                    SWP_NOACTIVATE
                } else {
                    SWP_NOACTIVATE | SWP_NOZORDER
                },
            )
            .map_err(std::io::Error::from)?;
        }
        if IsWindowVisible(hwnd).as_bool() != state.visible {
            change.toggled = true;
            // Its answer is whether the window was visible before, not whether it worked.
            let _ = ShowWindow(
                hwnd,
                if state.visible {
                    SW_SHOWNOACTIVATE
                } else {
                    SW_HIDE
                },
            );
        }
    }
    Ok(change)
}

/// The overlay as Windows has it now, whoever changed it.
pub fn overlay_state(window: &WebviewWindow) -> tauri::Result<ActualOverlay> {
    let hwnd = window.hwnd()?;
    let mut rect = RECT::default();
    // SAFETY: `hwnd` is our own window, alive while `window` is, and `rect` outlives the call.
    let (style, visible) = unsafe {
        GetWindowRect(hwnd, &raw mut rect).map_err(std::io::Error::from)?;
        (
            WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32),
            IsWindowVisible(hwnd).as_bool(),
        )
    };
    Ok(ActualOverlay {
        state: OverlayState {
            visible,
            click_through: style.contains(WS_EX_TRANSPARENT | WS_EX_LAYERED),
            bounds: rect.into(),
        },
        topmost: style.contains(WS_EX_TOPMOST),
    })
}

/// Gives one of our windows the keyboard, directly in answer to a hotkey, the tray or a click.
/// Returns false if Windows refused, which is final.
pub fn focus(window: &WebviewWindow) -> tauri::Result<bool> {
    let id = id_of(window)?;
    // SAFETY: a plain request, for our own window, that Windows is free to refuse.
    let granted = unsafe { SetForegroundWindow(id.hwnd()) }.as_bool();
    tracing::info!(label = window.label(), granted, "asked for the focus");
    Ok(granted)
}

/// Lays one of our ordinary windows over the others without the keyboard, for when Windows refused that: the player sees it
/// and can click it. It doesn't stay on top.
pub fn raise(window: &WebviewWindow) -> tauri::Result<()> {
    let hwnd = window.hwnd()?;
    for place in [HWND_TOPMOST, HWND_NOTOPMOST] {
        let as_it_is = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // SAFETY: `hwnd` is our own window, alive while `window` is.
        unsafe { SetWindowPos(hwnd, Some(place), 0, 0, 0, 0, as_it_is) }
            .map_err(std::io::Error::from)?;
    }
    Ok(())
}

/// Gives the focus back to the window that had it, the game's as a rule. Returns false if Windows refused.
pub fn focus_window(window: WindowId) -> bool {
    // SAFETY: a plain request that Windows is free to refuse; it does for a window that is gone.
    unsafe { SetForegroundWindow(window.hwnd()) }.as_bool()
}

/// Gives the page of a window that is already in front the keyboard. This only tells the web view, unlike the calls of
/// the same name on windows, which may press a key.
pub fn focus_page(window: &WebviewWindow) -> tauri::Result<()> {
    let page: &tauri::Webview = window.as_ref();
    page.set_focus()
}

pub fn is_minimised(window: WindowId) -> bool {
    // SAFETY: takes a handle by value; a window that is gone isn't minimised.
    unsafe { IsIconic(window.hwnd()) }.as_bool()
}

/// More windows than this nobody has. Their order may change while we go through them, which could go on for ever.
const MOST_WINDOWS: usize = 5_000;
/// An overlap of so many pixels or less is the see-through border of a window beside it.
const BORDER: i32 = 32;

/// Whether another program's window lies over the game. What stays on top of everything, like the taskbar, doesn't count.
pub fn is_covered(game: WindowId, area: Bounds) -> bool {
    // SAFETY: takes no window: the topmost of all.
    let mut next = unsafe { GetTopWindow(None) };
    for _ in 0..MOST_WINDOWS {
        let Ok(hwnd) = next else { return false };
        if hwnd == game.hwnd() {
            return false;
        }
        if lies_over(hwnd, area) {
            return true;
        }
        // SAFETY: takes a handle by value. After one that is gone there is none.
        next = unsafe { GetWindow(hwnd, GW_HWNDNEXT) };
    }
    false
}

fn lies_over(hwnd: HWND, area: Bounds) -> bool {
    let mut cloaked = 0_u32;
    // SAFETY: takes handles by value, and the last a number as large as we say. Of a window that is gone nothing is said.
    let shows = unsafe {
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of_val(&cloaked) as u32,
        );
        IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && cloaked == 0
    };
    if !shows {
        return false;
    }
    let look = look_of(hwnd.into());
    let overlap = |from: i32, long: i32, other: i32, other_long: i32| {
        (from + long).min(other + other_long) - from.max(other)
    };
    let own = look.area;
    !look.ours
        && !look.unusable
        && look.ex_style & WS_EX_TOPMOST.0 == 0
        && overlap(own.x, own.width, area.x, area.width) > BORDER
        && overlap(own.y, own.height, area.y, area.height) > BORDER
}

/// One of our own windows, to know it by later. Not for the game's.
pub fn id_of(window: &WebviewWindow) -> tauri::Result<WindowId> {
    Ok(window.hwnd()?.into())
}

/// Finds the game's window by its class and title. `_screen` is for other systems.
pub fn find_game(_screen: Option<Bounds>) -> Option<GameWindow> {
    let hwnd = find(Some(GAME_CLASS), Some(GAME_TITLE))?;
    let mut info = WINDOWINFO {
        cbSize: size_of::<WINDOWINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` says its own size and outlives the call. A window that is gone gives an error.
    unsafe { GetWindowInfo(hwnd, &raw mut info) }.ok()?;
    Some(GameWindow {
        id: hwnd.into(),
        class: class_of(hwnd.into()),
        title: title_of(hwnd),
        area: info.rcClient.into(),
        minimised: is_minimised(hwnd.into()),
        style: info.dwStyle.0,
        ex_style: info.dwExStyle.0,
    })
}

fn find(class: Option<&str>, title: Option<&str>) -> Option<HWND> {
    let (class, title) = (class.map(HSTRING::from), title.map(HSTRING::from));
    let pointer = |text: &Option<HSTRING>| {
        text.as_ref()
            .map_or(PCWSTR::null(), |text| PCWSTR(text.as_ptr()))
    };
    // SAFETY: both strings end in a zero and live until the end of this function.
    unsafe { FindWindowW(pointer(&class), pointer(&title)) }.ok()
}

/// The window in front, of whatever program. None for a moment while the focus moves.
pub fn foreground() -> Option<WindowId> {
    // SAFETY: takes nothing and gives a handle or null.
    let hwnd = unsafe { GetForegroundWindow() };
    (!hwnd.is_invalid()).then(|| hwnd.into())
}

pub fn class_of(window: WindowId) -> String {
    let mut name = [0; NAME_LENGTH];
    // SAFETY: writes at most the length of the slice it is given.
    let length = unsafe { GetClassNameW(window.hwnd(), &mut name) };
    text(&name, length)
}

/// Reads what Windows keeps of any window; asks the other program nothing.
pub fn look_of(window: WindowId) -> Look {
    let hwnd = window.hwnd();
    let mut area = RECT::default();
    let mut program = 0;
    // SAFETY: both outlive the calls. For a window that is gone they stay as they are.
    let (style, ex_style) = unsafe {
        let _ = GetWindowRect(hwnd, &raw mut area);
        GetWindowThreadProcessId(hwnd, Some(&raw mut program));
        (
            WINDOW_STYLE(GetWindowLongPtrW(hwnd, GWL_STYLE) as u32),
            WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32),
        )
    };
    Look {
        class: class_of(window),
        ex_style: ex_style.0,
        area: area.into(),
        ours: program == std::process::id(),
        unusable: style.contains(WS_DISABLED)
            || ex_style.contains(WS_EX_TRANSPARENT)
            || ex_style.contains(WS_EX_NOACTIVATE),
    }
}

/// Reads what Windows keeps of the title; asks the other program nothing.
fn title_of(hwnd: HWND) -> String {
    let mut name = [0; NAME_LENGTH];
    // SAFETY: writes at most the length of the slice it is given.
    let length = unsafe { GetWindowTextW(hwnd, &mut name) };
    text(&name, length)
}

fn text(buffer: &[u16], length: i32) -> String {
    let length = usize::try_from(length).unwrap_or(0);
    String::from_utf16_lossy(buffer.get(..length).unwrap_or_default())
}

pub fn near_misses() -> NearMisses {
    NearMisses {
        title_alone: find(None, Some(GAME_TITLE)).map(|hwnd| class_of(hwnd.into())),
        class_alone: find(Some(GAME_CLASS), None).is_some(),
    }
}

/// What Windows would tell a program about to show a notification: among others, that a game has the screen to
/// itself. It only reads a state. A game set to Fullscreen may show as Borderless all the same: that is the good case.
pub fn notification_state() -> Option<i32> {
    // SAFETY: takes nothing and gives a number.
    let state = unsafe { SHQueryUserNotificationState() };
    state.ok().map(|state| state.0)
}

pub fn is_exclusive(notification_state: Option<i32>) -> bool {
    notification_state == Some(QUNS_RUNNING_D3D_FULL_SCREEN.0)
}

// Declared here, as the feature of `windows` that has it also gives access to loading libraries.
windows::core::link!("kernel32.dll" "system" fn SetDefaultDllDirectories(folders: u32) -> windows::core::BOOL);
const WINDOWS_OWN_FOLDER: u32 = 0x800;

/// From here on Windows looks for a library that anything in this program names without a folder only in its own
/// folder, never beside the program, where a page may have put one. Returns false if it won't.
pub fn only_system_libraries() -> bool {
    // SAFETY: takes a number.
    unsafe { SetDefaultDllDirectories(WINDOWS_OWN_FOLDER) }.as_bool()
}

/// The program's icon at the size that the tray draws. The window's is larger: shrunk to 16 pixels its eyes blur.
pub fn tray_icon(app: &AppHandle) -> Option<Image<'_>> {
    // SAFETY: takes no pointers. It answers 0 when it fails.
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) };
    let size = u32::try_from(size).ok().filter(|size| *size > 0);
    size.and_then(|size| Image::from_app_icon_resource(size).ok())
        .or_else(|| app.default_window_icon().cloned())
}

/// Lets a program without a console of its own print to the one it was started from. It then ends when that one does.
pub fn attach_console() {
    // SAFETY: takes no pointers. It fails when there is no such console, and then nothing is printed.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

/// What Windows starts as the player signs in to it: a name for each, and the command line.
const STARTED: &HSTRING = windows::core::h!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Under the same name there, the Task Manager keeps whether the player turned it off. The first byte is odd then.
const APPROVED: &HSTRING = windows::core::h!(
    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run"
);

/// The command line that Windows starts under this name. None: it starts nothing.
pub fn started_with_windows(name: &str) -> Option<String> {
    let name = HSTRING::from(name);
    let mut approved = [0_u8; 32];
    let mut size = approved.len() as u32;
    // SAFETY: the texts end in a zero and live until the call is over, and so do the buffer, as long as we say, and `size`.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            APPROVED,
            &name,
            RRF_RT_REG_BINARY,
            None,
            Some(approved.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    if read.is_ok() && approved[0] % 2 == 1 {
        return None;
    }
    let mut command = [0_u16; 1024];
    let mut size = size_of_val(&command) as u32;
    // SAFETY: as above.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            STARTED,
            &name,
            RRF_RT_REG_SZ,
            None,
            Some(command.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    let length = command.iter().position(|unit| *unit == 0)?;
    read.is_ok().then(|| text(&command, length as i32))
}

/// Has Windows start this command line, or nothing any more. What the Task Manager was told about it before is over.
pub fn start_with_windows(name: &str, command: Option<&str>) -> std::io::Result<()> {
    let name = HSTRING::from(name);
    let gone = |answer: WIN32_ERROR| {
        if answer == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        answer.ok().map_err(std::io::Error::from)
    };
    // SAFETY: the texts end in a zero and live until the calls are over, the command as long as we say, its zero included.
    unsafe {
        gone(RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, &name))?;
        let Some(command) = command else {
            return gone(RegDeleteKeyValueW(HKEY_CURRENT_USER, STARTED, &name));
        };
        let command = HSTRING::from(command);
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            STARTED,
            &name,
            REG_SZ.0,
            Some(command.as_ptr().cast()),
            ((command.len() + 1) * size_of::<u16>()) as u32,
        )
    }
    .ok()
    .map_err(std::io::Error::from)
}
