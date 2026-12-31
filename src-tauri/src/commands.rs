//! The commands the webviews call: check, then forward to the engine.
//!
//! A new command also goes in `COMMANDS` in `build.rs`, in `generate_handler!` in `main.rs`, in the
//! capability file of each window that may call it, and in `ui/src/ipc.ts`.

use std::sync::Arc;
use std::time::Instant;

use rumterm_core::view::{
    CatalogueItem, HotkeyName, OptionsView, ScreensView, Section, UiError, UpdateWish, View,
};
use rumterm_core::{
    AboutLink, Area, Command, EngineHandle, Input, Link, Origin, Page, PartChoice, Pinned, Place,
    ReadFailure, Seen, SettingsEvent, Target, Wish, is_filter, is_slug, page_to_open,
};
use tauri::ipc::{Channel, Response};
use tauri::{AppHandle, Manager, State, WebviewWindow};

use crate::app_windows::{self, LOOKUP, OVERLAY, SETTINGS};
use crate::bridge::{self, Message};
use crate::game::{Followed, GameWatch};
use crate::logging::{self, Few};
use crate::lookup::{self, Why};
use crate::{hotkeys, interact, pages, screens, startup};

/// For each start: a page that fails over and over must not fill the log.
const PROBLEMS_LOGGED: u32 = 20;
const STARTS_LOGGED: u32 = 100;
const PROBLEM_LENGTH: usize = 300;

/// The calling window's view as it is now. Later ones, and all else it hears, come by the channel.
#[tauri::command]
pub fn get_view(
    channel: Channel<Message>,
    window: WebviewWindow,
    engine: State<'_, EngineHandle>,
) -> Result<View, UiError> {
    static STARTS: Few = Few::new("asked for its view", STARTS_LOGGED);
    STARTS.log(|| tracing::info!(label = window.label(), "asked for its view"));
    // First, so that no change is missed.
    bridge::listen(window.app_handle(), window.label(), channel);
    pages::began(window.app_handle(), window.label());
    match window.label() {
        OVERLAY => Ok(View::Overlay(engine.overlay.borrow().clone())),
        LOOKUP => Ok(View::Lookup(engine.lookup.borrow().clone())),
        SETTINGS => Ok(View::Settings(engine.settings.borrow().clone())),
        label => {
            tracing::error!(label, "a window without a view asked for it");
            Err(UiError {
                message: "This window has nothing to show.".to_owned(),
            })
        }
    }
}

/// The pinned craft plan with all that was read of it, for the overlay and the search. That it changed, the channel says.
#[tauri::command]
pub fn get_plan(engine: State<'_, EngineHandle>) -> Result<Response, UiError> {
    let plan = engine.plan.borrow().clone();
    let plan = serde_json::to_string(&plan.as_ref().map(Pinned::whole));
    plan.map(Response::new).map_err(|error| {
        tracing::error!(%error, "could not pass on the plan");
        UiError::new("The plan couldn't be shown.")
    })
}

/// Pins a craft plan in place of any other, or none.
#[tauri::command]
pub async fn pin_plan(
    slug: Option<String>,
    window: WebviewWindow,
    app: AppHandle,
    engine: State<'_, EngineHandle>,
) -> Result<(), UiError> {
    let is_sound = slug.as_deref().is_none_or(is_slug);
    if !is_sound || !can_be_chosen(&window, &app) {
        logging::refused(window.label(), "a plan nobody can have pinned", "");
        return Err(UiError::new("The plan couldn't be saved."));
    }
    engine
        .command(|reply| Command::PinPlan { slug, reply })
        .await
}

/// Which steps of the pinned plan are suggested.
#[tauri::command]
pub async fn set_plan_filter(
    skills: Vec<u32>,
    tiers: Vec<u8>,
    window: WebviewWindow,
    app: AppHandle,
    engine: State<'_, EngineHandle>,
) -> Result<(), UiError> {
    if !is_filter(&skills, &tiers) || !can_be_chosen(&window, &app) {
        logging::refused(window.label(), "a filter nobody can have chosen", "");
        return Err(UiError::new("The plan couldn't be saved."));
    }
    engine
        .command(|reply| Command::FilterPlan {
            skills,
            tiers,
            reply,
        })
        .await
}

/// Makes a craft plan of so many of an item, pins it, and returns its slug.
#[tauri::command]
pub async fn make_plan(
    item: String,
    quantity: u32,
    window: WebviewWindow,
    app: AppHandle,
    engine: State<'_, EngineHandle>,
) -> Result<String, UiError> {
    let wish = Wish::Make(Target { item, quantity });
    change_plan(wish, &window, &app, &engine).await
}

