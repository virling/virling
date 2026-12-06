use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, Uri};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::{Form, Json};
use serde::Deserialize;
use serde_json::json;

use crate::app::AppState;
use crate::auth::Account;
use crate::dashboard::{blocking, group, money};
use crate::providers::Provider;
use crate::sites::{self, Site};
use crate::stats::{PaymentFilter, Period};
use crate::sync;

mod payments;

pub(crate) use payments::key_hint;
pub use payments::{ProviderQuery, checkout_step, connect_payments, payments_step};

pub const TIMEZONES: &[&str] = &[
    "UTC",
    "Europe/London",
    "Europe/Berlin",
    "Europe/Paris",
    "Europe/Amsterdam",
    "Europe/Madrid",
    "Europe/Stockholm",
    "Europe/Warsaw",
    "Europe/Istanbul",
    "Asia/Dubai",
    "Asia/Kolkata",
    "Asia/Singapore",
    "Asia/Shanghai",
    "Asia/Tokyo",
    "Australia/Sydney",
    "Pacific/Auckland",
    "America/New_York",
    "America/Toronto",
    "America/Chicago",
    "America/Denver",
    "America/Los_Angeles",
    "America/Mexico_City",
    "America/Sao_Paulo",
    "America/Buenos_Aires",
    "Africa/Lagos",
    "Africa/Johannesburg",
];

#[derive(Template)]
#[template(path = "setup.html")]
struct SetupPage {
    step: u8,
    done: Done,
    domain: String,
    timezone: String,
    timezones: Vec<(String, bool)>,
    error: Option<&'static str>,
    script_host: String,
    /// Whether to offer sample data.
    sample: bool,
    /// The "Track revenue?" answer on the add-site step.
    track: bool,
}

/// The timezone menu; a zone outside the short list is added at the top.
pub fn tz_options(selected: &str) -> Vec<(String, bool)> {
    let extra = (!TIMEZONES.contains(&selected)).then(|| (selected.to_string(), true));
    extra
        .into_iter()
        .chain(TIMEZONES.iter().map(|tz| (tz.to_string(), *tz == selected)))
        .collect()
}

/// Whether `tz` is an IANA zone name the event store understands.
pub async fn valid_timezone(state: &AppState, tz: &str) -> bool {
    if TIMEZONES.contains(&tz) {
        return true;
    }
    let shaped = !tz.is_empty()
        && tz.len() <= 64
        && tz
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/_+-".contains(&b));
    if !shaped {
        return false;
    }
    let (store, tz) = (state.events.clone(), tz.to_string());
    tokio::task::spawn_blocking(move || store.utc_offset(&tz).is_ok())
        .await
        .unwrap_or(false)
}

