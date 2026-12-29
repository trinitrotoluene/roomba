//! What Tauri can't do, or does in a way a game would notice. Every system offers the same functions.

#[cfg(feature = "lock-test")]
pub mod lock_test;
#[cfg(not(windows))]
mod stub;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
pub use stub::*;
#[cfg(windows)]
pub use windows::*;

use tauri::Manager;

/// The class and title of the game's window.
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "only Windows looks for a window")
)]
pub const GAME_CLASS: &str = "UnityWndClass";
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "only Windows looks for a window")
)]
pub const GAME_TITLE: &str = "BitCraft";

/// Where a download begins, below the program's own folder. Chromium writes what a page sends before it asks whether it may,
/// by default in the player's folder for downloads.
pub fn refused_downloads(app: &tauri::AppHandle) -> tauri::Result<std::path::PathBuf> {
    Ok(app.path().app_local_data_dir()?.join("refused-downloads"))
}

/// Takes away what the program ended too early to, and says where the folder is. It must be there: without it Chromium begins a
/// download in the system's folder for temporary files. So the folder itself stays.
pub fn empty_refused_downloads(app: &tauri::AppHandle) -> tauri::Result<std::path::PathBuf> {
    let folder = refused_downloads(app)?;
    empty(&folder)?;
    Ok(folder)
}

fn empty(folder: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    for entry in folder.read_dir()? {
        let entry = entry?;
        let gone = if entry.file_type()?.is_dir() {
            std::fs::remove_dir_all(entry.path())
        } else {
            std::fs::remove_file(entry.path())
        };
        // Another program may be looking at it. It does no harm there, and goes the next time.
        if let Err(error) = gone {
            tracing::warn!(%error, "could not take a refused download away");
        }
    }
    Ok(())
}

/// Cancels going to an address if we can't tell where it leads, and says whether it did. The window library asks our
/// navigation rules only about the others: these it lets through.
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "only Windows tells of every address")
)]
pub fn cancel_unreadable<E>(
    address: &str,
    cancel: impl FnOnce() -> Result<(), E>,
) -> Result<bool, E> {
    let readable = tauri::Url::parse(address).is_ok();
    if !readable {
        cancel()?;
    }
    Ok(!readable)
}

/// All that ever changes about the overlay window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayState {
    pub visible: bool,
    /// The mouse acts on what is behind the overlay.
    pub click_through: bool,
    pub bounds: Bounds,
}

/// What was done to the overlay's window, for the log.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[allow(dead_code, reason = "for the log")]
pub struct Change {
    /// The extended styles before and after.
    pub styles: Option<(u32, u32)>,
    /// It lay elsewhere, or had another size.
    pub moved: bool,
    pub raised: bool,
    /// It was shown or hidden.
    pub toggled: bool,
}

/// What of a page has stopped, as far as it doesn't mend by itself.
#[cfg_attr(not(windows), allow(dead_code, reason = "only Windows tells of it"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The process that draws it. The page can be loaded again.
    Page,
    /// The process that all our pages need. Their windows are of no more use.
    Browser,
    /// It doesn't answer the player, and may do so again. Told every few seconds.
    Silent,
}

/// The overlay as the system says it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActualOverlay {
    pub state: OverlayState,
    pub topmost: bool,
}

/// In physical pixels of the whole desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Names a window of any program. It is only ever compared, or given back the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowId(pub isize);

/// The game's window, as far as we ever look at it.
#[derive(Debug, Clone, PartialEq)]
pub struct GameWindow {
    pub id: WindowId,
    pub class: String,
    pub title: String,
    /// What it draws in, without a title bar or borders.
    pub area: Bounds,
    pub minimised: bool,
    pub style: u32,
    pub ex_style: u32,
}

/// Any window, as far as the log tells of it: never its title.
#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code, reason = "for the log")]
pub struct Look {
    pub class: String,
    pub ex_style: u32,
    pub area: Bounds,
    /// It belongs to this program.
    pub ours: bool,
    /// It lets clicks through, is disabled or never takes the keyboard, so that nobody can have gone there.
    pub unusable: bool,
}

/// Windows that match the game's by half, for the log: the game may have changed its title or class.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NearMisses {
    /// The class of a window with the game's title.
    pub title_alone: Option<String>,
    /// There is a window with the game's class but another title, which isn't told: it may be another program's.
    pub class_alone: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_for_refused_downloads_is_empty_and_there() {
        let folder = std::env::temp_dir().join(format!("rumterm-refused-{}", std::process::id()));
        empty(&folder).unwrap();
        std::fs::write(folder.join("4f1c.tmp"), "x").unwrap();
        std::fs::create_dir(folder.join("below")).unwrap();
        empty(&folder).unwrap();
        assert_eq!(folder.read_dir().unwrap().count(), 0);
        std::fs::remove_dir(&folder).unwrap();

        // Where it can't be made, the page isn't locked.
        std::fs::write(&folder, "").unwrap();
        assert!(empty(&folder).is_err());
        std::fs::remove_file(&folder).unwrap();
    }

    #[test]
    fn an_address_that_browsers_read_and_we_do_not_is_cancelled() {
        for (address, unreadable) in [
            ("https://xn--a.attacker.example/", true),
            // What the lock test goes to.
            ("http://xn--a.localhost:8787/arrived", true),
            ("", true),
            ("https://rumbagh.app/", false),
        ] {
            let mut cancelled = false;
            let answer = cancel_unreadable(address, || {
                cancelled = true;
                Ok::<_, ()>(())
            });
            assert_eq!(
                (answer, cancelled),
                (Ok(unreadable), unreadable),
                "{address}"
            );
        }
        assert_eq!(cancel_unreadable("", || Err("no")), Err("no"));
    }
}