/// So many of an item in a craft plan that was made here, beside what else it makes.
#[tauri::command]
pub async fn set_plan_target(
    slug: String,
    item: String,
    quantity: u32,
    window: WebviewWindow,
    app: AppHandle,
    engine: State<'_, EngineHandle>,
) -> Result<(), UiError> {
    let target = Target { item, quantity };
    let wish = Wish::Set { slug, target };
    change_plan(wish, &window, &app, &engine).await.map(drop)
}

/// Deletes a craft plan that was made here.
#[tauri::command]
pub async fn delete_plan(
    slug: String,
    window: WebviewWindow,
    app: AppHandle,
    engine: State<'_, EngineHandle>,
) -> Result<(), UiError> {
    let wish = Wish::Delete { slug };
    change_plan(wish, &window, &app, &engine).await.map(drop)
}

/// The engine checks what is asked, and whose plan it is.
async fn change_plan(
    wish: Wish,
    window: &WebviewWindow,
    app: &AppHandle,
    engine: &EngineHandle,
) -> Result<String, UiError> {
    if !can_be_chosen(window, app) {
        logging::refused(window.label(), "a plan nobody can have changed", "");
        return Err(UiError::new("The plan couldn't be saved."));
    }
    engine
        .command(|reply| Command::ChangePlan { wish, reply })
        .await
}

/// Whether the player can have clicked something there.
fn can_be_chosen(window: &WebviewWindow, app: &AppHandle) -> bool {
    match window.label() {
        OVERLAY => app.state::<Arc<GameWatch>>().was_usable(Instant::now()),
        LOOKUP => lookup::is_open(app),
        _ => false,
    }
}

/// The search opens with the card of the pinned plan, and the overlay is the game's again.
#[tauri::command]
pub fn open_plan(window: WebviewWindow, app: AppHandle, engine: State<'_, EngineHandle>) {
    let is_pinned = engine.plan.borrow().is_some();
    if is_pinned && app.state::<Arc<GameWatch>>().is_usable() {
        lookup::open_at_plan(&app);
    } else {
        logging::refused(window.label(), "a plan nobody can have asked for", "");
    }
}

/// Something went wrong in a page. A release has no developer tools, so without this an empty window says nothing.
#[tauri::command]
pub fn report_problem(window: WebviewWindow, text: &str) {
    static PROBLEMS: Few = Few::new("a page went wrong", PROBLEMS_LOGGED);
    PROBLEMS.log(|| {
        let text: String = text.chars().take(PROBLEM_LENGTH).collect();
        tracing::warn!(label = window.label(), text, "a page went wrong");
    });
}

/// How it goes is in the overlay's view.
#[tauri::command]
pub fn start_session(keep: bool, window: WebviewWindow, app: AppHandle) {
    if app.state::<Arc<GameWatch>>().is_usable() {
        app_windows::tell(&app, Input::StartSession { keep });
    } else {
        logging::refused(window.label(), "a start nobody can have clicked", "");
    }
}

#[tauri::command]
pub fn end_session(window: WebviewWindow, app: AppHandle) {
    if app.state::<Arc<GameWatch>>().is_usable() {
        app_windows::tell(&app, Input::EndSession);
    } else {
        logging::refused(window.label(), "an end nobody can have clicked", "");
    }
}

#[tauri::command]
pub fn dismiss_notices(seen: Vec<Seen>, window: WebviewWindow, app: AppHandle) {
    if app.state::<Arc<GameWatch>>().was_usable(Instant::now()) {
        app_windows::tell(&app, Input::DismissNotices(seen));
    } else {
        logging::refused(window.label(), "notices nobody can have seen", "");
    }
}

/// Where the overlay is drawn, so that the mouse is the game's everywhere else. None: its page can't go on.
#[tauri::command]
pub fn report_area(area: Option<Area>, window: WebviewWindow, app: AppHandle) {
    if area.as_ref().is_none_or(Area::is_sound) {
        app.state::<Arc<GameWatch>>().hear(area);
    } else {
        // It then counts as having said nothing.
        logging::refused(window.label(), "an area that can't be", "");
    }
}

/// The player moved the overlay there.
#[tauri::command]
pub fn save_place(place: Place, window: WebviewWindow, app: AppHandle) {
    if place.is_sound() && app.state::<Arc<GameWatch>>().was_usable(Instant::now()) {
        tracing::info!(?place, "the overlay was moved");
        app_windows::tell(&app, Input::Placed(place));
    } else {
        logging::refused(window.label(), "a place nobody can have chosen", "");
    }
}

/// The player put the parts of its panel in this order. None: in its own again.
#[tauri::command]
pub fn save_parts(parts: Option<Vec<PartChoice>>, window: WebviewWindow, app: AppHandle) {
    let is_sound = parts.as_deref().is_none_or(PartChoice::are_sound);
    if is_sound && app.state::<Arc<GameWatch>>().was_usable(Instant::now()) {
        app_windows::tell(&app, Input::Arranged(parts));
    } else {
        logging::refused(window.label(), "parts nobody can have arranged", "");
    }
}

