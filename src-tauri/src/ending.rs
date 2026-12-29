//! Ends the program when a part it can't do without has ended: nothing of ours may freeze over the game.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager};

use crate::game::GameWatch;
use crate::logging;

/// The program was started by itself, after its web view had ended. It opens no window by itself then.
pub const AGAIN: &str = "--again";

static ENDING: AtomicBool = AtomicBool::new(false);
static STARTS_AGAIN: AtomicBool = AtomicBool::new(false);
/// How long the ordinary way out may take.
const PATIENCE: Duration = Duration::from_secs(2);

/// Runs something that must last as long as the program.
pub fn with(app: &AppHandle, what: &'static str, task: impl Future<Output = ()> + Send + 'static) {
    let app = app.clone();
    let task = tauri::async_runtime::spawn(task);
    tauri::async_runtime::spawn(async move {
        // An error is a panic, which the hook of `logging` has logged.
        let _ = task.await;
        end(&app, what);
    });
}

/// The player asked to quit: what ends from here on is no surprise.
pub fn expected() {
    ENDING.store(true, Ordering::Relaxed);
}

pub fn is_ending() -> bool {
    ENDING.load(Ordering::Relaxed)
}

/// Hides the overlay and ends the program.
pub fn end(app: &AppHandle, what: &'static str) {
    if ENDING.swap(true, Ordering::Relaxed) {
        return;
    }
    tracing::error!(what, "ended unexpectedly, so the program ends too");
    leave(app, 1);
}

/// The same, and starts it anew.
pub fn end_and_start_again(app: &AppHandle, what: &'static str) {
    if ENDING.swap(true, Ordering::Relaxed) {
        return;
    }
    tracing::error!(what, "ended unexpectedly, so the program starts again");
    STARTS_AGAIN.store(true, Ordering::Relaxed);
    leave(app, 0);
}

fn leave(app: &AppHandle, code: i32) {
    if let Some(watch) = app.try_state::<Arc<GameWatch>>() {
        watch.end();
    }
    app.exit(code);
    // Should the main thread no longer answer either.
    std::thread::spawn(move || {
        std::thread::sleep(PATIENCE);
        logging::finish();
        std::process::exit(1);
    });
}

/// The last thing the program does. It starts nothing but itself, as it was started.
pub fn ended(app: &AppHandle) {
    if !STARTS_AGAIN.load(Ordering::Relaxed) {
        return;
    }
    // Among others this lets go of what tells a second copy that one runs.
    app.cleanup_before_exit();
    let mut env = app.env();
    if !env.args_os.iter().any(|argument| argument == AGAIN) {
        env.args_os.push(AGAIN.into());
    }
    tauri::process::restart(&env);
}
