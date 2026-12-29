//! Checks whose an update is, and starts its installer. Everything else about updates is the core's.
//!
//! The updater's library does both, and nothing more: it never looks or downloads by itself, and no window may call it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rumterm_core::updates::{Installer, Release, Releases, Updater};
use serde_json::json;
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::{Config, Update, UpdaterBuilder, UpdaterExt};

use crate::{app_windows, ending, logging};

/// What `pnpm tauri signer generate` wrote for the public. The other half, which signs, is the maintainer's alone.
/// Empty: this program can't update itself.
const KEY: &str = include_str!("../update-key.pub");
/// A name of our own for what the program runs on, as only one is ever put before the library.
const HERE: &str = "here";
/// The library wants an address to look at before it does anything, and we never let it look. This one leads nowhere.
const NOWHERE: &str = "https://update.invalid";

pub fn key() -> Option<String> {
    #[cfg(debug_assertions)]
    if let Ok(key) = std::env::var("RUMTERM_UPDATES_KEY") {
        return Some(key);
    }
    let key = KEY.trim();
    (!key.is_empty()).then(|| key.to_owned())
}

pub fn plugin<R: Runtime>(key: &str) -> TauriPlugin<R, Config> {
    tauri_plugin_updater::Builder::new().pubkey(key).build()
}

pub fn updater(app: &AppHandle) -> Result<Updater, url::ParseError> {
    Ok(Updater {
        releases: Releases::new()?,
        installer: Arc::new(ByLibrary(app.clone())),
    })
}

struct ByLibrary<R: Runtime>(AppHandle<R>);

/// The release as the library knows it. It takes no version that isn't newer than this one, and no signature that doesn't
/// name that version.
fn update_of<R: Runtime>(
    app: &AppHandle<R>,
    release: &Release,
    quietly: bool,
    before_exit: impl Fn() + Send + Sync + 'static,
) -> Result<Update, String> {
    let list = json!({
        "version": release.version.to_string(),
        "platforms": {
            HERE: { "url": release.address, "signature": release.signature },
        },
    });
    let mut updater = app
        .updater_builder()
        .target(HERE)
        .on_before_exit(before_exit);
    if quietly {
        // After those of `tauri.conf.json`, which have a window with the progress.
        updater = updater.installer_arg("/S");
    }
    updater
        .endpoints(NOWHERE.parse().into_iter().collect())
        .and_then(UpdaterBuilder::build)
        .and_then(|updater| updater.restore_update(list))
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "it isn't newer".to_owned())
}

impl<R: Runtime> Installer for ByLibrary<R> {
    fn check(&self, release: &Release, file: &[u8]) -> Result<(), String> {
        let update = update_of(&self.0, release, false, || {})?;
        update.verify(file).map_err(|error| error.to_string())
    }

    fn install(&self, release: &Release, file: &[u8], quietly: bool) -> Result<(), String> {
        tracing::info!(version = %release.version, quietly, "installing the update, so the program ends");
        let is_over = Arc::new(AtomicBool::new(false));
        let app = self.0.clone();
        let over = is_over.clone();
        let update = update_of(&self.0, release, quietly, move || {
            over.store(true, Ordering::Relaxed);
            ending::expected();
            app.cleanup_before_exit();
            logging::finish();
        })?;
        if quietly {
            // The game runs, and settings goes with the program.
            app_windows::give_focus_back(&self.0);
        }
        // On Windows it comes back only if the installer couldn't start.
        let done = update.install(file).map_err(|error| error.to_string());
        if done.is_ok() || is_over.load(Ordering::Relaxed) {
            // There the tray's icon is gone already. The next start finds out which version it is.
            ending::expected();
            self.0.restart();
        }
        done
    }
}

#[cfg(test)]
mod tests;
