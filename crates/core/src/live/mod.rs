//! One WebSocket connection, from opening to its loss. When to open the next is the engine's to say.
//!
//! We send JSON text and get one protobuf message a frame.

mod messages;

use std::collections::BTreeMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use prost::Message as _;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, MissedTickBehavior, interval, sleep_until, timeout};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async_with_config};
use url::Url;

use crate::api::types::rarity;
use crate::auth::{Secret, Tokens};
use crate::catalogue::key;
use crate::data::{
    Account, Craft, CraftXp, Gathered, Growing, GrowingNeed, OrderSide, PassiveCrafts, PlanTold,
    Progress, Reading, Skill, Stamina, Trade,
};
use crate::input::{Answer, Input, Loss, SocketEvent};
use crate::jobs::Ticket;
use crate::view::PlanCount;
use messages::{
    GatheringSession, LootItem, MarketUpdate, PlanCounts, ProgressAccount, ProgressCraft,
    SessionItem, StaminaAccount, TradeExecuted,
};

const OPENS_WITHIN: Duration = Duration::from_secs(15);
const PING_EVERY: Duration = Duration::from_secs(30);
/// Hearing nothing at all for this long, not even answers to our pings, the connection is dead.
const SILENT_FOR: Duration = Duration::from_secs(45);
const COUNTS_EVERY: Duration = Duration::from_secs(5 * 60);
/// So that no message grows long.
const KEYS_A_MESSAGE: usize = 100;
/// Matches no market. It must be in the first message: without it we are sent far more than we use.
const NO_INDEX: &str = "none";
/// Far more items than a plan has.
const MOST_COUNTS: usize = 2_000;
const LARGEST_MESSAGE: usize = 4 * 1024 * 1024;

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
type Renewals = watch::Receiver<Option<Secret>>;

pub(crate) struct Connection {
    pub address: Url,
    pub tokens: Arc<Tokens>,
    /// The token that the server refused, if it did. It wants another.
    pub refused: Option<Secret>,
    /// The token that was last sent, for the next connection to know.
    pub sent: Arc<std::sync::Mutex<Option<Secret>>>,
    /// The items to follow.
    pub items: watch::Receiver<Vec<String>>,
    /// The plan to say how it stands, by its slug.
    pub plan: watch::Receiver<Option<String>>,
    /// The characters whose stamina we sound for, so that the site doesn't.
    pub sounds: watch::Receiver<Vec<String>>,
    pub ticket: Ticket,
    pub inputs: mpsc::Sender<Input>,
}

impl Connection {
    /// Runs until the connection is lost, and then tells the engine why.
    pub async fn run(mut self) {
        let loss = match self.open().await {
            Ok((socket, items, renewals)) => self.listen(socket, items, renewals).await,
            Err(loss) => loss,
        };
        self.tell(SocketEvent::Lost(loss)).await;
    }

    async fn tell(&self, event: SocketEvent) -> bool {
        let answer = Input::Answer(self.ticket, Answer::Socket(event));
        self.inputs.send(answer).await.is_ok()
    }

    fn remember(&self, token: Secret) {
        *self
            .sent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(token);
    }

    /// The renewals are those after the token it was opened with, even the ones that came meanwhile.
    async fn open(&mut self) -> Result<(Socket, HashSet<String>, Renewals), Loss> {
        let mut renewals = self.tokens.renewals();
        let access = self.tokens.access(self.refused.as_ref()).await;
        let token = access.map_err(|_| Loss::Network)?;
        // A newer one, if it was renewed since.
        let token = renewals.borrow_and_update().clone().unwrap_or(token);
        tracing::info!("opening the socket");
        let mut socket = connect(&self.address).await?;
        self.identify(&mut socket, token).await?;

        let items = self.items.borrow_and_update().clone();
        let mut parts = items.chunks(KEYS_A_MESSAGE);
        // Everything that keeps us out of the whole market's events goes in the first message.
        let first = json!({
            "type": "subscribe",
            "indexSlugs": [NO_INDEX],
            "items": parts.next().unwrap_or_default(),
            "gatheringStamina": true,
            "gatheringProgress": true,
            "currentCrafts": true,
            "gatheringSession": true,
            "gatheringNow": true,
            "passiveCrafts": true,
        });
        send(&mut socket, &first).await?;
        self.claim(&mut socket).await?;
        self.pin(&mut socket, None).await?;
        for part in parts {
            send(&mut socket, &json!({ "type": "subscribe", "items": part })).await?;
        }
        tracing::info!(items = items.len(), "the socket is open and subscribed");
        self.tell(SocketEvent::Open).await;
        Ok((socket, items.into_iter().collect(), renewals))
    }

