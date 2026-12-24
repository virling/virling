use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;
use time::macros::format_description;
use time::{Date, Duration, OffsetDateTime, UtcOffset};

use crate::alias::{Alias, Names};
use crate::app::AppState;
use crate::auth::Account;
use crate::fx::minor_to_major;
use crate::onboarding::render;
use crate::sites::{self, Site};
use crate::stats::{Activity, GoalRow, Journey, PaymentFilter, PaymentRow, Period, Who};
use crate::{favicon, icons, visitor_pages};

/// Builds a link from the current params with some set or cleared.
pub(crate) type Href<'a> = dyn Fn(&[(&str, &str)]) -> String + 'a;
/// Builds a link that filters the dashboard by owned params.
pub(crate) type FilterHref<'a> = dyn Fn(&[(&'static str, String)]) -> String + 'a;

pub mod answers;
mod cards;
pub mod clients;
mod customers;
pub(crate) mod daterange;
mod goal_card;
mod goals;
mod home;
mod insight;
mod path;
mod payers;
mod payments;
pub mod report;
pub mod schedule;
pub mod segments;
mod views;

pub(crate) use payers::payer_key;
pub use payers::{
    Chip, CustomerView, ReportQuery, Summary, dismiss_setup, icon, payment_customer, public_icon,
    source_icon,
};
use payers::{
    Found, PaymentsPage, View, encode, goal_customer, goal_key, hay, path_chips, since, source_of,
};
pub(crate) use payments::{duration, visit_time};
pub use payments::{payment, payments};

pub(crate) use daterange::{Picked, RangeMenu};
pub use goals::{delete as delete_funnel, save as save_funnel};
pub use home::{dashboard, public};

pub(crate) const RANGES: [(&str, &str, i64); 6] = [
    ("today", "Today", 1),
    ("7d", "Last 7 days", 7),
    ("30d", "Last 30 days", 30),
    ("90d", "Last 90 days", 90),
    ("12m", "Last 12 months", 365),
    ("all", "Since tracking started", 0),
];
const FILTERS: [(&str, &str); 4] = [
    ("all", "All"),
    ("attributed", "Attributed"),
    ("unattributed", "Unattributed"),
    ("refunded", "Refunded"),
];
pub(crate) const PER_PAGE: u32 = 50;
/// Rows read when searching, since names are generated outside the database.
const SEARCH_LIMIT: u32 = 5000;

/// Sidebar and top bar data shared by every app page.
pub struct Shell {
    pub domain: String,
    pub initial: String,
    /// URL of the cached favicon, empty until one is stored.
    pub icon: String,
    pub sites: Vec<SiteOpt>,
    pub nav: &'static str,
    pub plan: String,
    pub usage: String,
    /// The query that keeps the active date range when switching pages, like "?range=7d".
    pub keep: String,
    pub email: String,
    pub avatar: String,
    pub live: u64,
    /// Agency accounts get the client report; personal ones a weekly email to themselves.
    pub agency: bool,
    /// Set while the site holds sample data; true when the viewer may remove it.
    pub sample: Option<bool>,
    /// A billing line above the page, such as the days left in the trial.
    pub banner: String,
    /// Off when the site does not track revenue, which hides the Connect payments prompts.
    pub revenue: bool,
}

/// A site in the switcher.
pub struct SiteOpt {
    /// The client name above the first site of each client, else empty.
    pub heading: String,
    pub label: String,
    pub href: String,
    pub on: bool,
    pub initial: String,
    pub icon: String,
}

/// A link in a custom dropdown, tab row or segmented control.
pub struct Opt {
    pub label: String,
    pub href: String,
    pub on: bool,
    pub count: String,
}

pub struct Ctx {
    pub site: Site,
    pub shell: Shell,
    pub offset: UtcOffset,
    pub today: Date,
    /// Local date of the site's first event.
    pub first_day: Option<Date>,
    /// The signed-in user; empty on public pages.
    pub user: String,
}

