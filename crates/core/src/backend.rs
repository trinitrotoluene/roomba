//! Does the engine's jobs: the network and the disk.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio::task::AbortHandle;

use crate::api::documents::{self, Document};
use crate::api::{Client, Endpoints, types};
use crate::auth::{Secret, TokenStore, Tokens};
use crate::catalogue::CatalogueRead;
use crate::catalogue::disk::Stored;
use crate::data::{OwnOrders, SiteAlert};
use crate::input::{Answer, Input};
use crate::jobs::{Backend, Failure, Job, SocketJob, Ticket};
use crate::live::Connection;
use crate::now_ms;
use crate::plan::change::Changer;
use crate::reads::Reads;
use crate::session::change;
use crate::updates::{Fetcher, Installer, Release, UpdateNews, Updater};
use crate::view::UpdateFailure;

const SITE_ALERTS: u32 = 20;

/// Where our files are.
#[derive(Debug, Clone)]
pub struct Paths {
    pub settings: PathBuf,
    /// The copy of the items.
    pub items: PathBuf,
}

pub(crate) struct NetworkBackend {
    shared: Arc<Shared>,
    socket: Mutex<Option<Socket>>,
    /// A start or an end under way.
    change: Mutex<Option<AbortHandle>>,
    /// An update on its way.
    download: Mutex<Option<AbortHandle>>,
    /// The token given to the server last.
    sent: Arc<Mutex<Option<Secret>>>,
}

struct Shared {
    paths: Paths,
    endpoints: Endpoints,
    inputs: mpsc::Sender<Input>,
    client: Arc<Client>,
    tokens: Arc<Tokens>,
    /// Where an older version kept its session.
    old_store: Arc<dyn TokenStore>,
    plans: Changer,
    updates: Option<Updating>,
}

struct Updating {
    fetcher: Fetcher,
    installer: Arc<dyn Installer>,
    /// The installer that was downloaded and checked, until it runs.
    file: Mutex<Option<Vec<u8>>>,
}

struct Socket {
    items: watch::Sender<Vec<String>>,
    plan: watch::Sender<Option<String>>,
    sounds: watch::Sender<Vec<String>>,
    task: AbortHandle,
}

impl Drop for Socket {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl NetworkBackend {
    /// `stored` is the session of the last run.
    pub fn new(
        paths: Paths,
        endpoints: Endpoints,
        store: Arc<dyn TokenStore>,
        old_store: Arc<dyn TokenStore>,
        stored: Option<(Ticket, Secret)>,
        updater: Option<Updater>,
        inputs: mpsc::Sender<Input>,
    ) -> Result<Self, reqwest::Error> {
        let updates = match updater {
            Some(updater) => Some(Updating {
                fetcher: Fetcher::new(updater.releases)?,
                installer: updater.installer,
                file: Mutex::default(),
            }),
            None => None,
        };
        let client = Arc::new(Client::new(endpoints.clone())?);
        let tokens = Tokens::new(client.clone(), store, inputs.clone(), stored);
        let tokens = Arc::new(tokens);
        Ok(Self {
            shared: Arc::new(Shared {
                paths,
                endpoints,
                inputs,
                plans: Changer::new(client.clone(), tokens.clone()),
                client,
                tokens,
                old_store,
                updates,
            }),
            socket: Mutex::default(),
            change: Mutex::default(),
            download: Mutex::default(),
            sent: Arc::default(),
        })
    }

    /// Answers the reads of a screen, as the same player.
    pub fn reads(&self) -> Reads {
        Reads::new(self.shared.client.clone(), self.shared.tokens.clone())
    }

