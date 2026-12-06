use askama::Template;
use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;
use sqlx::SqlitePool;
use time::OffsetDateTime;

use crate::answers::{self, Assistant};
use crate::api;
use crate::app::AppState;
use crate::auth::{Account, random_token};
use crate::dashboard::{Opt, Shell, ago, blocking, load, plural, provider_name};
use crate::onboarding::render;
use crate::sites::{app_path, normalize_domain};
use crate::sync;

mod ai;
mod brand;
mod save;
pub use ai::*;
pub use brand::*;
pub use save::*;

const WINDOWS: [i64; 4] = [30, 60, 90, 365];
const MODELS: [&str; 3] = ["last_non_direct", "first_touch", "last_touch"];
const RETURNS: [i64; 3] = [1, 5, 30];

type IntegrationRow = (String, Option<i64>, Option<String>, Option<String>);
type AiKeyRow = (String, Vec<u8>, Vec<u8>, Option<String>);
type AiSettingsRow = (String, String, Option<i64>, i64, i64, i64, String, bool);

/// One assistant in the AI answers settings: its saved key's last four characters, or a key form.
pub struct AiKeyView {
    key: &'static str,
    name: &'static str,
    icon: String,
    /// "gpt-6-luna, about $0.011 a question"
    about: String,
    placeholder: &'static str,
    help_url: &'static str,
    hint: String,
    error: String,
    /// The server sets this key for every site.
    server: bool,
    connected: bool,
    replacing: bool,
}

/// The AI answers settings: keys on a self-hosted server, questions, names to look for and the run line.
pub struct AiSettings {
    keys: Vec<AiKeyView>,
    questions: Vec<String>,
    /// "8 of 20"
    count: String,
    names: String,
    placeholder: String,
    /// The questions showing are suggestions, not saved ones.
    suggested: bool,
    /// Empty on the hosted service, where runs are included.
    cost: String,
    run: String,
    /// Days between scheduled runs, and the choices.
    every: i64,
    frequencies: &'static [(i64, &'static str)],
    can_run: bool,
    note: &'static str,
    error: &'static str,
}

pub struct Connection {
    provider: String,
    name: &'static str,
    status: &'static str,
    status_class: &'static str,
    error: String,
    synced: String,
    /// Synced without error but no payment has ever come in.
    empty: bool,
    /// Product IDs the connection imports, comma separated; empty imports all.
    products: String,
}

