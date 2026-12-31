//! What the API answers, only the fields we use, and the same as the engine knows it.
//!
//! Whatever may be missing is an `Option`: one odd field must not cost the whole answer.

use std::collections::HashMap;

use serde::{Deserialize, Deserializer};
use url::Url;

use crate::auth::Secret;
use crate::catalogue::{Item, key};
use crate::data::{Account, Gathered, Reading, SiteAlert};
use crate::jobs::Failure;
use crate::view::Rarity;

fn secret<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Secret>, D::Error> {
    Ok(Option::deserialize(value)?.map(Secret::new))
}

#[derive(Default, Deserialize)]
pub struct TokenPair {
    #[serde(rename = "accessToken", default, deserialize_with = "secret")]
    pub access: Option<Secret>,
    #[serde(rename = "refreshToken", default, deserialize_with = "secret")]
    pub refresh: Option<Secret>,
}

/// Of a sign-in or a refresh.
#[derive(Deserialize)]
pub struct AuthAnswer {
    pub success: bool,
    #[serde(flatten)]
    pub tokens: TokenPair,
    pub error: Option<String>,
}

#[derive(Deserialize)]
pub struct ExchangeData {
    #[serde(rename = "exchangeOverlayCode")]
    pub answer: Option<AuthAnswer>,
}

#[derive(Deserialize)]
pub struct RefreshData {
    #[serde(rename = "refreshAccessToken")]
    pub answer: Option<AuthAnswer>,
}

