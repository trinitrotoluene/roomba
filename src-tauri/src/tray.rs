//! The tray icon, the only way to quit.
//!
//! Never add the menu library's ready-made Copy or Paste items: they synthesise input.

use std::time::Duration;

use rumterm_core::view::{SettingsView, overlay::OverlayView};
use rumterm_core::{Command, EngineHandle, Input, Origin, SettingsEvent};
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};
use tokio::sync::watch;

use crate::{app_windows, ending, interact, platform};

const UPDATE: &str = "update";
const SETTINGS: &str = "settings";
const HIDE: &str = "hide";
const QUIT: &str = "quit";

/// The player waits for it. Most often there is nothing to wait for.
const LEAVES_WITHIN: Duration = Duration::from_secs(4);

pub fn create(
    app: &AppHandle,
    view: watch::Receiver<SettingsView>,
    overlay: watch::Receiver<OverlayView>,
) -> tauri::Result<()> {
    let settings = MenuItem::with_id(app, SETTINGS, "Settings", true, None::<&str>)?;
    let hide = CheckMenuItem::with_id(app, HIDE, "Hide overlay", true, false, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT, "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&settings, &hide, &quit])?;
    let update = MenuItem::with_id(app, UPDATE, "", true, None::<&str>)?;
    tauri::async_runtime::spawn(offer_updates(menu.clone(), update, view));
    tauri::async_runtime::spawn(keep_tick(hide.clone(), overlay));
    let mut tray = TrayIconBuilder::new()
        .tooltip("RumTerm Overlay")
        .menu(&menu)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            SETTINGS => app_windows::open_settings(app),
            // It shows the update; the button there is what starts it.
            UPDATE => {
                app_windows::tell(
                    app,
                    Input::Settings(SettingsEvent::ComesFrom(Origin::Update)),
                );
                app_windows::open_settings(app);
            }
            HIDE => match hide.is_checked() {
                Ok(hidden) => interact::set_hidden(app, hidden),
                Err(error) => tracing::warn!(%error, "could not read the tray's tick"),
            },
            QUIT => leave(app),
            _ => {}
        });
    if let Some(icon) = platform::tray_icon(app) {
        tray = tray.icon(icon);
    }
    tray.build(app)?;
    Ok(())
}

/// A sign-in that is under way ends first, or the server might keep a session that nobody has.
fn leave(app: &AppHandle) {
    ending::expected();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let engine = app.state::<EngineHandle>().inner().clone();
        let left = engine.command(|reply| Command::Leave { reply });
        if tokio::time::timeout(LEAVES_WITHIN, left).await.is_err() {
            tracing::warn!("a session on the server may not have ended");
        }
        app.exit(0);
    });
}

/// The item is there only while there is an update.
async fn offer_updates(
    menu: Menu<Wry>,
    item: MenuItem<Wry>,
    mut view: watch::Receiver<SettingsView>,
) {
    let mut shown = None;
    loop {
        let offered = view
            .borrow_and_update()
            .update
            .offers()
            .map(ToOwned::to_owned);
        if offered != shown {
            let changed = match &offered {
                Some(version) => item
                    .set_text(format!("Update to {version}\u{2026}"))
                    .and_then(|()| match shown {
                        None => menu.insert(&item, 0),
                        Some(_) => Ok(()),
                    }),
                None => menu.remove(&item),
            };
            if let Err(error) = changed {
                tracing::warn!(%error, "could not change the tray's menu");
            }
            shown = offered;
        }
        if view.changed().await.is_err() {
            return;
        }
    }
}

/// The hotkeys hide and show the overlay too.
async fn keep_tick(item: CheckMenuItem<Wry>, mut view: watch::Receiver<OverlayView>) {
    let mut shown = false;
    while view.changed().await.is_ok() {
        let hidden = view.borrow_and_update().hidden;
        if hidden != shown {
            shown = hidden;
            if let Err(error) = item.set_checked(hidden) {
                tracing::warn!(%error, "could not change the tray's tick");
            }
        }
    }
}