    // Not in a task of its own: opening, changing and closing must stay in order.
    fn socket(&self, ticket: Ticket, job: SocketJob) {
        let mut socket = self.socket.lock().unwrap_or_else(PoisonError::into_inner);
        match job {
            SocketJob::Open {
                items,
                plan,
                refused,
            } => {
                // The old one goes first: two would count against the player's browser.
                *socket = None;
                let (items, followed) = watch::channel(items);
                let (plan, pinned) = watch::channel(plan);
                let (sounds, claimed) = watch::channel(Vec::new());
                let last = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
                let connection = Connection {
                    address: self.shared.endpoints.socket.clone(),
                    tokens: self.shared.tokens.clone(),
                    refused: last.clone().filter(|_| refused),
                    sent: self.sent.clone(),
                    items: followed,
                    plan: pinned,
                    sounds: claimed,
                    ticket,
                    inputs: self.shared.inputs.clone(),
                };
                let task = tokio::spawn(connection.run()).abort_handle();
                *socket = Some(Socket {
                    items,
                    plan,
                    sounds,
                    task,
                });
            }
            SocketJob::Items(items) => {
                if let Some(socket) = &*socket {
                    socket.items.send_replace(items);
                }
            }
            SocketJob::Plan(slug) => {
                if let Some(socket) = &*socket {
                    socket.plan.send_replace(slug);
                }
            }
            SocketJob::Sounds(accounts) => {
                if let Some(socket) = &*socket {
                    socket.sounds.send_replace(accounts);
                }
            }
            SocketJob::Close => {
                if socket.take().is_some() {
                    tracing::info!("closed the socket");
                }
            }
        }
    }
}

impl Backend for NetworkBackend {
    fn start(&self, ticket: Ticket, job: Job) {
        if let Job::Socket(job) = job {
            self.socket(ticket, job);
            return;
        }
        if job == Job::SignIn {
            let tokens = self.shared.tokens.clone();
            // Not in the task: an end that comes right after this must find it.
            let attempt = tokens.begin(ticket);
            tokio::spawn(async move { tokens.sign_in(attempt).await });
            return;
        }
        let downloads = matches!(job, Job::DownloadUpdate(_));
        if downloads || job == Job::DropUpdate {
            let mut download = self.download.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(last) = download.take() {
                last.abort();
            }
        }
        let changes = matches!(job, Job::ChangeSession { .. });
        let signs_out = matches!(job, Job::EndSession);
        let shared = self.shared.clone();
        let task = tokio::spawn(async move {
            if let Some(answer) = shared.work(ticket, job).await {
                // This fails only when the program is ending.
                let _ = shared.inputs.send(Input::Answer(ticket, answer)).await;
            }
        });
        if downloads {
            let mut download = self.download.lock().unwrap_or_else(PoisonError::into_inner);
            *download = Some(task.abort_handle());
        }
        if changes || signs_out {
            let mut change = self.change.lock().unwrap_or_else(PoisonError::into_inner);
            let last = std::mem::replace(&mut *change, changes.then(|| task.abort_handle()));
            if let Some(last) = last {
                last.abort();
            }
        }
    }
}

impl Shared {
    /// Does a job. Returns None if whoever did it has already told the engine what came of it.
    async fn work(&self, ticket: Ticket, job: Job) -> Option<Answer> {
        Some(match job {
            Job::Refresh { anyway } => {
                if anyway {
                    self.tokens.refresh_now().await;
                } else {
                    let _ = self.tokens.access(None).await;
                }
                return None;
            }
            Job::EndSession => {
                self.tokens.end(ticket).await;
                Answer::Ended
            }
            Job::EndOldSession => {
                self.tokens.end_old(self.old_store.clone()).await;
                return None;
            }
            // Those have begun already. Plans are the engine's: they are read as a screen reads.
            Job::SignIn | Job::Socket(_) | Job::Plan { .. } | Job::PlanScratch { .. } => {
                return None;
            }
            Job::ChangeSession {
                change: what,
                sign_in,
            } => {
                Answer::SessionChanged(change::run(&self.client, &self.tokens, sign_in, what).await)
            }
            Job::ChangePlan {
                wish,
                name,
                sign_in,
            } => Answer::PlanChanged(self.plans.run(sign_in, wish, &name).await),
            Job::Running => Answer::Running(
                self.ask::<types::RunningData>(&documents::RUNNING_GATHERING, json!({}))
                    .await
                    .map(types::RunningData::session),
            ),
            Job::Reading => Answer::Reading(
                self.ask::<types::GatheringData>(&documents::GATHERING, json!({ "session": null }))
                    .await
                    .and_then(types::GatheringData::reading),
            ),
            Job::Accounts => Answer::Accounts(
                self.ask::<types::AccountsData>(&documents::LINKED_ACCOUNTS, json!({}))
                    .await
                    .and_then(types::AccountsData::accounts),
            ),
            Job::Orders => Answer::Orders(self.orders().await),
            Job::SiteAlerts => Answer::SiteAlerts(self.site_alerts().await),
            Job::StoredCatalogue => Answer::StoredCatalogue(self.stored_catalogue().await),
            Job::Catalogue => Answer::Catalogue(self.catalogue().await),
            Job::SaveSettings(settings) => {
                let path = self.paths.settings.clone();
                let written = tokio::task::spawn_blocking(move || settings.save(&path)).await;
                Answer::SettingsSaved(match written {
                    Ok(Ok(())) => true,
                    Ok(Err(error)) => {
                        tracing::warn!(%error, "could not write the settings");
                        false
                    }
                    Err(_) => false,
                })
            }
            Job::LookForUpdate(version) => {
                let updates = self.updates.as_ref()?;
                Answer::Update(UpdateNews::Looked(
                    updates.fetcher.look(version.as_ref()).await,
                ))
            }
            Job::DownloadUpdate(release) => {
                let updates = self.updates.as_ref()?;
                let percent = |percent| {
                    // Another comes: this one may be lost.
                    let answer = Answer::Update(UpdateNews::Percent(percent));
                    let _ = self.inputs.try_send(Input::Answer(ticket, answer));
                };
                Answer::Update(UpdateNews::Downloaded(
                    updates.download(&release, percent).await,
                ))
            }
            Job::DropUpdate => {
                self.updates.as_ref()?.take_file();
                return None;
            }
            Job::InstallUpdate { release, quietly } => {
                self.updates.as_ref()?.install(&release, quietly);
                Answer::Update(UpdateNews::NotInstalled)
            }
        })
    }

