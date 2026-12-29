//! Brings the screens of the overlay and the search from the site, keeps them, and serves them to those two pages, as if
//! they were files of ours. They run with the rights of their window and no others (`src-tauri/capabilities/`).

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rumterm_core::Input;
#[cfg(any(debug_assertions, trial_screens))]
use rumterm_core::screens::Problem;
use rumterm_core::screens::{Fetcher, Found, Pack, Screen, Shelf, Site, next_look};
use rumterm_core::view::{ScreensFrom, ScreensState, ScreensView};
use tauri::utils::assets::{AssetKey, AssetsIter, CspHash};
use tauri::{AppHandle, Assets, Context, Manager, Runtime};

use crate::app_windows::{self, LOOKUP, OVERLAY};
use crate::game::GameWatch;
use crate::{lookup, pages};

/// Where a page finds them: below it the pack's id, then the file.
const FOLDER: &str = "/screens/";
/// A page that hasn't said by then that they work hangs.
const WORK_WITHIN: Duration = Duration::from_mins(1);
/// While others wait to be shown: how often to see whether the player looks.
const LOOK_AWAY_EVERY: Duration = Duration::from_secs(5);

/// The pack that the pages load. Others that came since wait for a quiet moment.
pub type Shown = Arc<Mutex<Option<Pack>>>;

fn locked<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Screens {
    shown: Shown,
    stock: Mutex<Stock>,
    from: ScreensFrom,
    /// None: these aren't stored.
    path: Option<PathBuf>,
}

struct Stock {
    shelf: Shelf,
    state: ScreensState,
    /// The site was asked since the start.
    asked: bool,
}

impl Screens {
    fn save(&self, shelf: &Shelf) {
        if let Some(path) = &self.path {
            shelf.save(path);
        }
    }

    fn view(&self) -> ScreensView {
        let state = locked(&self.stock).state;
        let shown = locked(&self.shown);
        let pack = shown.as_ref();
        ScreensView {
            id: pack.map(|pack| pack.id.clone()),
            built: pack.map(|pack| pack.built.clone()),
            from: self.from,
            state,
        }
    }

    fn shown_id(&self) -> Option<String> {
        locked(&self.shown).as_ref().map(|pack| pack.id.clone())
    }

    /// This start went well, if the site was asked and the overlay works.
    fn settle(&self) {
        let mut stock = locked(&self.stock);
        if stock.asked && stock.shelf.lives() {
            self.save(&stock.shelf);
        }
    }

    fn set_state(&self, app: &AppHandle, state: ScreensState) {
        locked(&self.stock).state = state;
        app_windows::tell(app, Input::Screens(self.view()));
    }

    /// The pages get the newest from here on. Returns whether those are others.
    fn show_newest(&self, app: &AppHandle) -> bool {
        let newest = locked(&self.stock).shelf.newest().cloned();
        let id = newest.as_ref().map(|pack| pack.id.clone());
        if self.shown_id() == id {
            return false;
        }
        *locked(&self.shown) = newest;
        tracing::info!(id, "the pages get these screens");
        app_windows::tell(app, Input::Screens(self.view()));
        true
    }
}

/// Our own files, and the screens that are shown. The pages' policy allows scripts of ours alone, and stays so.
struct Files<R: Runtime> {
    own: Option<Box<dyn Assets<R>>>,
    shown: Shown,
}

impl<R: Runtime> Assets<R> for Files<R> {
    fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        let Some(path) = key.as_ref().strip_prefix(FOLDER) else {
            return self.own.as_ref()?.get(key);
        };
        let (id, name) = path.split_once('/')?;
        let shown = locked(&self.shown);
        let pack = shown.as_ref().filter(|pack| pack.id == id)?;
        Some(Cow::Owned(pack.file(name)?.as_bytes().to_vec()))
    }

    fn iter(&self) -> Box<AssetsIter<'_>> {
        match &self.own {
            Some(own) => own.iter(),
            None => Box::new(std::iter::empty()),
        }
    }

    fn csp_hashes(&self, page: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        match &self.own {
            Some(own) => own.csp_hashes(page),
            None => Box::new(std::iter::empty()),
        }
    }
}

