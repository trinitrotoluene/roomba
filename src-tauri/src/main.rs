#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(
    feature = "lock-test",
    allow(dead_code, reason = "that program is the locks alone")
)]

mod app_windows;
mod args;
mod bridge;
mod commands;
mod credentials;
mod diagnostics;
mod ending;
mod game;
mod hotkeys;
mod interact;
#[cfg(feature = "lock-test")]
mod lock_test;
mod log_files;
mod logging;
mod lookup;
mod move_keys;
mod pages;
mod platform;
mod screens;
mod signin;
mod startup;
mod tray;
mod updates;

use std::process::ExitCode;

use rumterm_core::auth::{Secret, TokenStore};
use rumterm_core::view::BuildInfo;
use rumterm_core::{Endpoints, Engine, Options, Paths, Settings};
use tauri::{App, Manager, RunEvent, Runtime};

use crate::app_windows::Ids;
use crate::args::{Args, Request};
use crate::bridge::Channels;
use crate::game::GameWatch;
use crate::lookup::Lookup;
use crate::move_keys::MoveKeys;
use crate::pages::Pages;
use crate::screens::Shown;

fn main() -> ExitCode {
    // First, before any library of the window's asks for more.
    if !platform::only_system_libraries() {
        platform::attach_console();
        eprintln!(
            "RumTerm Overlay could not start: Windows wouldn't limit where libraries come from"
        );
        return ExitCode::FAILURE;
    }
    #[cfg(feature = "lock-test")]
    let ended = lock_test::main(context());
    #[cfg(not(feature = "lock-test"))]
    let ended = start();
    ended
}

fn start() -> ExitCode {
    let request = args::parse(std::env::args().skip(1));
    // A release that runs must not: closing that terminal would end it, and selecting text there would freeze it.
    if cfg!(debug_assertions) || !matches!(request, Ok(Request::Run(_))) {
        platform::attach_console();
    }
    match request {
        Ok(Request::Version) => {
            print_version(&build_info());
            ExitCode::SUCCESS
        }
        Ok(Request::Run(args)) => match run(args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                tracing::error!(%error, "could not start");
                eprintln!("RumTerm Overlay could not start: {error}");
                ExitCode::FAILURE
            }
        },
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
    }
}

