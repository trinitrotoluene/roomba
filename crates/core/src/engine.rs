//! The one task that owns all state. Everything reaches it as an [`Input`]; views leave through a
//! `watch` channel each.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;

use crate::api::Endpoints;
use crate::auth::{Secret, TokenStore};
use crate::backend::{NetworkBackend, Paths};
use crate::input::{Answer, Command, Input};
use crate::jobs::{Backend, Job, Ticket};
use crate::now_ms;
use crate::plan::{Pinned, With};
use crate::reads::{self, ReadFailure, Reads};
use crate::settings::{Hotkeys, Settings};
use crate::state::State;
use crate::updates::{Setup, Updater};
use crate::view::{
    BuildInfo, CatalogueItem, LookupView, SettingsView, UiError, overlay::OverlayView,
};

/// How many answers of the network wait while the engine is busy. After that whoever brings more waits
/// too, so that a flood from the server can't fill the memory.
const ANSWER_QUEUE: usize = 256;
/// The least time between two overlay views, unless the player did something.
const OVERLAY_EVERY: Duration = Duration::from_millis(500);

pub struct Options {
    pub build: BuildInfo,
    pub settings: Settings,
    /// The keys in use. They differ from those in the settings where these can't be used.
    pub hotkeys: Hotkeys,
    /// Where the shell keeps the log, for the player to read.
    pub log_folder: String,
    pub paths: Paths,
    pub endpoints: Endpoints,
    pub store: Arc<dyn TokenStore>,
    /// Where versions before 0.9.5 kept their session. It is ended, and never used.
    pub old_store: Arc<dyn TokenStore>,
    /// The refresh token of the last run's session.
    pub stored: Option<Secret>,
    /// None: this program was built without a key, and can't update itself.
    pub updater: Option<Updater>,
}