/// From here on the program's pages find what is shown beside our own files.
pub fn serve<R: Runtime>(context: &mut Context<R>) -> Shown {
    let shown = Shown::default();
    let files = |own| {
        let shown = shown.clone();
        Box::new(Files { own, shown })
    };
    let own = context.set_assets(files(None));
    context.set_assets(files(Some(own)));
    shown
}

/// Before the windows are made: they show what was stored at once.
pub fn start(
    app: &AppHandle,
    path: PathBuf,
    shown: Shown,
) -> Result<(), Box<dyn std::error::Error>> {
    let (from, path, shelf) = match given() {
        Some((from, pack)) => {
            let mut shelf = Shelf::default();
            if let Some(pack) = pack {
                shelf.bring(pack);
            }
            (from, None, shelf)
        }
        None => {
            let mut shelf = Shelf::load(&path);
            shelf.begins();
            (ScreensFrom::Site, Some(path), shelf)
        }
    };
    let state = if from == ScreensFrom::Site {
        ScreensState::Getting
    } else {
        ScreensState::Newest
    };
    let screens = Screens {
        shown,
        stock: Mutex::new(Stock {
            shelf,
            state,
            asked: false,
        }),
        from,
        path,
    };
    screens.save(&locked(&screens.stock).shelf);
    app.manage(screens);
    let screens = app.state::<Screens>();
    screens.show_newest(app);
    screens.set_state(app, state);
    if from == ScreensFrom::Site {
        let fetcher = Fetcher::new(Site::new()?)?;
        tauri::async_runtime::spawn(keep_up(app.clone(), fetcher));
    }
    Ok(())
}

/// Looks for others at the start and every few hours, and shows them once nobody is looking.
async fn keep_up(app: AppHandle, fetcher: Fetcher) {
    let mut failures = 0_u32;
    loop {
        let screens = app.state::<Screens>();
        let found = fetcher
            .look(|id| locked(&screens.stock).shelf.knows(id))
            .await;
        let state = match found {
            Ok(Found::New(pack)) => {
                tracing::info!(id = pack.id, built = pack.built, "new screens");
                let mut stock = locked(&screens.stock);
                stock.shelf.bring(pack);
                screens.save(&stock.shelf);
                ScreensState::Newest
            }
            Ok(Found::Known) if locked(&screens.stock).shelf.has_refused() => ScreensState::Failed,
            Ok(Found::Known) => ScreensState::Newest,
            Ok(Found::ForNewer) => ScreensState::ForNewer,
            Err(problem) => {
                tracing::warn!(%problem, "could not get the newest screens");
                ScreensState::Unreachable
            }
        };
        locked(&screens.stock).asked = true;
        screens.settle();
        failures = if state == ScreensState::Unreachable {
            failures.saturating_add(1)
        } else {
            0
        };
        screens.set_state(&app, state);

        let has_screens = locked(&screens.stock).shelf.newest().is_some();
        let next = tokio::time::Instant::now() + next_look(failures, has_screens, random());
        while !take_up(&app) && tokio::time::Instant::now() < next {
            tokio::time::sleep(LOOK_AWAY_EVERY).await;
        }
        tokio::time::sleep_until(next).await;
    }
}

/// From 0 to 1.
fn random() -> f64 {
    f64::from(rumterm_core::now_ms().unsigned_abs() as u32 % 1000) / 1000.0
}

/// Shows the newest screens if the player sees neither window now, or has none yet. The page begins anew with them: what the
/// overlay shows is the engine's, and loses nothing. Returns whether nothing waits any more.
fn take_up(app: &AppHandle) -> bool {
    let screens = app.state::<Screens>();
    let shown = screens.shown_id();
    if locked(&screens.stock).shelf.newest().map(|pack| &pack.id) == shown.as_ref() {
        return true;
    }
    if shown.is_none() {
        // Both pages ask again and again, and load them by themselves.
        screens.show_newest(app);
        return true;
    }
    let is_seen = app.state::<Arc<GameWatch>>().is_shown() || lookup::is_open(app);
    if !is_seen {
        renew(app);
    }
    !is_seen
}

fn renew(app: &AppHandle) {
    pages::renew(app, || {
        app.state::<Screens>().show_newest(app);
    });
}

