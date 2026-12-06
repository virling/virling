//! Branding, theme, plan, public sharing and API keys.

use super::*;

pub async fn save_brand(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<BrandInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let settings = app_path(&ctx.site.domain, "settings");
    let b = match clean_brand(input) {
        Ok(b) => b,
        Err(field) => {
            return Redirect::to(&format!("{settings}?error={field}#report")).into_response();
        }
    };
    let saved = sqlx::query(
        "INSERT INTO report_brands (site_id, agency_name, logo_url, accent, footer, powered_by) VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(site_id) DO UPDATE SET agency_name = excluded.agency_name, logo_url = excluded.logo_url, accent = excluded.accent, footer = excluded.footer, powered_by = excluded.powered_by",
    )
    .bind(&ctx.site.id)
    .bind(&b.agency_name)
    .bind(&b.logo_url)
    .bind(&b.accent)
    .bind(&b.footer)
    .bind(b.powered_by)
    .execute(&state.db)
    .await;
    if let Err(err) = saved {
        tracing::error!(%err, "saving report branding failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Redirect::to(&format!("{settings}?saved=report#report")).into_response()
}

#[derive(Deserialize)]
pub struct PlanInput {
    account_type: String,
}

#[derive(Deserialize)]
pub struct ThemeInput {
    theme: String,
}

/// Sets the signed-in user's color theme: auto, light or dark.
pub async fn save_theme(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<ThemeInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "account").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    if !matches!(input.theme.as_str(), "auto" | "light" | "dark") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if let Err(err) = sqlx::query("UPDATE accounts SET theme = ? WHERE id = ?")
        .bind(&input.theme)
        .bind(&account.user)
        .execute(&state.db)
        .await
    {
        tracing::error!(%err, "saving the theme failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Redirect::to(&format!(
        "{}?saved=theme#theme",
        app_path(&ctx.site.domain, "account")
    ))
    .into_response()
}

/// Sets the account to Personal or Agency.
pub async fn save_plan(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<PlanInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "account").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    if !account.owner {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !matches!(input.account_type.as_str(), "personal" | "agency") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if crate::appsumo::lifetime(&state.db, &account.id)
        .await
        .unwrap_or(true)
    {
        return Redirect::to(&format!("{}#plan", app_path(&ctx.site.domain, "account")))
            .into_response();
    }
    if input.account_type == "personal" {
        let others: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM members WHERE org_id = ?1) + (SELECT count(*) FROM invites WHERE org_id = ?1)",
        )
        .bind(&account.id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(1);
        if others > 0 {
            return Redirect::to(&format!(
                "{}?error=team#team",
                app_path(&ctx.site.domain, "account")
            ))
            .into_response();
        }
    }
    if ctx.shell.agency != (input.account_type == "agency")
        && let Err(err) =
            crate::billing::change_plan(&state, &account.id, &input.account_type).await
    {
        tracing::error!(%err, "changing the Dodo plan failed");
        return Redirect::to(&format!(
            "{}?error=billing#plan",
            app_path(&ctx.site.domain, "account")
        ))
        .into_response();
    }
    if let Err(err) = sqlx::query("UPDATE accounts SET account_type = ? WHERE id = ?")
        .bind(&input.account_type)
        .bind(&account.id)
        .execute(&state.db)
        .await
    {
        tracing::error!(%err, "saving the plan failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Redirect::to(&format!(
        "{}?saved=plan#plan",
        app_path(&ctx.site.domain, "account")
    ))
    .into_response()
}

/// Creates or replaces the read-only client link; the old link stops working.
pub async fn share(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let saved = sqlx::query(
        "INSERT INTO report_brands (site_id, share_token) VALUES (?, ?)
         ON CONFLICT(site_id) DO UPDATE SET share_token = excluded.share_token",
    )
    .bind(&ctx.site.id)
    .bind(random_token())
    .execute(&state.db)
    .await;
    if let Err(err) = saved {
        tracing::error!(%err, "creating the client link failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Redirect::to(&format!("{}#share", app_path(&ctx.site.domain, "settings"))).into_response()
}

pub async fn revoke(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    if let Err(err) = sqlx::query("UPDATE report_brands SET share_token = NULL WHERE site_id = ?")
        .bind(&ctx.site.id)
        .execute(&state.db)
        .await
    {
        tracing::error!(%err, "revoking the client link failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Redirect::to(&format!("{}#share", app_path(&ctx.site.domain, "settings"))).into_response()
}

#[derive(Deserialize)]
pub struct KeyInput {
    name: String,
}

/// Creates an API key for the account and shows it once on the account page.
pub async fn create_key(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<KeyInput>,
) -> Response {
    if !account.owner {
        return StatusCode::FORBIDDEN.into_response();
    }
    if let Err(code) = load(&state, &account, &domain, "account").await {
        return code.into_response();
    }
    match api::create_key(&state.db, &account.id, &input.name).await {
        Ok(key) => show_account(&state, &account, &domain, SavedQuery::default(), Some(key)).await,
        Err(err) => {
            tracing::error!(%err, "creating an API key failed");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

#[derive(Deserialize)]
pub struct RevokeKeyInput {
    id: String,
}

pub async fn revoke_app(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<RevokeKeyInput>,
) -> Response {
    if !account.owner {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ctx = match load(&state, &account, &domain, "account").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    if let Err(err) = crate::oauth::revoke_grant(&state.db, &account.id, &input.id).await {
        tracing::error!(%err, "revoking an app failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Redirect::to(&format!("{}#apps", app_path(&ctx.site.domain, "account"))).into_response()
}

pub async fn revoke_key(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<RevokeKeyInput>,
) -> Response {
    if !account.owner {
        return StatusCode::FORBIDDEN.into_response();
    }
    let ctx = match load(&state, &account, &domain, "account").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    if let Err(err) = api::revoke_key(&state.db, &account.id, &input.id).await {
        tracing::error!(%err, "revoking an API key failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Redirect::to(&format!("{}#api", app_path(&ctx.site.domain, "account"))).into_response()
}
