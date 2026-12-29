//! Starting with Windows: an entry in the player's own list of what it starts, under the program's name, which the
//! uninstaller takes away too. That list alone says whether it is on, as the player can change it in the Task Manager.

use rumterm_core::Input;
use tauri::AppHandle;

use crate::{app_windows, platform};

/// Started this way the program opens no window by itself.
pub const QUIETLY: &str = "--tray";

/// Tells the engine how it is now.
pub fn look(app: &AppHandle) {
    let is_on = is_on(&app.package_info().name);
    app_windows::tell(app, Input::StartsWithWindows(is_on));
}

pub fn set(app: &AppHandle, on: bool) -> std::io::Result<()> {
    let set = switch(&app.package_info().name, on);
    tracing::info!(on, ok = set.is_ok(), "starting with Windows");
    look(app);
    set
}

/// An entry for another copy of the program isn't about this one.
fn is_on(name: &str) -> bool {
    command().is_ok_and(|command| platform::started_with_windows(name) == Some(command))
}

fn switch(name: &str, on: bool) -> std::io::Result<()> {
    let command = on.then(command).transpose()?;
    platform::start_with_windows(name, command.as_deref())
}

fn command() -> std::io::Result<String> {
    let program = std::env::current_exe()?;
    let program = program
        .to_str()
        .ok_or_else(|| std::io::Error::other("the program's path is no text"))?;
    Ok(format!("\"{program}\" {QUIETLY}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On Windows this writes to the real list, under a name of its own.
    #[test]
    fn it_is_on_once_switched_on_and_off_again_once_switched_off() {
        let name = "RumTerm Overlay test";
        switch(name, false).unwrap();
        assert!(!is_on(name));
        switch(name, true).unwrap();
        assert!(is_on(name));
        let other = "\"C:\\Elsewhere\\rumterm-overlay.exe\" --tray";
        platform::start_with_windows(name, Some(other)).unwrap();
        assert!(!is_on(name), "that is another copy");
        switch(name, false).unwrap();
        assert!(!is_on(name));
        // Off already.
        switch(name, false).unwrap();
    }
}