#[derive(Debug, thiserror::Error)]
#[error("the network can't be used: {0}")]
pub struct StartError(#[from] reqwest::Error);

pub struct Engine {
    state: State,
    backend: Arc<dyn Backend>,
    /// What the shell tells: what the player does, and where the game is.
    told: mpsc::UnboundedReceiver<Input>,
    /// What came of the jobs.
    answers: mpsc::Receiver<Input>,
    answers_go_to: mpsc::Sender<Input>,
    overlay: watch::Sender<OverlayView>,
    overlay_sent: Option<Instant>,
    lookup: watch::Sender<LookupView>,
    settings: watch::Sender<SettingsView>,
    plan: watch::Sender<Option<Pinned>>,
    reads: Arc<Reads>,
}

/// The shell's end of the engine: inputs go in, the latest views come out.
#[derive(Clone)]
pub struct EngineHandle {
    inputs: mpsc::UnboundedSender<Input>,
    pub overlay: watch::Receiver<OverlayView>,
    pub lookup: watch::Receiver<LookupView>,
    pub settings: watch::Receiver<SettingsView>,
    /// Apart from the views, as its figures are large.
    pub plan: watch::Receiver<Option<Pinned>>,
    reads: Arc<Reads>,
}

impl EngineHandle {
    /// Tells the engine something. It never waits, so the main thread may call it, and nothing is ever lost.
    /// This queue has no limit, which is safe as only the player, our own pages and the thread that watches the game fill
    /// it. Returns false once the engine has ended.
    pub fn tell(&self, input: Input) -> bool {
        self.inputs.send(input).is_ok()
    }

    /// Has the engine do something a player asked for, and waits for how it went.
    pub async fn command<T>(
        &self,
        command: impl FnOnce(oneshot::Sender<Result<T, UiError>>) -> Command,
    ) -> Result<T, UiError> {
        let (reply, answer) = oneshot::channel();
        let gone = || UiError::new("The program is ending.");
        if !self.tell(Input::Command(command(reply))) {
            return Err(gone());
        }
        answer.await.map_err(|_| gone())?
    }

    /// Every item, for a page that searches them itself. Waits until they were read once.
    pub async fn items(&self) -> Result<Vec<CatalogueItem>, ReadFailure> {
        let (reply, answer) = oneshot::channel();
        self.tell(Input::Command(Command::Items { reply }));
        answer.await.unwrap_or(Err(ReadFailure::Unreachable))
    }

    /// Asks one of the queries that a screen may ask as the player, and returns its `data`. Dropping this ends it.
    pub async fn read(&self, name: &str, variables: Value) -> Result<Value, ReadFailure> {
        let slug = reads::saved_slug(name, &variables);
        let answer = self.reads.read(name, variables).await?;
        if let Some(slug) = slug.filter(|_| reads::is_no_plan(&answer)) {
            self.tell(Input::PlanGone(slug));
        }
        Ok(answer)
    }
}

impl Engine {
    /// Fails when Windows has no TLS for us.
    pub fn new(options: Options) -> Result<(Self, EngineHandle), StartError> {
        let now = now_ms();
        let updates = match &options.updater {
            None => Setup::NoKey,
            Some(_) => Setup::On,
        };
        let state = State::new(
            options.build,
            options.settings,
            options.hotkeys,
            options.log_folder,
            options.stored.is_some(),
            updates,
            now,
        );
        let (inputs, told) = mpsc::unbounded_channel();
        let (answers_go_to, answers) = mpsc::channel(ANSWER_QUEUE);
        let (overlay, overlay_view) = watch::channel(state.overlay(now));
        let (lookup, lookup_view) = watch::channel(state.lookup(now));
        let (settings, settings_view) = watch::channel(state.settings());
        let (plan, pinned) = watch::channel(None);
        let stored = state.sign_in_ticket().zip(options.stored);
        let backend = NetworkBackend::new(
            options.paths,
            options.endpoints,
            options.store,
            options.old_store,
            stored,
            options.updater,
            answers_go_to.clone(),
        )?;
        let reads = Arc::new(backend.reads());
        let handle = EngineHandle {
            inputs,
            overlay: overlay_view,
            lookup: lookup_view,
            settings: settings_view,
            plan: pinned,
            reads: reads.clone(),
        };
        let engine = Self {
            state,
            backend: Arc::new(backend),
            told,
            answers,
            answers_go_to,
            overlay,
            overlay_sent: None,
            lookup,
            settings,
            plan,
            reads,
        };
        Ok((engine, handle))
    }

    /// Runs for as long as the program does. Must be polled inside a Tokio runtime.
    pub async fn run(mut self) {
        let mut at_once = false;
        loop {
            self.reads.allow(self.state.may_read(now_ms()));
            for (ticket, job) in self.state.take_jobs() {
                match job {
                    Job::Plan { slug } => self.read(ticket, |reads| async move {
                        Answer::Plan(reads.plan(&slug).await)
                    }),
                    Job::PlanScratch { saved } => self.read(ticket, |reads| async move {
                        Answer::PlanScratch(reads.costing(&saved, With::Nothing).await)
                    }),
                    job => self.backend.start(ticket, job),
                }
            }
            let held = self.publish(at_once);
            let deadline = self.deadline(held);
            let input = tokio::select! {
                input = self.told.recv() => match input {
                    Some(input) => Some(input),
                    // Nobody is left to show anything.
                    None => return,
                },
                Some(answer) = self.answers.recv() => Some(answer),
                () = until(deadline) => None,
            };
            at_once = matches!(
                input,
                Some(
                    Input::Command(_)
                        | Input::DismissNotices(_)
                        | Input::Interact(_)
                        | Input::Hidden(_)
                        | Input::Update(_)
                        | Input::Placed(_)
                        | Input::Arranged(_)
                        | Input::Game(_)
                        | Input::Answer(_, Answer::SettingsSaved(_))
                )
            );
            let now = now_ms();
            match input {
                Some(input) => {
                    tracing::debug!(kind = input.kind(), "input");
                    self.state.apply(input, now);
                }
                None => self.state.tick(now),
            }
            at_once |= self.state.take_urgent();
        }
    }

    /// Has a craft plan read as a screen reads.
    fn read<F>(&self, ticket: Ticket, read: impl FnOnce(Arc<Reads>) -> F)
    where
        F: Future<Output = Answer> + Send + 'static,
    {
        let answer = read(self.reads.clone());
        let answers = self.answers_go_to.clone();
        tokio::spawn(async move {
            // This fails only when the program is ending.
            let _ = answers.send(Input::Answer(ticket, answer.await)).await;
        });
    }

    /// Sends the views that changed. If the overlay's has to wait, returns until when.
    fn publish(&mut self, at_once: bool) -> Option<Instant> {
        let now = now_ms();
        send_if_changed(&self.plan, self.state.plan());
        send_if_changed(&self.lookup, self.state.lookup(now));
        send_if_changed(&self.settings, self.state.settings());
        let view = self.state.overlay(now);
        if *self.overlay.borrow() == view {
            return None;
        }
        let next = self.overlay_sent.map(|sent| sent + OVERLAY_EVERY);
        if !at_once && let Some(next) = next.filter(|&next| next > Instant::now()) {
            return Some(next);
        }
        self.overlay_sent = Some(Instant::now());
        self.overlay.send_replace(view);
        None
    }

    fn deadline(&self, held: Option<Instant>) -> Option<Instant> {
        let now = now_ms();
        let next = self.state.deadline(now).map(|at| {
            // At least a little ahead, so that a deadline that stays can't make this spin.
            let wait = u64::try_from(at - now).unwrap_or(0).max(10);
            Instant::now() + Duration::from_millis(wait)
        });
        held.into_iter().chain(next).min()
    }
}

/// Waits until the deadline, or for ever if there is none.
async fn until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

fn send_if_changed<V: PartialEq>(channel: &watch::Sender<V>, view: V) {
    channel.send_if_modified(|last| {
        let changed = *last != view;
        if changed {
            *last = view;
        }
        changed
    });
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;
    use crate::api::fake::{FakeApi, Respond};
    use crate::auth::{MemoryStore, Tokens};
    use crate::data::Reading;
    use crate::game::{GameMode, GameState};
    use crate::session::Change;
    use crate::view::SessionState;

    /// Stands in for the network: knows of a gathering session alone, and takes as long for each answer.
    struct Session {
        answers: mpsc::Sender<Input>,
        runs: AtomicBool,
    }

    impl Backend for Session {
        fn start(&self, ticket: Ticket, job: Job) {
            if let Job::ChangeSession { change, .. } = job {
                self.runs.store(change != Change::End, Ordering::Relaxed);
            }
            let runs = self.runs.load(Ordering::Relaxed);
            let answer = match job {
                Job::ChangeSession { .. } => Answer::SessionChanged(Ok(())),
                Job::Running => Answer::Running(Ok(runs.then(String::new))),
                Job::Reading => Answer::Reading(Ok(runs.then(|| Reading {
                    loot: None,
                    id: Some(String::new()),
                    elapsed_seconds: 0,
                    tracked_seconds: 0,
                    worth: 0.0,
                    hourly: None,
                    items: Vec::new(),
                }))),
                _ => return,
            };
            let answers = self.answers.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(300)).await;
                let _ = answers.send(Input::Answer(ticket, answer)).await;
            });
        }
    }

    /// Signed in, and asks the network for nothing.
    fn engine() -> (Engine, EngineHandle) {
        let options = Options {
            build: BuildInfo {
                version: String::new(),
                commit: String::new(),
                dirty: false,
                local: true,
            },
            settings: Settings::default(),
            hotkeys: Hotkeys::default(),
            log_folder: String::new(),
            paths: Paths {
                settings: "".into(),
                items: "".into(),
            },
            endpoints: Endpoints::new().unwrap(),
            store: Arc::new(MemoryStore::default()),
            old_store: Arc::new(MemoryStore::default()),
            stored: Some(Secret::new(String::new())),
            updater: None,
        };
        let (mut engine, handle) = Engine::new(options).unwrap();
        engine.backend = Arc::new(Session {
            answers: engine.answers_go_to.clone(),
            runs: AtomicBool::new(false),
        });
        (engine, handle)
    }

    /// Each answer takes 300 ms, less than the overlay's views are apart otherwise.
    #[tokio::test(start_paused = true)]
    async fn what_came_of_a_click_and_the_reading_after_it_show_at_once() {
        let (engine, handle) = engine();
        let mut overlay = handle.overlay.clone();
        tokio::spawn(engine.run());
        handle.tell(Input::Game(GameState::InFront {
            mode: GameMode::Borderless,
        }));
        handle.tell(Input::Interact(true));
        let is = |state| move |view: &OverlayView| view.session.state == state;
        overlay.wait_for(is(SessionState::Idle)).await.unwrap();

        let clicked = Instant::now();
        handle.tell(Input::StartSession { keep: false });
        overlay.wait_for(is(SessionState::Starting)).await.unwrap();
        overlay.wait_for(is(SessionState::Running)).await.unwrap();
        assert!(clicked.elapsed() < Duration::from_millis(350));
        overlay
            .wait_for(|view| view.gathering.is_some())
            .await
            .unwrap();
        assert!(clicked.elapsed() < Duration::from_millis(700));
    }

    /// One "hidden" or "the mouse is off" that got lost would leave the overlay the wrong way round until the next.
    #[tokio::test]
    async fn nothing_the_shell_tells_is_lost_however_much_waits() {
        let (engine, handle) = engine();

        let openings = 10_000;
        for _ in 0..openings {
            assert!(handle.tell(Input::Lookup(true)));
        }
        tokio::spawn(engine.run());

        let mut lookup = handle.lookup.clone();
        let all = lookup.wait_for(|view| view.opening == openings);
        let in_time = tokio::time::timeout(Duration::from_secs(10), all).await;
        assert!(in_time.is_ok());
    }

    #[tokio::test]
    async fn a_screen_reads_only_with_the_game_there_and_until_the_player_signs_out() {
        let data = serde_json::json!({ "items": [] });
        let body = serde_json::json!({ "data": data });
        let never = Arc::default();
        let api = FakeApi::start([Respond::With(body.clone()), Respond::Once(never, body)]).await;
        let (mut engine, mut handle) = engine();
        let store = Arc::new(MemoryStore::default());
        let tokens = Tokens::new(api.client(), store, engine.answers_go_to.clone(), None);
        let sign_in = engine.state.sign_in_ticket().unwrap();
        tokens.hold_in(sign_in, "token").await;
        handle.reads = Arc::new(Reads::new(api.client(), Arc::new(tokens)));
        engine.reads = handle.reads.clone();
        let read = || handle.read("GetMyOrders", Value::Null);
        let soon = Duration::from_millis(100);

        assert_eq!(read().await, Err(ReadFailure::SignedOut));
        tokio::spawn(engine.run());
        tokio::time::sleep(soon).await;
        assert_eq!(read().await, Err(ReadFailure::Unreachable));
        handle.tell(Input::Game(GameState::InFront {
            mode: GameMode::Borderless,
        }));
        tokio::time::sleep(soon).await;
        assert_eq!(read().await, Ok(data));

        let sign_out = async {
            tokio::time::sleep(soon).await;
            handle.command(|reply| Command::SignOut { reply }).await
        };
        let (cut_off, signed_out) = tokio::join!(read(), sign_out);
        assert!(signed_out.is_ok());
        assert_eq!(cut_off, Err(ReadFailure::SignedOut));
    }
}
