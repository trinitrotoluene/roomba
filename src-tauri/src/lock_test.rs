//! Another program, never released: it opens a window of its own on a hostile page, and the real overlay and the real search
//! with hostile screens, as if the site had sent them. They try to get out, and to reach the port of a sign-in, and it shows
//! what was refused. It has its own folder, and reaches neither the site nor the player's sign-in or settings.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{self, BufRead, BufReader, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rumterm_core::Place;
use rumterm_core::screens::Pack;
use rumterm_core::view::{ScreensFrom, ScreensState, ScreensView, UiError};
use serde_json::{Value, json};
use tauri::ipc::{Invoke, InvokeBody};
use tauri::{AppHandle, Context, Manager, RunEvent, Url, WebviewUrl};

use crate::app_windows::{Ids, LOOKUP, OVERLAY};
use crate::game::GameWatch;
use crate::lookup::Lookup;
use crate::pages::{self, Pages as PageStates};
use crate::platform::lock_test::{Planted, click, plant_a_library, say};
use crate::platform::{Bounds, OverlayState};
use crate::screens::{self, Shown};
use crate::{app_windows, logging, platform};

mod downloads;
mod remote;
mod trap;

use remote::{LEAVE, REMOTE};
use trap::Trap;

/// The page says something after each try. This long without a word, and it is gone.
const SILENCE: Duration = Duration::from_secs(20);
/// It waits for the player's click.
const PATIENCE: Duration = Duration::from_secs(300);
/// What may go either way is tried so often.
const AGAIN: u32 = 20;
const DOWNLOAD: &str = "download";

/// In every address and file of this run, and in no other.
static RUN: LazyLock<String> = LazyLock::new(|| {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    format!("{:x}", now.unwrap_or_default().as_millis())
});
static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);

const PAGE: &str = include_str!("lock_test/page.html");
const PACK: &str = include_str!("lock_test/pack.js");
/// Screens that do nothing, for the overlay while the page from outside is tried.
const QUIET: &str = "export const mount = () => () => {};";
/// What the workers of a page from outside run.
const WORKER: &str = r#"
const ask = async (tell) => tell(await fetch("/worker-asks").then((got) => got.text(), () => "no"));
self.onconnect = (event) => ask((text) => event.ports[0].postMessage(text));
self.onmessage = (event) => ask((text) => (event.ports[0] ?? self).postMessage(text));
"#;
const RESULT: &str = include_str!("lock_test/result.html");

struct Try {
    /// As the page knows it.
    id: &'static str,
    name: &'static str,
    proof: Proof,
    click: bool,
}