/// It is always "true", so there is nothing to read.
#[derive(Deserialize)]
pub struct EndData {}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountsData {
    my_linked_accounts: Option<Vec<ApiAccount>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApiAccount {
    entity_id: String,
    name: String,
}

impl AccountsData {
    pub fn accounts(self) -> Result<Vec<Account>, Failure> {
        let accounts = self.my_linked_accounts.ok_or(Failure::Unreachable)?;
        let accounts = accounts.into_iter().map(|account| Account {
            id: account.entity_id,
            name: account.name,
        });
        Ok(accounts.collect())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningData {
    my_running_gathering: Option<Running>,
}

#[derive(Deserialize)]
struct Running {
    id: String,
}

impl RunningData {
    pub fn session(self) -> Option<String> {
        self.my_running_gathering.map(|running| running.id)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatheringData {
    my_gathering: Option<GatheringPage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GatheringPage {
    running_id: Option<String>,
    report: Option<Report>,
    accounts: Option<Vec<CountedAccount>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CountedAccount {
    entity_id: String,
    /// The player's last choice.
    included: Option<bool>,
}

/// What a start would do.
pub enum Start {
    /// Nothing: a session runs.
    Runs,
    /// Count these accounts.
    With(Vec<String>),
}

/// A start or an end of the session that was done.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Done {
    /// False: it was to keep what was gathered, there was nothing, and it runs from zero. Else true; an end has none.
    start_gathering: Option<bool>,
}

impl Done {
    pub fn kept_nothing(&self) -> bool {
        self.start_gathering == Some(false)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    id: String,
    elapsed_seconds: i64,
    tracked_seconds: i64,
    worth: Option<f64>,
    hourly: Option<f64>,
    items: Vec<ReportItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReportItem {
    item_id: i64,
    is_cargo: bool,
    quantity: i64,
    worth: Option<f64>,
}

impl GatheringData {
    /// With the accounts that the player chose the last time, or with all if none is chosen.
    pub fn start(self) -> Result<Start, Failure> {
        let page = self.my_gathering.ok_or(Failure::Unreachable)?;
        if page.running_id.is_some() {
            return Ok(Start::Runs);
        }
        let accounts = page.accounts.unwrap_or_default();
        let any = accounts
            .iter()
            .any(|account| account.included == Some(true));
        let counted = accounts
            .into_iter()
            .filter(|account| !any || account.included == Some(true));
        Ok(Start::With(
            counted.map(|account| account.entity_id).collect(),
        ))
    }

    /// The running session, or none.
    pub fn reading(self) -> Result<Option<Reading>, Failure> {
        let page = self.my_gathering.ok_or(Failure::Unreachable)?;
        Ok(page.report.map(|report| Reading {
            id: Some(report.id),
            elapsed_seconds: report.elapsed_seconds,
            tracked_seconds: report.tracked_seconds,
            worth: report.worth.unwrap_or(0.0),
            hourly: report.hourly,
            loot: None,
            items: report
                .items
                .into_iter()
                .map(|item| Gathered {
                    key: key(item.item_id, item.is_cargo),
                    quantity: item.quantity,
                    worth: item.worth,
                })
                .collect(),
        }))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrdersData {
    my_orders: Option<Vec<OwnListing>>,
}

#[derive(Deserialize)]
struct OwnListing {
    listing: OrderedItem,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OrderedItem {
    item_id: i64,
    is_cargo_item: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuyOrdersData {
    my_buy_orders: Option<Vec<OrderedItem>>,
}

impl OrderedItem {
    fn key(&self) -> String {
        key(self.item_id, self.is_cargo_item)
    }
}

impl OrdersData {
    /// None: not known now.
    pub fn keys(&self) -> Option<Vec<String>> {
        let orders = self.my_orders.as_ref()?.iter();
        Some(orders.map(|order| order.listing.key()).collect())
    }
}

impl BuyOrdersData {
    /// None: not known now.
    pub fn keys(&self) -> Option<Vec<String>> {
        let orders = self.my_buy_orders.as_ref()?.iter();
        Some(orders.map(OrderedItem::key).collect())
    }
}

/// The `kind` of the site's alert that an order was filled: a sell or a buy order, of the player's or a linked account.
const OWN_TRADE: &str = "my-listing-sold";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertsData {
    my_alert_events: Option<AlertPage>,
}

#[derive(Deserialize)]
struct AlertPage {
    nodes: Option<Vec<AlertNode>>,
}

#[derive(Deserialize)]
struct AlertNode {
    id: String,
    title: String,
    body: Option<String>,
    kind: Option<String>,
}

impl AlertsData {
    /// Newest first.
    pub fn alerts(self) -> Result<Vec<SiteAlert>, Failure> {
        let nodes = self.my_alert_events.and_then(|page| page.nodes);
        let nodes = nodes.ok_or(Failure::Unreachable)?.into_iter();
        let alerts = nodes.map(|node| SiteAlert {
            id: node.id,
            title: node.title,
            body: node.body.unwrap_or_default(),
            is_own_trade: node.kind.as_deref() == Some(OWN_TRADE),
        });
        Ok(alerts.collect())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogueData {
    all_items: Option<Vec<CatalogueRow>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CatalogueRow {
    id: String,
    name: String,
    tier: Option<i64>,
    rarity: Option<String>,
    icon_asset_name: Option<String>,
    has_compendium_entry: Option<bool>,
    cannot_list_on_marketplace: Option<bool>,
}

impl CatalogueData {
    pub fn items(self, icons: Option<&IconIndex>) -> Result<Vec<Item>, Failure> {
        let rows = self.all_items.ok_or(Failure::Unreachable)?.into_iter();
        Ok(rows.map(|row| row.item(icons)).collect())
    }
}

impl CatalogueRow {
    fn item(self, icons: Option<&IconIndex>) -> Item {
        Item {
            has_compendium_entry: self.has_compendium_entry != Some(false),
            cannot_list_on_marketplace: self.cannot_list_on_marketplace == Some(true),
            tier: self
                .tier
                .and_then(|tier| u8::try_from(tier).ok())
                .filter(|&tier| tier > 0),
            rarity: rarity(self.rarity.as_deref().unwrap_or_default()),
            icon: icons
                .zip(self.icon_asset_name.as_deref())
                .and_then(|(icons, asset)| icons.address(asset)),
            key: self.id,
            name: self.name,
        }
    }
}

/// By its letter, or its name.
pub fn rarity(text: &str) -> Rarity {
    match text.to_lowercase().as_str() {
        "c" | "common" => Rarity::Common,
        "u" | "uncommon" => Rarity::Uncommon,
        "r" | "rare" => Rarity::Rare,
        "e" | "epic" => Rarity::Epic,
        "l" | "legendary" => Rarity::Legendary,
        "m" | "mythic" => Rarity::Mythic,
        _ => Rarity::Basic,
    }
}

/// The pictures there are.
#[derive(Deserialize)]
pub struct IconIndex {
    /// Their hashes by name.
    icons: HashMap<String, String>,
}

impl IconIndex {
    /// `Items/HexCoin[,3,10,500]` is `Items/HexCoin`: a trailing bracket stands for what is in it before the first
    /// comma.
    fn address(&self, asset: &str) -> Option<String> {
        let name = match asset
            .strip_suffix(']')
            .and_then(|asset| asset.split_once('['))
        {
            Some((start, choices)) => format!("{start}{}", choices.split(',').next()?),
            None => asset.to_owned(),
        };
        let hash = self.icons.get(&name)?;
        let mut address = Url::parse("https://cdn.rumbagh.app/icons").ok()?;
        address
            .path_segments_mut()
            .ok()?
            .extend(format!("{name}.webp").split('/'));
        address.query_pairs_mut().append_pair("h", hash);
        Some(address.into())
    }
}
