//! Operator panel at /admin, open to the emails in the admins table; everyone else gets a 404.
#![allow(clippy::type_complexity)]
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use askama::Template;
use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use sqlx::SqliteConnection;
use time::OffsetDateTime;
use time::macros::format_description;

use crate::app::AppState;
use crate::auth::{SESSION_COOKIE, cookie, hash_token, random_token};
use crate::waitlist::valid_email;

mod actions;
mod pages;
pub use actions::*;
pub use pages::*;

const PAGE: usize = 50;
const SUPPORT_TTL_SECS: i64 = 30 * 60;
const BETA_TTL: Duration = Duration::from_secs(60);
const RETURN_COOKIE: &str = "virling_return";
pub const PLANS: [(&str, &str); 5] = [
    ("self_hosted", "None"),
    ("paid", "Paid"),
    ("founding", "Founding"),
    ("comped", "Free access"),
    ("lifetime", "Lifetime"),
];

#[derive(Default)]
pub struct Settings {
    applications: Option<(String, String)>,
    beta: Mutex<Beta>,
}

#[derive(Default)]
struct Beta {
    fetched: Option<Instant>,
    fetching: bool,
    rows: Vec<Application>,
    failed: bool,
}

#[derive(Clone, Deserialize)]
struct Application {
    email: String,
    wedge: String,
    created_at: i64,
    site: Option<String>,
    payments: Option<String>,
    revenue: Option<String>,
    audience: Option<String>,
}

impl Settings {
    pub fn new(applications_url: Option<String>, applications_token: Option<String>) -> Self {
        Settings {
            applications: applications_url
                .zip(applications_token)
                .filter(|(u, t)| !u.is_empty() && !t.is_empty()),
            ..Default::default()
        }
    }
}

async fn is_admin(db: &sqlx::SqlitePool, email: &str) -> bool {
    sqlx::query_scalar::<_, i64>("SELECT 1 FROM admins WHERE email = lower(?)")
        .bind(email)
        .fetch_optional(db)
        .await
        .is_ok_and(|r| r.is_some())
}

pub(crate) async fn admin_emails(db: &sqlx::SqlitePool) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("SELECT email FROM admins ORDER BY email")
        .fetch_all(db)
        .await
}

fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

fn when(secs: i64) -> String {
    OffsetDateTime::from_unix_timestamp(secs)
        .ok()
        .and_then(|t| {
            t.format(format_description!("[year]-[month]-[day] [hour]:[minute]"))
                .ok()
        })
        .unwrap_or_default()
}

fn label(plan: &str) -> &'static str {
    PLANS
        .iter()
        .find(|(k, _)| *k == plan)
        .map_or("Unknown", |(_, l)| l)
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/admin", get(overview))
        .route("/admin/accounts", get(accounts))
        .route("/admin/accounts/{id}", get(account))
        .route("/admin/accounts/{id}/plan", post(set_plan))
        .route("/admin/accounts/{id}/suspend", post(suspend))
        .route("/admin/accounts/{id}/sign-in", post(sign_in_as))
        .route("/admin/accounts/{id}/delete", post(delete_account))
        .route("/admin/sites", get(sites))
        .route("/admin/sites/{id}/delete", post(delete_site))
        .route("/admin/signups", get(signups))
        .route("/admin/applications", get(beta))
        .route("/admin/applications/invite", post(invite))
        .route("/admin/audit", get(audit_page))
        .route("/admin/stop", post(stop))
        .route("/metrics", get(crate::metrics::serve))
        .layer(axum::middleware::map_response(private))
}

async fn private(mut res: Response) -> Response {
    let h = res.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert("x-robots-tag", HeaderValue::from_static("noindex"));
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    res
}

#[derive(Template)]
#[template(
    source = r#"<div class="support-bar" role="status"><span>Signed in as <b>{{ email }}</b> by {{ by }}. Read only, ends in {{ minutes }} min.</span><form method="post" action="/admin/stop"><button class="btn secondary" type="submit">Exit</button></form></div>"#,
    ext = "html"
)]
pub struct Banner<'a> {
    pub email: &'a str,
    pub by: &'a str,
    pub minutes: i64,
}

/// A signed-in operator; any other request to an admin page is a 404.
pub struct Admin {
    email: String,
    csrf: String,
}