    async fn identify(&self, socket: &mut Socket, token: Secret) -> Result<(), Loss> {
        let identify = json!({ "type": "identify", "token": token.expose() });
        self.remember(token);
        send(socket, &identify).await
    }

    async fn claim(&mut self, socket: &mut Socket) -> Result<(), Loss> {
        let sounds = self.sounds.borrow_and_update().clone();
        send(socket, &json!({ "type": "overlay", "sounds": sounds })).await
    }

    /// Tells the server which plan to say how it stands, in place of `last`, and returns it.
    async fn pin(
        &mut self,
        socket: &mut Socket,
        last: Option<String>,
    ) -> Result<Option<String>, Loss> {
        let next = self.plan.borrow_and_update().clone();
        let change = match (&next, last) {
            (Some(slug), _) => json!({ "type": "subscribe", "plan": slug }),
            (None, Some(last)) => json!({ "type": "unsubscribe", "plan": last }),
            (None, None) => return Ok(None),
        };
        send(socket, &change).await?;
        Ok(next)
    }

    async fn listen(
        &mut self,
        mut socket: Socket,
        mut followed: HashSet<String>,
        mut renewals: Renewals,
    ) -> Loss {
        let mut ping = interval(PING_EVERY);
        ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
        ping.reset();
        let mut count = interval(COUNTS_EVERY);
        count.reset();
        let mut counts = Counts::default();
        let mut pinned = self.plan.borrow().clone();
        let mut silent_at = Instant::now() + SILENT_FOR;
        loop {
            let sent = tokio::select! {
                message = socket.next() => {
                    silent_at = Instant::now() + SILENT_FOR;
                    match message {
                        Some(Ok(Message::Binary(frame))) => {
                            if let Some(event) = counts.read(&frame) && !self.tell(event).await {
                                return Loss::Network;
                            }
                            Ok(())
                        }
                        Some(Ok(Message::Close(frame))) => return closed(frame.as_ref()),
                        Some(Ok(_)) => Ok(()),
                        Some(Err(error)) => {
                            tracing::info!(error = describe(&error), "the socket broke");
                            return Loss::Network;
                        }
                        None => {
                            tracing::info!("the socket ended");
                            return Loss::Network;
                        }
                    }
                }
                _ = ping.tick() => send(&mut socket, &json!({ "type": "ping" })).await,
                _ = count.tick() => {
                    counts.log();
                    Ok(())
                }
                () = sleep_until(silent_at) => {
                    tracing::info!("the socket went silent");
                    return Loss::Network;
                }
                Ok(()) = renewals.changed() => {
                    let token = renewals.borrow_and_update().clone();
                    match token {
                        // Private messages stop when the token given before ends.
                        Some(token) => {
                            tracing::debug!("identifying again");
                            self.identify(&mut socket, token).await
                        }
                        None => Ok(()),
                    }
                }
                Ok(()) = self.items.changed() => {
                    let items = self.items.borrow_and_update().iter().cloned().collect();
                    let result = follow(&mut socket, &followed, &items).await;
                    followed = items;
                    result
                }
                Ok(()) = self.plan.changed() => match self.pin(&mut socket, pinned.take()).await {
                    Ok(next) => {
                        pinned = next;
                        Ok(())
                    }
                    Err(loss) => Err(loss),
                },
                Ok(()) = self.sounds.changed() => self.claim(&mut socket).await,
            };
            if let Err(loss) = sent {
                return loss;
            }
        }
    }
}