    /// Asks as the signed-in player. What the server refuses to tell isn't known now.
    async fn ask<T: DeserializeOwned>(
        &self,
        document: &Document,
        variables: Value,
    ) -> Result<T, Failure> {
        change::ask(&self.client, &self.tokens, None, document, variables)
            .await
            .map_err(|failure| match failure {
                Failure::Refused(_) => Failure::NotKnown,
                other => other,
            })
    }

    async fn orders(&self) -> Result<OwnOrders, Failure> {
        let (sell, buy) = tokio::join!(
            self.ask::<types::OrdersData>(&documents::ORDERS, json!({})),
            self.ask::<types::BuyOrdersData>(&documents::BUY_ORDERS, json!({})),
        );
        Ok(OwnOrders {
            sell: sell?.keys(),
            buy: buy?.keys(),
        })
    }

    async fn site_alerts(&self) -> Result<Vec<SiteAlert>, Failure> {
        let variables = json!({ "first": SITE_ALERTS });
        self.ask::<types::AlertsData>(&documents::ALERT_EVENTS, variables)
            .await?
            .alerts()
    }

    async fn stored_catalogue(&self) -> Option<CatalogueRead> {
        let path = self.paths.items.clone();
        let read = move || Stored::load(&path).map(Stored::into_read);
        tokio::task::spawn_blocking(read).await.ok().flatten()
    }

    async fn catalogue(&self) -> Result<CatalogueRead, Failure> {
        let (data, icons) = tokio::join!(
            self.ask::<types::CatalogueData>(&documents::CATALOGUE, json!({})),
            self.client.icon_index(),
        );
        let icons = icons.ok();
        let has_icons = icons.is_some();
        let mut items = data?.items(icons.as_ref())?;
        let path = self.paths.items.clone();
        let store = move || {
            if !has_icons && let Some(old) = Stored::load(&path) {
                // Better an older picture than none.
                let mut icons: HashMap<_, _> = old
                    .items
                    .into_iter()
                    .map(|item| (item.key, item.icon))
                    .collect();
                for item in &mut items {
                    item.icon = icons.remove(&item.key).flatten();
                }
            }
            let stored = Stored::new(items, has_icons, now_ms());
            stored.save(&path);
            stored.into_read()
        };
        tokio::task::spawn_blocking(store)
            .await
            .map_err(|_| Failure::Unreachable)
    }
}

impl Updating {
    async fn download(
        &self,
        release: &Release,
        on_percent: impl FnMut(u8),
    ) -> Result<(), UpdateFailure> {
        self.take_file();
        let file = self.fetcher.download(release, on_percent).await?;
        if let Err(error) = self.installer.check(release, &file) {
            tracing::error!(error, "what came as the update isn't the maintainer's");
            return Err(UpdateFailure::NotOurs);
        }
        tracing::info!(
            size = file.len(),
            "the update is here, and the maintainer's"
        );
        *self.file.lock().unwrap_or_else(PoisonError::into_inner) = Some(file);
        Ok(())
    }

    fn take_file(&self) -> Option<Vec<u8>> {
        self.file
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Returns only if it didn't work.
    fn install(&self, release: &Release, quietly: bool) {
        let Some(file) = self.take_file() else {
            tracing::error!("there is no update to install");
            return;
        };
        if let Err(error) = self.installer.install(release, &file, quietly) {
            tracing::error!(error, "could not start the installer");
        }
    }
}
