use std::net::SocketAddr;
use std::time::Duration;

use askama::Template;
use axum::extract::{ConnectInfo, FromRequestParts, Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Form, Json};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use time::OffsetDateTime;
use url::Url;

use crate::api;
use crate::app::{AppState, Config};
use crate::auth::{self, Account, hash_token, random_token};
use crate::onboarding::render;

mod authorize;
mod token;
pub use authorize::*;
pub use token::*;

const CODE_TTL_SECS: i64 = 5 * 60;
const ACCESS_TTL_SECS: i64 = 3600;
const REFRESH_TTL_SECS: i64 = 30 * 24 * 3600;
pub const ACCESS_PREFIX: &str = "vo_";
const REFRESH_PREFIX: &str = "vr_";
/// The one scope: read every site of the account, like an API key.
const SCOPE: &str = "read";
pub const NEXT_COOKIE: &str = "virling_next";
const DOCS: &str = "https://docs.virling.com/reference/mcp";
const REGISTER_PER_SECOND: u32 = 3;
const TOKEN_PER_SECOND: u32 = 20;
const METADATA_MAX_BYTES: usize = 5 * 1024;
const METADATA_MAX_AGE_SECS: i64 = 86_400;

/// Registered clients that never got a code or grant are removed after a day.
const UNUSED_CLIENT_SECS: i64 = 86_400;

fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

/// OAuth sign-in needs a public https base URL at the root of its host, where clients look for the metadata.
pub fn enabled(config: &Config) -> bool {
    Url::parse(&config.base_url).is_ok_and(|u| u.scheme() == "https" && u.path() == "/")
}

/// The MCP endpoint's canonical URI on the base URL, which tokens are bound to by default.
fn resource(config: &Config) -> String {
    format!("{}/mcp", config.base_url)
}

/// Whether the request was sent to the dedicated MCP host.
pub fn on_mcp_host(config: &Config, headers: &HeaderMap) -> bool {
    let Some(mcp) = config.mcp_url.as_deref().and_then(|u| Url::parse(u).ok()) else {
        return false;
    };
    let sent = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .and_then(|h| Url::parse(&format!("https://{h}")).ok());
    sent.is_some_and(|s| s.host_str().is_some() && s.host_str() == mcp.host_str())
}

/// The MCP endpoint URI of the host a request was sent to.
fn resource_for(config: &Config, headers: &HeaderMap) -> String {
    match &config.mcp_url {
        Some(mcp) if on_mcp_host(config, headers) => format!("{mcp}/mcp"),
        _ => resource(config),
    }
}

/// The canonical resource a client asked for, when it is one this server issues tokens for.
fn asked_resource(config: &Config, asked: &str) -> Option<String> {
    let asked = asked.trim_end_matches('/');
    std::iter::once(resource(config))
        .chain(config.mcp_url.iter().map(|u| format!("{u}/mcp")))
        .find(|r| r == asked)
}

fn same_resource(config: &Config, asked: &str) -> bool {
    asked_resource(config, asked).is_some()
}

/// RFC 9728 metadata of the MCP endpoint, at the root and path-suffixed well-known URIs.
pub async fn protected_resource(State(state): State<AppState>, headers: HeaderMap) -> Json<Value> {
    Json(json!({
        "resource": resource_for(&state.config, &headers),
        "authorization_servers": [state.config.base_url],
        "scopes_supported": [SCOPE],
        "bearer_methods_supported": ["header"],
        "resource_name": "Virling",
        "resource_documentation": DOCS,
    }))
}

/// Access tokens are opaque, so the key set is empty.
pub async fn jwks() -> Json<Value> {
    Json(json!({ "keys": [] }))
}

/// RFC 8414 metadata; this server is its own authorization server.
pub async fn authorization_server(State(state): State<AppState>) -> Json<Value> {
    let base = &state.config.base_url;
    Json(json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/oauth/authorize"),
        "token_endpoint": format!("{base}/oauth/token"),
        "jwks_uri": format!("{base}/oauth/jwks"),
        "registration_endpoint": format!("{base}/oauth/register"),
        "scopes_supported": [SCOPE],
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "client_id_metadata_document_supported": true,
        "authorization_response_iss_parameter_supported": true,
        "service_documentation": DOCS,
    }))
}

/// Redirect hosts of connectors we know; any other app is shown as unverified.
const KNOWN_HOSTS: [&str; 3] = ["claude.ai", "claude.com", "chatgpt.com"];

/// Whether a redirect host belongs to a known connector or one of its subdomains.
fn known_host(host: &str) -> bool {
    KNOWN_HOSTS
        .iter()
        .any(|k| host == *k || host.ends_with(&format!(".{k}")))
}

fn loopback(u: &Url) -> bool {
    matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

/// https, or http on a loopback host for apps on the user's machine; never a fragment.
fn valid_redirect(uri: &str) -> bool {
    let Ok(u) = Url::parse(uri) else {
        return false;
    };
    uri.len() <= 2000
        && u.fragment().is_none()
        && match u.scheme() {
            "https" => u.host().is_some(),
            "http" => loopback(&u),
            _ => false,
        }
}

/// Exact match, except that a loopback redirect may use any port (RFC 8252).
fn redirect_matches(registered: &str, asked: &str) -> bool {
    if registered == asked {
        return true;
    }
    let (Ok(mut r), Ok(mut a)) = (Url::parse(registered), Url::parse(asked)) else {
        return false;
    };
    if r.scheme() != "http" || !loopback(&r) {
        return false;
    }
    let _ = (r.set_port(None), a.set_port(None));
    r == a
}

fn client_error(code: &str, description: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({ "error": code, "error_description": description })),
    )
        .into_response()
}

