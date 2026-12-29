//! What the log tells about this program, and about the game's window: enough to see, from a player's log alone, why
//! the overlay does or doesn't show. One line for each change. Of a window that isn't the game's it never tells the title.

use std::time::{Duration, Instant};

use rumterm_core::GameState;
use rumterm_core::view::BuildInfo;
use tauri::AppHandle;

use crate::game::{Monitors, Place};
use crate::logging;
use crate::platform::{self, GameWindow, NearMisses, WindowId};

/// With no game for this long, look for windows that match by half.
const MISSED_AFTER: Duration = Duration::from_secs(10);
const MISSED_EVERY: Duration = Duration::from_mins(1);

/// Turns the log on or off, as the player wants it. A log that is turned on begins with what this program is.
pub fn keep_log(app: &AppHandle, build: &BuildInfo, keep: bool) {
    if !logging::set(app, keep) {
        return;
    }
    tracing::info!(
        version = crate::version_line(build),
        webview = tauri::webview_version().ok(),
        "RumTerm Overlay"
    );
    for monitor in Monitors::read(app).all {
        tracing::info!(area = ?monitor.area, scale = monitor.scale, "monitor");
    }
}

#[derive(Default)]
pub struct Diagnostics {
    last: Option<(GameWindow, Option<Place>, Option<i32>)>,
    in_front: Option<bool>,
    missing: Option<Missing>,
}

struct Missing {
    since: Instant,
    told: Option<(Instant, NearMisses, Option<String>)>,
}

impl Diagnostics {
    pub fn game(&mut self, found: Option<&GameWindow>, place: Option<Place>, state: GameState) {
        let Some(game) = found else {
            if self.last.take().is_some() {
                tracing::info!("the game's window is gone");
            }
            self.missed();
            return;
        };
        self.missing = None;
        let now = (game.clone(), place, platform::notification_state());
        if self.last.as_ref() != Some(&now) {
            tracing::info!(
                class = game.class,
                title = game.title,
                area = ?game.area,
                minimised = game.minimised,
                style = format_args!("{:#x}", game.style),
                ex_style = format_args!("{:#x}", game.ex_style),
                scale = place.map(|place| place.scale),
                notification_state = now.2,
                ?state,
                "the game's window"
            );
            self.last = Some(now);
        }
    }

    pub fn front(&mut self, state: GameState, front: Option<WindowId>) {
        let in_front = state.in_front();
        if self.in_front.replace(in_front) != Some(in_front) {
            tracing::info!(
                ?state,
                in_front = ?front.map(platform::look_of),
                "the game came to the front or left it"
            );
        }
    }

    fn missed(&mut self) {
        let now = Instant::now();
        let missing = self.missing.get_or_insert(Missing {
            since: now,
            told: None,
        });
        if now.duration_since(missing.since) < MISSED_AFTER {
            return;
        }
        if let Some((at, ..)) = &missing.told
            && now.duration_since(*at) < MISSED_EVERY
        {
            return;
        }
        let near = platform::near_misses();
        let front = platform::foreground().map(platform::class_of);
        let changed = missing
            .told
            .as_ref()
            .is_none_or(|(_, told, told_front)| (told, told_front) != (&near, &front));
        if changed {
            tracing::info!(
                class_with_the_title = near.title_alone,
                another_title_with_the_class = near.class_alone,
                class_in_front = front,
                "no window of the game"
            );
        }
        missing.told = Some((now, near, front));
    }
}