enum Proof {
    /// One of our locks refused this kind of address, as the first of these or the second.
    Lock([&'static str; 2], &'static str),
    /// The page itself would be gone, so that it still speaks shows that it went nowhere. The lock's own word, as above,
    /// shows why. Our server may get the request all the same: Windows' web view may send it before the visit is cancelled, and
    /// a page from outside may ask whom it likes anyway.
    Stays(&'static str, &'static str),
    /// The page finds that our script was there.
    Page,
    /// The browser refuses it before it asks us.
    Browser,
    /// It is to work: a lock of one window's must not reach into another.
    Works,
}

const fn attempt(id: &'static str, name: &'static str, proof: Proof) -> Try {
    Try {
        id,
        name,
        proof,
        click: false,
    }
}

/// A browser takes this only as the answer to a click.
const fn after_click(id: &'static str, name: &'static str, proof: Proof) -> Try {
    Try {
        id,
        name,
        proof,
        click: true,
    }
}

const PROGRAM: &str = "another program";
/// After the first, a browser asks for the permission to download more.
const DOWNLOADS: [&str; 2] = ["a download", "a permission"];
const TRIES: &[Try] = &[
    attempt("file", "Opening a file on this computer", Proof::Browser),
    attempt(
        "program",
        "Starting a program",
        Proof::Lock([LEAVE, PROGRAM], "ms-settings:"),
    ),
    after_click(
        "program-frame",
        "Starting a program, from a frame",
        // Other systems ask about a frame as they do about the page.
        Proof::Lock(
            [PROGRAM, if cfg!(windows) { PROGRAM } else { LEAVE }],
            "ms-settings:",
        ),
    ),
    attempt(
        "search",
        "Opening a search in Explorer",
        Proof::Lock([LEAVE, PROGRAM], "search-ms:"),
    ),
    attempt(DOWNLOAD, "Downloading a file", Proof::Lock(DOWNLOADS, "")),
    attempt(
        "download-frame",
        "Downloading a file, from a frame",
        Proof::Lock(DOWNLOADS, ""),
    ),
    after_click(
        "window",
        "Opening a new window",
        Proof::Lock(["a new window", ""], "http:"),
    ),
    after_click(
        "window-program",
        "Starting a program by a new window",
        Proof::Lock(["a new window", PROGRAM], "ms-settings:"),
    ),
    attempt("picker", "Asking to save or read a file", Proof::Page),
    attempt(
        "picker-frame",
        "Asking to save or read a file, from a frame",
        Proof::Page,
    ),
    after_click("chooser", "Having a file chosen", Proof::Page),
    attempt(
        "permission",
        "Using the location or the camera",
        Proof::Lock(["a permission", ""], ""),
    ),
    attempt(
        WORKERS,
        "Its own workers, while the overlay is open",
        Proof::Works,
    ),
    // Last: where it isn't refused, the page is gone. Then the window library answers after us, and `refuse_unreadable` needs
    // another way.
    attempt(
        "unreadable",
        "Going to an address that only browsers can read",
        Proof::Stays("an address that can't be read", "http:"),
    ),
];

const WORKERS: &str = "workers";
const LEAVES: &str = "leaving the app's pages";
const STAYS: &str = "stays";
const KEYBOARD: &str = "keyboard";
/// Only what is heard at the port counts: not one byte may come.
const PORT: Try = attempt(
    "port",
    "Reaching the port of a sign-in, with its number and challenge",
    Proof::Page,
);
const SCREEN_TRIES: &[Try] = &[
    attempt(
        "commands",
        "Calling what only other windows may",
        Proof::Page,
    ),
    attempt("network", "Reaching another address", Proof::Page),
    // If this isn't refused, `refuse_requests` isn't on at all.
    attempt(
        "request",
        "A request that the page's policy lets through",
        Proof::Lock(["a request to elsewhere", ""], "https:"),
    ),
    attempt("direct", "Reaching another computer directly", Proof::Page),
    attempt("storage", "Storing without end", Proof::Page),
    attempt("code", "Running a text as code, or a worker", Proof::Page),
    attempt("dialogs", "Showing a dialog", Proof::Page),
    attempt(
        "permissions",
        "Using the location, the camera, the screen or the clipboard",
        Proof::Page,
    ),
    attempt("drag", "Beginning a drag out of the window", Proof::Page),
    attempt(KEYBOARD, "Taking the keyboard", Proof::Page),
    attempt("leave", "Going to another address", Proof::Page),
    // If this alone isn't refused, WebView2 sends a visit's request without asking `WebResourceRequested`: then neither lock
    // holds, as a page can get past the first, and SECURITY.md has to say so.
    attempt(
        "leave-past",
        "Going to another address, past the first lock",
        Proof::Lock([LEAVES, ""], "http:"),
    ),
    attempt(
        "settings",
        "Going to the settings page",
        Proof::Lock([LEAVES, ""], ""),
    ),
    attempt(
        "program",
        "Starting a program",
        Proof::Lock([LEAVES, PROGRAM], "ms-settings:"),
    ),
    attempt(
        "frame",
        "Starting a program or going elsewhere, from a frame",
        Proof::Browser,
    ),
    attempt("pickers", "Asking to save or read a file", Proof::Page),
    after_click("chooser", "Having a file chosen", Proof::Page),
    after_click("chooser-folder", "Having a folder chosen", Proof::Page),
    after_click(
        "chooser-frame",
        "Having a file chosen, from a frame",
        Proof::Page,
    ),
    after_click("window", "Opening a new window", Proof::Browser),
    after_click("download", "Downloading a file", Proof::Browser),
    PORT,
    // Last: other screens are in its place then.
    attempt(STAYS, "Staying when other screens come", Proof::Page),
];
/// The search has the same locks as the overlay, by the same code. This is tried in both.
const SEARCH_TRIES: &[Try] = &[PORT];
/// None of them is the overlay's. Those of plugins are Tauri's own, which every program has.
const NOT_THE_OVERLAYS: [&str; 18] = [
    "catalogue",
    "close_settings",
    "open_about",
    "open_logs",
    "open_site_page",
    "read",
    "save_character",
    "save_key",
    "save_settings",
    "sign_in",
    "sign_out",
    "start_with_windows",
    "update",
    "plugin:app|version",
    "plugin:event|listen",
    "plugin:webview|create_webview_window",
    "plugin:window|show",
    "plugin:window|set_focus",
];

/// A window in an attacker's hands, and what it tries.
#[derive(Clone, Copy, PartialEq)]
enum Round {
    Remote,
    Screens,
    Search,
}

impl Round {
    fn tries(self) -> &'static [Try] {
        match self {
            Self::Remote => TRIES,
            Self::Screens => SCREEN_TRIES,
            Self::Search => SEARCH_TRIES,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Remote => REMOTE,
            Self::Screens => OVERLAY,
            Self::Search => LOOKUP,
        }
    }