pub fn render(t: impl Template) -> Response {
    match t.render() {
        Ok(html) => Html(html).into_response(),
        Err(err) => {
            tracing::error!(%err, "template render failed");
            (StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong").into_response()
        }
    }
}

pub async fn home(State(state): State<AppState>, account: Account) -> Response {
    match sites::for_account(&state.db, &account.id)
        .await
        .ok()
        .and_then(|s| s.into_iter().next())
    {
        Some(site) => {
            let store = state.events.clone();
            let id = site.id.clone();
            let has_events = tokio::task::spawn_blocking(move || store.latest_pageview(&id))
                .await
                .is_ok_and(|r| r.is_ok_and(|e| e.is_some()));
            let has_integration =
                sqlx::query_scalar::<_, i64>("SELECT count(*) FROM integrations WHERE site_id = ?")
                    .bind(&site.id)
                    .fetch_one(&state.db)
                    .await
                    .is_ok_and(|n| n > 0);
            let next = if has_events || has_integration {
                "dashboard"
            } else {
                "setup/script"
            };
            Redirect::to(&sites::app_path(&site.domain, next)).into_response()
        }
        None => Redirect::to("/app/setup").into_response(),
    }
}

pub async fn site_form(_account: Account) -> Response {
    render(SetupPage {
        step: 1,
        done: Done::default(),
        domain: String::new(),
        timezone: "UTC".into(),
        timezones: tz_options("UTC"),
        error: None,
        script_host: String::new(),
        sample: false,
        track: true,
    })
}

#[derive(Deserialize)]
pub struct SiteInput {
    domain: String,
    timezone: String,
    track: Option<String>,
}

pub async fn create_site(
    State(state): State<AppState>,
    account: Account,
    Form(input): Form<SiteInput>,
) -> Response {
    let timezone = if valid_timezone(&state, &input.timezone).await {
        input.timezone
    } else {
        "UTC".into()
    };
    let track = input.track.as_deref() != Some("no");
    let retry = |error| {
        render(SetupPage {
            step: 1,
            done: Done::default(),
            domain: input.domain.clone(),
            timezone: timezone.clone(),
            timezones: tz_options(&timezone),
            error: Some(error),
            script_host: String::new(),
            sample: false,
            track,
        })
    };
    let Some(domain) = sites::normalize_domain(&input.domain) else {
        return retry("Enter a domain like yourproduct.com.");
    };
    match sites::create_site(&state.db, &account.id, &domain, &timezone).await {
        Ok(id) => {
            if !track
                && let Err(err) = sqlx::query("UPDATE sites SET track_revenue = 0 WHERE id = ?")
                    .bind(&id)
                    .execute(&state.db)
                    .await
            {
                tracing::error!(%err, "saving revenue tracking failed");
            }
            state.sites.invalidate(&domain);
            crate::favicon::refresh(&state, &id, &domain, None);
            Redirect::to(&sites::app_path(&domain, "setup/script")).into_response()
        }
        Err(err) if err.to_string().contains("UNIQUE") => {
            retry("This domain is already on Virling. Ask its owner to invite you.")
        }
        Err(err) => {
            tracing::error!(%err, "creating site failed");
            retry("Something went wrong. Try again.")
        }
    }
}

/// Which setup steps are done, read from what is stored rather than from navigation.
#[derive(Default)]
pub struct Done {
    script: bool,
    payments: bool,
    /// The owner chose not to track revenue and nothing is connected, which hides the payment steps.
    skip: bool,
}

async fn done(state: &AppState, site: &Site) -> Done {
    let store = state.events.clone();
    let id = site.id.clone();
    let script = !site.sample_data
        && tokio::task::spawn_blocking(move || store.latest_pageview(&id))
            .await
            .is_ok_and(|r| r.is_ok_and(|e| e.is_some()));
    let payments =
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM integrations WHERE site_id = ?")
            .bind(&site.id)
            .fetch_one(&state.db)
            .await
            .is_ok_and(|n| n > 0);
    Done {
        script,
        payments,
        skip: !site.track_revenue && !payments,
    }
}

async fn owned_site(state: &AppState, account: &Account, domain: &str) -> Option<Site> {
    sites::for_account(&state.db, &account.id)
        .await
        .ok()?
        .into_iter()
        .find(|s| s.domain == domain)
}

/// Permanently redirects an old `/app/sites/{id}/...` URL to the site's domain URL.
pub async fn legacy(
    State(state): State<AppState>,
    account: Account,
    Path(path): Path<String>,
    uri: Uri,
) -> Response {
    let (id, page) = path.split_once('/').unwrap_or((&path, ""));
    let site = sites::for_account(&state.db, &account.id)
        .await
        .ok()
        .and_then(|all| all.into_iter().find(|s| s.id == id));
    let Some(site) = site else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let query = uri.query().map(|q| format!("?{q}")).unwrap_or_default();
    Redirect::permanent(&format!("{}{query}", sites::app_path(&site.domain, page))).into_response()
}

pub async fn script_step(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
) -> Response {
    let Some(site) = owned_site(&state, &account, &domain).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let done = done(&state, &site).await;
    render(SetupPage {
        step: 2,
        sample: !done.script && !done.payments && !site.sample_data,
        done,
        domain: site.domain,
        timezone: site.timezone,
        timezones: Vec::new(),
        error: None,
        script_host: state.config.base_url.clone(),
        track: site.track_revenue,
    })
}

/// Counts one sample AI answer fetch, so the AI card shows what the server snippet will do.
pub async fn ai_test(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
) -> Response {
    let Some(site) = owned_site(&state, &account, &domain).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if let Some(bot) = crate::crawlers::detect("ChatGPT-User/1.0") {
        let page = format!("https://{}/", site.domain);
        crate::crawlers::record(&state, bot, &site.domain, &page).await;
    }
    StatusCode::ACCEPTED.into_response()
}

/// The framework, payment providers and install status read from the site's live homepage.
pub async fn stack(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
) -> Response {
    let Some(site) = owned_site(&state, &account, &domain).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !crate::stack::take(&account.id) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    match crate::stack::homepage(&crate::stack::client(), &site.domain).await {
        Ok(html) => {
            let s = crate::stack::detect(&html, &state.config.base_url);
            Json(json!({
                "platform": s.platform,
                "providers": s.providers.iter().map(|p| p.as_str()).collect::<Vec<_>>(),
                "installed": s.installed,
            }))
            .into_response()
        }
        Err(_) => Json(json!({ "error": "unreachable" })).into_response(),
    }
}

pub async fn latest_event(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
) -> Response {
    let Some(site) = owned_site(&state, &account, &domain).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if site.sample_data {
        return Json(json!(null)).into_response();
    }
    let online = state.presence.count(&site.id);
    let store = state.events.clone();
    match tokio::task::spawn_blocking(move || store.latest_pageview(&site.id)).await {
        Ok(Ok(Some(e))) => Json(json!({
            "path": e.path,
            "country": e.country,
            "device": e.device,
            "referrer": e.referrer_host,
            "online": online,
        }))
        .into_response(),
        Ok(Ok(None)) => Json(json!(null)).into_response(),
        other => {
            tracing::error!(?other, "latest event lookup failed");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

#[derive(Template)]
#[template(path = "setup_revenue.html")]
struct RevenueStep {
    step: u8,
    done: Done,
    domain: String,
    track: bool,
    /// The provider read from the live site, passed on to the payments step.
    provider: &'static str,
}

pub async fn revenue_step(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Query(q): Query<ProviderQuery>,
) -> Response {
    let Some(site) = owned_site(&state, &account, &domain).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    render(RevenueStep {
        step: 3,
        done: done(&state, &site).await,
        track: site.track_revenue,
        provider: q
            .provider
            .as_deref()
            .and_then(Provider::parse)
            .map_or("", |p| p.as_str()),
        domain: site.domain,
    })
}

#[derive(Deserialize)]
pub struct RevenueInput {
    track: Option<String>,
    provider: Option<String>,
}

/// Saves whether the site tracks revenue; no goes straight to the dashboard.
pub async fn save_revenue(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<RevenueInput>,
) -> Response {
    let Some(site) = owned_site(&state, &account, &domain).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let track = input.track.as_deref() != Some("no");
    if let Err(err) = sqlx::query("UPDATE sites SET track_revenue = ? WHERE id = ?")
        .bind(track)
        .bind(&site.id)
        .execute(&state.db)
        .await
    {
        tracing::error!(%err, "saving revenue tracking failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    state.sites.invalidate(&site.domain);
    if !track {
        return Redirect::to(&sites::app_path(&site.domain, "dashboard")).into_response();
    }
    let provider = input.provider.as_deref().and_then(Provider::parse);
    let page = sites::app_path(&site.domain, "setup/payments");
    Redirect::to(&match provider {
        Some(p) => format!("{page}?provider={}", p.as_str()),
        None => page,
    })
    .into_response()
}