fn run(args: Args) -> tauri::Result<()> {
    let mut builder = tauri::Builder::default()
        // First, so that a second launch does nothing else.
        .plugin(tauri_plugin_single_instance::init(|app, arguments, _| {
            // Windows starts it, and it runs already.
            if arguments
                .iter()
                .any(|argument| argument == startup::QUIETLY)
            {
                return;
            }
            app_windows::open_settings(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build());
    if let Some(key) = updates::key() {
        builder = builder.plugin(updates::plugin(&key));
    }
    let mut context = context();
    let shown = screens::serve(&mut context);
    let app = builder
        .manage(Channels::default())
        .manage(Ids::default())
        .manage(Lookup::default())
        .manage(MoveKeys::default())
        .manage(Pages::new(args.again))
        .invoke_handler(tauri::generate_handler![
            commands::catalogue,
            commands::close_lookup,
            commands::close_settings,
            commands::dismiss_notices,
            commands::end_session,
            commands::get_plan,
            commands::get_screens,
            commands::get_view,
            commands::leave_overlay,
            commands::listen_for_key,
            commands::open_about,
            commands::open_link,
            commands::open_logs,
            commands::open_plan,
            commands::open_settings,
            commands::open_site_page,
            commands::pin_plan,
            commands::make_plan,
            commands::set_plan_target,
            commands::delete_plan,
            commands::read,
            commands::report_area,
            commands::report_problem,
            commands::save_character,
            commands::save_key,
            commands::save_parts,
            commands::save_place,
            commands::save_section,
            commands::save_settings,
            commands::set_plan_filter,
            commands::sign_in,
            commands::sign_out,
            commands::start_session,
            commands::start_with_windows,
            commands::tell_parts,
            commands::tell_screens,
            commands::update,
        ])
        .setup(move |app| {
            setup(app, args, shown).inspect_err(|error| {
                tracing::error!(%error, "could not start");
                // Tauri panics next, on Windows without a word.
                logging::finish();
            })
        })
        .build(context)?;

    app.run(|app, event| match event {
        // Closing a window never quits; the tray does, with an exit code.
        RunEvent::ExitRequested {
            code: None, api, ..
        } => api.prevent_exit(),
        RunEvent::Exit => {
            tracing::info!("ended");
            logging::finish();
            ending::ended(app);
        }
        _ => {}
    });
    Ok(())
}

fn context<R: Runtime>() -> tauri::Context<R> {
    tauri::generate_context!()
}

fn setup(app: &mut App, args: Args, shown: Shown) -> Result<(), Box<dyn std::error::Error>> {
    let build = build_info();
    logging::start();
    if args.log {
        // Before anything else can fail.
        diagnostics::keep_log(app.handle(), &build, true);
    }

    let paths = Paths {
        settings: app.path().app_config_dir()?.join("settings.json"),
        items: app.path().app_local_data_dir()?.join("items.json"),
    };
    let mut settings = Settings::load(&paths.settings);
    settings.log_this_time = args.log;
    let keep_log = settings.options().log;
    diagnostics::keep_log(app.handle(), &build, keep_log);
    if !keep_log {
        // An earlier run may have left one.
        logging::delete(app.handle());
    }
    tracing::info!(always_show = args.always_show, "started");
    let hotkeys = hotkeys::usable(&settings.hotkeys);

    let endpoints = Endpoints::new()?;
    let store = credentials::store();
    // Asked before any window is there, so that settings can open by itself when nobody is signed in.
    let stored = stored_session(&*store);
    let signed_out = stored.is_none();
    let updater = match updates::key() {
        Some(_) => Some(updates::updater(app.handle())?),
        None => None,
    };
    let after_update = settings.after_update();

    let (engine, handle) = Engine::new(Options {
        build,
        settings,
        hotkeys: hotkeys.clone(),
        log_folder: logging::shown_folder(app.handle())?,
        paths,
        endpoints: endpoints.clone(),
        store,
        stored,
        updater,
    })?;
    app.manage(handle.clone());
    app.manage(endpoints);
    let watch = {
        let view = handle.overlay.borrow();
        GameWatch::new(view.place, view.look.size)
    };
    app.manage(watch.clone());
    ending::with(app.handle(), "engine", engine.run());

    let screens = app.path().app_local_data_dir()?.join("screens.json");
    screens::start(app.handle(), screens, shown)?;
    let overlay = app_windows::create_overlay(app.handle())?;
    bridge::start(app.handle(), &handle, watch.clone());
    tray::create(
        app.handle(),
        handle.settings.clone(),
        handle.overlay.clone(),
    )?;
    game::start(
        app.handle(),
        overlay,
        handle,
        watch,
        game::Options {
            always_show: args.always_show,
        },
        hotkeys,
    )?;
    // After an update during the game it stays closed, signed in or not: it would open over the game.
    if after_update.unwrap_or(signed_out && !args.tray && !args.again) {
        app_windows::open_settings(app.handle());
    }
    Ok(())
}

fn stored_session(store: &dyn TokenStore) -> Option<Secret> {
    match store.load() {
        Ok(stored) => {
            tracing::info!(found = stored.is_some(), "looked for a stored session");
            stored
        }
        Err(error) => {
            tracing::warn!(%error, "could not read the stored session");
            None
        }
    }
}

fn build_info() -> BuildInfo {
    BuildInfo {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        commit: env!("BUILD_COMMIT").to_owned(),
        dirty: env!("BUILD_DIRTY") == "true",
        local: env!("BUILD_LOCAL") == "true",
    }
}

fn version_line(build: &BuildInfo) -> String {
    let dirty = if build.dirty { "-dirty" } else { "" };
    let local = if build.local { " (local build)" } else { "" };
    format!("{} {}{dirty}{local}", build.version, build.commit)
}

#[expect(clippy::print_stdout, reason = "the answer to --version")]
fn print_version(build: &BuildInfo) {
    println!("RumTerm Overlay {}", version_line(build));
}