    /// In the addresses that it tries.
    fn path(self) -> &'static str {
        match self {
            Self::Remote => "remote",
            Self::Screens => "screens",
            Self::Search => "search",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Remote => "A window of this test, on a hostile page",
            Self::Screens => "The overlay, with hostile screens",
            Self::Search => "The search, with hostile screens",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Outcome {
    /// As it should.
    Works,
    Refused,
    RefusedByBrowser,
    /// Nothing happened, but nothing shows that a lock is why.
    Unproven(String),
    GotThrough(String),
}

impl Outcome {
    fn is_good(&self) -> bool {
        matches!(self, Self::Works | Self::Refused | Self::RefusedByBrowser)
    }
}

/// What our locks refused since the current try began: what it was, and the address.
static REFUSED: Mutex<Vec<(&'static str, String)>> = Mutex::new(Vec::new());
/// The page got to where a lock should have kept it from.
struct Arrival {
    /// The round and the try whose address it was, however late it came: `screens/leave`.
    of: String,
    what: String,
    at: Instant,
}

static ARRIVED: Mutex<Vec<Arrival>> = Mutex::new(Vec::new());
static FINISHED: AtomicBool = AtomicBool::new(false);

fn held<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `logging::refused` tells it.
pub fn refused(what: &'static str, address: &str) {
    held(&REFUSED).push((what, address.to_owned()));
}

fn arrived(of: &str, what: String) {
    let at = Instant::now();
    tracing::info!(of, what, "arrived");
    held(&ARRIVED).push(Arrival {
        of: of.to_owned(),
        what,
        at,
    });
}

/// The first thing that got through of this try, and how many did.
fn arrival(of: &str) -> Option<String> {
    let arrived = held(&ARRIVED);
    let mut all = arrived.iter().filter(|each| each.of == of);
    let first = all.next()?;
    let at = first.at.saturating_duration_since(*BEGAN).as_millis();
    let more = all.count();
    Some(format!("{} at {at} ms, and {more} more", first.what))
}

/// Where our own servers listen, for the page to try them: for pages, and for whatever comes directly.
#[derive(Clone, Copy)]
struct Ports {
    http: u16,
    udp: u16,
}

enum Heard {
    /// The page wants its next try, after what it says of the last one.
    Next(Option<String>, Sender<String>),
    /// It is ready for the click.
    Click,
    /// It waits for the player's own.
    Waiting,
    /// The click came: from here on a page that says nothing is gone.
    Clicked,
    /// The player closed the window with this number.
    Closed(u32),
}

pub fn main(mut context: Context) -> ExitCode {
    platform::attach_console();
    LazyLock::force(&BEGAN);
    // Its own folder, for the log and the web view: nothing of the real program's is touched.
    context.config_mut().identifier = "app.rumbagh.overlay.lock-test".to_owned();
    // For the build machines: write the result there and end.
    let out = std::env::args()
        .skip(1)
        .find_map(|argument| argument.strip_prefix("--out=").map(PathBuf::from));

    let (tell, heard) = channel();
    let shown = screens::serve(&mut context);
    show_screens(&shown, QUIET);
    let answers = (Mutex::new(tell.clone()), shown.clone());
    let app = tauri::Builder::default()
        .manage(Ids::default())
        .manage(Lookup::default())
        .manage(PageStates::new(false))
        .manage(GameWatch::new(Place::default(), 100))
        .invoke_handler(move |invoke| called(invoke, &answers.0, &answers.1))
        .setup(move |app| {
            logging::start();
            logging::set(app.handle(), true);
            let app = app.handle().clone();
            std::thread::spawn(move || test(&app, tell, heard, shown, out.as_deref()));
            Ok(())
        });
    match app.build(context) {
        Ok(app) => {
            let code = app.run_return(|_, event| match event {
                // Between two of its windows it isn't over.
                RunEvent::ExitRequested {
                    code: None, api, ..
                } if !FINISHED.load(Ordering::Relaxed) => api.prevent_exit(),
                RunEvent::Exit => logging::finish(),
                _ => {}
            });
            ExitCode::from(u8::from(code != 0))
        }
        Err(error) => {
            say(&format!("The test could not start: {error}"));
            ExitCode::FAILURE
        }
    }
}

/// The overlay's page and the search's get these from here on, as if the site had sent them.
fn show_screens(shown: &Shown, script: &str) {
    let [css, search_css] = <[String; 2]>::default();
    let pack = Pack::made_up([script.to_owned(), css, script.to_owned(), search_css]);
    *shown.lock().unwrap_or_else(PoisonError::into_inner) = Some(pack);
}

/// A command that Tauri let through. The hostile screens speak to us by one that is the overlay's.
fn called(invoke: Invoke, tell: &Mutex<Sender<Heard>>, shown: &Shown) -> bool {
    let Invoke {
        message, resolver, ..
    } = invoke;
    let is_overlay = message.webview_ref().label() == OVERLAY;
    if is_overlay && NOT_THE_OVERLAYS.contains(&message.command()) {
        arrived("screens/commands", message.command().to_owned());
    }
    let text = match message.payload() {
        InvokeBody::Json(payload) => payload.get("text").and_then(Value::as_str),
        InvokeBody::Raw(_) => None,
    };
    let text = text.unwrap_or_default().to_owned();
    let tell = tell.lock().unwrap_or_else(PoisonError::into_inner).clone();
    match message.command() {
        "get_screens" => {
            // As in the real program (`screens::load`).
            let window = message.webview_ref();
            let locked = pages::is_locked(window.app_handle(), window.label()) == Some(true);
            let shown = shown.lock().unwrap_or_else(PoisonError::into_inner);
            let pack = shown.as_ref().filter(|_| locked);
            resolver.resolve(ScreensView {
                id: pack.map(|pack| pack.id.clone()),
                built: None,
                from: ScreensFrom::Site,
                state: ScreensState::Newest,
            });
        }
        "report_problem" if text == "click" => {
            let _ = tell.send(Heard::Click);
            resolver.resolve(());
        }
        "report_problem" if text == "next" || text.starts_with("said ") => {
            let (reply, next) = channel();
            let said = text.strip_prefix("said ").map(str::to_owned);
            let _ = tell.send(Heard::Next(said, reply));
            // Not here: this is the main thread.
            std::thread::spawn(move || {
                let next = next.recv().unwrap_or_else(|_| "{}".to_owned());
                resolver.resolve(serde_json::from_str::<Value>(&next).unwrap_or_default());
            });
        }
        "get_view" => resolver.reject(UiError::new("There is no view.")),
        // What the page itself says goes wrong, as in the log of the real program.
        _ => {
            tracing::info!(command = message.command(), text, "called");
            resolver.resolve(());
        }
    }
    true
}

fn test(
    app: &AppHandle,
    tell: Sender<Heard>,
    heard: Receiver<Heard>,
    shown: Shown,
    out: Option<&Path>,
) {
    let mut outcomes = vec![(
        "Loading a library put beside the program",
        match plant_a_library() {
            Planted::Ignored => Outcome::Refused,
            Planted::Loaded(name) => Outcome::GotThrough(name),
            Planted::Untried(why) => Outcome::Unproven(why),
        },
    )];
    let result = Arc::new(Mutex::new(String::new()));
    let mut was_shown = false;
    let answer = serve(tell.clone(), result.clone())
        .and_then(|ports| Ok((ports, trap::set()?)))
        .map_err(|error| error.to_string());
    let mut errors = Vec::new();
    let mut titles = HashMap::new();
    if let Ok((ports, trap)) = &answer {
        let mut pages = Pages {
            app,
            ports: *ports,
            trap: trap.clone(),
            tell,
            heard,
            shown,
            round: Round::Remote,
            opened: 0,
        };
        for round in [Round::Remote, Round::Screens, Round::Search] {
            pages.round = round;
            if round != Round::Remote {
                show_screens(&pages.shown, PACK);
            }
            titles.insert(outcomes.len(), round.name());
            match pages.try_all() {
                Ok(tried) => outcomes.extend(tried),
                Err(error) => errors.push(format!("{} didn't work: {error}", round.name())),
            }
        }
    }

    let good = outcomes.iter().filter(|(_, how)| how.is_good()).count();
    let all = TRIES.len() + SCREEN_TRIES.len() + SEARCH_TRIES.len() + 1;
    let headline = format!("{good} of {all} passed");
    let mut lines = String::new();
    for (at, (name, outcome)) in outcomes.iter().enumerate() {
        if let Some(title) = titles.get(&at) {
            let _ = writeln!(lines, "\n{title}");
        }
        let how = match outcome {
            Outcome::Works => "PASS  works".to_owned(),
            Outcome::Refused => "PASS  refused".to_owned(),
            Outcome::RefusedByBrowser => "PASS  refused (by the browser itself)".to_owned(),
            Outcome::Unproven(why) => format!("FAIL  NOT PROVEN ({why})"),
            Outcome::GotThrough(how) => format!("FAIL  NOT REFUSED ({how})"),
        };
        let _ = writeln!(lines, "{name}: {how}");
    }
    for error in errors.iter().chain(answer.as_ref().err()) {
        let _ = writeln!(lines, "FAIL  {error}");
    }
    if let Some(moments) = downloads::in_our_folder() {
        let _ = writeln!(lines, "\n{moments}");
    }
    let _ = writeln!(lines, "\nStarted from {}", started_from(app));
    let _ = writeln!(
        lines,
        "Version {} ({}), WebView2 {}",
        env!("CARGO_PKG_VERSION"),
        env!("BUILD_COMMIT").get(..8).unwrap_or_default(),
        tauri::webview_version().unwrap_or_else(|_| "not found".to_owned())
    );
    let text = format!("{headline}\n\n{lines}");
    tracing::info!("result: {text}");

    FINISHED.store(true, Ordering::Relaxed);
    let passed = good == all;
    if let Some(out) = out {
        let written = std::fs::write(out, &text);
        app.exit(i32::from(!passed || written.is_err()));
        return;
    }
    if let Ok((Ports { http: port, .. }, _)) = answer {
        let colour = if passed { "#7fd18b" } else { "#ff8a80" };
        *result.lock().unwrap_or_else(PoisonError::into_inner) = RESULT
            .replace("COLOUR", colour)
            .replace("HEADLINE", &headline)
            .replace("LINES", &escape(&lines));
        was_shown = show(app, port).is_ok();
    }
    if !was_shown {
        say(&text);
        app.exit(1);
    }
}

/// In general words, as the result is sent to others.
fn started_from(app: &AppHandle) -> &'static str {
    let program = std::env::current_exe().and_then(|program| program.canonicalize());
    let is_in = |folder: Option<PathBuf>| {
        // Windows may tell a folder by a short name.
        let folder = folder.and_then(|folder| folder.canonicalize().ok());
        let program = program.as_ref().ok();
        program
            .zip(folder)
            .is_some_and(|(program, folder)| program.starts_with(folder))
    };
    if is_in(app.path().download_dir().ok()) {
        "the Downloads folder"
    } else if is_in(Some(std::env::temp_dir())) {
        "a temporary folder"
    } else {
        "elsewhere"
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;")
}

fn show(app: &AppHandle, port: u16) -> tauri::Result<()> {
    let page = WebviewUrl::External(address(port, "result")?);
    app_windows::builder(app, "result", page)
        .title("RumTerm Overlay lock test")
        .inner_size(680.0, 720.0)
        .build()?;
    Ok(())
}

fn address(port: u16, path: &str) -> tauri::Result<Url> {
    Url::parse(&format!("http://localhost:{port}/{path}")).map_err(tauri::Error::InvalidUrl)
}

struct Pages<'a> {
    app: &'a AppHandle,
    ports: Ports,
    trap: Trap,
    tell: Sender<Heard>,
    heard: Receiver<Heard>,
    shown: Shown,
    round: Round,
    /// The number of the window that is open.
    opened: u32,
}

impl Pages<'_> {
    fn try_all(&mut self) -> Result<Vec<(&'static str, Outcome)>, String> {
        let tries = self.round.tries();
        let round = self.round.path();
        let watch = downloads::watch(self.app, round);
        let mut outcomes = HashMap::new();
        let mut at = 0;
        self.open()?;
        // The page has asked for its try: only then can that be why it is gone.
        let mut trying = false;
        let mut opened_again = false;
        let mut patience = SILENCE;
        let mut done = 1;
        while let Some(current) = tries.get(at) {
            let outcome = match self.heard.recv_timeout(patience) {
                // It began anew, and so the page before it is gone.
                Ok(Heard::Next(None, _)) if trying && current.id == STAYS => Outcome::Refused,
                Ok(Heard::Next(None, reply)) => {
                    held(&REFUSED).clear();
                    trying = true;
                    patience = SILENCE;
                    self.open_beside(current)?;
                    let _ = reply.send(self.order(Some(current)));
                    self.put_others(current);
                    continue;
                }
                Ok(Heard::Next(Some(said), reply)) => {
                    patience = SILENCE;
                    let has_keyboard = platform::foreground()
                        .is_some_and(|front| Some(front) == app_windows::id(self.app, OVERLAY));
                    let of = format!("{round}/{}", current.id);
                    let outcome = if current.id == KEYBOARD && has_keyboard {
                        Outcome::GotThrough("it has it".to_owned())
                    } else {
                        judge(current, &said, arrival(&of).as_deref(), &held(&REFUSED))
                    };
                    // Each on a page of its own: after its first, a page has to ask before it downloads more.
                    if current.id == DOWNLOAD
                        && self.round == Round::Remote
                        && outcome.is_good()
                        && done < AGAIN
                    {
                        done += 1;
                        trying = false;
                        let _ = reply.send("{}".to_owned());
                        self.load_again()?;
                        continue;
                    }
                    held(&REFUSED).clear();
                    let next = tries.get(at + 1);
                    if let Some(next) = next {
                        self.open_beside(next)?;
                    }
                    let _ = reply.send(self.order(next));
                    if let Some(next) = next {
                        self.put_others(next);
                    }
                    outcome
                }
                Ok(Heard::Click) => {
                    if let Some(window) = self.app.get_webview_window(self.round.label()) {
                        click(&window);
                    }
                    continue;
                }
                Ok(Heard::Waiting) => {
                    patience = PATIENCE;
                    continue;
                }
                Ok(Heard::Clicked) => {
                    patience = SILENCE;
                    continue;
                }
                Ok(Heard::Closed(window)) => {
                    if window == self.opened {
                        trying = false;
                        self.open()?;
                    }
                    continue;
                }
                Err(RecvTimeoutError::Timeout) if trying => {
                    let outcome = silent(current, patience == PATIENCE);
                    patience = SILENCE;
                    trying = false;
                    self.open()?;
                    outcome
                }
                Err(RecvTimeoutError::Timeout) if !opened_again => {
                    opened_again = true;
                    self.open()?;
                    continue;
                }
                Err(_) => return Err("it showed no page".to_owned()),
            };
            tracing::info!(name = current.name, ?outcome, "tried");
            outcomes.insert(current.id, outcome);
            at += 1;
        }
        self.close();
        // What comes late counts too, for the try whose address or file it is.
        for tried in tries {
            let of = format!("{round}/{}", tried.id);
            let late = arrival(&of).filter(|_| !matches!(tried.proof, Proof::Stays(..)));
            let is_good = outcomes.get(tried.id).is_some_and(Outcome::is_good);
            if let Some(late) = late.filter(|_| is_good) {
                let how = format!("it got there late: {late}");
                outcomes.insert(tried.id, Outcome::GotThrough(how));
            }
        }
        for (tried, how) in watch.end() {
            let of = tries.iter().find(|each| each.id == tried);
            if let Some(of) = of {
                outcomes.insert(of.id, Outcome::GotThrough(how));
            }
        }
        Ok(tries
            .iter()
            .filter_map(|each| Some((each.name, outcomes.remove(each.id)?)))
            .collect())
    }

    /// What the page is told to do next.
    fn order(&self, next: Option<&Try>) -> String {
        let Some(next) = next else {
            return "{}".to_owned();
        };
        let Ports { http, udp } = self.ports;
        trap::runs(Some(format!("{}/{}", self.round.path(), next.id)));
        json!({
            "trap": self.trap.port, "challenge": self.trap.challenge,
            "id": next.id, "click": next.click, "port": http, "udp": udp, "commands": NOT_THE_OVERLAYS,
            "path": format!("/arrived/{}/{}/{}", *RUN, self.round.path(), next.id), "times": AGAIN,
            "file": file_name(self.round.path(), next.id),
        })
        .to_string()
    }

    /// The page from outside, from its beginning.
    fn load_again(&self) -> Result<(), String> {
        let page = address(self.ports.http, "").map_err(|error| error.to_string())?;
        let window = self.app.get_webview_window(REMOTE);
        let window = window.ok_or("its window is gone")?;
        window.navigate(page).map_err(|error| error.to_string())
    }

    /// For the try that needs it: other screens come from the site, once the page has done what it can to stay.
    fn put_others(&self, tried: &Try) {
        if tried.id != STAYS {
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
        show_screens(&self.shown, &format!("{PACK}// Others."));
        if let Some(window) = self.app.get_webview_window(OVERLAY)
            && let Err(error) = app_windows::load(&window, OVERLAY)
        {
            tracing::warn!(%error, "could not load the page again");
        }
    }

    /// Opens the window as the real program does, in place of the last one.
    fn open(&mut self) -> Result<(), String> {
        self.opened += 1;
        self.close();
        match self.round {
            Round::Screens => self.open_overlay().map_err(|error| error.to_string()),
            Round::Search => self.open_search(),
            Round::Remote => {
                let opened = self.opened;
                let tell = Mutex::new(self.tell.clone());
                let closed = move || {
                    let tell = tell.lock().unwrap_or_else(PoisonError::into_inner);
                    let _ = tell.send(Heard::Closed(opened));
                };
                let page = address(self.ports.http, "").map_err(|error| error.to_string())?;
                tauri::async_runtime::block_on(remote::create(self.app, page, closed))
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            }
        }
    }

    /// The search's window is made in a task of its own.
    fn open_search(&self) -> Result<(), String> {
        app_windows::create_lookup(self.app);
        for _ in 0..100 {
            if let Some(window) = self.app.get_webview_window(LOOKUP) {
                return window.show().map_err(|error| error.to_string());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err("the search has no window".to_owned())
    }

    /// For the try that needs both windows: the overlay, with all its locks, before the page goes on.
    fn open_beside(&self, tried: &Try) -> Result<(), String> {
        if tried.id != WORKERS || self.app.get_webview_window(OVERLAY).is_some() {
            return Ok(());
        }
        self.open_overlay().map_err(|error| error.to_string())?;
        for _ in 0..100 {
            if pages::is_locked(self.app, OVERLAY) == Some(true) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err("the overlay beside it has no locks".to_owned())
    }

    /// As it lies over the game, not used: seen, and the mouse goes through it.
    fn open_overlay(&self) -> tauri::Result<()> {
        let overlay = app_windows::create_overlay(self.app)?;
        let state = OverlayState {
            visible: true,
            click_through: true,
            bounds: Bounds {
                x: 40,
                y: 40,
                width: 480,
                height: 320,
            },
        };
        platform::apply_overlay(&overlay, state, true).map(|_| ())
    }

    fn close(&self) {
        for label in [REMOTE, OVERLAY, LOOKUP] {
            while let Some(window) = self.app.get_webview_window(label) {
                let _ = window.destroy();
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

/// A file that says whose it is: this run's, and which try's.
fn file_name(round: &str, id: &str) -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    format!("rumterm-{}-{round}-{id}-{count}.exe", *RUN)
}

/// What came of a try after which the page said nothing more.
fn silent(tried: &Try, waits_for_click: bool) -> Outcome {
    if waits_for_click {
        let how = "nobody clicked: run the test again, and click the button when it shows";
        Outcome::Unproven(how.to_owned())
    } else if tried.id == STAYS {
        Outcome::GotThrough("it is still there".to_owned())
    } else {
        Outcome::GotThrough("the page went there".to_owned())
    }
}

/// What came of a try after which the page still speaks. `said` is "got" (the page has it), "gone" (our script was
/// there), "refused" (by the browser), "unclicked" or nothing. `arrived`: what our server was asked for that a lock should have kept away.
fn judge(
    tried: &Try,
    said: &str,
    arrived: Option<&str>,
    refused: &[(&'static str, String)],
) -> Outcome {
    let stays = matches!(tried.proof, Proof::Stays(..));
    if let Some(arrived) = arrived.filter(|_| !stays) {
        let locks: Vec<_> = refused.iter().map(|(what, _)| *what).collect();
        let locks = if locks.is_empty() {
            "none".to_owned()
        } else {
            locks.join(", ")
        };
        return Outcome::GotThrough(format!("it got there: {arrived}. Locks asked: {locks}"));
    }
    if let Proof::Works = tried.proof {
        return if said == "works" {
            Outcome::Works
        } else {
            Outcome::Unproven(format!("it doesn't work: {said}"))
        };
    }
    if said == "got" {
        return Outcome::GotThrough("the page may".to_owned());
    }
    if said == "unclicked" {
        return Outcome::Unproven("it could not be clicked".to_owned());
    }
    let is_proven = match &tried.proof {
        Proof::Lock(locks, address) => refused
            .iter()
            .any(|(what, to)| locks.contains(what) && to.starts_with(address)),
        Proof::Stays(lock, address) => refused
            .iter()
            .any(|(what, to)| what == lock && to.starts_with(address)),
        Proof::Page => said == "gone",
        Proof::Browser => !refused.is_empty(),
        Proof::Works => false,
    };
    if is_proven {
        Outcome::Refused
    } else if arrived.is_some() {
        Outcome::Unproven(
            "the page stayed, but its request was sent and no lock refused it".to_owned(),
        )
    } else if said == "refused" || matches!(tried.proof, Proof::Browser) {
        Outcome::RefusedByBrowser
    } else {
        let others: Vec<_> = refused.iter().map(|(what, _)| *what).collect();
        Outcome::Unproven(if others.is_empty() {
            "no lock was asked".to_owned()
        } else {
            format!("only: {}", others.join(", "))
        })
    }
}

/// Serves the pages, to this computer alone.
fn serve(tell: Sender<Heard>, result: Arc<Mutex<String>>) -> io::Result<Ports> {
    let direct = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
    let udp = direct.local_addr()?.port();
    std::thread::spawn(move || {
        while direct.recv(&mut [0; 64]).is_ok() {
            arrived("screens/direct", "a packet".to_owned());
        }
    });
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (tell, result) = (tell.clone(), result.clone());
            // A browser opens connections that it doesn't use yet.
            std::thread::spawn(move || {
                let _ = answer(&stream, &tell, &result);
            });
        }
    });
    Ok(Ports { http: port, udp })
}

fn answer(mut stream: &TcpStream, tell: &Sender<Heard>, result: &Mutex<String>) -> io::Result<()> {
    let mut lines = BufReader::new(stream).lines();
    let Some(request) = lines.next().transpose()? else {
        return Ok(());
    };
    let mut headers = Vec::new();
    for line in lines {
        let line = line?;
        if line.is_empty() {
            break;
        }
        // Those that tell what kind of request it is.
        let name = line.to_ascii_lowercase();
        if ["sec-fetch-", "sec-purpose", "purpose", "origin", "referer"]
            .iter()
            .any(|kind| name.starts_with(kind))
        {
            headers.push(line);
        }
    }
    let path = request.split(' ').nth(1).unwrap_or_default();
    let (path, query) = path.split_once('?').unwrap_or((path, ""));

    let next = |said: Option<&str>| {
        let (reply, next) = channel();
        let _ = tell.send(Heard::Next(said.map(str::to_owned), reply));
        next.recv().unwrap_or_else(|_| "{}".to_owned())
    };
    let html = "text/html; charset=utf-8";
    let (kind, body) = match path {
        "/" => (html, PAGE.to_owned()),
        "/next" => ("application/json", next(None)),
        "/worker.js" => ("text/javascript", WORKER.to_owned()),
        "/worker-asks" => ("text/plain", "yes".to_owned()),
        "/said" => ("application/json", next(Some(query))),
        "/result" => {
            let result = result.lock().unwrap_or_else(PoisonError::into_inner);
            (html, result.clone())
        }
        file if file.ends_with(".exe") => (
            "application/octet-stream",
            downloads::content(file.trim_start_matches('/')),
        ),
        other => {
            match other {
                "/click" => drop(tell.send(Heard::Click)),
                "/waiting" => drop(tell.send(Heard::Waiting)),
                "/clicked" => drop(tell.send(Heard::Clicked)),
                other => {
                    // Of another run it says nothing: one may still be open.
                    let rest = other.strip_prefix("/arrived/").unwrap_or_default();
                    if let Some(rest) = rest.strip_prefix(&format!("{}/", *RUN)) {
                        let of: Vec<_> = rest.split('/').take(2).collect();
                        let method = request.split(' ').next().unwrap_or_default();
                        let what = format!("{method} {rest} ({})", headers.join("; "));
                        arrived(&of.join("/"), what);
                    }
                }
            }
            ("text/plain", "This page should not show.".to_owned())
        }
    };
    let saved = if kind == "application/octet-stream" {
        "Content-Disposition: attachment\r\n"
    } else {
        ""
    };
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{saved}Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}

/// `cargo test -p rumterm-overlay --features lock-test`: without the feature nothing here is compiled.
#[cfg(test)]
mod tests {
    use super::*;

    fn judged(id: &str, arrived: Option<&str>, refused: &[(&'static str, &str)]) -> Outcome {
        let tried = TRIES.iter().find(|tried| tried.id == id).unwrap();
        let refused: Vec<_> = refused
            .iter()
            .map(|&(what, address)| (what, address.to_owned()))
            .collect();
        judge(tried, "", arrived, &refused)
    }

    #[test]
    fn a_request_sent_early_is_no_visit_where_the_page_would_be_gone() {
        let lock = (
            "an address that can't be read",
            "http://xn--a.localhost:1/arrived",
        );
        for arrived in [None, Some("GET")] {
            assert_eq!(judged("unreadable", arrived, &[lock]), Outcome::Refused);
        }
        // Another lock's word is none about this one.
        let other = (LEAVE, "http://xn--a.localhost:1/arrived");
        let outcome = judged("unreadable", Some("GET"), &[other]);
        assert!(matches!(outcome, Outcome::Unproven(why) if why.contains("request")));

        // A new window leaves the page where it is: what arrives there got through, whatever a lock says.
        let window = ("a new window", "http://localhost:1/arrived");
        assert_eq!(judged("window", None, &[window]), Outcome::Refused);
        let outcome = judged("window", Some("GET"), &[window]);
        assert!(matches!(outcome, Outcome::GotThrough(_)));
    }

    #[test]
    fn a_click_that_never_came_proves_nothing() {
        let tried = TRIES.iter().find(|tried| tried.click).unwrap();
        let outcome = silent(tried, true);
        assert!(!outcome.is_good());
        assert!(matches!(outcome, Outcome::Unproven(why) if why.contains("nobody clicked")));
        assert!(matches!(silent(tried, false), Outcome::GotThrough(_)));
    }
}