fn screen_of(label: &str) -> Option<Screen> {
    match label {
        OVERLAY => Some(Screen::Overlay),
        LOOKUP => Some(Screen::Search),
        _ => None,
    }
}

/// What the window's page is to load now. It has a minute to say that it works.
pub fn load(app: &AppHandle, label: &str) -> ScreensView {
    let screens = app.state::<Screens>();
    let mut view = screens.view();
    // From Vite there are none. And a page that is about to go must not learn of those that come.
    if tauri::is_dev() || pages::leaves(app, label) {
        view.id = None;
    }
    // They are taken for hostile, and wait for the locks. The page asks again.
    match pages::is_locked(app, label) {
        Some(true) => {}
        Some(false) => (view.id, view.state) = (None, ScreensState::Failed),
        None => view.id = None,
    }
    let (Some(id), Some(screen)) = (view.id.clone(), screen_of(label)) else {
        return view;
    };
    let waits = move |app: &AppHandle| {
        let screens = app.state::<Screens>();
        locked(&screens.stock).shelf.waits_for(screen, &id)
    };
    if waits(app) {
        let app = app.clone();
        let label = label.to_owned();
        let id = view.id.clone().unwrap_or_default();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(WORK_WITHIN).await;
            if waits(&app) {
                tracing::error!(label, "its screen doesn't say that it works");
                fail(&app, &id);
            }
        });
    }
    view
}

/// The page tells whether its screen works.
pub fn hear(app: &AppHandle, label: &str, id: &str, work: bool) {
    let Some(screen) = screen_of(label).filter(|_| !pages::leaves(app, label)) else {
        return;
    };
    if !work {
        fail(app, id);
        return;
    }
    let screens = app.state::<Screens>();
    {
        let mut stock = locked(&screens.stock);
        if stock.shelf.works(screen, id) {
            tracing::info!(label, "its screen works");
            screens.save(&stock.shelf);
        }
    }
    screens.settle();
}

/// The page of the overlay or the search has crashed or hangs, or all have.
pub fn page_failed(app: &AppHandle) {
    if let Some(id) = app.state::<Screens>().shown_id() {
        fail(app, &id);
    }
}

/// Goes back to the last screens that worked, if these never have.
fn fail(app: &AppHandle, id: &str) {
    let screens = app.state::<Screens>();
    {
        let mut stock = locked(&screens.stock);
        if !stock.shelf.fails(id) {
            return;
        }
        screens.save(&stock.shelf);
    }
    tracing::error!(id, "these screens don't work: back to the last that did");
    renew(app);
    screens.set_state(app, ScreensState::Failed);
}

/// Screens that aren't the site's. A release has none, and doesn't know of any way to give it some.
fn given() -> Option<(ScreensFrom, Option<Pack>)> {
    #[cfg(debug_assertions)]
    if let Some(folder) = std::env::var_os("RUMTERM_SCREENS") {
        let pack = Pack::from_folder(folder.as_ref());
        return Some((ScreensFrom::Folder, usable(pack)));
    }
    #[cfg(trial_screens)]
    return Some((ScreensFrom::Trial, usable(built_in())));
    #[cfg(not(trial_screens))]
    None
}

#[cfg(any(debug_assertions, trial_screens))]
fn usable(pack: Result<Pack, Problem>) -> Option<Pack> {
    pack.inspect_err(|error| tracing::error!(%error, "the screens given can't be used"))
        .ok()
}

/// Of a build made with `RUMTERM_TRIAL_SCREENS` (`build.rs`).
#[cfg(trial_screens)]
fn built_in() -> Result<Pack, Problem> {
    macro_rules! file {
        ($name:literal) => {
            include_bytes!(concat!(env!("TRIAL_SCREENS"), "/", $name)).as_slice()
        };
    }
    Pack::new(file!("manifest.json"), |name| {
        let file = match name {
            "overlay.js" => file!("overlay.js"),
            "overlay.css" => file!("overlay.css"),
            "search.js" => file!("search.js"),
            "search.css" => file!("search.css"),
            _ => return None,
        };
        Some(file.to_vec())
    })
}