async fn connect(address: &Url) -> Result<Socket, Loss> {
    let mut request = address.as_str().into_client_request().map_err(|error| {
        tracing::error!(error = describe(&error), "not an address for a socket");
        Loss::Network
    })?;
    request.headers_mut().insert(
        "User-Agent",
        HeaderValue::from_static(concat!("RumTermOverlay/", env!("CARGO_PKG_VERSION"))),
    );
    let config = WebSocketConfig::default().max_message_size(Some(LARGEST_MESSAGE));
    let opened = timeout(
        OPENS_WITHIN,
        connect_async_with_config(request, Some(config), false),
    )
    .await;
    match opened {
        Ok(Ok((socket, _))) => Ok(socket),
        Ok(Err(Error::Http(response))) => {
            let status = response.status().as_u16();
            tracing::info!(status, "the socket was refused");
            Err(match status {
                401 | 403 => Loss::Verify,
                429 | 503 => Loss::Busy,
                _ => Loss::Network,
            })
        }
        Ok(Err(error)) => {
            tracing::info!(error = describe(&error), "could not open the socket");
            Err(Loss::Network)
        }
        Err(_) => {
            tracing::info!("the socket took too long to open");
            Err(Loss::Network)
        }
    }
}

// Not the library's words: they may hold what was sent.
fn describe(error: &Error) -> &'static str {
    match error {
        Error::ConnectionClosed | Error::AlreadyClosed => "closed",
        Error::Io(_) => "no connection",
        Error::Tls(_) => "no secure connection",
        Error::Capacity(_) => "a message is too large",
        Error::Protocol(_) => "broken off",
        Error::Http(_) | Error::HttpFormat(_) => "refused",
        Error::Url(_) => "not an address",
        _ => "other",
    }
}

fn closed(frame: Option<&CloseFrame>) -> Loss {
    let code = frame.map(|frame| u16::from(frame.code));
    let reason = frame.map_or("", |frame| frame.reason.as_str());
    tracing::info!(code, reason, "the server closed the socket");
    if reason == "verify" {
        Loss::Verify
    } else {
        Loss::Network
    }
}

async fn send(socket: &mut Socket, message: &Value) -> Result<(), Loss> {
    let sent = timeout(
        OPENS_WITHIN,
        socket.send(Message::text(message.to_string())),
    )
    .await;
    if matches!(sent, Ok(Ok(()))) {
        return Ok(());
    }
    tracing::info!("could not send on the socket");
    Err(Loss::Network)
}

/// Tells the server the differences. First what to drop, as it takes 500 at most.
async fn follow(
    socket: &mut Socket,
    old: &HashSet<String>,
    new: &HashSet<String>,
) -> Result<(), Loss> {
    let dropped: Vec<&String> = old.difference(new).collect();
    let added: Vec<&String> = new.difference(old).collect();
    tracing::info!(
        added = added.len(),
        dropped = dropped.len(),
        "the items to follow changed"
    );
    for (kind, keys) in [("unsubscribe", dropped), ("subscribe", added)] {
        for part in keys.chunks(KEYS_A_MESSAGE) {
            send(socket, &json!({ "type": kind, "items": part })).await?;
        }
    }
    Ok(())
}

/// How many messages came, by type.
#[derive(Default)]
struct Counts {
    by_kind: BTreeMap<i32, u32>,
    unreadable: u32,
}

