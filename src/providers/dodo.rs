use std::collections::HashMap;

use anyhow::{Context, anyhow, bail};
use reqwest::StatusCode;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

use super::{Fetched, MAX_SUBSCRIPTION_PAGES, Page, Subscription};
use crate::events::TRIAL;

const LIVE_URL: &str = "https://live.dodopayments.com";
const TEST_URL: &str = "https://test.dodopayments.com";
pub(crate) const BACKFILL: Duration = Duration::days(90);
/// Longest created_at window per listing, so offset pagination never goes deep.
const WINDOW: Duration = Duration::days(1);
/// Each incremental window re-reads this much so payments that succeed late are not missed.
const OVERLAP: Duration = Duration::minutes(30);
const CAUGHT_UP: Duration = Duration::minutes(5);
/// Once an hour payments and refunds are re-read this far back, since Dodo lists by created_at and both can succeed days later.
const RESCAN: Duration = Duration::days(30);
const RESCAN_EVERY: i64 = 3600;
const PAGE_SIZE: usize = 20;
const MAX_PAGE: u32 = 1000;
/// Extra GETs per fetch before ending the round, keeping a round under Dodo's 240 requests/minute.
const LOOKUP_BUDGET: usize = 2;
const SUBSCRIPTION_PAGE: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Live,
    Test,
}

impl Mode {
    fn base(self) -> &'static str {
        match self {
            Mode::Live => LIVE_URL,
            Mode::Test => TEST_URL,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Payments,
    Refunds,
}

/// A created_at window being paged through; lte 0 means it is fixed on first use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Window {
    gte: i64,
    lte: i64,
    page: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Cursor {
    mode: Mode,
    phase: Phase,
    payments: Window,
    refunds: Window,
}

impl Cursor {
    fn start(mode: Mode, now: OffsetDateTime) -> Self {
        let w = Window {
            gte: (now - BACKFILL).unix_timestamp(),
            lte: 0,
            page: 0,
        };
        Cursor {
            mode,
            phase: Phase::Payments,
            payments: w,
            refunds: w,
        }
    }

    fn encode(&self) -> String {
        let mode = match self.mode {
            Mode::Live => "live",
            Mode::Test => "test",
        };
        let phase = match self.phase {
            Phase::Payments => "p",
            Phase::Refunds => "r",
        };
        let (p, r) = (self.payments, self.refunds);
        format!(
            "v1:{mode}:{phase}:{},{},{}:{},{},{}",
            p.gte, p.lte, p.page, r.gte, r.lte, r.page
        )
    }

    fn decode(s: &str) -> anyhow::Result<Self> {
        let bad = || anyhow!("invalid Dodo sync cursor {s:?}");
        let parts: Vec<&str> = s.split(':').collect();
        let ["v1", mode, phase, p, r] = parts[..] else {
            return Err(bad());
        };
        let window = |w: &str| -> anyhow::Result<Window> {
            let n: Vec<&str> = w.split(',').collect();
            let [gte, lte, page] = n[..] else {
                return Err(bad());
            };
            Ok(Window {
                gte: gte.parse().map_err(|_| bad())?,
                lte: lte.parse().map_err(|_| bad())?,
                page: page.parse().map_err(|_| bad())?,
            })
        };
        Ok(Cursor {
            mode: match mode {
                "live" => Mode::Live,
                "test" => Mode::Test,
                _ => return Err(bad()),
            },
            phase: match phase {
                "p" => Phase::Payments,
                "r" => Phase::Refunds,
                _ => return Err(bad()),
            },
            payments: window(p)?,
            refunds: window(r)?,
        })
    }

    fn window_mut(&mut self) -> &mut Window {
        match self.phase {
            Phase::Payments => &mut self.payments,
            Phase::Refunds => &mut self.refunds,
        }
    }

    /// Fixes the open end of the current window and returns it.
    fn window(&mut self, now: OffsetDateTime) -> Window {
        let w = self.window_mut();
        if w.lte == 0 {
            w.lte = (w.gte + WINDOW.whole_seconds()).min(now.unix_timestamp());
        }
        *w
    }

