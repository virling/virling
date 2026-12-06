//! Admin actions: plans, suspensions, support sessions, deletions and invites.

use super::*;

#[derive(Deserialize)]
pub struct Act {
    csrf: String,
    #[serde(default)]
    value: String,
}

async fn target(state: &AppState, id: &str) -> Option<(String, bool)> {
    let email: Option<String> = sqlx::query_scalar("SELECT email FROM accounts WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
    let email = email?;
    let admin = is_admin(&state.db, &email).await;
    Some((email, admin))
}

pub async fn set_plan(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<String>,
    Form(f): Form<Act>,
) -> Response {
    if !admin.checks(&f.csrf) || !PLANS.iter().any(|(k, _)| *k == f.value) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some((email, _)) = target(&state, &id).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let done = async {
        let mut tx = state.db.begin().await?;
        sqlx::query("UPDATE accounts SET plan = ? WHERE id = ?")
            .bind(&f.value)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        log(&mut tx, &admin.email, "plan", &email, &f.value).await?;
        tx.commit().await
    }
    .await;
    match done {
        Ok(()) => back(&format!("/admin/accounts/{id}"), "plan"),
        Err(err) => unavailable(err, "changing the plan"),
    }
}

/// Suspends the account with value "on", or lifts it with "off".
pub async fn suspend(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<String>,
    Form(f): Form<Act>,
) -> Response {
    if !admin.checks(&f.csrf) || !matches!(f.value.as_str(), "on" | "off") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some((email, protected)) = target(&state, &id).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let path = format!("/admin/accounts/{id}");
    let on = f.value == "on";
    if on && protected {
        return back(&path, "admin");
    }
    let done = async {
        let mut tx = state.db.begin().await?;
        sqlx::query("UPDATE accounts SET suspended_at = ? WHERE id = ?")
            .bind(on.then(now))
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        if on {
            sqlx::query("DELETE FROM sessions WHERE account_id = ?")
                .bind(&id)
                .execute(&mut *tx)
                .await?;
        }
        log(
            &mut tx,
            &admin.email,
            if on { "suspend" } else { "unsuspend" },
            &email,
            "",
        )
        .await?;
        tx.commit().await
    }
    .await;
    match done {
        Ok(()) => back(&path, if on { "suspended" } else { "unsuspended" }),
        Err(err) => unavailable(err, "suspending the account"),
    }
}

/// Starts a read-only support session as the account, never for an admin.
pub async fn sign_in_as(
    State(state): State<AppState>,
    admin: Admin,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(f): Form<Act>,
) -> Response {
    if !admin.checks(&f.csrf) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some((email, protected)) = target(&state, &id).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let path = format!("/admin/accounts/{id}");
    if protected {
        return back(&path, "admin");
    }
    let session = random_token();
    let done = async {
        let mut tx = state.db.begin().await?;
        let active = sqlx::query(
            "INSERT INTO sessions (token_hash, account_id, created_at, expires_at, impersonator) SELECT ?, id, ?, ?, ? FROM accounts WHERE id = ? AND suspended_at IS NULL",
        )
        .bind(hash_token(&session))
        .bind(now())
        .bind(now() + SUPPORT_TTL_SECS)
        .bind(&admin.email)
        .bind(&id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if active == 0 {
            return Ok(false);
        }
        log(&mut tx, &admin.email, "sign_in_as", &email, "30 minutes, read only").await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(true)
    }
    .await;
    match done {
        Ok(true) => {}
        Ok(false) => return back(&path, "inactive"),
        Err(err) => return unavailable(err, "starting a support session"),
    }
    let secure = if state.config.base_url.starts_with("https://") {
        "; Secure"
    } else {
        ""
    };
    let set = |name: &str, value: &str| {
        HeaderValue::from_str(&format!(
            "{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={SUPPORT_TTL_SECS}{secure}"
        ))
        .expect("ascii cookie")
    };
    let mut res = Redirect::to("/app").into_response();
    let h = res.headers_mut();
    h.append(header::SET_COOKIE, set(SESSION_COOKIE, &session));
    if let Some(own) = cookie(&headers, SESSION_COOKIE) {
        h.append(header::SET_COOKIE, set(RETURN_COOKIE, &own));
    }
    res
}

/// Ends a support session and returns to the operator's own sign-in.
pub async fn stop(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ended: Option<(String, String)> = match cookie(&headers, SESSION_COOKIE) {
        Some(token) => sqlx::query_as(
            "DELETE FROM sessions WHERE token_hash = ? AND impersonator IS NOT NULL RETURNING impersonator, (SELECT email FROM accounts WHERE id = account_id)",
        )
        .bind(hash_token(&token))
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten(),
        None => None,
    };
    let Some((by, email)) = ended else {
        return Redirect::to("/app").into_response();
    };
    if let Ok(mut conn) = state.db.acquire().await {
        let _ = log(&mut conn, &by, "sign_in_as_end", &email, "").await;
    }
    let own = cookie(&headers, RETURN_COOKIE)
        .filter(|t| t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit()));
    let secure = if state.config.base_url.starts_with("https://") {
        "; Secure"
    } else {
        ""
    };
    let mut res = Redirect::to("/admin").into_response();
    let h = res.headers_mut();
    let value = |name: &str, v: &str, age: i64| {
        HeaderValue::from_str(&format!(
            "{name}={v}; Path=/; HttpOnly; SameSite=Lax; Max-Age={age}{secure}"
        ))
        .expect("ascii cookie")
    };
    match own {
        Some(t) => h.append(
            header::SET_COOKIE,
            value(SESSION_COOKIE, &t, 30 * 24 * 3600),
        ),
        None => h.append(header::SET_COOKIE, value(SESSION_COOKIE, "", 0)),
    };
    h.append(header::SET_COOKIE, value(RETURN_COOKIE, "", 0));
    res
}

#[derive(Deserialize)]
pub struct Typed {
    csrf: String,
    #[serde(default)]
    confirm: String,
}

async fn purge(state: &AppState, sites: &[(String, String)]) -> bool {
    let mut clean = true;
    for (id, domain) in sites {
        state.sites.invalidate(domain);
        if let Err(err) = state.events.purge_site(id) {
            tracing::error!(%err, site_id = id, "purging site events failed");
            clean = false;
        }
    }
    clean
}

pub async fn delete_site(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<String>,
    Form(f): Form<Typed>,
) -> Response {
    if !admin.checks(&f.csrf) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let site: sqlx::Result<Option<(String, String)>> =
        sqlx::query_as("SELECT domain, account_id FROM sites WHERE id = ?")
            .bind(&id)
            .fetch_optional(&state.db)
            .await;
    let Ok(Some((domain, owner))) = site else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let path = format!("/admin/accounts/{owner}");
    if !equal(&f.confirm.trim().to_ascii_lowercase(), &domain) {
        return back(&path, "nomatch");
    }
    let done = async {
        let mut tx = state.db.begin().await?;
        log(&mut tx, &admin.email, "delete_site", &domain, "").await?;
        sqlx::query("DELETE FROM sites WHERE id = ?")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await
    }
    .await;
    if let Err(err) = done {
        return unavailable(err, "deleting the site");
    }
    back(
        &path,
        if purge(&state, &[(id, domain)]).await {
            "deleted"
        } else {
            "purge"
        },
    )
}

pub async fn delete_account(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<String>,
    Form(f): Form<Typed>,
) -> Response {
    if !admin.checks(&f.csrf) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some((email, protected)) = target(&state, &id).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let path = format!("/admin/accounts/{id}");
    if protected {
        return back(&path, "admin");
    }
    if !equal(&f.confirm.trim().to_ascii_lowercase(), &email) {
        return back(&path, "nomatch");
    }
    let done = async {
        let mut tx = state.db.begin().await?;
        let sites: Vec<(String, String)> =
            sqlx::query_as("SELECT id, domain FROM sites WHERE account_id = ?")
                .bind(&id)
                .fetch_all(&mut *tx)
                .await?;
        log(
            &mut tx,
            &admin.email,
            "delete_account",
            &email,
            &format!("{} sites", sites.len()),
        )
        .await?;
        sqlx::query("DELETE FROM sites WHERE account_id = ?")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM accounts WHERE id = ?")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(sites)
    }
    .await;
    match done {
        Ok(sites) => back(
            "/admin/accounts",
            if purge(&state, &sites).await {
                "deleted"
            } else {
                "purge"
            },
        ),
        Err(err) => unavailable(err, "deleting the account"),
    }
}

#[derive(Deserialize)]
pub struct Invite {
    csrf: String,
    email: String,
}

async fn send_invite(state: &AppState, to: &str) -> anyhow::Result<()> {
    let link = format!("{}/login", state.config.base_url);
    let text = format!(
        "Your Virling account is ready.\n\nSign in with this email address:\n{link}\n\nWe email you a one-time sign-in link that works for 15 minutes."
    );
    let html = format!(
        "<p>Your Virling account is ready.</p><p><a href=\"{link}\">Sign in to Virling</a> with this email address. We email you a one-time sign-in link that works for 15 minutes.</p>"
    );
    state
        .mailer
        .send(to, "Your Virling account is ready", text, html)
        .await
}

/// Approves an applicant and emails the invite.
pub async fn invite(
    State(state): State<AppState>,
    admin: Admin,
    Form(f): Form<Invite>,
) -> Response {
    if !admin.checks(&f.csrf) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let email = f.email.trim().to_ascii_lowercase();
    let applied = state
        .admin
        .beta
        .lock()
        .unwrap()
        .rows
        .iter()
        .any(|a| a.email.eq_ignore_ascii_case(&email));
    if !applied || !valid_email(&email) {
        return back("/admin/applications", "nomatch");
    }
    if matches!(*state.mailer, crate::mail::Mailer::Log) {
        return back("/admin/applications", "nomail");
    }
    let recorded = async {
        let mut tx = state.db.begin().await?;
        let new = sqlx::query(
            "INSERT INTO beta_invites (email, invited_by, invited_at) VALUES (?, ?, ?) ON CONFLICT DO NOTHING",
        )
        .bind(&email)
        .bind(&admin.email)
        .bind(now())
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if new == 1 {
            log(&mut tx, &admin.email, "beta_invite", &email, "").await?;
            tx.commit().await?;
        }
        Ok::<_, sqlx::Error>(new == 1)
    }
    .await;
    match recorded {
        Ok(true) => {}
        Ok(false) => return back("/admin/applications", "already"),
        Err(err) => return unavailable(err, "recording the invite"),
    }
    if let Err(err) = send_invite(&state, &email).await {
        tracing::error!(%err, "sending the invite failed");
        let undo = async {
            let mut tx = state.db.begin().await?;
            sqlx::query("DELETE FROM beta_invites WHERE email = ?")
                .bind(&email)
                .execute(&mut *tx)
                .await?;
            log(&mut tx, &admin.email, "beta_invite_failed", &email, "").await?;
            tx.commit().await
        }
        .await;
        if let Err(err) = undo {
            tracing::error!(%err, "undoing the invite failed");
        }
        return back("/admin/applications", "failed");
    }
    back("/admin/applications", "invited")
}
