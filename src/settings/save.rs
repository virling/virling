//! The account page and the site settings forms.

use super::*;

/// The account page: email, plan and API keys, which apply to every site.
pub async fn account_page(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Query(q): Query<SavedQuery>,
) -> Response {
    show_account(&state, &account, &domain, q, None).await
}

pub(super) async fn show_account(
    state: &AppState,
    account: &Account,
    domain: &str,
    q: SavedQuery,
    new_key: Option<String>,
) -> Response {
    let ctx = match load(state, account, domain, "account").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let keys = if account.owner {
        api::list_keys(&state.db, &account.id).await
    } else {
        Ok(Vec::new())
    };
    let apps = if account.owner && crate::oauth::enabled(&state.config) {
        crate::oauth::list_grants(&state.db, &account.id)
            .await
            .map(Some)
    } else {
        Ok(None)
    };
    let (Ok(keys), Ok(apps), Ok(team)) = (
        keys,
        apps,
        crate::team::load(&state.db, &account.id, state.config.hosted).await,
    ) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Ok(theme) = sqlx::query_scalar::<_, String>("SELECT theme FROM accounts WHERE id = ?")
        .bind(&account.user)
        .fetch_one(&state.db)
        .await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let billing = match &state.config.billing {
        Some(_) if account.owner => {
            let now = OffsetDateTime::now_utc().unix_timestamp();
            match crate::billing::view(&state.db, &account.id, now).await {
                Ok(v) => Some(v),
                Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
            }
        }
        _ => None,
    };
    let billing_note = match (q.billing.as_deref(), q.error.as_deref()) {
        (Some("started"), _) => "Thanks. Your plan shows here as soon as Dodo confirms it.",
        (Some("error"), _) | (_, Some("billing")) => {
            "Billing didn't respond. Nothing was changed, so try again in a minute."
        }
        _ => "",
    };
    let team_note = match (q.saved.as_deref(), q.team.as_deref(), q.error.as_deref()) {
        (Some("invite"), _, _) => "Invite sent. The link works for 7 days.",
        (_, Some("email"), _) => "Enter a valid email.",
        (_, Some("taken"), _) => "That person is already on the team or invited.",
        (_, Some("limit"), _) => "The team is full on this plan.",
        (_, _, Some("team")) => "Remove team members and invites before switching to Personal.",
        _ => "",
    };
    let now = OffsetDateTime::now_utc();
    let at = |t: i64| OffsetDateTime::from_unix_timestamp(t).unwrap_or(now);
    let used = |t: Option<i64>| {
        t.map_or_else(
            || "Never used".into(),
            |t| format!("Used {}", ago(at(t), now)),
        )
    };
    render(AccountPage {
        apps: apps.map(|apps| {
            apps.into_iter()
                .map(|g| AppView {
                    host: g.host(),
                    created: format!("Connected {}", ago(at(g.created_at), now)),
                    used: used(g.last_used_at),
                    id: g.id,
                    name: g.name,
                })
                .collect()
        }),
        title: "Account settings",
        api_keys: keys
            .into_iter()
            .map(|k| {
                let at = |t: i64| OffsetDateTime::from_unix_timestamp(t).unwrap_or(now);
                KeyView {
                    created: format!("Created {}", ago(at(k.created_at), now)),
                    used: k.last_used_at.map_or_else(
                        || "Never used".into(),
                        |t| format!("Used {}", ago(at(t), now)),
                    ),
                    id: k.id,
                    name: k.name,
                    prefix: k.prefix,
                }
            })
            .collect(),
        new_key,
        plan_saved: q.saved.as_deref() == Some("plan"),
        theme_saved: q.saved.as_deref() == Some("theme"),
        theme,
        shell: ctx.shell,
        owner: account.owner,
        team,
        team_note,
        adding: q.add.unwrap_or_default(),
        lifetime: billing.as_ref().is_some_and(|b| b.state == "lifetime"),
        billing,
        billing_note,
    })
}

#[derive(Deserialize)]
pub struct SettingsInput {
    model: String,
    window_days: i64,
    cookieless: Option<String>,
    #[serde(default)]
    same_visit: String,
    #[serde(default = "default_return")]
    return_minutes: i64,
    #[serde(default)]
    ignore_ips: String,
    #[serde(default)]
    spend: String,
}

fn default_return() -> i64 {
    5
}

/// Up to 20 distinct domains from free text, normalized, without the site's own domain or its subdomains.
pub(super) fn same_visit_domains(input: &str, domain: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for d in input
        .split([' ', ',', '\n', '\r', '\t'])
        .filter_map(normalize_domain)
    {
        if !crate::ingest::host_belongs(&d, domain) && !out.contains(&d) && out.len() < 20 {
            out.push(d);
        }
    }
    out.join(" ")
}

/// Up to 20 distinct valid addresses or CIDR ranges from free text.
fn ignore_list(input: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for e in input
        .split([' ', ',', '\n', '\r', '\t'])
        .filter(|e| crate::ingest::valid_ignore(e))
    {
        if !out.contains(&e) && out.len() < 20 {
            out.push(e);
        }
    }
    out.join(" ")
}