/// Which screens the page is to load, if there are any yet.
#[tauri::command]
pub fn get_screens(window: WebviewWindow, app: AppHandle) -> ScreensView {
    screens::load(&app, window.label())
}

/// Whether the page could show those, and still does after a while. It may lie: what it is allowed doesn't hang on it.
#[tauri::command]
pub fn tell_screens(id: &str, work: bool, window: WebviewWindow, app: AppHandle) {
    screens::hear(&app, window.label(), id, work);
}

/// What the overlay's page has: its parts, for settings to list, and whether its sounds can be heard. Each only if it is told.
#[tauri::command]
pub fn tell_parts(
    parts: Option<Vec<PartChoice>>,
    sounds: Option<bool>,
    window: WebviewWindow,
    app: AppHandle,
) {
    match parts {
        Some(parts) if PartChoice::are_sound(&parts) => {
            app_windows::tell(&app, Input::Parts(parts));
        }
        Some(_) => logging::refused(window.label(), "parts that can't be", ""),
        None => {}
    }
    if let Some(sounds) = sounds {
        app_windows::tell(&app, Input::Sounds(sounds));
    }
}

/// As F8 does.
#[tauri::command]
pub fn leave_overlay(app: AppHandle) {
    interact::end(&app);
}

/// The keys and the mouse go back first: they were for the overlay.
#[tauri::command]
pub fn open_settings(window: WebviewWindow, app: AppHandle) {
    if app.state::<Arc<GameWatch>>().is_usable() {
        interact::end(&app);
        app_windows::tell(
            &app,
            Input::Settings(SettingsEvent::ComesFrom(Origin::Overlay)),
        );
        app_windows::open_settings(&app);
    } else {
        logging::refused(window.label(), "settings nobody can have asked for", "");
    }
}

/// Every item, for the search. It asks once, before it is first opened.
#[tauri::command]
pub async fn catalogue(engine: State<'_, EngineHandle>) -> Result<Vec<CatalogueItem>, ReadFailure> {
    engine.items().await
}

/// Asks the site one of the queries that the program has, by its name, and gives back its `data`.
#[tauri::command]
pub async fn read(
    name: String,
    variables: serde_json::Value,
    engine: State<'_, EngineHandle>,
) -> Result<serde_json::Value, ReadFailure> {
    engine.read(&name, variables).await
}

/// Has the player approve a sign-in in the browser, or opens the same page again. How it goes is in settings' view.
#[tauri::command]
pub async fn sign_in(engine: State<'_, EngineHandle>) -> Result<(), UiError> {
    let Some(link) = engine.command(|reply| Command::SignIn { reply }).await? else {
        return Ok(());
    };
    // It may take a while to start a browser.
    let opened = tauri::async_runtime::spawn_blocking(move || open_page(&link)).await;
    engine.tell(Input::BrowserOpened(opened.unwrap_or(false)));
    Ok(())
}

/// Also cancels a sign-in.
#[tauri::command]
pub async fn sign_out(engine: State<'_, EngineHandle>) -> Result<(), UiError> {
    engine.command(|reply| Command::SignOut { reply }).await
}

#[tauri::command]
pub async fn save_settings(
    options: OptionsView,
    engine: State<'_, EngineHandle>,
) -> Result<(), UiError> {
    let are_sound = options.parts.as_deref().is_none_or(PartChoice::are_sound);
    if !options.place.is_sound() || !options.look.is_sound() || !are_sound {
        return Err(UiError::new("The settings couldn't be saved."));
    }
    engine
        .command(|reply| Command::SaveSettings { options, reply })
        .await
}

/// Whether the stamina of one of the player's characters is worth an alert. An id that isn't known changes nothing.
#[tauri::command]
pub async fn save_character(
    id: String,
    alerts: bool,
    engine: State<'_, EngineHandle>,
) -> Result<(), UiError> {
    engine
        .command(|reply| Command::SaveCharacter { id, alerts, reply })
        .await
}

/// Not on the main thread: there it would close the window in the middle of the page's own call.
#[tauri::command(async)]
pub fn close_settings(app: AppHandle) {
    app_windows::close_settings(&app);
}

#[tauri::command]
pub fn save_section(section: Section, app: AppHandle) {
    app_windows::tell(&app, Input::Settings(SettingsEvent::Section(section)));
}

/// The page waits for the player to press a key, or no longer does.
#[tauri::command]
pub fn listen_for_key(on: bool, app: AppHandle) {
    app.state::<Arc<GameWatch>>().set_listening(on);
}

