//! The token endpoint, bearer tokens for MCP, and grants.

use super::*;

/// Unpadded base64url, as PKCE uses.
pub(super) fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// RFC 7636 S256: the challenge is base64url(sha256(verifier)).
pub(super) fn pkce_ok(verifier: &str, challenge: &str) -> bool {
    (43..=128).contains(&verifier.len())
        && verifier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
        && base64url(&Sha256::digest(verifier.as_bytes())) == challenge
}

#[derive(Deserialize)]
pub struct TokenParams {
    grant_type: Option<String>,
    code: Option<String>,
    redirect_uri: Option<String>,
    client_id: Option<String>,
    code_verifier: Option<String>,
    refresh_token: Option<String>,
    resource: Option<String>,
}

fn token_error(code: &'static str) -> Response {
    let status = match code {
        "invalid_client" => StatusCode::UNAUTHORIZED,
        "server_error" => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::BAD_REQUEST,
    };
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "error": code })),
    )
        .into_response()
}

fn new_tokens() -> (String, String) {
    (
        format!("{ACCESS_PREFIX}{}", random_token()),
        format!("{REFRESH_PREFIX}{}", random_token()),
    )
}

/// Code exchange and refresh; refresh tokens rotate, and reusing an old one revokes the grant.
pub async fn token(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(p): Form<TokenParams>,
) -> Response {
    if let Some(res) = limited(&state, "token", peer, &headers, TOKEN_PER_SECOND) {
        return res;
    }
    if !p
        .resource
        .as_deref()
        .is_none_or(|r| same_resource(&state.config, r))
    {
        return token_error("invalid_target");
    }
    let client = p.client_id.as_deref().unwrap_or_default();
    let issued = match p.grant_type.as_deref() {
        Some("authorization_code") => exchange(&state.db, client, &p).await,
        Some("refresh_token") => refresh(&state.db, client, &p).await,
        _ => Err("unsupported_grant_type"),
    };
    match issued {
        Ok((access, refresh)) => (
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({
                "access_token": access,
                "token_type": "Bearer",
                "expires_in": ACCESS_TTL_SECS,
                "refresh_token": refresh,
                "scope": SCOPE,
            })),
        )
            .into_response(),
        Err(code) => token_error(code),
    }
}

type Issued = Result<(String, String), &'static str>;