#[derive(Template)]
#[template(path = "settings.html")]
struct SettingsPage {
    shell: Shell,
    title: &'static str,
    script_host: String,
    cookieless: bool,
    consent: bool,
    /// Same-visit domains, one per line.
    same_visit: String,
    return_minutes: i64,
    /// Ignored addresses and ranges, one per line.
    ignore_ips: String,
    spend: String,
    /// Bot visitors filtered in the last 30 days.
    bots: String,
    model: String,
    window_days: i64,
    windows: Vec<Opt>,
    connections: Vec<Connection>,
    saved: bool,
    timezone: String,
    timezones: Vec<(String, bool)>,
    tz_saved: bool,
    /// The client this site belongs to, for agencies.
    client: String,
    brand: Brand,
    brand_saved: bool,
    brand_error: &'static str,
    share_link: Option<String>,
    /// The public dashboard's URL, its switches, and whether they were just saved.
    public_link: String,
    public_on: bool,
    public_hide: bool,
    public_saved: bool,
    ai: AiSettings,
    /// The chat that gets payment alerts and the last send error, when set up.
    telegram: Option<(String, String)>,
    telegram_note: &'static str,
    /// Host, signing secret, chat app if any, and the last send error, when a webhook is set.
    webhook: Option<(String, String, &'static str, String)>,
    /// The note after saving, and whether it reports an error.
    webhook_note: (&'static str, bool),
    alerts: crate::alerts::Settings,
    alert_hours: Vec<i64>,
    alerts_saved: bool,
}

#[derive(Template)]
#[template(path = "account.html")]
struct AccountPage {
    shell: Shell,
    title: &'static str,
    plan_saved: bool,
    /// The user's color theme: auto, light or dark.
    theme: String,
    theme_saved: bool,
    api_keys: Vec<KeyView>,
    /// Apps signed in with OAuth, shown when the base URL is https.
    apps: Option<Vec<AppView>>,
    /// A key just created, shown this once.
    new_key: Option<String>,
    owner: bool,
    team: crate::team::Team,
    /// A message about the last team change, if any.
    team_note: &'static str,
    /// An email waiting for the owner to confirm a paid seat.
    adding: String,
    /// The hosted subscription, for the owner when billing is set up.
    billing: Option<crate::billing::View>,
    billing_note: &'static str,
    /// An AppSumo lifetime plan, whose team stays at the included users.
    lifetime: bool,
}

pub struct KeyView {
    id: String,
    name: String,
    prefix: String,
    created: String,
    used: String,
}

pub struct AppView {
    id: String,
    name: String,
    host: String,
    created: String,
    used: String,
}

#[derive(Deserialize, Default)]
pub struct SavedQuery {
    saved: Option<String>,
    error: Option<String>,
    team: Option<String>,
    add: Option<String>,
    replace: Option<String>,
    billing: Option<String>,
}

/// Agency branding on a site's client report; empty fields are left off.
#[derive(sqlx::FromRow)]
pub struct Brand {
    pub agency_name: String,
    pub logo_url: String,
    pub accent: String,
    pub footer: String,
    /// Shows the small "Powered by virling" line.
    pub powered_by: bool,
}

impl Default for Brand {
    fn default() -> Self {
        Brand {
            agency_name: String::new(),
            logo_url: String::new(),
            accent: String::new(),
            footer: String::new(),
            powered_by: true,
        }
    }
}

pub async fn brand(db: &SqlitePool, site_id: &str) -> sqlx::Result<Brand> {
    Ok(sqlx::query_as(
        "SELECT agency_name, logo_url, accent, footer, powered_by FROM report_brands WHERE site_id = ?",
    )
    .bind(site_id)
    .fetch_optional(db)
    .await?
    .unwrap_or_default())
}

pub async fn page(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Query(q): Query<SavedQuery>,
) -> Response {
    show(state, account, domain, q, None).await
}

async fn show(
    state: AppState,
    account: Account,
    domain: String,
    q: SavedQuery,
    typed: Option<Typed>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let row: Result<(String, i64, bool, bool), _> = sqlx::query_as(
        "SELECT attribution_model, window_days, public_dashboard, public_hide_revenue FROM sites WHERE id = ?",
    )
    .bind(&ctx.site.id)
    .fetch_one(&state.db)
    .await;
    let integrations: Result<Vec<IntegrationRow>, _> = sqlx::query_as(
        "SELECT provider, last_synced_at, last_error, products FROM integrations WHERE site_id = ? ORDER BY created_at",
    )
    .bind(&ctx.site.id)
    .fetch_all(&state.db)
    .await;
    let brand = brand(&state.db, &ctx.site.id).await;
    let token: Result<Option<Option<String>>, _> =
        sqlx::query_scalar("SELECT share_token FROM report_brands WHERE site_id = ?")
            .bind(&ctx.site.id)
            .fetch_optional(&state.db)
            .await;
    let (Ok((model, window_days, public_on, public_hide)), Ok(integrations), Ok(brand), Ok(token)) =
        (row, integrations, brand, token)
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let store = state.events.clone();
    let id = ctx.site.id.clone();
    let bots = match blocking(move || store.bots_filtered(&id, 30)).await {
        Ok(n) => plural(n, "bot visitor"),
        Err(code) => return code.into_response(),
    };
    let store = state.events.clone();
    let id = ctx.site.id.clone();
    let paid = match blocking(move || store.payment_providers(&id)).await {
        Ok(p) => p,
        Err(code) => return code.into_response(),
    };
    let ai = match ai_settings(&state, &ctx.site.id, &ctx.site.domain, &q, typed.as_ref()).await {
        Ok(ai) => ai,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let telegram: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT chat_id, last_error FROM telegram_alerts WHERE site_id = ?")
            .bind(&ctx.site.id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
    let telegram_note = match (q.saved.as_deref(), q.error.as_deref()) {
        (Some("telegram"), _) => "Saved. A test message was sent to your chat.",
        (_, Some("telegram")) => "Telegram did not accept that bot token and chat ID.",
        _ => "",
    };
    let webhook =
        crate::webhooks::view(&state, &ctx.site.id)
            .await
            .map(|(host, secret, chat, error)| {
                let secret = if account.owner { secret } else { String::new() };
                (host, secret, chat, error)
            });
    let webhook_note = match (q.saved.as_deref(), q.error.as_deref()) {
        (Some("webhook"), _) => ("Saved. A test event was sent to the URL.", false),
        (_, Some("webhook")) => (
            "That URL did not accept a test event. Use a public https URL that answers 2xx.",
            true,
        ),
        _ => ("", false),
    };
    let Ok(alerts) = crate::alerts::load_settings(&state.db, &ctx.site.id).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let spend_lines = crate::spend::load(&state.db, &ctx.site.id)
        .await
        .unwrap_or_default();
    let now = OffsetDateTime::now_utc();
    render(SettingsPage {
        ai,
        telegram: telegram.map(|(chat, error)| (chat, error.unwrap_or_default())),
        telegram_note,
        webhook,
        webhook_note,
        alerts,
        alert_hours: (0..24).collect(),
        alerts_saved: q.saved.as_deref() == Some("alerts"),
        title: "Site settings",
        script_host: state.config.base_url.clone(),
        cookieless: ctx.site.cookieless,
        consent: ctx.site.consent,
        same_visit: ctx.site.same_visit.replace(' ', "\n"),
        return_minutes: ctx.site.return_minutes,
        ignore_ips: ctx.site.ignore_ips.replace(' ', "\n"),
        spend: spend_lines,
        bots,
        windows: WINDOWS
            .iter()
            .map(|d| Opt {
                label: format!("{d} days"),
                href: d.to_string(),
                on: *d == window_days,
                count: String::new(),
            })
            .collect(),
        model,
        window_days,
        connections: integrations
            .into_iter()
            .map(|(provider, synced_at, error, products)| {
                let synced_at = synced_at.and_then(|t| OffsetDateTime::from_unix_timestamp(t).ok());
                let (status, status_class) = match (&error, synced_at) {
                    (Some(_), _) => ("Error", "bad"),
                    (None, None) => ("Syncing", "warn"),
                    (None, Some(_)) => ("Connected", "ok"),
                };
                let empty = error.is_none() && synced_at.is_some() && !paid.contains(&provider);
                Connection {
                    empty,
                    name: provider_name(&provider),
                    provider,
                    status,
                    status_class,
                    error: error.unwrap_or_default(),
                    synced: synced_at.map_or_else(
                        || "Importing the last 90 days".into(),
                        |t| format!("Last synced {}", ago(t, now)),
                    ),
                    products: crate::providers::product_list(products.as_deref().unwrap_or(""))
                        .join(", "),
                }
            })
            .collect(),
        saved: q.saved.as_deref() == Some("1"),
        timezones: crate::onboarding::tz_options(&ctx.site.timezone),
        timezone: ctx.site.timezone.clone(),
        tz_saved: q.saved.as_deref() == Some("timezone"),
        client: ctx.site.client.clone().unwrap_or_default(),
        brand,
        public_link: format!("{}/share/{}", state.config.base_url, ctx.site.domain),
        public_on,
        public_hide,
        public_saved: q.saved.as_deref() == Some("public"),
        share_link: token
            .flatten()
            .map(|t| format!("{}/r/{t}", state.config.base_url)),
        brand_saved: q.saved.as_deref() == Some("report"),
        brand_error: match q.error.as_deref() {
            Some("logo") => "The logo URL must start with https://.",
            Some("accent") => "The accent color must be a hex color like #2F5BEA.",
            _ => "",
        },
        shell: ctx.shell,
    })
}

/// "$0.48", or "$0.011" and "$0.0002" under ten cents.
fn cents(usd: f64) -> String {
    if usd < 0.001 {
        format!("${usd:.4}")
    } else if usd < 0.1 {
        format!("${usd:.3}")
    } else {
        format!("${usd:.2}")
    }
}

#[derive(Deserialize)]
pub struct BrandInput {
    agency_name: String,
    logo_url: String,
    accent: String,
    footer: String,
    powered_by: Option<String>,
}

/// Checks and tidies branding input; the error names the bad field.
fn clean_brand(input: BrandInput) -> Result<Brand, &'static str> {
    let cut = |s: &str, n: usize| s.trim().chars().take(n).collect::<String>();
    let logo_url = input.logo_url.trim().to_string();
    let logo_ok = logo_url.is_empty()
        || (logo_url.len() <= 500
            && url::Url::parse(&logo_url).is_ok_and(|u| u.scheme() == "https"));
    if !logo_ok {
        return Err("logo");
    }
    let accent = input.accent.trim().to_ascii_lowercase();
    let accent_ok = accent.is_empty()
        || (accent.len() == 7
            && accent.starts_with('#')
            && accent[1..].bytes().all(|b| b.is_ascii_hexdigit()));
    if !accent_ok {
        return Err("accent");
    }
    Ok(Brand {
        agency_name: cut(&input.agency_name, 80),
        logo_url,
        accent,
        footer: cut(&input.footer, 200),
        powered_by: input.powered_by.is_some(),
    })
}

#[cfg(test)]
mod tests;