/// Runs event store work off the async runtime; failures become a 503.
pub async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> Result<T, StatusCode> {
    match tokio::task::spawn_blocking(f).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(err)) => {
            tracing::error!(%err, "event store query failed");
            Err(StatusCode::SERVICE_UNAVAILABLE)
        }
        Err(err) => {
            tracing::error!(%err, "event store task failed");
            Err(StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

/// Loads the site if the account owns it (else 404) plus the shell and the site's local clock.
/// Connected payment providers, oldest first, and whether one has not finished its first sync.
pub(crate) async fn providers(
    db: &sqlx::SqlitePool,
    site_id: &str,
) -> sqlx::Result<(Vec<String>, bool)> {
    let rows: Vec<(String, bool)> = sqlx::query_as(
        "SELECT provider, last_synced_at IS NULL FROM integrations WHERE site_id = ? ORDER BY created_at",
    )
    .bind(site_id)
    .fetch_all(db)
    .await?;
    let syncing = rows.iter().any(|r| r.1);
    Ok((rows.into_iter().map(|r| r.0).collect(), syncing))
}

pub async fn load(
    state: &AppState,
    account: &Account,
    domain: &str,
    nav: &'static str,
) -> Result<Ctx, StatusCode> {
    Ok(load_in(state, account, domain, nav, None).await?.0)
}

/// The ?range=, ?from=, ?to= and ?compare= params of a page.
#[derive(Deserialize, Default)]
pub struct RangeArgs {
    pub range: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub compare: Option<String>,
}

/// `load` for a page with a date range; the sidebar footer and nav links follow the range.
pub async fn load_ranged(
    state: &AppState,
    account: &Account,
    domain: &str,
    nav: &'static str,
    args: RangeArgs,
) -> Result<(Ctx, Picked), StatusCode> {
    let (ctx, picked) = load_in(state, account, domain, nav, Some(args)).await?;
    Ok((ctx, picked.ok_or(StatusCode::SERVICE_UNAVAILABLE)?))
}

async fn load_in(
    state: &AppState,
    account: &Account,
    domain: &str,
    nav: &'static str,
    args: Option<RangeArgs>,
) -> Result<(Ctx, Option<Picked>), StatusCode> {
    let all = sites::for_account(&state.db, &account.id)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let Some(site) = all.iter().find(|s| s.domain == domain).cloned() else {
        return Err(StatusCode::NOT_FOUND);
    };
    let (email, account_type): (String, String) = sqlx::query_as(
        "SELECT u.email, a.account_type FROM accounts a, accounts u WHERE a.id = ? AND u.id = ?",
    )
    .bind(&account.id)
    .bind(&account.user)
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let store = state.events.clone();
    let (id, tz) = (site.id.clone(), site.timezone.clone());
    let live = state.presence.count(&id);
    let (offset, live, visitors, first, picked) = blocking(move || {
        let offset = store.utc_offset(&tz)?;
        let today = OffsetDateTime::now_utc().to_offset(offset).date();
        let first = store.first_event(&id)?;
        let picked = args.map(|a| {
            let first_day = first.map(|t| t.to_offset(offset).date());
            Picked::read(
                today,
                first_day,
                a.range.as_deref(),
                a.from.as_deref(),
                a.to.as_deref(),
                a.compare.as_deref(),
            )
        });
        let period = match &picked {
            Some(p) => p.period(&tz),
            None => Period {
                from: today - Duration::days(29),
                to: today,
                tz,
            },
        };
        let visitors = store.overview(&id, &period)?.current.visitors;
        Ok((offset, live, visitors, first, picked))
    })
    .await?;
    let icons: Vec<(String, i64, bool)> = sqlx::query_as(
        "SELECT i.site_id, i.fetched_at, i.body IS NOT NULL FROM site_icons i
         JOIN sites s ON s.id = i.site_id WHERE s.account_id = ?",
    )
    .bind(&account.id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let icon_of = |s: &Site| {
        icons
            .iter()
            .find(|i| i.0 == s.id && i.2)
            .map(|i| format!("{}?v={}", sites::app_path(&s.domain, "icon"), i.1))
            .unwrap_or_default()
    };
    let fetched = icons.iter().find(|i| i.0 == site.id).map(|i| (i.1, i.2));
    favicon::refresh(state, &site.id, &site.domain, fetched);
    let mut prev: Option<Option<String>> = None;
    let mut shell = Shell {
        domain: site.domain.clone(),
        initial: site.domain[..1].to_ascii_uppercase(),
        icon: icon_of(&site),
        sites: clients::by_client(all.clone())
            .iter()
            .map(|s| SiteOpt {
                heading: match &s.client {
                    Some(c) if prev.replace(s.client.clone()) != Some(s.client.clone()) => {
                        c.clone()
                    }
                    _ => {
                        prev = Some(s.client.clone());
                        String::new()
                    }
                },
                label: s.domain.clone(),
                href: sites::app_path(&s.domain, nav),
                on: s.id == site.id,
                initial: s.domain[..1].to_ascii_uppercase(),
                icon: icon_of(s),
            })
            .collect(),
        nav,
        plan: plan_label(&account_type).into(),
        usage: match &picked {
            Some(p) => p.usage(visitors),
            None => format!("{} in the last 30 days", plural(visitors, "visitor")),
        },
        keep: picked.as_ref().map(Picked::query).unwrap_or_default(),
        avatar: initials(&email),
        email,
        live,
        agency: account_type == "agency",
        sample: site.sample_data.then_some(account.owner),
        banner: String::new(),
        revenue: site.track_revenue,
    };
    if state.config.billing.is_some()
        && crate::billing::locked(
            &state.db,
            &account.id,
            OffsetDateTime::now_utc().unix_timestamp(),
        )
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    {
        shell.banner = if account.owner {
            "Your free trial has ended. Add a card in Plan and billing to open your dashboard again. Tracking keeps running."
        } else {
            "The free trial of this account has ended. The account owner can add a card to open the dashboard again."
        }
        .into();
    }
    if shell.banner.is_empty() && state.config.hosted && account.owner {
        shell.banner = crate::usage::banner(&state.db, &account.id, &account_type)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    }
    let ctx = Ctx {
        site,
        shell,
        today: OffsetDateTime::now_utc().to_offset(offset).date(),
        first_day: first.map(|t| t.to_offset(offset).date()),
        offset,
        user: account.user.clone(),
    };
    Ok((ctx, picked))
}

/// The plan name shown everywhere: Personal or Agency.
pub fn plan_label(account_type: &str) -> &'static str {
    if account_type == "agency" {
        "Agency"
    } else {
        "Personal"
    }
}

impl Shell {
    /// The local part of the email as a name ("maya.chen@x.com" -> "Maya Chen").
    pub fn display_name(&self) -> String {
        let local = self.email.split('@').next().unwrap_or_default();
        local
            .split(['.', '_', '-', '+'])
            .filter(|p| !p.is_empty())
            .map(|p| {
                let mut c = p.chars();
                c.next()
                    .map(|f| f.to_uppercase().chain(c).collect::<String>())
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Up to two initials from the local part of an email ("maya.chen@x.com" -> "MC").
fn initials(email: &str) -> String {
    email
        .split('@')
        .next()
        .unwrap_or_default()
        .split(['.', '_', '-', '+'])
        .filter_map(|p| p.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

/// `range` for a site whose local today and first tracked day are known.
pub(crate) fn resolve_range(
    today: Date,
    first_day: Option<Date>,
    key: Option<&str>,
) -> (&'static str, &'static str, i64, &'static str) {
    let tracked = first_day.map(|d| (today - d).whole_days() + 1);
    let default = if tracked.is_some_and(|n| n <= 30) {
        "all"
    } else {
        "30d"
    };
    let find = |k: &str| RANGES.into_iter().find(|r| r.0 == k);
    let (k, label, days) = key
        .and_then(find)
        .filter(|r| r.0 != "all" || tracked.is_some())
        .or_else(|| find(default))
        .unwrap_or(RANGES[2]);
    let days = if k == "all" {
        tracked.unwrap_or(30)
    } else {
        days
    };
    (k, label, days, default)
}

/// `base` plus the non-empty query params.
pub(crate) fn href(base: &str, params: &[(&str, &str)]) -> String {
    let q: Vec<String> = params
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    if q.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{}", q.join("&"))
    }
}

pub fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn decimals(v: f64, symbol: &str, code: &str) -> String {
    let sign = if v < 0.0 { "-" } else { "" };
    let v = v.abs();
    let c = (v * 100.0).round() as u64;
    let body = if v >= 100.0 {
        group(v.round() as u64)
    } else if c.is_multiple_of(100) {
        group(c / 100)
    } else {
        format!("{}.{:02}", group(c / 100), c % 100)
    };
    if code.is_empty() {
        format!("{sign}{symbol}{body}")
    } else {
        format!("{sign}{body} {code}")
    }
}

/// "$12,480", "$480", "$48.50"
pub fn money(usd: f64) -> String {
    decimals(usd, "$", "")
}

/// A provider amount in its own currency.
pub fn native(minor: i64, currency: &str) -> String {
    let v = minor_to_major(minor, currency);
    match currency {
        "usd" => decimals(v, "$", ""),
        "eur" => decimals(v, "€", ""),
        "gbp" => decimals(v, "£", ""),
        "inr" => decimals(v, "₹", ""),
        "jpy" => decimals(v, "¥", ""),
        other => decimals(v, "", &other.to_ascii_uppercase()),
    }
}

pub fn provider_name(provider: &str) -> &'static str {
    match provider {
        "stripe" => "Stripe",
        "dodo" => "Dodo Payments",
        "polar" => "Polar",
        "lemonsqueezy" => "LemonSqueezy",
        "creem" => "Creem",
        "revenuecat" => "RevenueCat",
        "paddle" => "Paddle",
        "woocommerce" => "WooCommerce",
        "shopify" => "Shopify",
        _ => "Other",
    }
}

pub fn ago(ts: OffsetDateTime, now: OffsetDateTime) -> String {
    let secs = (now - ts).whole_seconds().max(0);
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{}m ago", secs / 60),
        3600..86400 => format!("{}h ago", secs / 3600),
        _ => format!("{}d ago", secs / 86400),
    }
}

pub(crate) fn local(ts: OffsetDateTime, offset: UtcOffset) -> String {
    ts.to_offset(offset)
        .format(format_description!(
            "[month repr:short] [day padding:none], [hour]:[minute]"
        ))
        .unwrap_or_default()
}

pub(crate) fn day(d: Date) -> String {
    d.format(format_description!("[month repr:short] [day padding:none]"))
        .unwrap_or_default()
}

pub(crate) fn status(status: &str) -> (&'static str, &'static str) {
    match status {
        "refunded" => ("Refunded", "ref"),
        "partially_refunded" => ("Partly refunded", "warn"),
        "failed" => ("Failed", "bad"),
        _ => ("Paid", "ok"),
    }
}

/// "1 payment", "1,204 payments"
pub(crate) fn plural(n: u64, unit: &str) -> String {
    format!("{} {unit}{}", group(n), if n == 1 { "" } else { "s" })
}

/// Money for list columns: "$480" from $100, "$48.00" below and "$0".
pub fn cash(v: f64) -> String {
    if v == 0.0 || v.abs() >= 100.0 {
        money(v)
    } else {
        usd(v)
    }
}

/// "$59.88"
pub fn usd(v: f64) -> String {
    let sign = if v < 0.0 { "-" } else { "" };
    let c = (v.abs() * 100.0).round() as u64;
    format!("{sign}${}.{:02}", group(c / 100), c % 100)
}

/// A payment's USD amount, or its own currency when it has no conversion.
pub(crate) fn amount(p: &PaymentRow) -> String {
    p.amount_usd
        .map_or_else(|| native(p.amount, &p.currency), usd)
}

pub fn provider_short(provider: &str) -> &'static str {
    match provider {
        "dodo" => "Dodo",
        other => provider_name(other),
    }
}

/// `base` with `params`, overridden in place by `set`; empty values are dropped.
pub(crate) fn link(base: &str, params: &[(&str, &str)], set: &[(&str, &str)]) -> String {
    let mut all: Vec<(&str, &str)> = params
        .iter()
        .map(|&(k, v)| set.iter().copied().find(|(s, _)| *s == k).unwrap_or((k, v)))
        .collect();
    all.extend(
        set.iter()
            .filter(|(s, _)| !params.iter().any(|(k, _)| k == s)),
    );
    href(base, &all)
}

pub(crate) fn delta(cur: Option<f64>, prev: Option<f64>) -> (&'static str, String) {
    match (cur, prev) {
        (Some(c), Some(p)) if p > 0.0 => {
            let pct = (c - p) / p * 100.0;
            let text = if pct.abs() >= 10.0 {
                format!("{:+.0}%", pct)
            } else {
                format!("{:+.1}%", pct)
            };
            let trend = if pct > 0.05 {
                "up"
            } else if pct < -0.05 {
                "down"
            } else {
                "flat"
            };
            (trend, text)
        }
        _ => ("", String::new()),
    }
}

/// Like delta, but a drop of 90% or more reads as plain counts, "1 of 124", not as a red "-99%".
pub(crate) fn count_delta(cur: u64, prev: u64) -> (&'static str, String) {
    if prev > 0 && cur * 10 <= prev {
        return ("flat", format!("{} of {}", group(cur), group(prev)));
    }
    delta(Some(cur as f64), Some(prev as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_money_and_counts() {
        assert_eq!(group(1234567), "1,234,567");
        assert_eq!(group(12), "12");
        assert_eq!(money(12480.4), "$12,480");
        assert_eq!(money(48.5), "$48.50");
        assert_eq!(money(480.0), "$480");
        assert_eq!(native(2900, "eur"), "€29");
        assert_eq!(native(123456, "sek"), "1,235 SEK");
        assert_eq!(money(701.52), "$702");
        assert_eq!(native(500, "jpy"), "¥500");
    }

    #[test]
    fn near_total_drops_read_as_counts() {
        assert_eq!(count_delta(1, 124), ("flat", "1 of 124".into()));
        assert_eq!(count_delta(0, 3), ("flat", "0 of 3".into()));
        assert_eq!(count_delta(60, 124), ("down", "-52%".into()));
        assert_eq!(count_delta(5, 0), ("", String::new()));
    }

    #[test]
    fn formats_visit_time() {
        assert_eq!(visit_time(45.4), "45s");
        assert_eq!(visit_time(134.0), "2m 14s");
        assert_eq!(visit_time(3900.0), "1h 05m");
    }

    #[test]
    fn links_drop_defaults_and_keep_other_params() {
        let base = "/app/virling.com";
        assert_eq!(link(base, &[("range", ""), ("metric", "")], &[]), base);
        let params = [
            ("range", "7d"),
            ("metric", ""),
            ("chart", ""),
            ("sort_pages", "visitors"),
        ];
        assert_eq!(
            link(base, &params, &[("metric", "visitors")]),
            "/app/virling.com?range=7d&metric=visitors&sort_pages=visitors"
        );
        assert_eq!(
            link(base, &params, &[("range", "")]),
            "/app/virling.com?sort_pages=visitors"
        );
    }
}