    /// Moves past the page just read and reports whether more pages are available now.
    fn advance(&mut self, full_page: bool, now: OffsetDateTime) -> bool {
        let w = self.window_mut();
        if full_page {
            w.page += 1;
            return true;
        }
        let caught_up = w.lte >= (now - CAUGHT_UP).unix_timestamp();
        let overlap = OVERLAP.whole_seconds();
        let rescan = w.lte - w.gte <= 2 * overlap
            && (w.gte + overlap) / RESCAN_EVERY != w.lte / RESCAN_EVERY;
        w.gte = match (caught_up, rescan) {
            (true, true) => w.lte - RESCAN.whole_seconds(),
            (true, false) => w.lte - overlap,
            (false, _) => w.lte,
        };
        w.lte = 0;
        w.page = 0;
        if !caught_up {
            return true;
        }
        match self.phase {
            Phase::Payments => {
                self.phase = Phase::Refunds;
                true
            }
            Phase::Refunds => {
                self.phase = Phase::Payments;
                false
            }
        }
    }
}

#[derive(Debug, Deserialize)]
struct List<T> {
    items: Vec<T>,
}

#[derive(Debug, Deserialize)]
struct Customer {
    customer_id: String,
}

/// A payment from the list endpoint, or the detail endpoint which adds refunds and disputes.
#[derive(Debug, Deserialize)]
struct DodoPayment {
    payment_id: String,
    total_amount: i64,
    currency: String,
    customer: Customer,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(default)]
    metadata: HashMap<String, serde_json::Value>,
    status: Option<String>,
    refund_status: Option<String>,
    dispute_status: Option<String>,
    subscription_id: Option<String>,
    /// Only on the detail endpoint, and empty for subscription payments.
    #[serde(default)]
    product_cart: Option<Vec<CartItem>>,
    #[serde(default)]
    refunds: Vec<DodoRefund>,
    #[serde(default)]
    disputes: Vec<DodoDispute>,
}

#[derive(Debug, Deserialize)]
struct CartItem {
    product_id: String,
}

#[derive(Debug, Deserialize)]
struct SubscriptionProduct {
    product_id: String,
}

#[derive(Debug, Deserialize)]
struct DodoRefund {
    payment_id: String,
    amount: Option<i64>,
    status: String,
}

#[derive(Debug, Deserialize)]
struct DodoDispute {
    dispute_status: String,
}

#[derive(Debug, Deserialize)]
struct DodoSubscriptionRow {
    subscription_id: String,
    status: String,
    customer: Customer,
    recurring_pre_tax_amount: Option<i64>,
    currency: Option<String>,
    payment_frequency_interval: Option<String>,
    payment_frequency_count: Option<i64>,
    #[serde(default)]
    product_id: Option<String>,
}

impl DodoSubscriptionRow {
    /// Active is live, and so is on_hold while Dodo waits for a new payment method after a failed renewal.
    fn into_subscription(self) -> Subscription {
        Subscription {
            live: matches!(self.status.as_str(), "active" | "on_hold"),
            subscription_id: self.subscription_id,
            customer_id: self.customer.customer_id,
            status: self.status,
            ends_at: None,
            amount: self.recurring_pre_tax_amount,
            currency: self.currency,
            interval: self
                .payment_frequency_interval
                .map(|i| i.to_ascii_lowercase()),
            interval_count: self.payment_frequency_count.unwrap_or(1),
            mrr_usd: None,
        }
    }
}

/// Lost or accepted disputes mean the money went back to the customer.
fn dispute_lost(status: &str) -> bool {
    matches!(status, "dispute_lost" | "dispute_accepted")
}

impl DodoPayment {
    /// Refunded amount from list fields alone, or None when only the detail endpoint knows it.
    fn refunded_from_list(&self) -> Option<i64> {
        if self.dispute_status.as_deref().is_some_and(dispute_lost)
            || self.refund_status.as_deref() == Some("full")
        {
            return Some(self.total_amount);
        }
        match self.refund_status {
            None => Some(0),
            Some(_) => None,
        }
    }

    fn refunded_from_detail(&self) -> i64 {
        if self
            .disputes
            .iter()
            .any(|d| dispute_lost(&d.dispute_status))
            || self.refund_status.as_deref() == Some("full")
        {
            return self.total_amount;
        }
        let sum: i64 = self
            .refunds
            .iter()
            .filter(|r| r.status == "succeeded")
            .filter_map(|r| r.amount)
            .sum();
        sum.min(self.total_amount)
    }

