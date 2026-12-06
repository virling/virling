//! The authorize endpoint and its consent page.

use super::*;

#[derive(Deserialize, Default)]
pub struct AuthorizeParams {
    response_type: Option<String>,
    client_id: Option<String>,
    redirect_uri: Option<String>,
    code_challenge: Option<String>,
    code_challenge_method: Option<String>,
    state: Option<String>,
    scope: Option<String>,
    resource: Option<String>,
    decision: Option<String>,
}

impl AuthorizeParams {
    /// The request's parameters, carried through the consent form.
    fn fields(&self) -> Vec<(&'static str, String)> {
        [
            ("response_type", &self.response_type),
            ("client_id", &self.client_id),
            ("redirect_uri", &self.redirect_uri),
            ("code_challenge", &self.code_challenge),
            ("code_challenge_method", &self.code_challenge_method),
            ("state", &self.state),
            ("scope", &self.scope),
            ("resource", &self.resource),
        ]
        .into_iter()
        .filter_map(|(k, v)| v.clone().map(|v| (k, v)))
        .collect()
    }
}

#[derive(Template)]
#[template(path = "consent.html")]
struct ConsentPage {
    /// ask, member or invalid
    view: &'static str,
    client: String,
    host: String,
    /// The redirect host is a known connector.
    known: bool,
    /// The redirect goes to an app on the user's own machine.
    local: bool,
    email: String,
    message: &'static str,
    fields: Vec<(&'static str, String)>,
}

fn invalid(message: &'static str) -> Response {
    let mut res = render(ConsentPage {
        view: "invalid",
        client: String::new(),
        host: String::new(),
        known: false,
        local: false,
        email: String::new(),
        message,
        fields: Vec::new(),
    });
    *res.status_mut() = StatusCode::BAD_REQUEST;
    res
}

/// Back to the app's redirect URI with `pairs`, the state and the issuer (RFC 9207).
fn back(config: &Config, redirect: &str, p: &AuthorizeParams, pairs: &[(&str, &str)]) -> Response {
    let mut url = Url::parse(redirect).expect("redirect URIs are checked at registration");
    {
        let mut q = url.query_pairs_mut();
        for (k, v) in pairs {
            q.append_pair(k, v);
        }
        if let Some(s) = &p.state {
            q.append_pair("state", s);
        }
        q.append_pair("iss", &config.base_url);
    }
    Redirect::to(url.as_str()).into_response()
}

pub(super) fn valid_challenge(c: &str) -> bool {
    c.len() == 43
        && c.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The client's name and redirect URI; an error page when either is wrong, else an error sent back to the app.
async fn check(state: &AppState, p: &AuthorizeParams) -> Result<(String, String), Box<Response>> {
    let id = p.client_id.as_deref().unwrap_or_default();
    if metadata_url(id) {
        let refresh_at: Option<Option<i64>> =
            sqlx::query_scalar("SELECT refresh_at FROM oauth_clients WHERE id = ?")
                .bind(id)
                .fetch_optional(&state.db)
                .await
                .map_err(|_| Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()))?;
        if !refresh_at.flatten().is_some_and(|t| t > now()) {
            let fetched = match state
                .limiter
                .allow(&format!("oauth-metadata:{}", host(id)), REGISTER_PER_SECOND)
            {
                true => fetch_client(state, id).await,
                false => Err(anyhow::anyhow!("too many fetches")),
            };
            if let Err(err) = fetched {
                tracing::info!(%err, client = id, "reading client metadata failed");
                return Err(Box::new(invalid(
                    "Virling could not read this app's client metadata.",
                )));
            }
        }
    }
    let client: Option<(String, String)> =
        sqlx::query_as("SELECT name, redirect_uris FROM oauth_clients WHERE id = ?")
            .bind(id)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()))?;
    let Some((name, uris)) = client else {
        return Err(Box::new(invalid(
            "This app is not registered with Virling.",
        )));
    };
    let redirect = match &p.redirect_uri {
        Some(r) => uris
            .lines()
            .any(|u| redirect_matches(u, r))
            .then(|| r.clone()),
        None => match uris.lines().collect::<Vec<_>>()[..] {
            [one] => Some(one.to_string()),
            _ => None,
        },
    };
    let Some(redirect) = redirect else {
        return Err(Box::new(invalid(
            "The return address does not match the app.",
        )));
    };
    let error = |code| {
        Err(Box::new(back(
            &state.config,
            &redirect,
            p,
            &[("error", code)],
        )))
    };
    if p.response_type.as_deref() != Some("code") {
        return error("unsupported_response_type");
    }
    if p.code_challenge_method.as_deref() != Some("S256")
        || !p.code_challenge.as_deref().is_some_and(valid_challenge)
    {
        return error("invalid_request");
    }
    if !p
        .resource
        .as_deref()
        .is_none_or(|r| same_resource(&state.config, r))
    {
        return error("invalid_target");
    }
    Ok((name, redirect))
}