pub async fn save(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<SettingsInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    if !MODELS.contains(&input.model.as_str())
        || !WINDOWS.contains(&input.window_days)
        || !RETURNS.contains(&input.return_minutes)
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let updated = sqlx::query(
        "UPDATE sites SET attribution_model = ?, window_days = ?, cookieless = ?, consent = ?, same_visit = ?, return_minutes = ?, ignore_ips = ? WHERE id = ?",
    )
    .bind(&input.model)
    .bind(input.window_days)
    .bind(matches!(input.cookieless.as_deref(), Some("on" | "consent")))
    .bind(input.cookieless.as_deref() == Some("consent"))
    .bind(same_visit_domains(&input.same_visit, &ctx.site.domain))
    .bind(input.return_minutes)
    .bind(ignore_list(&input.ignore_ips))
    .bind(&ctx.site.id)
    .execute(&state.db)
    .await;
    if let Err(err) = updated {
        tracing::error!(%err, "saving site settings failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    if let Err(err) = crate::spend::save(&state.db, &ctx.site.id, &input.spend).await {
        tracing::error!(%err, "saving channel spend failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    state.sites.invalidate(&ctx.site.domain);
    sync::rebuild_attribution(&state, Some(&ctx.site.id)).await;
    Redirect::to(&format!(
        "{}?saved=1",
        app_path(&ctx.site.domain, "settings")
    ))
    .into_response()
}

#[derive(Deserialize)]
pub struct TimezoneInput {
    timezone: String,
}

/// Sets the zone whose midnight starts each day of the site's reports.
pub async fn save_timezone(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<TimezoneInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    if !crate::onboarding::valid_timezone(&state, &input.timezone).await {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if let Err(err) = sqlx::query("UPDATE sites SET timezone = ? WHERE id = ?")
        .bind(&input.timezone)
        .bind(&ctx.site.id)
        .execute(&state.db)
        .await
    {
        tracing::error!(%err, "saving the timezone failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    state.sites.invalidate(&ctx.site.domain);
    Redirect::to(&format!(
        "{}?saved=timezone#timezone",
        app_path(&ctx.site.domain, "settings")
    ))
    .into_response()
}

#[derive(Deserialize)]
pub struct ClientInput {
    #[serde(default)]
    client: String,
}

/// Groups the site under a client in the switcher and on the all-clients page; empty removes it.
pub async fn save_client(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<ClientInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let client: String = input.client.trim().chars().take(80).collect();
    if let Err(err) = sqlx::query("UPDATE sites SET client = ? WHERE id = ?")
        .bind(Some(client).filter(|c| !c.is_empty()))
        .bind(&ctx.site.id)
        .execute(&state.db)
        .await
    {
        tracing::error!(%err, "saving the client failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    state.sites.invalidate(&ctx.site.domain);
    Redirect::to(&format!(
        "{}#client",
        app_path(&ctx.site.domain, "settings")
    ))
    .into_response()
}

#[derive(Deserialize)]
pub struct PublicInput {
    public_dashboard: Option<String>,
    hide_revenue: Option<String>,
}

#[derive(Deserialize)]
pub struct RevenueInput {
    track_revenue: Option<String>,
}

/// Turns revenue tracking on, which opens the Connect payments step, or off.
pub async fn save_revenue(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<RevenueInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let on = input.track_revenue.is_some();
    if let Err(err) = sqlx::query("UPDATE sites SET track_revenue = ? WHERE id = ?")
        .bind(on)
        .bind(&ctx.site.id)
        .execute(&state.db)
        .await
    {
        tracing::error!(%err, "saving revenue tracking failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    state.sites.invalidate(&ctx.site.domain);
    let next = if on && !ctx.site.track_revenue {
        "setup/payments"
    } else {
        "settings#payments"
    };
    Redirect::to(&app_path(&ctx.site.domain, next)).into_response()
}

/// Turns the public dashboard on or off; off is a 404 on the next request.
pub async fn save_public(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<PublicInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    if let Err(err) =
        sqlx::query("UPDATE sites SET public_dashboard = ?, public_hide_revenue = ? WHERE id = ?")
            .bind(input.public_dashboard.is_some())
            .bind(input.hide_revenue.is_some())
            .bind(&ctx.site.id)
            .execute(&state.db)
            .await
    {
        tracing::error!(%err, "saving the public dashboard failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Redirect::to(&format!(
        "{}?saved=public#public",
        app_path(&ctx.site.domain, "settings")
    ))
    .into_response()
}

#[derive(Deserialize)]
pub struct ProductsInput {
    provider: String,
    #[serde(default)]
    products: String,
}

/// Limits a connection to some product IDs and imports the last 90 days again with the new list.
pub async fn products(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<ProductsInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let list = crate::providers::product_list(&input.products).join(",");
    let saved = sqlx::query(
        "UPDATE integrations SET products = ?, sync_cursor = NULL WHERE site_id = ? AND provider = ?",
    )
    .bind(Some(list).filter(|l| !l.is_empty()))
    .bind(&ctx.site.id)
    .bind(&input.provider)
    .execute(&state.db)
    .await;
    if let Err(err) = saved {
        tracing::error!(%err, "saving connection products failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let store = state.events.clone();
    let (site, provider) = (ctx.site.id.clone(), input.provider.clone());
    let since = OffsetDateTime::now_utc() - crate::providers::DODO_BACKFILL;
    if let Err(code) = blocking(move || store.forget_payments(&site, &provider, since)).await {
        return code.into_response();
    }
    Redirect::to(&app_path(&ctx.site.domain, "settings#payments")).into_response()
}

#[derive(Deserialize)]
pub struct DisconnectInput {
    provider: String,
    back: Option<String>,
}

pub async fn disconnect(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<DisconnectInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    if let Err(err) = sqlx::query("DELETE FROM integrations WHERE site_id = ? AND provider = ?")
        .bind(&ctx.site.id)
        .bind(&input.provider)
        .execute(&state.db)
        .await
    {
        tracing::error!(%err, "disconnecting integration failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let back = match input.back.as_deref() {
        Some("setup") => "setup/payments",
        _ => "settings#payments",
    };
    Redirect::to(&app_path(&ctx.site.domain, back)).into_response()
}