    fn to_fetched(&self, refunded: i64, is_renewal: bool) -> Fetched {
        let status = if refunded >= self.total_amount {
            "refunded"
        } else if refunded > 0 {
            "partially_refunded"
        } else {
            "paid"
        };
        Fetched {
            provider_payment_id: self.payment_id.clone(),
            ts: self.created_at,
            amount: self.total_amount,
            currency: self.currency.clone(),
            refunded,
            status: status.to_string(),
            visitor_id: super::VID_KEYS
                .iter()
                .filter_map(|k| self.metadata.get(*k)?.as_str())
                .find(|v| !v.is_empty())
                .map(str::to_string),
            customer_id: Some(self.customer.customer_id.clone()),
            is_renewal,
            plan: None,
            email: None,
        }
    }
}

/// The earliest paid payment of a subscription, by time then id; a free trial's $0 start does not count.
fn first_paid(payments: &[DodoPayment]) -> Option<(OffsetDateTime, String)> {
    payments
        .iter()
        .filter(|p| p.total_amount > 0)
        .map(|p| (p.created_at, p.payment_id.clone()))
        .min()
}

/// A subscription payment is a renewal when the subscription was paid before it.
fn is_renewal(p: &DodoPayment, first: Option<&(OffsetDateTime, String)>) -> bool {
    first.is_some_and(|(at, id)| (p.created_at, &p.payment_id) > (*at, id))
}

/// A subscription's $0 payment, such as a free trial start, kept only to credit the subscription's later payments.
fn trial_start(p: &DodoPayment) -> Option<Fetched> {
    (p.total_amount == 0 && p.subscription_id.is_some()).then(|| Fetched {
        status: TRIAL.into(),
        ..p.to_fetched(0, false)
    })
}

/// Distinct payments touched by a page of refunds, in first-seen order.
fn refunded_payment_ids(refunds: &[DodoRefund]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for r in refunds {
        if !ids.contains(&r.payment_id) {
            ids.push(r.payment_id.clone());
        }
    }
    ids
}

fn rfc3339(unix: i64) -> anyhow::Result<String> {
    Ok(OffsetDateTime::from_unix_timestamp(unix)?.format(&Rfc3339)?)
}

fn list_query(w: Window) -> anyhow::Result<[(&'static str, String); 5]> {
    Ok([
        ("status", "succeeded".to_string()),
        ("created_at_gte", rfc3339(w.gte)?),
        ("created_at_lte", rfc3339(w.lte)?),
        ("page_size", PAGE_SIZE.to_string()),
        ("page_number", w.page.to_string()),
    ])
}

/// Any non-2xx or non-JSON body is an error, so sync records it instead of seeing no payments.
fn parse<T: DeserializeOwned>(path: &str, status: StatusCode, body: &str) -> anyhow::Result<T> {
    if !status.is_success() {
        let detail = body.trim();
        if detail.is_empty() || matches!(status.as_u16(), 401 | 403 | 429) {
            bail!("{}", error_message(status));
        }
        let detail: String = detail.chars().take(200).collect();
        bail!("{} on {path}: {detail}", error_message(status));
    }
    serde_json::from_str(body).map_err(|e| {
        anyhow!(
            "Dodo Payments returned HTTP {} with an unreadable response on {path}: {e}",
            status.as_u16()
        )
    })
}

fn error_message(status: StatusCode) -> String {
    match status {
        StatusCode::UNAUTHORIZED => "Dodo Payments rejected this API key. Copy a fresh key from Developer > API Keys in your Dodo dashboard.".into(),
        StatusCode::FORBIDDEN => "This Dodo Payments API key is not allowed to read payments. Create a key with read access.".into(),
        StatusCode::TOO_MANY_REQUESTS => "Dodo Payments is rate limiting requests. Sync will retry in a minute.".into(),
        s => format!("Dodo Payments returned HTTP {}", s.as_u16()),
    }
}

async fn request(
    client: &reqwest::Client,
    key: &str,
    base: &str,
    path: &str,
    query: &[(&str, String)],
) -> anyhow::Result<reqwest::Response> {
    client
        .get(format!("{base}{path}"))
        .bearer_auth(key)
        .query(query)
        .send()
        .await
        .context("could not reach Dodo Payments")
}

struct Api<'a> {
    client: &'a reqwest::Client,
    key: &'a str,
    base: &'static str,
    lookups: usize,
    first_paid: HashMap<String, Option<(OffsetDateTime, String)>>,
    /// Product IDs to import; empty imports every product.
    products: &'a [String],
    /// Product of each subscription looked up so far.
    sub_products: HashMap<String, Option<String>>,
}

