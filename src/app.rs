use std::sync::Arc;

use askama::Template;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use sqlx::SqlitePool;
use time::OffsetDateTime;

use crate::crypto::Vault;
use crate::events::EventStore;
use crate::fx::Rates;
use crate::ingest::{self, DailySalt, RateLimiter, Sessions};
use crate::mail::Mailer;
use crate::sites::SiteCache;
use crate::{
    api, auth, crawlers, dashboard, flags, links, mcp, oauth, onboarding, retention_page, settings,
    visitor_pages, waitlist,
};

mod routes;

pub use routes::router;

#[derive(Debug, Clone)]
pub struct Config {
    /// Serve the hosted product's marketing pages at / and /agency.
    pub marketing: bool,
    /// Serve sign-in and the app. Off during the validation phase.
    pub app: bool,
    /// Read the client IP from X-Forwarded-For (behind a reverse proxy).
    pub trust_proxy: bool,
    pub events_per_second: u32,
    /// Public URL of this server, used in emails and script snippets, without a trailing slash.
    pub base_url: String,
    /// Optional separate https origin that serves only the MCP endpoint, without a trailing slash.
    pub mcp_url: Option<String>,
    /// Sender for waitlist emails; replies go to this address.
    pub waitlist_from: String,
    /// The hosted service, where Agency teams can buy seats past the 3 included.
    pub hosted: bool,
    /// Assistant keys every site's AI answers use; a site may add its own only when self-hosted.
    pub ai_keys: crate::answers::ServerKeys,
    /// Monthly USD after which AI answer runs pause, server-wide.
    pub ai_budget_usd: Option<f64>,
    /// Cloudflare Turnstile on the sign-in form, off unless both keys are set; the free AI checker refuses to run without it.
    pub turnstile: Option<Turnstile>,
    /// Dodo billing for the hosted plans; None on self-hosted servers.
    pub billing: Option<crate::billing::Dodo>,
    /// AppSumo lifetime licenses; None unless hosted with the AppSumo keys set.
    pub appsumo: Option<crate::appsumo::AppSumo>,
    /// Site whose script the sign-in page loads, so visits that start on the app are tracked too.
    pub self_track_site: Option<String>,
}

#[derive(Clone)]
pub struct Turnstile {
    pub site_key: String,
    pub secret: String,
    pub verify_url: String,
}

impl std::fmt::Debug for Turnstile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Turnstile")
            .field("site_key", &self.site_key)
            .finish_non_exhaustive()
    }
}

/// Runs `round` every `interval` forever; a failed round is logged as `what` and the next one still runs.
pub async fn every<T, F, Fut>(state: AppState, interval: std::time::Duration, what: &str, round: F)
where
    F: Fn(AppState) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<T>>,
{
    loop {
        if let Err(err) = round(state.clone()).await {
            tracing::error!(%err, "{what} failed");
        }
        tokio::time::sleep(interval).await;
    }
}

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db: SqlitePool,
    pub events: Arc<dyn EventStore>,
    pub sites: Arc<SiteCache>,
    pub sessions: Arc<Sessions>,
    pub salt: Arc<DailySalt>,
    pub limiter: Arc<RateLimiter>,
    pub mailer: Arc<Mailer>,
    pub vault: Arc<Vault>,
    pub http: reqwest::Client,
    /// Fetches site favicons from public hosts only.
    pub favicons: reqwest::Client,
    /// Reaches the store URLs users enter, on public hosts only.
    pub stores: reqwest::Client,
    pub rates: Arc<Rates>,
    pub presence: Arc<crate::live::Presence>,
    pub pins: Arc<crate::live::Pins>,
    pub admin: Arc<crate::admin::Settings>,
    pub metrics: Arc<crate::metrics::Metrics>,
    /// Event writes allowed in flight; past it ingest answers 503 at once.
    pub writes: Arc<tokio::sync::Semaphore>,
}

impl AppState {
    pub fn new(
        config: Config,
        db: SqlitePool,
        events: Arc<dyn EventStore>,
        mailer: Mailer,
        vault: Vault,
    ) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("virling/", env!("CARGO_PKG_VERSION")))
            .timeout(std::time::Duration::from_secs(30))
            .build()
            // Fails only when the TLS backend cannot start, which no request could survive.
            .expect("http client");
        Self {
            vault: Arc::new(vault),
            rates: Arc::new(Rates::new(http.clone())),
            http,
            favicons: crate::favicon::client(),
            stores: crate::favicon::public_client(std::time::Duration::from_secs(30)),
            config: Arc::new(config),
            db,
            events,
            sites: Arc::default(),
            sessions: Arc::default(),
            salt: Arc::default(),
            limiter: Arc::default(),
            mailer: Arc::new(mailer),
            presence: Arc::default(),
            pins: Arc::default(),
            admin: Arc::default(),
            metrics: Arc::default(),
            writes: Arc::new(tokio::sync::Semaphore::new(crate::ingest::WRITES)),
        }
    }
}

