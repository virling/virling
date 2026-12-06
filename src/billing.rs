//! Hosted plans through Dodo Payments: the cardless 14-day trial, cancel, seats and the subscription webhooks.

use askama::Template;
use axum::Form;
use axum::body::Bytes;
use axum::extract::{FromRequestParts, Path, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;
use time::{Duration, OffsetDateTime};

use crate::app::AppState;
use crate::auth::Account;
use crate::sites::{self, app_path};

mod checkout;
mod reminders;

pub use checkout::{
    View, cancel, change_plan, expire_founders, link_founder, portal, resume, start, sync_seats,
    view,
};
pub use reminders::{Email, run};
#[cfg(test)]
use reminders::{remind, remind_trials, reprice};

pub const TRIAL_DAYS: i64 = 14;
/// The first month a founding pre-order already paid for.
const FOUNDER_MONTH: Duration = Duration::days(30);
const REMIND_BEFORE: Duration = Duration::days(3);
const TOLERANCE_SECS: i64 = 5 * 60;
const INTERVAL: std::time::Duration = std::time::Duration::from_secs(3600);

/// Dodo API access and the hosted products, set with --dodo-api-key on the hosted service.
#[derive(Debug, Clone)]
pub struct Dodo {
    pub api_url: String,
    pub api_key: String,
    pub webhook_secret: String,
    pub personal: String,
    pub agency: String,
    /// The add-on for each Agency user past the included ones.
    pub seat: String,
    /// The $19 and $79 products of subscribers from before the price drop, moved off by `reprice`.
    pub personal_old: Option<String>,
    pub agency_old: Option<String>,
    /// Products at the founding price, kept by founders who bought a spot.
    pub personal_founding: String,
    pub agency_founding: String,
    /// The virling.com lookup of founding pre-orders by email, and its bearer token.
    pub founders_url: String,
    pub founders_token: String,
}

/// Monthly price in cents of a plan with `extra` paid seats.
pub fn price(product: &str, extra: i64, founding: bool) -> i64 {
    match (product, founding) {
        ("agency", false) => 3900 + 900 * extra,
        ("agency", true) => 2900 + 900 * extra,
        (_, false) => 900,
        (_, true) => 900,
    }
}

/// The accounts.plan value for a subscription status at `now`.
pub fn plan(status: &str, trial_ends_at: Option<i64>, now: i64) -> &'static str {
    match status {
        "active" if trial_ends_at.is_some_and(|t| now < t) => "trialing",
        "active" => "paid",
        "past_due" | "on_hold" | "paused" => "past_due",
        _ => "cancelled",
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Billing {
    pub subscription_id: String,
    pub customer_id: String,
    pub status: String,
    pub product: String,
    pub trial_ends_at: Option<i64>,
    pub renews_at: Option<i64>,
    pub cancelling: bool,
    pub extra_seats: i64,
    pub founding: bool,
}

pub async fn load(db: &sqlx::SqlitePool, account_id: &str) -> sqlx::Result<Option<Billing>> {
    sqlx::query_as(
        "SELECT subscription_id, customer_id, status, product, trial_ends_at, renews_at, cancelling, extra_seats, founding
         FROM billing WHERE account_id = ?",
    )
    .bind(account_id)
    .fetch_optional(db)
    .await
}

/// "November 6, 2026"
pub fn date(ts: i64) -> String {
    OffsetDateTime::from_unix_timestamp(ts)
        .unwrap_or(OffsetDateTime::UNIX_EPOCH)
        .format(format_description!(
            "[month repr:long] [day padding:none], [year]"
        ))
        .unwrap_or_default()
}

/// Whole days left until `ts`, counting a started day.
pub fn days_left(ts: i64, now: i64) -> i64 {
    ((ts - now).max(0) + 86399) / 86400
}

fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

/// Standard Webhooks base64.
fn base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = (acc << 6 | u32::from(v)) & 0xffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

/// Checks a Dodo webhook the Standard Webhooks way, as the virling.com worker does.
pub fn verify(
    secret: &str,
    id: &str,
    timestamp: &str,
    body: &[u8],
    signatures: &str,
    now: i64,
) -> bool {
    let (Ok(ts), Some(key)) = (
        timestamp.parse::<i64>(),
        base64(secret.strip_prefix("whsec_").unwrap_or(secret)),
    ) else {
        return false;
    };
    if (now - ts).abs() > TOLERANCE_SECS {
        return false;
    }
    let mut msg = format!("{id}.{timestamp}.").into_bytes();
    msg.extend_from_slice(body);
    let want = crate::crypto::hmac_sha256(&key, &msg);
    signatures
        .split_whitespace()
        .filter_map(|s| s.strip_prefix("v1,"))
        .filter_map(base64)
        .any(|sig| {
            sig.len() == 32 && sig.iter().zip(want).fold(0, |acc, (a, b)| acc | (a ^ b)) == 0
        })
}

#[derive(Deserialize)]
struct Hook {
    #[serde(rename = "type")]
    kind: String,
    timestamp: String,
    data: Value,
}

#[derive(Deserialize)]
struct Sub {
    subscription_id: String,
    status: String,
    product_id: String,
    customer: Customer,
    #[serde(default)]
    addons: Vec<Addon>,
    next_billing_date: Option<String>,
    #[serde(default)]
    trial_period_days: i64,
    #[serde(default)]
    cancel_at_next_billing_date: bool,
    #[serde(default)]
    metadata: serde_json::Map<String, Value>,
}

#[derive(Deserialize)]
struct Customer {
    customer_id: String,
}

#[derive(Deserialize)]
struct Addon {
    addon_id: String,
    quantity: i64,
}

pub async fn webhook(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> StatusCode {
    let Some(dodo) = &state.config.billing else {
        return StatusCode::NOT_FOUND;
    };
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
    };
    let id = header("webhook-id");
    if id.is_empty()
        || !verify(
            &dodo.webhook_secret,
            id,
            header("webhook-timestamp"),
            &body,
            header("webhook-signature"),
            now(),
        )
    {
        return StatusCode::UNAUTHORIZED;
    }
    match apply(&state, id, &body).await {
        Ok(()) => StatusCode::OK,
        Err(err) => {
            tracing::error!(%err, "handling a Dodo billing webhook failed");
            StatusCode::SERVICE_UNAVAILABLE
        }
    }
}

/// Applies a verified webhook once, skipping events older than the last one applied.
pub async fn apply(state: &AppState, id: &str, body: &[u8]) -> anyhow::Result<()> {
    let Some(dodo) = &state.config.billing else {
        return Ok(());
    };
    let hook: Hook = serde_json::from_slice(body)?;
    let mut tx = state.db.begin().await?;
    let fresh = sqlx::query(
        "INSERT INTO billing_webhooks (id, received_at) VALUES (?, ?) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(now())
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if fresh && hook.kind.starts_with("subscription.") {
        let sub: Sub = serde_json::from_value(hook.data)?;
        let at = OffsetDateTime::parse(&hook.timestamp, &Rfc3339)?.unix_timestamp();
        subscription(&mut tx, dodo, &hook.kind, &sub, at).await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn subscription(
    tx: &mut sqlx::SqliteConnection,
    dodo: &Dodo,
    kind: &str,
    sub: &Sub,
    at: i64,
) -> anyhow::Result<()> {
    let (product, founding, old_price) = match sub.product_id.as_str() {
        p if p == dodo.agency => ("agency", false, false),
        p if p == dodo.personal => ("personal", false, false),
        p if p == dodo.agency_founding => ("agency", true, false),
        p if p == dodo.personal_founding => ("personal", true, false),
        p if dodo.agency_old.as_deref() == Some(p) => ("agency", false, true),
        p if dodo.personal_old.as_deref() == Some(p) => ("personal", false, true),
        _ => return Ok(()),
    };
    let account = match sub.metadata.get("account_id").and_then(Value::as_str) {
        Some(a) => Some(a.to_string()),
        None => {
            sqlx::query_scalar("SELECT account_id FROM billing WHERE subscription_id = ?")
                .bind(&sub.subscription_id)
                .fetch_optional(&mut *tx)
                .await?
        }
    };
    let Some(account) = account else {
        return Ok(());
    };
    let old: Option<(String, Option<i64>, i64)> = sqlx::query_as(
        "SELECT subscription_id, trial_ends_at, event_at FROM billing WHERE account_id = ?",
    )
    .bind(&account)
    .fetch_optional(&mut *tx)
    .await?;
    if old.as_ref().is_some_and(|o| o.2 > at) || sub.status == "pending" {
        return Ok(());
    }
    let renews = sub
        .next_billing_date
        .as_deref()
        .and_then(|d| OffsetDateTime::parse(d, &Rfc3339).ok())
        .map(OffsetDateTime::unix_timestamp);
    let mut trial = old
        .filter(|o| o.0 == sub.subscription_id)
        .map_or_else(|| renews.filter(|_| sub.trial_period_days > 0), |o| o.1);
    if kind == "subscription.renewed" {
        trial = trial.map(|t| t.min(at));
    }
    let extra: i64 = sub
        .addons
        .iter()
        .filter(|a| a.addon_id == dodo.seat)
        .map(|a| a.quantity)
        .sum();
    sqlx::query(
        "INSERT INTO billing (account_id, subscription_id, customer_id, status, product, trial_ends_at, renews_at, cancelling, extra_seats, event_at, founding, old_price)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (account_id) DO UPDATE SET subscription_id = excluded.subscription_id,
           customer_id = excluded.customer_id, status = excluded.status, product = excluded.product,
           trial_ends_at = excluded.trial_ends_at, renews_at = excluded.renews_at,
           cancelling = excluded.cancelling, extra_seats = excluded.extra_seats, event_at = excluded.event_at,
           founding = excluded.founding, old_price = excluded.old_price",
    )
    .bind(&account)
    .bind(&sub.subscription_id)
    .bind(&sub.customer.customer_id)
    .bind(&sub.status)
    .bind(product)
    .bind(trial)
    .bind(renews)
    .bind(sub.cancel_at_next_billing_date)
    .bind(extra)
    .bind(at)
    .bind(founding)
    .bind(old_price)
    .execute(&mut *tx)
    .await?;
    let prepaid: Option<i64> =
        sqlx::query_scalar("SELECT founder_until FROM accounts WHERE id = ?")
            .bind(&account)
            .fetch_one(&mut *tx)
            .await?;
    let plan = match plan(&sub.status, trial, at) {
        "trialing" | "paid" if founding => "founding",
        "cancelled" if prepaid.is_some_and(|t| at < t) => "founding",
        p => p,
    };
    sqlx::query("UPDATE accounts SET plan = ?, account_type = ? WHERE id = ?")
        .bind(plan)
        .bind(product)
        .bind(&account)
        .execute(&mut *tx)
        .await?;
    Ok(())
}

async fn call(state: &AppState, method: Method, path: &str, body: Value) -> anyhow::Result<Value> {
    let dodo = state
        .config
        .billing
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("billing is not set up"))?;
    let resp = state
        .http
        .request(method, format!("{}{path}", dodo.api_url))
        .bearer_auth(&dodo.api_key)
        .json(&body)
        .send()
        .await?;
    let status = resp.status();
    let text = resp.text().await?;
    anyhow::ensure!(status.is_success(), "Dodo answered HTTP {status}: {text}");
    Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// The cart for a plan: Agency carries one seat add-on per user past the included ones.
fn cart(dodo: &Dodo, product: &str, extra: i64, founding: bool) -> Value {
    let id = match (product, founding) {
        ("agency", false) => &dodo.agency,
        ("agency", true) => &dodo.agency_founding,
        (_, false) => &dodo.personal,
        (_, true) => &dodo.personal_founding,
    };
    let mut item = json!({ "product_id": id, "quantity": 1 });
    if product == "agency" && extra > 0 {
        item["addons"] = json!([{ "addon_id": dodo.seat, "quantity": extra }]);
    }
    item
}

/// Users past the ones included with Agency.
async fn extra_seats(db: &sqlx::SqlitePool, account_id: &str) -> sqlx::Result<i64> {
    let seats: i64 = sqlx::query_scalar("SELECT seats FROM accounts WHERE id = ?")
        .bind(account_id)
        .fetch_one(db)
        .await?;
    Ok((seats - crate::team::INCLUDED).max(0))
}

/// The account page of an owner's site, or the status to answer with.
async fn owner_page(
    state: &AppState,
    account: &Account,
    domain: &str,
) -> Result<String, StatusCode> {
    if state.config.billing.is_none() {
        return Err(StatusCode::NOT_FOUND);
    }
    if !account.owner {
        return Err(StatusCode::FORBIDDEN);
    }
    let all = sites::for_account(&state.db, &account.id)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if !all.iter().any(|s| s.domain == domain) {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(app_path(domain, "account"))
}

/// A subscription that still runs: active, or waiting on a payment.
pub fn live(b: &Billing) -> bool {
    matches!(
        b.status.as_str(),
        "active" | "past_due" | "on_hold" | "paused"
    )
}

/// Accounts `a` that would need a card: no running subscription, founding spot, free access or lifetime plan.
const NO_CARD: &str = "a.founder IS NULL AND a.plan NOT IN ('comped', 'lifetime', 'founding')
    AND NOT EXISTS (SELECT 1 FROM billing b WHERE b.account_id = a.id
                    AND b.status IN ('active', 'past_due', 'on_hold', 'paused'))";

/// True when the trial is over and no card was added, so the app waits for one; tracking goes on.
pub async fn locked(db: &sqlx::SqlitePool, account_id: &str, now: i64) -> sqlx::Result<bool> {
    let locked: Option<bool> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT coalesce(a.trial_ends_at, 0) <= ? AND {NO_CARD} FROM accounts a WHERE a.id = ?"
    )))
    .bind(now)
    .bind(account_id)
    .fetch_optional(db)
    .await?;
    Ok(locked.unwrap_or(false))
}

/// Sends a locked account's app pages to Plan and billing, where the owner adds a card.
pub async fn gate(
    State(state): State<AppState>,
    req: Request,
    next: axum::middleware::Next,
) -> Response {
    let mut path = req.uri().path().split('/').skip(1);
    let domain = match (path.next(), path.next(), path.next()) {
        (Some("app"), Some(d), rest)
            if state.config.billing.is_some()
                && !matches!(d, "" | "setup" | "sites")
                && !matches!(
                    rest,
                    Some("account" | "help" | "icon" | "setup" | "latest-event")
                ) =>
        {
            d.to_string()
        }
        _ => return next.run(req).await,
    };
    let (mut parts, body) = req.into_parts();
    if let Ok(account) = Account::from_request_parts(&mut parts, &state).await
        && locked(&state.db, &account.id, now()).await.unwrap_or(false)
    {
        return Redirect::to(&format!("{}#plan", app_path(&domain, "account"))).into_response();
    }
    next.run(Request::from_parts(parts, body)).await
}

#[cfg(test)]
mod tests;
