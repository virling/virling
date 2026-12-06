use std::collections::HashMap;

use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;

use super::{Fetched, MAX_SUBSCRIPTION_PAGES, Page, Scan, Subscription};

const API: &str = "https://api.lemonsqueezy.com/v1";
const PAGE_SIZE: u32 = 100;
/// Events whose payloads carry the checkout's custom data, and with it the visitor ID.
const WEBHOOK_EVENTS: [&str; 2] = ["order_created", "subscription_payment_success"];

pub async fn check_key(client: &reqwest::Client, key: &str) -> anyhow::Result<()> {
    get(client, key, "users/me", &[]).await?;
    Ok(())
}

pub async fn fetch(
    client: &reqwest::Client,
    key: &str,
    cursor: Option<&str>,
) -> anyhow::Result<Page> {
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let cur = match cursor {
        None => Cursor::backfill(now),
        Some(s) => serde_json::from_str::<Cursor>(s)?.resume(now),
    };
    let path = match cur.stage {
        Stage::Orders => "orders",
        Stage::Invoices | Stage::Idle => "subscription-invoices",
    };
    let body = get(
        client,
        key,
        path,
        &[("page[number]", cur.page), ("page[size]", PAGE_SIZE)],
    )
    .await?;
    step(cur, serde_json::from_str(&body)?)
}

/// Lists every subscription with its price and store currency; LemonSqueezy keys can always read them.
pub async fn subscriptions(
    client: &reqwest::Client,
    key: &str,
) -> anyhow::Result<Option<Vec<Subscription>>> {
    let mut out = Vec::new();
    let mut prices = HashMap::new();
    let mut currencies = HashMap::new();
    for page in 1..=MAX_SUBSCRIPTION_PAGES {
        let body = get(
            client,
            key,
            "subscriptions",
            &[("page[number]", page), ("page[size]", PAGE_SIZE)],
        )
        .await?;
        let list: SubscriptionList = serde_json::from_str(&body)?;
        // Subscriptions carry only a price ID and store ID; each distinct one is read once.
        for a in list.data.iter().map(|r| &r.attributes) {
            if let Some(item) = &a.first_subscription_item
                && !prices.contains_key(&item.price_id)
            {
                let body = get(client, key, &format!("prices/{}", item.price_id), &[]).await?;
                let price: One<PriceAttributes> = serde_json::from_str(&body)?;
                prices.insert(item.price_id, price.data.attributes);
            }
            if let Some(store) = a.store_id
                && !currencies.contains_key(&store)
            {
                let body = get(client, key, &format!("stores/{store}"), &[]).await?;
                let s: One<StoreAttributes> = serde_json::from_str(&body)?;
                currencies.insert(store, s.data.attributes.currency);
            }
        }
        out.extend(
            list.data
                .into_iter()
                .filter_map(|r| to_subscription(r, &prices, &currencies)),
        );
        if list.links.next.is_none() {
            break;
        }
    }
    Ok(Some(out))
}

/// on_trial, active and past_due are live, and so is cancelled until its ends_at (its grace period).
fn to_subscription(
    r: SubscriptionResource,
    prices: &HashMap<i64, PriceAttributes>,
    currencies: &HashMap<i64, String>,
) -> Option<Subscription> {
    let a = r.attributes;
    let item = a
        .first_subscription_item
        .as_ref()
        .filter(|i| !i.is_usage_based);
    let price = item.and_then(|i| prices.get(&i.price_id));
    let (live, ends_at) = match a.status.as_str() {
        "on_trial" | "active" | "past_due" => (true, None),
        "cancelled" => (a.ends_at.is_some(), a.ends_at),
        _ => (false, None),
    };
    Some(Subscription {
        subscription_id: r.id,
        customer_id: a.customer_id?.to_string(),
        status: a.status,
        live,
        ends_at,
        amount: item
            .zip(price)
            .and_then(|(i, p)| Some(p.unit_price? * i.quantity)),
        currency: a.store_id.and_then(|s| currencies.get(&s)).cloned(),
        interval: price.and_then(|p| p.renewal_interval_unit.clone()),
        interval_count: price.and_then(|p| p.renewal_interval_quantity).unwrap_or(1),
        mrr_usd: None,
    })
}