impl Counts {
    fn read(&mut self, frame: &[u8]) -> Option<SocketEvent> {
        let Ok(message) = MarketUpdate::decode(frame) else {
            self.unreadable += 1;
            return None;
        };
        *self.by_kind.entry(message.kind).or_default() += 1;
        match message.kind {
            messages::TRADE_EXECUTED => message.trade.and_then(trade).map(SocketEvent::Trade),
            messages::CLOSED_LISTING => Some(SocketEvent::ClosedListing),
            messages::GATHERING_STAMINA => {
                let accounts = message.stamina.unwrap_or_default().accounts;
                Some(SocketEvent::Stamina(
                    accounts.into_iter().map(stamina).collect(),
                ))
            }
            messages::GATHERING_PROGRESS => {
                let accounts = message.progress.unwrap_or_default().accounts;
                Some(SocketEvent::Progress(
                    accounts.into_iter().map(progress).collect(),
                ))
            }
            messages::PLAN_COUNTS => message.plan.map(plan).map(SocketEvent::Plan),
            messages::GATHERING_SESSION => {
                Some(SocketEvent::Session(message.session.and_then(session)))
            }
            messages::PASSIVE_CRAFTS => {
                let told = message.passive.unwrap_or_default();
                Some(SocketEvent::Passive(
                    told.crafts.into_iter().map(passive).collect(),
                    told.growing.into_iter().map(growing).collect(),
                ))
            }
            messages::PONG => Some(SocketEvent::Heard),
            _ => None,
        }
    }

    fn log(&self) {
        tracing::info!(
            by_type = ?self.by_kind,
            unreadable = self.unreadable,
            "messages of this connection"
        );
    }
}

fn trade(message: TradeExecuted) -> Option<Trade> {
    // It says what the other side did: they bought, so a sell order was filled.
    let order = match message.event_type.as_str() {
        "buy" => OrderSide::Sell,
        "sell" => OrderSide::Buy,
        _ => return None,
    };
    Some(Trade {
        listing: message.listing_id,
        key: key(message.item_id.into(), message.is_cargo_item),
        name: message.item_name,
        rarity: rarity(&message.item_rarity),
        quantity: message.quantity.into(),
        coins: message.total_value,
        module: message.module,
        order,
        seller: message.seller_id,
        buyer: message.buyer_id,
        at_ms: message.timestamp_ms,
    })
}

fn stamina(account: StaminaAccount) -> Stamina {
    Stamina {
        account: Account {
            id: account.entity_id,
            name: account.username,
        },
        now: account.stamina,
        max: account.max_stamina,
        empty_in_seconds: account.empty_in_seconds,
        refilled_at_ms: account.refilled_at_ms,
        stuck_at_ms: account.stuck_at_ms,
        in_session: account.in_session,
        place: account.place.and_then(|place| place.try_into().ok()),
        starving_at_ms: account.starving_at_ms,
    }
}

fn progress(account: ProgressAccount) -> Progress {
    let skill = account.skill.map(|id| Skill {
        id,
        name: account.skill_name,
        xp: account.xp,
        hourly: account.xp_per_hour,
        at_ms: account.xp_at_ms.unwrap_or_default(),
    });
    Progress {
        account: account.entity_id,
        place: account.place.and_then(|place| place.try_into().ok()),
        skill,
        craft: account.craft.map(craft),
    }
}

/// None: no session runs, and nothing is gathered without one.
fn session(session: GatheringSession) -> Option<Reading> {
    let gathered = |items: Vec<SessionItem>| {
        let items = items.into_iter().map(|item| Gathered {
            key: key(item.item_id.into(), item.is_cargo),
            quantity: item.quantity,
            worth: item.worth,
        });
        items.collect()
    };
    let looted = |loot: Vec<LootItem>| {
        let loot = loot.into_iter().map(|item| Gathered {
            key: key(item.item_id.into(), item.is_cargo),
            quantity: item.quantity,
            worth: None,
        });
        Some(loot.collect())
    };
    if session.id.is_some() {
        return Some(Reading {
            id: session.id,
            elapsed_seconds: session.elapsed_seconds,
            tracked_seconds: session.tracked_seconds,
            worth: session.worth.unwrap_or_default(),
            hourly: session.hourly,
            items: gathered(session.items),
            loot: looted(session.loot),
        });
    }
    let now = session.now?;
    Some(Reading {
        id: None,
        elapsed_seconds: now.elapsed_seconds,
        tracked_seconds: now.elapsed_seconds,
        worth: now.worth.unwrap_or_default(),
        hourly: now.hourly,
        items: gathered(now.items),
        loot: looted(now.loot),
    })
}