fn same_origin(headers: &HeaderMap, base_url: &str) -> bool {
    let get = |name| headers.get(name).and_then(|v| v.to_str().ok());
    match get("origin") {
        Some(origin) => {
            url::Url::parse(base_url).is_ok_and(|u| u.origin().ascii_serialization() == origin)
        }
        None => get("sec-fetch-site") == Some("same-origin"),
    }
}

fn equal(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

impl FromRequestParts<AppState> for Admin {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let not_found = || StatusCode::NOT_FOUND.into_response();
        let token = cookie(&parts.headers, SESSION_COOKIE).ok_or_else(not_found)?;
        let email: Option<String> = sqlx::query_scalar(
            "SELECT a.email FROM sessions s JOIN accounts a ON a.id = s.account_id WHERE s.token_hash = ? AND s.expires_at > ? AND s.impersonator IS NULL AND a.suspended_at IS NULL",
        )
        .bind(hash_token(&token))
        .bind(now())
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
        let email = email.ok_or_else(not_found)?;
        if !is_admin(&state.db, &email).await {
            return Err(not_found());
        }
        let writes = !matches!(parts.method, Method::GET | Method::HEAD);
        if writes && !same_origin(&parts.headers, &state.config.base_url) {
            return Err(StatusCode::FORBIDDEN.into_response());
        }
        if writes && !state.limiter.allow(&format!("admin:{email}"), 2) {
            return Err(
                (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, "1")]).into_response(),
            );
        }
        Ok(Admin {
            email,
            csrf: hash_token(&format!("admin-csrf:{token}")),
        })
    }
}

impl Admin {
    fn checks(&self, given: &str) -> bool {
        equal(&self.csrf, given)
    }
}

fn unavailable(err: impl std::fmt::Display, what: &str) -> Response {
    tracing::error!(%err, "{what} failed");
    StatusCode::SERVICE_UNAVAILABLE.into_response()
}

async fn log(
    conn: &mut SqliteConnection,
    admin: &str,
    action: &str,
    target: &str,
    detail: &str,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO audit_log (admin, action, target, detail, created_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(admin)
    .bind(action)
    .bind(target)
    .bind(detail)
    .bind(now())
    .execute(conn)
    .await?;
    Ok(())
}

fn back(path: &str, note: &str) -> Response {
    Redirect::to(&format!("{path}?n={note}")).into_response()
}

fn notice(code: &str) -> &'static str {
    match code {
        "plan" => "Plan changed.",
        "suspended" => "Account suspended and signed out.",
        "unsuspended" => "Account active again.",
        "deleted" => "Deleted.",
        "invited" => "Invite sent.",
        "already" => "Already invited.",
        "failed" => "The invite email could not be sent. See the server log.",
        "nomail" => "Email is not configured. Set VIRLING_SMTP_URL to send invites.",
        "nomatch" => "That does not match. Nothing was changed.",
        "admin" => "Not allowed for an admin account.",
        "inactive" => "Nothing to sign in to: the account is suspended.",
        "purge" => "Removed, but stored events could not be purged. See the server log.",
        _ => "",
    }
}

struct AccountRow {
    id: String,
    email: String,
    plan: &'static str,
    plan_key: String,
    kind: String,
    created: String,
    suspended: bool,
    admin: bool,
    sites: i64,
}

struct SiteRow {
    id: String,
    domain: String,
    owner: String,
    created: String,
    events: String,
}

struct SignupRow {
    email: String,
    wedge: String,
    clients: String,
    created: String,
}

struct ApplicationRow {
    email: String,
    wedge: String,
    site: String,
    payments: String,
    revenue: String,
    audience: String,
    created: String,
    invited: bool,
}

struct AuditRow {
    admin: String,
    action: String,
    target: String,
    detail: String,
    created: String,
}

#[derive(Template, Default)]
#[template(path = "admin.html")]
struct Page {
    tab: &'static str,
    admin: String,
    csrf: String,
    notice: &'static str,
    note: String,
    q: String,
    prev: String,
    next: String,
    stats: Vec<(String, String)>,
    health: Vec<(String, String)>,
    busiest: Vec<(String, String)>,
    admins: Vec<String>,
    accounts: Vec<AccountRow>,
    account: Option<AccountRow>,
    sites: Vec<SiteRow>,
    signups: Vec<SignupRow>,
    applications: Vec<ApplicationRow>,
    audit: Vec<AuditRow>,
}

