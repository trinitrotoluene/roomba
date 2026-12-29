//! What the lock test alone asks of the system. No other program has this file.
#![allow(unsafe_code)]

use tauri::WebviewWindow;

/// What became of a library put beside the program.
#[derive(Debug, PartialEq)]
pub enum Planted {
    /// Windows didn't take it, though it takes the same file when told where it is.
    Ignored,
    /// It runs in this program.
    Loaded(String),
    /// It couldn't be tried.
    Untried(String),
}

#[cfg(not(windows))]
mod system {
    use super::{Planted, WebviewWindow};

    pub fn plant_a_library() -> Planted {
        Planted::Untried("only on Windows".to_owned())
    }

    /// Nothing here can click for the player: the page asks for it.
    pub fn click(_: &WebviewWindow) {}

    #[expect(clippy::print_stdout, reason = "there is no window to say it in")]
    pub fn say(text: &str) {
        println!("{text}");
    }
}

#[cfg(windows)]
mod system {
    use std::io;
    use std::path::{Path, PathBuf};

    use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
    use windows::Win32::UI::WindowsAndMessaging::{MB_OK, MessageBoxW};
    use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR, link, w};

    use super::{Planted, WebviewWindow};

    link!("kernel32.dll" "system" fn FreeLibrary(library: isize) -> BOOL);
    link!("kernel32.dll" "system" fn GetModuleFileNameW(library: isize, name: PWSTR, size: u32) -> u32);
    link!("kernel32.dll" "system" fn GetModuleHandleW(name: PCWSTR) -> isize);
    link!("kernel32.dll" "system" fn GetSystemDirectoryW(name: PWSTR, size: u32) -> u32);
    link!("kernel32.dll" "system" fn LoadLibraryW(name: PCWSTR) -> isize);

    /// Those that the libraries we build on, or Windows for them, look for by name alone.
    const WANTED: [&str; 3] = ["uxtheme.dll", "shcore.dll", "dwmapi.dll"];
    const PLANTED: &str = "rumterm-lock-test.dll";

    pub fn plant_a_library() -> Planted {
        try_planting().unwrap_or_else(|error| Planted::Untried(error.to_string()))
    }

    /// Puts a copy of one of Windows' own libraries beside the program under another name, and asks for it by that name.
    fn try_planting() -> io::Result<Planted> {
        // SAFETY: writes at most `size` characters where `name` points.
        let system = path(|name, size| unsafe { GetSystemDirectoryW(name, size) });
        for name in WANTED {
            // SAFETY: the name lives until the end of the call.
            let library = unsafe { GetModuleHandleW(PCWSTR(HSTRING::from(name).as_ptr())) };
            if library == 0 {
                continue;
            }
            // SAFETY: as above.
            let from = path(|name, size| unsafe { GetModuleFileNameW(library, name, size) });
            if !is_in(&from, &system) {
                return Ok(Planted::Loaded(name.to_owned()));
            }
        }

        let planted = std::env::current_exe()?.with_file_name(PLANTED);
        std::fs::copy(system.join("version.dll"), &planted)?;
        let by_name = load(Path::new(PLANTED));
        let by_path = load(&planted);
        std::fs::remove_file(&planted)?;
        Ok(match (by_name, by_path) {
            (true, _) => Planted::Loaded(PLANTED.to_owned()),
            (false, true) => Planted::Ignored,
            (false, false) => Planted::Untried("the library doesn't load at all".to_owned()),
        })
    }

    /// Loads it and lets go of it again. False: Windows didn't find it.
    fn load(library: &Path) -> bool {
        let name = HSTRING::from(library);
        // SAFETY: the name lives until the end of the call. The library is Windows' own, which does nothing when loaded.
        let library = unsafe { LoadLibraryW(PCWSTR(name.as_ptr())) };
        if library != 0 {
            // SAFETY: we have just loaded it, and use nothing of it.
            let _ = unsafe { FreeLibrary(library) };
        }
        library != 0
    }

    fn path(read: impl FnOnce(PWSTR, u32) -> u32) -> PathBuf {
        let mut name = [0; 1024];
        let length = read(PWSTR(name.as_mut_ptr()), name.len() as u32) as usize;
        PathBuf::from(String::from_utf16_lossy(
            name.get(..length).unwrap_or_default(),
        ))
    }

    fn is_in(file: &Path, folder: &Path) -> bool {
        file.parent()
            .is_some_and(|parent| parent.as_os_str().eq_ignore_ascii_case(folder))
    }

    /// Runs the page's `attempt()` as if the player had clicked. If it can't, the page asks for a click.
    pub fn click(window: &WebviewWindow) {
        let clicked = window.with_webview(|webview| {
            let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
            // SAFETY: we are on the web view's own thread, and `webview` keeps it alive. The texts live for good.
            let _ = unsafe {
                webview.controller().CoreWebView2().and_then(|page| {
                    page.CallDevToolsProtocolMethod(
                        w!("Runtime.evaluate"),
                        w!(r#"{"expression":"attempt()","userGesture":true}"#),
                        &done,
                    )
                })
            };
        });
        if let Err(error) = clicked {
            tracing::warn!(%error, "could not click");
        }
    }

    /// Says it without a web view, for when that is what is missing.
    pub fn say(text: &str) {
        // SAFETY: the texts live until the end of the call, which is when the player has closed it.
        unsafe {
            MessageBoxW(
                None,
                &HSTRING::from(text),
                w!("RumTerm Overlay lock test"),
                MB_OK,
            );
        }
    }
}

pub use system::{click, plant_a_library, say};