impl Api<'_> {
    async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> anyhow::Result<T> {
        let res = request(self.client, self.key, self.base, path, query).await?;
        let status = res.status();
        let body = res
            .text()
            .await
            .context("could not read Dodo Payments response")?;
        parse(path, status, &body)
    }

    async fn list<T: DeserializeOwned>(&self, path: &str, w: Window) -> anyhow::Result<Vec<T>> {
        let list: List<T> = self.get(path, &list_query(w)?).await?;
        Ok(list.items)
    }

    async fn payment(&mut self, id: &str) -> anyhow::Result<DodoPayment> {
        self.lookups += 1;
        self.get(&format!("/payments/{id}"), &[]).await
    }

    async fn renewal(&mut self, p: &DodoPayment) -> anyhow::Result<bool> {
        let Some(sub) = &p.subscription_id else {
            return Ok(false);
        };
        if !self.first_paid.contains_key(sub) {
            let mut firsts = Vec::new();
            for page in 0..MAX_SUBSCRIPTION_PAGES {
                self.lookups += 1;
                let query = [
                    ("subscription_id", sub.clone()),
                    ("status", "succeeded".into()),
                    ("page_size", SUBSCRIPTION_PAGE.to_string()),
                    ("page_number", page.to_string()),
                ];
                let list: List<DodoPayment> = self.get("/payments", &query).await?;
                let done = list.items.len() < SUBSCRIPTION_PAGE;
                firsts.extend(first_paid(&list.items));
                if done {
                    break;
                }
            }
            self.first_paid
                .insert(sub.clone(), firsts.into_iter().min());
        }
        Ok(is_renewal(p, self.first_paid[sub].as_ref()))
    }

    /// Whether the payment is for a product in the list: from its cart, else its subscription, else the detail endpoint.
    async fn wanted(&mut self, p: &DodoPayment) -> anyhow::Result<bool> {
        if self.products.is_empty() {
            return Ok(true);
        }
        let ids: Vec<String> = match (&p.product_cart, &p.subscription_id) {
            (Some(cart), _) if !cart.is_empty() => {
                cart.iter().map(|c| c.product_id.clone()).collect()
            }
            (_, Some(sub)) => {
                if !self.sub_products.contains_key(sub) {
                    self.lookups += 1;
                    let s: SubscriptionProduct =
                        self.get(&format!("/subscriptions/{sub}"), &[]).await?;
                    self.sub_products.insert(sub.clone(), Some(s.product_id));
                }
                self.sub_products[sub].iter().cloned().collect()
            }
            _ => {
                let detail = self.payment(&p.payment_id).await?;
                detail
                    .product_cart
                    .unwrap_or_default()
                    .into_iter()
                    .map(|c| c.product_id)
                    .collect()
            }
        };
        Ok(ids.iter().any(|id| self.products.contains(id)))
    }

    async fn payments_page(&mut self, w: Window) -> anyhow::Result<(usize, Vec<Fetched>)> {
        let items: Vec<DodoPayment> = self.list("/payments", w).await?;
        let mut out = Vec::with_capacity(items.len());
        for item in &items {
            if !self.wanted(item).await? {
                continue;
            }
            out.extend(trial_start(item));
            if item.total_amount <= 0 {
                continue;
            }
            let renewal = self.renewal(item).await?;
            let refunded = match item.refunded_from_list() {
                Some(r) => r,
                None => self.payment(&item.payment_id).await?.refunded_from_detail(),
            };
            out.push(item.to_fetched(refunded, renewal));
        }
        Ok((items.len(), out))
    }

    async fn refunds_page(&mut self, w: Window) -> anyhow::Result<(usize, Vec<Fetched>)> {
        let items: Vec<DodoRefund> = self.list("/refunds", w).await?;
        let mut out = Vec::new();
        for id in refunded_payment_ids(&items) {
            let p = self.payment(&id).await?;
            if p.status.as_deref() != Some("succeeded")
                || p.total_amount <= 0
                || !self.wanted(&p).await?
            {
                continue;
            }
            let renewal = self.renewal(&p).await?;
            out.push(p.to_fetched(p.refunded_from_detail(), renewal));
        }
        Ok((items.len(), out))
    }
}

