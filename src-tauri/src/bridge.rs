//! Passes the engine's views on to the windows that show them. Each page gave a channel with `get_view`, and hears what
//! goes in that one alone. No window may listen to Tauri's events: by those it would hear what is meant for the others.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use rumterm_core::view::{KeyPress, Notice, PlanView, SettingsView, View};
use rumterm_core::{EngineHandle, Hotkeys};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};
use tokio::sync::watch;

use crate::app_windows::{LOOKUP, OVERLAY, SETTINGS};
use crate::game::GameWatch;
use crate::{diagnostics, ending, interact};

/// What a page hears.
#[derive(Clone, Serialize)]
#[serde(tag = "kind", content = "it", rename_all = "camelCase")]
pub enum Message {
    View(Box<View>),
    /// The pinned plan without its figures, which a page asks for with `get_plan`.
    Plan(Option<PlanView>),
    /// Of F8 mode.
    Key(KeyPress),
}

/// By the window's label, where its page hears of us.
#[derive(Default)]
pub struct Channels(Mutex<HashMap<String, Channel<Message>>>);

/// A page has begun, in place of any before it in this window.
pub fn listen(app: &AppHandle, label: &str, channel: Channel<Message>) {
    let channels = app.state::<Channels>();
    let mut channels = channels.0.lock().unwrap_or_else(PoisonError::into_inner);
    let before = channels.insert(label.to_owned(), channel);
    drop(channels);
    // It tells its page of its end, which waits for the window.
    drop(before);
}

/// Does nothing for a window that isn't open: its page asks when it is.
pub fn tell(app: &AppHandle, label: &str, message: Message) {
    let channel = {
        let channels = app.state::<Channels>();
        let channels = channels.0.lock().unwrap_or_else(PoisonError::into_inner);
        channels.get(label).cloned()
    };
    if app.get_webview_window(label).is_some()
        && let Some(channel) = channel
        && let Err(error) = channel.send(message)
    {
        tracing::warn!(%error, label, "could not tell a page");
    }
}

pub fn start(app: &AppHandle, engine: &EngineHandle, watch: Arc<GameWatch>) {
    let handle = app.clone();
    let mut was_signed_out = true;
    let mut keys = {
        let view = engine.settings.borrow();
        watch.set_quiet_when_hidden(!view.options.alerts.while_hidden);
        in_use(&view)
    };
    let game = watch.clone();
    forward(app, OVERLAY, engine.overlay.clone(), move |view| {
        watch.set_place(view.place, view.look.size);
        let is_signed_out = view.notice == Some(Notice::SignedOut);
        if is_signed_out && !was_signed_out {
            // What the player was using is gone.
            interact::end(&handle);
        }
        was_signed_out = is_signed_out;
        Message::View(Box::new(View::Overlay(view)))
    });
    forward(app, LOOKUP, engine.lookup.clone(), |view| {
        Message::View(Box::new(View::Lookup(view)))
    });
    for label in [OVERLAY, LOOKUP] {
        forward(app, label, engine.plan.clone(), |plan| {
            Message::Plan(plan.map(|pinned| pinned.view))
        });
    }
    let handle = app.clone();
    forward(app, SETTINGS, engine.settings.clone(), move |view| {
        diagnostics::keep_log(&handle, &view.build, view.options.log);
        game.set_quiet_when_hidden(!view.options.alerts.while_hidden);
        let now = in_use(&view);
        if now != keys {
            keys = now.clone();
            game.use_hotkeys(now);
        }
        Message::View(Box::new(View::Settings(view)))
    });
}

fn in_use(SettingsView { hotkeys, .. }: &SettingsView) -> Hotkeys {
    Hotkeys {
        lookup: hotkeys.lookup.keys.clone(),
        interact: hotkeys.interact.keys.clone(),
        hide: hotkeys.hide.keys.clone(),
    }
}

/// `made` sees each view first.
fn forward<V: Clone + Send + Sync + 'static>(
    app: &AppHandle,
    label: &'static str,
    mut views: watch::Receiver<V>,
    mut made: impl FnMut(V) -> Message + Send + 'static,
) {
    let handle = app.clone();
    ending::with(app, label, async move {
        while views.changed().await.is_ok() {
            let view = views.borrow_and_update().clone();
            tell(&handle, label, made(view));
        }
    });
}