fn plan(told: PlanCounts) -> PlanTold {
    let amount = |it: f64| if it.is_finite() { it.max(0.0) } else { 0.0 };
    let counts = told.items.into_iter().take(MOST_COUNTS).map(|it| {
        let count = PlanCount {
            needed: amount(it.needed),
            covered: amount(it.covered),
            to_make: amount(it.to_make),
            held: amount(it.held),
            in_crafts: amount(it.in_crafts),
            growing: amount(it.growing),
        };
        (it.item, count)
    });
    PlanTold {
        slug: told.slug,
        revision: told.revision.into(),
        gone: told.gone,
        counts: counts.collect(),
    }
}

fn passive(crafts: messages::PassiveCrafts) -> PassiveCrafts {
    PassiveCrafts {
        account: crafts.entity_id,
        place: crafts.place.and_then(|place| place.try_into().ok()),
        building: crafts.building_id,
        building_name: crafts.building_name,
        recipe: crafts.recipe_id,
        item: key(crafts.item_id.into(), crafts.is_cargo),
        quantity: crafts.quantity.max(0),
        queued: crafts.queued.max(0),
        running: crafts.running.max(0),
        done: crafts.done.max(0),
        next_at_ms: crafts.next_at_ms,
        last_at_ms: crafts.last_at_ms,
        done_at_ms: crafts.done_at_ms,
    }
}

fn growing(placed: messages::Growing) -> Growing {
    let needs = placed.needs_item_id;
    let each = placed.needs.into_iter().map(|need| GrowingNeed {
        item: key(need.item_id.into(), need.is_cargo),
        count: need.count.max(0),
    });
    Growing {
        account: placed.entity_id,
        place: placed.place.and_then(|place| place.try_into().ok()),
        placed: placed.placed_id,
        item: key(placed.item_id.into(), placed.is_cargo),
        growing: placed.growing.max(0),
        waiting: placed.waiting.max(0),
        ready: placed.ready.max(0),
        needs: needs.map(|id| key(id.into(), placed.needs_is_cargo)),
        needs_each: each.collect(),
        next_at_ms: placed.next_at_ms,
        last_at_ms: placed.last_at_ms,
    }
}