#[derive(Template)]
#[template(path = "error.html")]
struct ErrorPage {
    title: &'static str,
    message: &'static str,
}

/// Gives a browser a readable page for a bare 404 or 5xx; API and JSON responses keep their own bodies.
async fn error_page(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let html = req
        .headers()
        .get(axum::http::header::ACCEPT)
        .and_then(|a| a.to_str().ok())
        .is_some_and(|a| a.contains("text/html"));
    let res = next.run(req).await;
    let status = res.status();
    if !html
        || res.headers().contains_key(axum::http::header::CONTENT_TYPE)
        || !(status == StatusCode::NOT_FOUND || status.is_server_error())
    {
        return res;
    }
    let (title, message) = if status == StatusCode::NOT_FOUND {
        ("Page not found", "This page does not exist or has moved.")
    } else {
        (
            "Something went wrong",
            "We could not load this page. Try again in a minute.",
        )
    };
    let page = ErrorPage { title, message }.render().unwrap_or_default();
    (status, Html(page)).into_response()
}

/// The app and its sign-in page are not for search results; only the marketing pages are.
async fn keep_out_of_search(
    State(state): State<AppState>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let mut res = next.run(req).await;
    if !state.config.marketing {
        res.headers_mut()
            .entry("x-robots-tag")
            .or_insert(axum::http::HeaderValue::from_static("noindex"));
    }
    res
}

/// Stops other sites from framing pages (the public share pages stay embeddable) and pins HTTPS.
async fn security_headers(
    State(state): State<AppState>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let share = req.uri().path().starts_with("/share/");
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    if !share {
        headers
            .entry(axum::http::header::CONTENT_SECURITY_POLICY)
            .or_insert(axum::http::HeaderValue::from_static(
                "frame-ancestors 'none'; object-src 'none'; base-uri 'self'",
            ));
    }
    headers
        .entry(axum::http::header::X_CONTENT_TYPE_OPTIONS)
        .or_insert(axum::http::HeaderValue::from_static("nosniff"));
    headers
        .entry(axum::http::header::REFERRER_POLICY)
        .or_insert(axum::http::HeaderValue::from_static(
            "strict-origin-when-cross-origin",
        ));
    if state.config.base_url.starts_with("https://") {
        headers
            .entry(axum::http::header::STRICT_TRANSPORT_SECURITY)
            .or_insert(axum::http::HeaderValue::from_static("max-age=31536000"));
    }
    res
}

/// On the MCP host only the MCP endpoint and its metadata answer; everything else is a bare 404.
async fn mcp_host_only(
    State(state): State<AppState>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if oauth::on_mcp_host(&state.config, req.headers()) {
        let path = req.uri().path();
        let allowed = matches!(
            path,
            "/mcp"
                | "/.well-known/oauth-protected-resource"
                | "/.well-known/oauth-protected-resource/mcp"
        );
        if !allowed {
            return StatusCode::NOT_FOUND.into_response();
        }
    }
    next.run(req).await
}

/// Marks a signed-in user's pages with their Light or Dark choice, so they render in it without a flash.
/// A support session is read only and shows a banner.
async fn theme(
    State(state): State<AppState>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let token = auth::cookie(req.headers(), auth::SESSION_COOKIE);
    if let Some(token) = token.as_ref().filter(|_| {
        !matches!(
            *req.method(),
            axum::http::Method::GET | axum::http::Method::HEAD
        ) && req.uri().path() != "/admin/stop"
    }) {
        let support: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM sessions WHERE token_hash = ? AND impersonator IS NOT NULL",
        )
        .bind(auth::hash_token(token))
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
        if support.is_some() {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    let res = next.run(req).await;
    let html = res
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|v| v.as_bytes().starts_with(b"text/html"));
    let Some(token) = token.filter(|_| html) else {
        return res;
    };
    let row: Option<(String, Option<String>, i64, String)> = sqlx::query_as(
        "SELECT a.theme, s.impersonator, s.expires_at, a.email FROM sessions s JOIN accounts a ON a.id = s.account_id WHERE s.token_hash = ?",
    )
    .bind(auth::hash_token(&token))
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    let Some((theme, by, expires, email)) = row else {
        return res;
    };
    let themed = theme == "light" || theme == "dark";
    if !themed && by.is_none() {
        return res;
    }
    let (mut parts, body) = res.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, usize::MAX).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let mut page = String::from_utf8_lossy(&bytes).into_owned();
    if themed {
        page = page.replacen(
            r#"<html lang="en""#,
            &format!(r#"<html lang="en" data-theme="{theme}""#),
            1,
        );
    }
    if let Some(by) = by
        && let Some(at) = page
            .find("<body")
            .and_then(|i| page[i..].find('>').map(|j| i + j + 1))
    {
        let minutes = ((expires - OffsetDateTime::now_utc().unix_timestamp()) / 60).max(0);
        let banner = crate::admin::Banner {
            email: &email,
            by: &by,
            minutes,
        }
        .render()
        .unwrap_or_default();
        page.insert_str(at, &banner);
    }
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, axum::body::Body::from(page))
}