/// Per-IP requests per second, with the ingest limiter; a 429 when over.
fn limited(
    state: &AppState,
    route: &str,
    peer: SocketAddr,
    headers: &HeaderMap,
    limit: u32,
) -> Option<Response> {
    let trust = state.config.trust_proxy;
    let ip = crate::ingest::client_ip(
        headers,
        peer,
        trust,
        crate::ingest::via_cloudflare(peer.ip(), trust),
    );
    (!state.limiter.allow(&format!("oauth-{route}:{ip}"), limit)).then(|| {
        (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, "1")],
            Json(json!({ "error": "too_many_requests" })),
        )
            .into_response()
    })
}

/// RFC 7591 registration of a public client; it gets no secret and uses PKCE.
pub async fn register(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Some(res) = limited(&state, "register", peer, &headers, REGISTER_PER_SECOND) {
        return res;
    }
    let Ok(meta) = serde_json::from_slice::<Value>(&body) else {
        return client_error("invalid_client_metadata", "send the metadata as JSON");
    };
    let uris: Vec<String> = meta["redirect_uris"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|u| u.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    if uris.is_empty() || uris.len() > 10 || !uris.iter().all(|u| valid_redirect(u)) {
        return client_error(
            "invalid_redirect_uri",
            "redirect_uris must be https, or http on localhost",
        );
    }
    let mut name: String = meta["client_name"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .chars()
        .take(60)
        .collect();
    if name.is_empty() {
        name = host(&uris[0]);
    }
    let id = uuid::Uuid::new_v4().to_string();
    let issued = now();
    let _ = sqlx::query(
        "DELETE FROM oauth_clients WHERE created_at < ?
        AND id NOT IN (SELECT client_id FROM oauth_grants) AND id NOT IN (SELECT client_id FROM oauth_codes)",
    )
    .bind(issued - UNUSED_CLIENT_SECS)
    .execute(&state.db)
    .await;
    let saved = sqlx::query(
        "INSERT INTO oauth_clients (id, name, redirect_uris, created_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&name)
    .bind(uris.join("\n"))
    .bind(issued)
    .execute(&state.db)
    .await;
    if let Err(err) = saved {
        tracing::error!(%err, "registering an OAuth client failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    (
        StatusCode::CREATED,
        Json(json!({
            "client_id": id,
            "client_id_issued_at": issued,
            "client_name": name,
            "redirect_uris": uris,
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
            "scope": SCOPE,
        })),
    )
        .into_response()
}

/// A Client ID Metadata Document URL: https on a domain, with a path and nothing to normalize.
fn metadata_url(id: &str) -> bool {
    let Ok(u) = Url::parse(id) else {
        return false;
    };
    id.len() <= 2000
        && u.scheme() == "https"
        && u.as_str() == id
        && matches!(u.host(), Some(url::Host::Domain(_)))
        && u.path() != "/"
        && u.fragment().is_none()
        && u.username().is_empty()
        && u.password().is_none()
}

/// The name and redirect URIs of a metadata document whose client_id is `id`.
fn from_document(id: &str, doc: &Value) -> Option<(String, Vec<String>)> {
    let uris: Vec<String> = doc["redirect_uris"]
        .as_array()?
        .iter()
        .map(|u| u.as_str().map(String::from))
        .collect::<Option<_>>()?;
    let name: String = doc["client_name"]
        .as_str()?
        .trim()
        .chars()
        .take(60)
        .collect();
    (doc["client_id"] == id
        && !name.is_empty()
        && (1..=10).contains(&uris.len())
        && uris.iter().all(|u| valid_redirect(u))
        && doc
            .get("token_endpoint_auth_method")
            .is_none_or(|m| m == "none"))
    .then_some((name, uris))
}

/// Seconds to keep a fetched document, from its Cache-Control; an hour when it has none.
fn max_age(cache_control: &str) -> i64 {
    let mut age = 3600;
    for d in cache_control.to_ascii_lowercase().split(',').map(str::trim) {
        match d.strip_prefix("max-age=") {
            Some(s) => age = s.parse().unwrap_or(0),
            None if d == "no-store" || d == "no-cache" => return 0,
            None => {}
        }
    }
    age.clamp(0, METADATA_MAX_AGE_SECS)
}

/// Fetches a client's metadata document from a public host and saves it as the client's row.
async fn fetch_client(state: &AppState, id: &str) -> anyhow::Result<()> {
    let res = state
        .favicons
        .get(id)
        .header(reqwest::header::ACCEPT, "application/json")
        .timeout(Duration::from_secs(3))
        .send()
        .await?;
    anyhow::ensure!(
        res.status() == StatusCode::OK && res.url().as_str() == id,
        "not served at its own URL"
    );
    let age = max_age(
        res.headers()
            .get(reqwest::header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default(),
    );
    let doc: Value = serde_json::from_slice(&crate::favicon::body(res, METADATA_MAX_BYTES).await?)?;
    let (name, uris) = from_document(id, &doc).ok_or(anyhow::anyhow!("invalid metadata"))?;
    sqlx::query(
        "INSERT INTO oauth_clients (id, name, redirect_uris, created_at, refresh_at) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, redirect_uris = excluded.redirect_uris, refresh_at = excluded.refresh_at",
    )
    .bind(id)
    .bind(name)
    .bind(uris.join("\n"))
    .bind(now())
    .bind(now() + age)
    .execute(&state.db)
    .await?;
    Ok(())
}

fn host(uri: &str) -> String {
    Url::parse(uri)
        .ok()
        .and_then(|u| u.host_str().map(String::from))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