async fn get(
    client: &reqwest::Client,
    key: &str,
    path: &str,
    query: &[(&str, u32)],
) -> anyhow::Result<String> {
    let resp = client
        .get(format!("{API}/{path}"))
        .bearer_auth(key)
        .header(reqwest::header::ACCEPT, "application/vnd.api+json")
        .query(query)
        .send()
        .await?;
    match resp.status() {
        s if s.is_success() => Ok(resp.text().await?),
        StatusCode::UNAUTHORIZED => anyhow::bail!(
            "LemonSqueezy did not accept this API key. Copy it again from Settings > API; it may have been deleted or expired."
        ),
        StatusCode::FORBIDDEN => anyhow::bail!(
            "This LemonSqueezy API key is not allowed to read orders. Create a new key under Settings > API."
        ),
        StatusCode::TOO_MANY_REQUESTS => {
            anyhow::bail!("LemonSqueezy rate limit reached; sync will retry shortly.")
        }
        s => anyhow::bail!("LemonSqueezy returned HTTP {s}. Try again in a minute."),
    }
}

/// Points a webhook of every store the key can see at `url`, creating it or giving the existing one `secret`.
pub async fn register_webhook(
    client: &reqwest::Client,
    key: &str,
    url: &str,
    secret: &str,
) -> anyhow::Result<()> {
    let me: Me = serde_json::from_str(&get(client, key, "users/me", &[]).await?)?;
    let stores: Ids = serde_json::from_str(&get(client, key, "stores", &[]).await?)?;
    for store in stores.data {
        let path = format!("webhooks?filter[store_id]={}", store.id);
        let hooks: Hooks = serde_json::from_str(&get(client, key, &path, &[]).await?)?;
        let mut attributes = json!({ "url": url, "events": WEBHOOK_EVENTS, "secret": secret });
        let (method, path, body) = match hooks.data.iter().find(|h| h.attributes.url == url) {
            Some(h) => (
                reqwest::Method::PATCH,
                format!("webhooks/{}", h.id),
                json!({ "data": { "type": "webhooks", "id": h.id, "attributes": attributes } }),
            ),
            None => {
                attributes["test_mode"] = me.meta.test_mode.into();
                (
                    reqwest::Method::POST,
                    "webhooks".to_string(),
                    json!({ "data": { "type": "webhooks", "attributes": attributes,
                        "relationships": { "store": { "data": { "type": "stores", "id": store.id } } } } }),
                )
            }
        };
        let resp = client
            .request(method, format!("{API}/{path}"))
            .bearer_auth(key)
            .header(reqwest::header::ACCEPT, "application/vnd.api+json")
            .header(reqwest::header::CONTENT_TYPE, "application/vnd.api+json")
            .body(body.to_string())
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!(
                "LemonSqueezy did not accept the webhook (HTTP {}). Virling needs a public https address to receive it.",
                resp.status()
            );
        }
    }
    Ok(())
}

