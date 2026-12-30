//! Everything in RumTerm Overlay that isn't a window: no Tauri, no Windows.

#![forbid(unsafe_code)]

mod accounts;
mod api;
pub mod auth;
mod backend;
mod bell;
mod catalogue;
mod crafting;
mod data;
mod engine;
mod files;
mod freshness;
mod game;
mod gathering;
mod input;
mod jobs;
mod links;
mod live;
mod look;
mod moving;
mod notices;
mod orders;
mod parts;
mod passive;
mod plan;
mod polls;
mod reads;
mod reconnect;
pub mod screens;
mod session;
mod settings;
mod stamina;
mod state;
pub mod updates;
pub mod view;

pub use api::Endpoints;
pub use backend::Paths;
pub use engine::{Engine, EngineHandle, Options};
pub use game::{GameMode, GameState};
pub use input::{Command, HotkeyStates, Input, Origin, Seen, SettingsEvent, SignInEvent};
pub use links::{AboutLink, Link, Page, PageKind, is_slug, page_to_open};
pub use moving::{Area, OVERLAY_SIZE, Place, Shape, Sight, Stage};
pub use parts::PartChoice;
pub use plan::{Pinned, Target, Wish, is_filter};
pub use reads::ReadFailure;
pub use settings::{Hotkeys, Settings};

/// Unix time in milliseconds. Rules don't call it: they are given the time.
pub fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// As much of a server's text as goes in the log.
const LOGGED_TEXT: usize = 100;

/// A server's text for the log: it can be of any length.
fn cut(text: &str) -> String {
    text.chars().take(LOGGED_TEXT).collect()
}