async fn exchange(db: &SqlitePool, client: &str, p: &TokenParams) -> Issued {
    let row: Option<(String, String, String, String, String)> = sqlx::query_as(
        "DELETE FROM oauth_codes WHERE code_hash = ? AND expires_at > ? RETURNING client_id, account_id, redirect_uri, challenge, resource",
    )
    .bind(hash_token(p.code.as_deref().unwrap_or_default()))
    .bind(now())
    .fetch_optional(db)
    .await
    .map_err(|_| "server_error")?;
    let Some((code_client, account, redirect, challenge, resource)) = row else {
        return Err("invalid_grant");
    };
    if code_client != client
        || p.resource
            .as_deref()
            .is_some_and(|r| r.trim_end_matches('/') != resource)
        || p.redirect_uri.as_ref().is_some_and(|r| *r != redirect)
        || !pkce_ok(p.code_verifier.as_deref().unwrap_or_default(), &challenge)
    {
        return Err("invalid_grant");
    }
    let (access, refresh) = new_tokens();
    sqlx::query(
        "INSERT INTO oauth_grants (id, account_id, client_id, resource, access_hash, access_expires_at, refresh_hash, refresh_expires_at, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(&account)
    .bind(client)
    .bind(&resource)
    .bind(hash_token(&access))
    .bind(now() + ACCESS_TTL_SECS)
    .bind(hash_token(&refresh))
    .bind(now() + REFRESH_TTL_SECS)
    .bind(now())
    .execute(db)
    .await
    .map_err(|_| "server_error")?;
    Ok((access, refresh))
}

async fn refresh(db: &SqlitePool, client: &str, p: &TokenParams) -> Issued {
    let old = hash_token(p.refresh_token.as_deref().unwrap_or_default());
    let (access, refresh) = new_tokens();
    let rotated: Option<String> = sqlx::query_scalar(
        "UPDATE oauth_grants SET access_hash = ?, access_expires_at = ?, refresh_hash = ?, refresh_expires_at = ?, old_refresh_hash = refresh_hash
         WHERE refresh_hash = ? AND client_id = ? AND revoked_at IS NULL AND refresh_expires_at > ? RETURNING id",
    )
    .bind(hash_token(&access))
    .bind(now() + ACCESS_TTL_SECS)
    .bind(hash_token(&refresh))
    .bind(now() + REFRESH_TTL_SECS)
    .bind(&old)
    .bind(client)
    .bind(now())
    .fetch_optional(db)
    .await
    .map_err(|_| "server_error")?;
    if rotated.is_none() {
        let _ = sqlx::query(
            "UPDATE oauth_grants SET revoked_at = ? WHERE old_refresh_hash = ? AND revoked_at IS NULL",
        )
        .bind(now())
        .bind(&old)
        .execute(db)
        .await;
        return Err("invalid_grant");
    }
    Ok((access, refresh))
}

/// The account of a live access token issued for this server's MCP endpoint.
async fn token_account(state: &AppState, headers: &HeaderMap, token: &str) -> Option<String> {
    let row: Option<(String, String, String, Option<i64>)> = sqlx::query_as(
        "SELECT g.id, g.account_id, g.resource, g.last_used_at FROM oauth_grants g JOIN accounts a ON a.id = g.account_id WHERE g.access_hash = ? AND g.access_expires_at > ? AND g.revoked_at IS NULL AND a.suspended_at IS NULL",
    )
    .bind(hash_token(token))
    .bind(now())
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    let (id, account, aud, used) = row?;
    if aud != resource_for(&state.config, headers) && aud != resource(&state.config) {
        return None;
    }
    if used.is_none_or(|t| t < now() - 60) {
        let _ = sqlx::query("UPDATE oauth_grants SET last_used_at = ? WHERE id = ?")
            .bind(now())
            .bind(&id)
            .execute(&state.db)
            .await;
    }
    Some(account)
}

/// The account behind an MCP request's API key or OAuth access token.
pub struct McpAccount {
    pub id: String,
}

impl FromRequestParts<AppState> for McpAccount {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = api::bearer(parts);
        let id = match token {
            Some(t) if t.starts_with(ACCESS_PREFIX) => {
                token_account(state, &parts.headers, t).await
            }
            Some(t) => api::key_account(&state.db, t).await,
            None => None,
        };
        id.map(|id| McpAccount { id })
            .ok_or_else(|| challenge(&state.config, &parts.headers, token.is_some()))
    }
}

/// 401 that points clients at the resource metadata, so they can start OAuth sign-in.
fn challenge(config: &Config, headers: &HeaderMap, sent_token: bool) -> Response {
    let mut value = "Bearer".to_string();
    if enabled(config) {
        let origin = match &config.mcp_url {
            Some(mcp) if on_mcp_host(config, headers) => mcp,
            _ => &config.base_url,
        };
        value = format!(
            r#"Bearer resource_metadata="{origin}/.well-known/oauth-protected-resource/mcp", scope="{SCOPE}""#
        );
        if sent_token {
            value.push_str(r#", error="invalid_token""#);
        }
    }
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, value)],
        Json(json!({ "error": "missing or invalid API key or token; send Authorization: Bearer <key>" })),
    )
        .into_response()
}

#[derive(Debug, sqlx::FromRow)]
pub struct GrantRow {
    pub id: String,
    pub name: String,
    pub redirect_uris: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

impl GrantRow {
    /// Where the app sends users back to, such as claude.ai.
    pub fn host(&self) -> String {
        host(self.redirect_uris.lines().next().unwrap_or_default())
    }
}

/// Apps the account allowed that can still refresh their access.
pub async fn list_grants(db: &SqlitePool, account_id: &str) -> sqlx::Result<Vec<GrantRow>> {
    sqlx::query_as(
        "SELECT g.id, c.name, c.redirect_uris, g.created_at, g.last_used_at FROM oauth_grants g
         JOIN oauth_clients c ON c.id = g.client_id
         WHERE g.account_id = ? AND g.revoked_at IS NULL AND g.refresh_expires_at > ? ORDER BY g.created_at, g.id",
    )
    .bind(account_id)
    .bind(now())
    .fetch_all(db)
    .await
}

pub async fn revoke_grant(db: &SqlitePool, account_id: &str, id: &str) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE oauth_grants SET revoked_at = ? WHERE id = ? AND account_id = ? AND revoked_at IS NULL",
    )
    .bind(now())
    .bind(id)
    .bind(account_id)
    .execute(db)
    .await?;
    Ok(())
}