/// Finds whether the key belongs to live or test mode; each only works against its own host.
async fn detect_mode(client: &reqwest::Client, key: &str) -> anyhow::Result<Mode> {
    let probe = [("page_size", "1".to_string())];
    let mut worst = StatusCode::UNAUTHORIZED;
    for mode in [Mode::Live, Mode::Test] {
        let status = request(client, key, mode.base(), "/payments", &probe)
            .await?
            .status();
        if status.is_success() {
            return Ok(mode);
        }
        match status {
            StatusCode::UNAUTHORIZED => {}
            StatusCode::FORBIDDEN => worst = status,
            s => bail!("{}", error_message(s)),
        }
    }
    bail!("{}", error_message(worst))
}

pub async fn check_key(client: &reqwest::Client, key: &str) -> anyhow::Result<()> {
    detect_mode(client, key.trim()).await.map(|_| ())
}

/// Lists every subscription; None when the key may not read them.
pub async fn subscriptions(
    client: &reqwest::Client,
    key: &str,
    products: &[String],
) -> anyhow::Result<Option<Vec<Subscription>>> {
    let key = key.trim();
    let base = detect_mode(client, key).await?.base();
    let mut out = Vec::new();
    for page in 0..MAX_SUBSCRIPTION_PAGES {
        let query = [
            ("page_size", SUBSCRIPTION_PAGE.to_string()),
            ("page_number", page.to_string()),
        ];
        let res = request(client, key, base, "/subscriptions", &query).await?;
        let status = res.status();
        if status == StatusCode::FORBIDDEN {
            return Ok(None);
        }
        let body = res
            .text()
            .await
            .context("could not read Dodo Payments response")?;
        let list: List<DodoSubscriptionRow> = parse("/subscriptions", status, &body)?;
        let n = list.items.len();
        out.extend(
            list.items
                .into_iter()
                .filter(|s| in_products(s.product_id.as_deref(), products))
                .map(DodoSubscriptionRow::into_subscription),
        );
        if n < SUBSCRIPTION_PAGE {
            break;
        }
    }
    Ok(Some(out))
}

/// Whether a subscription's product is imported; every product when the list is empty.
fn in_products(product: Option<&str>, products: &[String]) -> bool {
    products.is_empty() || product.is_some_and(|p| products.iter().any(|q| q == p))
}

pub async fn fetch(
    client: &reqwest::Client,
    key: &str,
    cursor: Option<&str>,
    products: &[String],
) -> anyhow::Result<Page> {
    let key = key.trim();
    let now = OffsetDateTime::now_utc();
    let mut cursor = match cursor {
        Some(c) => Cursor::decode(c)?,
        None => Cursor::start(detect_mode(client, key).await?, now),
    };
    let w = cursor.window(now);
    if w.page > MAX_PAGE {
        bail!("Dodo Payments returned more than {MAX_PAGE} pages for one day");
    }
    let mut api = Api {
        client,
        key,
        base: cursor.mode.base(),
        lookups: 0,
        first_paid: HashMap::new(),
        products,
        sub_products: HashMap::new(),
    };
    let (n, payments) = match cursor.phase {
        Phase::Payments => api.payments_page(w).await?,
        Phase::Refunds => api.refunds_page(w).await?,
    };
    let more = cursor.advance(n >= PAGE_SIZE, now) && api.lookups <= LOOKUP_BUDGET;
    Ok(Page {
        payments,
        cursor: Some(cursor.encode()),
        more,
    })
}

#[cfg(test)]
mod tests;