/// HMAC-SHA256 of a webhook body with its signing secret, in lowercase hex as `X-Signature` carries it.
pub fn signature(secret: &str, body: &[u8]) -> String {
    crate::crypto::hmac_sha256(secret.as_bytes(), body)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The order or subscription invoice a webhook reports, with the visitor ID from its custom data.
pub fn webhook_payment(body: &[u8]) -> anyhow::Result<Option<Fetched>> {
    let hook: Webhook = serde_json::from_slice(body)?;
    let invoice = match hook.data.kind.as_str() {
        "orders" => false,
        "subscription-invoices" => true,
        _ => return Ok(None),
    };
    let resource = Resource {
        id: hook.data.id,
        attributes: serde_json::from_value(hook.data.attributes)?,
        meta: Some(hook.meta),
    };
    Ok(to_fetched(resource, invoice))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Stage {
    Orders,
    Invoices,
    Idle,
}

/// Scans orders then subscription invoices newest first, down to `floor`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Cursor {
    stage: Stage,
    page: u32,
    #[serde(flatten)]
    scan: Scan,
}

impl Cursor {
    fn backfill(now: i64) -> Self {
        Cursor {
            stage: Stage::Orders,
            page: 1,
            scan: Scan::backfill(now),
        }
    }

    fn resume(self, now: i64) -> Self {
        if self.stage != Stage::Idle {
            return self;
        }
        Cursor {
            stage: Stage::Orders,
            page: 1,
            scan: self.scan.next(now),
        }
    }
}

fn step(mut cur: Cursor, list: List) -> anyhow::Result<Page> {
    let invoices = cur.stage != Stage::Orders;
    let reached_floor = list
        .data
        .last()
        .is_none_or(|r| r.attributes.created_at.unix_timestamp() < cur.scan.floor);
    let payments = list
        .data
        .into_iter()
        .filter(|r| r.attributes.created_at.unix_timestamp() >= cur.scan.floor)
        .filter_map(|r| to_fetched(r, invoices))
        .collect();
    if list.links.next.is_some() && !reached_floor {
        cur.page += 1;
    } else if cur.stage == Stage::Orders {
        cur.stage = Stage::Invoices;
        cur.page = 1;
    } else {
        cur.stage = Stage::Idle;
        cur.page = 1;
    }
    Ok(Page {
        payments,
        more: cur.stage != Stage::Idle,
        cursor: Some(serde_json::to_string(&cur)?),
    })
}

fn to_fetched(r: Resource, invoice: bool) -> Option<Fetched> {
    let a = r.attributes;
    // A subscription's first charge is also an order.
    if invoice && a.billing_reason.as_deref() == Some("initial") {
        return None;
    }
    let status = match a.status.as_str() {
        "paid" => "paid",
        "refunded" => "refunded",
        "partial_refund" => "partially_refunded",
        "failed" | "fraudulent" | "void" => "failed",
        _ => return None,
    };
    let refunded = if status == "refunded" {
        a.total
    } else {
        a.refunded_amount
    };
    let visitor_id = r.meta.and_then(|m| {
        super::VID_KEYS
            .iter()
            .find_map(|k| m.custom_data.get(*k)?.as_str().map(str::to_owned))
    });
    Some(Fetched {
        provider_payment_id: format!("{}_{}", if invoice { "invoice" } else { "order" }, r.id),
        ts: a.created_at,
        amount: a.total,
        currency: a.currency.to_ascii_lowercase(),
        refunded,
        status: status.to_string(),
        visitor_id,
        customer_id: a.customer_id.map(|id| id.to_string()),
        is_renewal: invoice && matches!(a.billing_reason.as_deref(), Some("renewal" | "updated")),
        plan: a.first_order_item.map(|i| i.product_name),
        email: None,
    })
}

#[derive(Deserialize)]
struct List {
    data: Vec<Resource>,
    #[serde(default)]
    links: Links,
}

#[derive(Deserialize, Default)]
struct Links {
    next: Option<String>,
}

#[derive(Deserialize)]
struct SubscriptionList {
    data: Vec<SubscriptionResource>,
    #[serde(default)]
    links: Links,
}

#[derive(Deserialize)]
struct SubscriptionResource {
    id: String,
    attributes: SubscriptionAttributes,
}

#[derive(Deserialize)]
struct SubscriptionAttributes {
    customer_id: Option<i64>,
    store_id: Option<i64>,
    status: String,
    #[serde(default, with = "time::serde::rfc3339::option")]
    ends_at: Option<OffsetDateTime>,
    first_subscription_item: Option<SubscriptionItem>,
}

#[derive(Deserialize)]
struct SubscriptionItem {
    price_id: i64,
    quantity: i64,
    #[serde(default)]
    is_usage_based: bool,
}

#[derive(Deserialize)]
struct One<T> {
    data: OneData<T>,
}

#[derive(Deserialize)]
struct OneData<T> {
    attributes: T,
}

#[derive(Deserialize)]
struct PriceAttributes {
    unit_price: Option<i64>,
    renewal_interval_unit: Option<String>,
    renewal_interval_quantity: Option<i64>,
}

#[derive(Deserialize)]
struct StoreAttributes {
    currency: String,
}

#[derive(Deserialize)]
struct Me {
    meta: MeMeta,
}

#[derive(Deserialize)]
struct MeMeta {
    #[serde(default)]
    test_mode: bool,
}

#[derive(Deserialize)]
struct Ids {
    data: Vec<Id>,
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
struct Hooks {
    data: Vec<Hook>,
}

#[derive(Deserialize)]
struct Hook {
    id: String,
    attributes: HookAttributes,
}

#[derive(Deserialize)]
struct HookAttributes {
    url: String,
}

#[derive(Deserialize)]
struct Webhook {
    meta: ResourceMeta,
    data: WebhookData,
}

#[derive(Deserialize)]
struct WebhookData {
    #[serde(rename = "type")]
    kind: String,
    id: String,
    attributes: serde_json::Value,
}

#[derive(Deserialize)]
struct Resource {
    id: String,
    attributes: Attributes,
    meta: Option<ResourceMeta>,
}

#[derive(Deserialize)]
struct ResourceMeta {
    #[serde(default)]
    custom_data: HashMap<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct Attributes {
    customer_id: Option<i64>,
    currency: String,
    total: i64,
    #[serde(default)]
    refunded_amount: i64,
    status: String,
    billing_reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    /// Only on orders; subscription invoices name no product.
    first_order_item: Option<OrderItem>,
}

#[derive(Deserialize)]
struct OrderItem {
    product_name: String,
}

#[cfg(test)]
mod tests;