async fn tracker(State(state): State<AppState>, headers: HeaderMap) -> Response {
    crawlers::script_fetch(&state, &headers);
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (
                header::CACHE_CONTROL,
                "public, max-age=3600, stale-while-revalidate=86400, stale-if-error=86400",
            ),
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
        ],
        include_str!("../assets/v.js"),
    )
        .into_response()
}

const ART: [(&str, &[u8]); 4] = [
    (
        "02-empty-waiting.jpg",
        include_bytes!("../assets/art/02-empty-waiting.jpg"),
    ),
    (
        "03-empty-payments.jpg",
        include_bytes!("../assets/art/03-empty-payments.jpg"),
    ),
    (
        "04-empty-goals.jpg",
        include_bytes!("../assets/art/04-empty-goals.jpg"),
    ),
    ("og-share.jpg", include_bytes!("../assets/art/og-share.jpg")),
];

const FONTS: &[(&str, &[u8])] = &[
    (
        "schibsted-grotesk.woff2",
        include_bytes!("../assets/fonts/schibsted-grotesk.woff2"),
    ),
    (
        "geist-mono.woff2",
        include_bytes!("../assets/fonts/geist-mono.woff2"),
    ),
    (
        "caveat.woff2",
        include_bytes!("../assets/fonts/caveat.woff2"),
    ),
    (
        "funnel-display-500.woff2",
        include_bytes!("../assets/fonts/funnel-display-500.woff2"),
    ),
    (
        "funnel-sans.woff2",
        include_bytes!("../assets/fonts/funnel-sans.woff2"),
    ),
];

const DIAGRAMS: &[(&str, &str)] = &[
    ("journey-d.svg", include_str!("../assets/dia/journey-d.svg")),
    ("journey-m.svg", include_str!("../assets/dia/journey-m.svg")),
    (
        "channels-d.svg",
        include_str!("../assets/dia/channels-d.svg"),
    ),
    (
        "channels-m.svg",
        include_str!("../assets/dia/channels-m.svg"),
    ),
];

async fn diagram(Path(file): Path<String>) -> Response {
    match DIAGRAMS.iter().find(|(name, _)| *name == file) {
        Some((_, svg)) => (
            [
                (header::CONTENT_TYPE, "image/svg+xml"),
                (header::CACHE_CONTROL, "public, max-age=604800"),
            ],
            *svg,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn font(Path(file): Path<String>) -> Response {
    match FONTS.iter().find(|(name, _)| *name == file) {
        Some((_, bytes)) => (
            [
                (header::CONTENT_TYPE, "font/woff2"),
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            ],
            *bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn art(Path(file): Path<String>) -> Response {
    match ART.iter().find(|(name, _)| *name == file) {
        Some((_, bytes)) => (
            [
                (header::CONTENT_TYPE, "image/jpeg"),
                (header::CACHE_CONTROL, "public, max-age=86400"),
            ],
            *bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn ua_icon(Path(file): Path<String>) -> Response {
    let name = file.strip_suffix(".svg").unwrap_or_default();
    match crate::icons::file(name) {
        Some(svg) => (
            [
                (header::CONTENT_TYPE, "image/svg+xml"),
                (header::CACHE_CONTROL, "public, max-age=86400"),
            ],
            svg,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn flag(Path(file): Path<String>) -> Response {
    let code = file.strip_suffix(".svg").unwrap_or_default();
    match flags::lookup(&code.to_ascii_uppercase()) {
        Some((_, svg)) => (
            [
                (header::CONTENT_TYPE, "image/svg+xml"),
                (header::CACHE_CONTROL, "public, max-age=86400"),
            ],
            svg,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn asset(content_type: &'static str, body: &'static str) -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        body,
    )
        .into_response()
}