fn render(page: Page) -> Response {
    match page.render() {
        Ok(html) => Html(html).into_response(),
        Err(err) => unavailable(err, "rendering the admin page"),
    }
}

#[derive(Deserialize)]
pub struct View {
    q: Option<String>,
    p: Option<usize>,
    n: Option<String>,
}

impl View {
    fn page(&self, _state: &AppState, admin: &Admin, tab: &'static str) -> Page {
        Page {
            tab,
            admin: admin.email.clone(),
            csrf: admin.csrf.clone(),
            notice: notice(self.n.as_deref().unwrap_or_default()),
            q: self
                .q
                .clone()
                .unwrap_or_default()
                .trim()
                .chars()
                .take(100)
                .collect(),
            ..Default::default()
        }
    }

    fn offset(&self) -> i64 {
        (self.p.unwrap_or(0).min(10_000) * PAGE) as i64
    }

    /// Links to the previous and next pages of `path`, empty when there is none.
    fn links(&self, path: &str, q: &str, more: bool) -> (String, String) {
        let p = self.p.unwrap_or(0);
        let link = |p: usize| {
            let q = url::form_urlencoded::byte_serialize(q.as_bytes()).collect::<String>();
            format!("{path}?q={q}&p={p}")
        };
        (
            if p > 0 { link(p - 1) } else { String::new() },
            if more { link(p + 1) } else { String::new() },
        )
    }
}

/// Bounds of the emails or domains that start with `q`.
fn prefix(q: &str) -> (String, String) {
    let q = q.to_ascii_lowercase();
    (q.clone(), format!("{q}\u{10ffff}"))
}

async fn account_rows(
    state: &AppState,
    q: &str,
    limit: i64,
    offset: i64,
) -> sqlx::Result<Vec<AccountRow>> {
    let (lo, hi) = prefix(q);
    let filter = if q.is_empty() {
        ""
    } else {
        "WHERE a.email >= ?3 AND a.email < ?4"
    };
    let rows: Vec<(String, String, String, String, String, Option<i64>, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT a.id, a.email, a.plan, a.account_type, a.created_at, a.suspended_at, (SELECT count(*) FROM sites s WHERE s.account_id = a.id) FROM accounts a {filter} ORDER BY a.rowid DESC LIMIT ?1 OFFSET ?2"
    )))
    .bind(limit)
    .bind(offset)
    .bind(lo)
    .bind(hi)
    .fetch_all(&state.db)
    .await?;
    let admins = admin_emails(&state.db).await?;
    Ok(rows
        .into_iter()
        .map(
            |(id, email, plan, kind, created, suspended, sites)| AccountRow {
                id,
                admin: admins.contains(&email),
                email,
                plan: label(&plan),
                plan_key: plan,
                kind,
                created: when(created.parse().unwrap_or_default()),
                suspended: suspended.is_some(),
                sites,
            },
        )
        .collect())
}

async fn site_rows(
    state: &AppState,
    where_sql: &str,
    binds: &[&str],
    limit: i64,
    offset: i64,
) -> sqlx::Result<Vec<SiteRow>> {
    let sql = format!(
        "SELECT s.id, s.domain, a.email, s.created_at FROM sites s JOIN accounts a ON a.id = s.account_id {where_sql} ORDER BY s.rowid DESC LIMIT {limit} OFFSET {offset}"
    );
    let mut query = sqlx::query_as::<_, (String, String, String, String)>(sqlx::AssertSqlSafe(sql));
    for b in binds {
        query = query.bind(*b);
    }
    let rows = query.fetch_all(&state.db).await?;
    let today: HashMap<String, u64> = state
        .events
        .events_today()
        .unwrap_or_default()
        .into_iter()
        .collect();
    Ok(rows
        .into_iter()
        .map(|(id, domain, owner, created)| SiteRow {
            events: today.get(&id).copied().unwrap_or(0).to_string(),
            id,
            domain,
            owner,
            created: when(created.parse().unwrap_or_default()),
        })
        .collect())
}

#[cfg(test)]
mod tests;