fn craft(craft: ProgressCraft) -> Craft {
    let outputs = craft.outputs.into_iter().map(|it| {
        let quantity = it.quantity.max(0).into();
        (key(it.item_id.into(), it.is_cargo), quantity)
    });
    Craft {
        id: craft.craft_id,
        item: key(craft.item_id.into(), craft.is_cargo),
        quantity: craft.quantity.max(0).into(),
        outputs: outputs.collect(),
        xp: craft.xp_left.map(|left| CraftXp {
            left: left.max(0),
            level: craft.level,
            level_after: craft.level_after,
            level_part: craft.level_part,
        }),
        progress: craft.progress,
        total: craft.total,
        seconds_left: craft.seconds_left,
        owner: craft.owner_name,
        step_at_ms: craft.step_at_ms,
        finished_at_ms: craft.finished_at_ms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Client, Endpoints};
    use crate::auth::MemoryStore;

    #[test]
    fn each_need_keeps_its_own_count_and_an_older_server_names_only_one() {
        let need = |item_id, is_cargo, count| messages::GrowingNeed {
            item_id,
            is_cargo,
            count,
        };
        let of = |needs| {
            let told = growing(messages::Growing {
                waiting: 40,
                needs_item_id: Some(7),
                needs,
                ..Default::default()
            });
            let each = told.needs_each.into_iter().map(|it| (it.item, it.count));
            (told.needs.unwrap(), each.collect::<Vec<_>>())
        };
        let each = vec![("7".to_owned(), 39), ("cargo:7".to_owned(), 1)];
        let told = of(vec![need(7, false, 39), need(7, true, 1)]);
        assert_eq!(told, ("7".to_owned(), each));
        assert_eq!(of(Vec::new()), ("7".to_owned(), Vec::new()));
    }

    #[test]
    fn what_is_gathered_without_a_session_is_never_taken_for_one() {
        let item = |quantity| SessionItem {
            item_id: 7,
            is_cargo: true,
            quantity,
            worth: None,
        };
        let now = messages::GatheringNow {
            elapsed_seconds: 95,
            worth: Some(12.5),
            hourly: None,
            items: vec![item(3)],
            loot: vec![LootItem {
                item_id: 8,
                is_cargo: true,
                quantity: 2,
            }],
        };
        let mut told = GatheringSession {
            now: Some(now),
            ..Default::default()
        };
        let reading = session(told.clone()).unwrap();
        assert_eq!((reading.id, reading.elapsed_seconds), (None, 95));
        assert_eq!(reading.items[0].key, "cargo:7");
        let loot = &reading.loot.unwrap()[0];
        assert_eq!((loot.key.as_str(), loot.quantity), ("cargo:8", 2));
        told.id = Some("a".to_owned());
        told.items = vec![item(1)];
        let reading = session(told).unwrap();
        assert_eq!(
            (reading.id.unwrap(), reading.elapsed_seconds),
            ("a".to_owned(), 0)
        );
        assert_eq!(reading.items[0].quantity, 1);
        assert_eq!(reading.loot, Some(Vec::new()));
        assert_eq!(session(GatheringSession::default()), None);
    }

    /// On a socket of this computer. The engine takes the news of the opening only after the renewal.
    #[tokio::test]
    async fn a_socket_tells_of_a_renewed_token_and_of_who_sounds() {
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("ws://{}", server.local_addr().unwrap());
        let address = Url::parse(&address).unwrap();
        let client = Client::new(Endpoints {
            graphql: address.clone(),
            socket: address.clone(),
            login: address.clone(),
            icon_index: address.clone(),
            is_local: true,
        });
        let (inputs, mut told) = mpsc::channel(1);
        inputs.send(Input::Woke).await.unwrap();
        let store = Arc::new(MemoryStore::default());
        let tokens = Tokens::new(Arc::new(client.unwrap()), store, inputs.clone(), None);
        let tokens = Arc::new(tokens);
        tokens.hold("first").await;
        let (_items, followed) = watch::channel(Vec::new());
        let (plan, pinned) = watch::channel(Some("Logs000001".to_owned()));
        let (sounds, claimed) = watch::channel(Vec::new());
        let connection = Connection {
            address,
            tokens: tokens.clone(),
            refused: None,
            sent: Arc::default(),
            items: followed,
            plan: pinned,
            sounds: claimed,
            ticket: Ticket(2),
            inputs,
        };
        let running = tokio::spawn(connection.run());

        let (stream, _) = server.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        let mut next = async || socket.next().await.unwrap().unwrap().into_text().unwrap();
        assert!(next().await.contains("first"));
        assert!(next().await.contains("subscribe"));
        assert_eq!(next().await, r#"{"sounds":[],"type":"overlay"}"#);
        assert_eq!(next().await, r#"{"plan":"Logs000001","type":"subscribe"}"#);
        tokens.hold("second").await;
        told.recv().await.unwrap();
        let sent = timeout(Duration::from_secs(5), next()).await;
        assert!(sent.unwrap().contains("second"));
        sounds.send_replace(vec!["7".to_owned()]);
        let sent = timeout(Duration::from_secs(5), next()).await;
        assert_eq!(sent.unwrap(), r#"{"sounds":["7"],"type":"overlay"}"#);
        for (slug, sent) in [
            (
                Some("Rope000001"),
                r#"{"plan":"Rope000001","type":"subscribe"}"#,
            ),
            (None, r#"{"plan":"Rope000001","type":"unsubscribe"}"#),
        ] {
            plan.send_replace(slug.map(str::to_owned));
            let told = timeout(Duration::from_secs(5), next()).await;
            assert_eq!(told.unwrap(), sent);
        }
        running.abort();
    }
}