/// Another key for one of ours, by the name its page heard. If it can't be had the old one stays.
#[tauri::command]
pub async fn save_key(
    name: HotkeyName,
    keys: String,
    app: AppHandle,
    engine: State<'_, EngineHandle>,
) -> Result<(), UiError> {
    let in_use = engine.settings.borrow().hotkeys.clone();
    let hotkeys::Pressed { shortcut, keys } =
        hotkeys::pressed(name, &keys, &in_use).map_err(UiError::new)?;
    let watch = app.state::<Arc<GameWatch>>().inner().clone();
    if !watch.is_free(shortcut).await {
        tracing::info!(keys, "another program has the key that was chosen");
        return Err(UiError::new(format!("{keys} is taken by another program.")));
    }
    tracing::info!(?name, keys, "another key was chosen");
    engine
        .command(|reply| Command::SaveKey { name, keys, reply })
        .await
}

#[tauri::command(async)]
pub fn start_with_windows(on: bool, app: AppHandle) -> Result<(), UiError> {
    startup::set(&app, on).map_err(|error| {
        tracing::warn!(%error, "could not change what Windows starts");
        UiError::new("Windows didn't allow it.")
    })
}

/// What the player clicked about a new version. How it goes is in the view; which version, and where from, isn't the
/// page's to say.
#[tauri::command]
pub fn update(wish: UpdateWish, app: AppHandle) {
    app_windows::tell(&app, Input::Update(wish));
}

#[tauri::command(async)]
pub fn open_logs(app: AppHandle) -> Result<(), UiError> {
    let failed = || UiError::new("The folder couldn't be opened.");
    let folder = logging::folder(&app).map_err(|_| failed())?;
    tauri_plugin_opener::open_path(folder, None::<&str>).map_err(|error| {
        tracing::warn!(%error, "could not open the log folder");
        failed()
    })
}

#[tauri::command]
pub fn close_lookup(app: AppHandle) {
    lookup::close(&app, Why::Escape);
}

/// Opens the page of what the search found in the player's browser. The box closes: the browser is in front now.
#[tauri::command(async)]
pub fn open_site_page(page: Page, window: WebviewWindow, app: AppHandle) -> Result<(), UiError> {
    let link = Link::Page(page);
    let watch = app.state::<Arc<GameWatch>>();
    let opened = if lookup::is_open(&app) {
        watch.open_once(&link, Instant::now(), || open_page(&link))
    } else {
        Followed::Refused("a page nobody can have asked for")
    };
    match opened {
        Followed::Opened => lookup::close(&app, Why::FollowedLink),
        Followed::Again => {}
        Followed::Refused(what) => {
            logging::refused(window.label(), what, "");
            return Err(UiError::new("The browser couldn't be opened."));
        }
        Followed::Failed => return Err(UiError::new("The browser couldn't be opened.")),
    }
    Ok(())
}

/// Opens a page of the site in the player's browser.
#[tauri::command(async)]
pub fn open_link(link: Link, window: WebviewWindow, app: AppHandle) -> Result<(), UiError> {
    let failed = || UiError::new("The browser couldn't be opened.");
    let watch = app.state::<Arc<GameWatch>>();
    let followed = watch.follow(window.label(), &link, Instant::now(), || open_page(&link));
    match followed {
        Followed::Opened => lookup::close(&app, Why::FollowedLink),
        Followed::Again => {}
        Followed::Refused(what) => {
            logging::refused(window.label(), what, "");
            return Err(failed());
        }
        Followed::Failed => return Err(failed()),
    }
    Ok(())
}

/// Opens one of settings' links in the player's browser. The page only says which.
#[tauri::command(async)]
pub fn open_about(link: AboutLink, engine: State<'_, EngineHandle>) -> Result<(), UiError> {
    let link = match link {
        AboutLink::Site => Some(Link::Site),
        AboutLink::Release => Some(Link::Release),
        AboutLink::Commit => {
            let build = engine.settings.borrow().build.clone();
            build
                .exact_commit()
                .map(|hash| Link::Commit(hash.to_owned()))
        }
    };
    if link.as_ref().is_some_and(open_page) {
        return Ok(());
    }
    Err(UiError::new("The browser couldn't be opened."))
}

/// The one place that gives Windows an address to open. It would start a program by one as well, so whatever was asked
/// for, only a page of the site, of our own commit or of our newest release passes. Returns whether it opened.
fn open_page(link: &Link) -> bool {
    let Some(page) = link.address().as_deref().and_then(page_to_open) else {
        return false;
    };
    tauri_plugin_opener::open_url(page.as_str(), None::<&str>)
        .inspect_err(|error| {
            // Elsewhere its words hold the address, and that of a sign-in is not for the log.
            let error = cfg!(windows).then(|| error.to_string());
            tracing::warn!(error, "could not open the browser");
        })
        .is_ok()
}