/// Sends a visitor who is not signed in to the login, and back here after it.
fn to_login(uri: &Uri) -> Response {
    let next: String = uri
        .to_string()
        .bytes()
        .map(|b| format!("{b:02x}"))
        .collect();
    let cookie =
        format!("{NEXT_COOKIE}={next}; Path=/; HttpOnly; SameSite=Lax; Max-Age=3600; Secure");
    ([(header::SET_COOKIE, cookie)], Redirect::to("/login")).into_response()
}

/// After sign-in, returns to the consent page that sent the user to log in.
pub fn resume(headers: &HeaderMap, mut res: Response) -> Response {
    let Some(next) = auth::cookie(headers, NEXT_COOKIE) else {
        return res;
    };
    let bytes: Option<Vec<u8>> = (0..next.len())
        .step_by(2)
        .map(|i| {
            next.get(i..i + 2)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        })
        .collect();
    if let Some(location) = bytes
        .and_then(|b| String::from_utf8(b).ok())
        .filter(|n| n.starts_with("/oauth/authorize?") || n == crate::appsumo::PATH)
        .and_then(|n| HeaderValue::from_str(&n).ok())
    {
        res.headers_mut().insert(header::LOCATION, location);
    }
    res.headers_mut().append(
        header::SET_COOKIE,
        HeaderValue::from_static("virling_next=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0"),
    );
    res
}

/// The consent page for a signed-in owner.
pub async fn authorize(
    State(state): State<AppState>,
    account: Result<Account, Redirect>,
    uri: Uri,
    Query(p): Query<AuthorizeParams>,
) -> Response {
    let (client, redirect) = match check(&state, &p).await {
        Ok(c) => c,
        Err(res) => return *res,
    };
    let Ok(account) = account else {
        return to_login(&uri);
    };
    let email: String = sqlx::query_scalar("SELECT email FROM accounts WHERE id = ?")
        .bind(&account.user)
        .fetch_one(&state.db)
        .await
        .unwrap_or_default();
    render(ConsentPage {
        view: if account.owner { "ask" } else { "member" },
        client,
        known: known_host(&host(&redirect)),
        local: Url::parse(&redirect).is_ok_and(|u| loopback(&u)),
        host: host(&redirect),
        email,
        message: "",
        fields: p.fields(),
    })
}

/// Allow or Cancel on the consent page.
pub async fn consent(
    State(state): State<AppState>,
    account: Result<Account, Redirect>,
    Form(p): Form<AuthorizeParams>,
) -> Response {
    let (_, redirect) = match check(&state, &p).await {
        Ok(c) => c,
        Err(res) => return *res,
    };
    let account = match account {
        Ok(a) if a.owner && p.decision.as_deref() == Some("allow") => a,
        Ok(_) => return back(&state.config, &redirect, &p, &[("error", "access_denied")]),
        Err(r) => return r.into_response(),
    };
    let code = random_token();
    let _ = sqlx::query("DELETE FROM oauth_codes WHERE expires_at < ?")
        .bind(now())
        .execute(&state.db)
        .await;
    let saved = sqlx::query(
        "INSERT INTO oauth_codes (code_hash, client_id, account_id, redirect_uri, challenge, resource, expires_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(hash_token(&code))
    .bind(p.client_id.as_deref().unwrap_or_default())
    .bind(&account.id)
    .bind(&redirect)
    .bind(p.code_challenge.as_deref().unwrap_or_default())
    .bind(
        p.resource
            .as_deref()
            .and_then(|r| asked_resource(&state.config, r))
            .unwrap_or_else(|| resource(&state.config)),
    )
    .bind(now() + CODE_TTL_SECS)
    .execute(&state.db)
    .await;
    if let Err(err) = saved {
        tracing::error!(%err, "storing an OAuth code failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    back(&state.config, &redirect, &p, &[("code", &code)])
}
