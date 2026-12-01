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

/// Questions and names as typed, shown again when they do not save.
type Typed = (Vec<String>, String);

async fn ai_settings(
    state: &AppState,
    site_id: &str,
    domain: &str,
    q: &SavedQuery,
    typed: Option<&Typed>,
) -> sqlx::Result<AiSettings> {
    let hosted = state.config.hosted;
    let keys: Vec<AiKeyRow> = if hosted {
        Vec::new()
    } else {
        sqlx::query_as(
            "SELECT provider, key_ciphertext, key_nonce, last_error FROM ai_keys WHERE site_id = ?",
        )
        .bind(site_id)
        .fetch_all(&state.db)
        .await?
    };
    let saved: Option<AiSettingsRow> = sqlx::query_as(
        "SELECT questions, names, last_run_at, run_day, manual_runs, every_days, run_errors, run_failed FROM ai_settings WHERE site_id = ?",
    )
    .bind(site_id)
    .fetch_optional(&state.db)
    .await?;
    let title: Option<String> =
        sqlx::query_scalar("SELECT title FROM site_icons WHERE site_id = ?")
            .bind(site_id)
            .fetch_optional(&state.db)
            .await?
            .flatten();
    let (questions, names, last_run, run_day, manual, every, errors, failed) = saved.unwrap_or((
        String::new(),
        String::new(),
        None,
        0,
        0,
        answers::EVERY_DAYS,
        String::new(),
        false,
    ));
    let often = answers::FREQUENCIES
        .iter()
        .find(|f| f.0 == every)
        .map_or("week", |f| f.1);
    let suggested = questions.is_empty();
    let (questions, names) = match typed {
        Some((q, n)) => (q.clone(), n.clone()),
        None if suggested => (
            answers::suggest(domain, title.as_deref(), &[], &[]),
            answers::auto_names(domain, title.as_deref()),
        ),
        None => (answers::clean_questions(&questions), names),
    };
    let server = &state.config.ai_keys;
    let replace = q.replace.as_deref().and_then(Assistant::parse);
    let mut views: Vec<AiKeyView> = Assistant::ALL
        .into_iter()
        .filter(|_| !hosted)
        .map(|a| {
            let row = keys.iter().find(|k| k.0 == a.as_str());
            AiKeyView {
                key: a.as_str(),
                name: a.provider_name(),
                icon: crate::icons::source(a.logo(), 20),
                about: format!("{}, about {} a question", a.model(), cents(a.cost())),
                placeholder: a.placeholder(),
                help_url: a.help_url(),
                hint: row
                    .and_then(|k| state.vault.decrypt(&k.1, &k.2).ok())
                    .map(|k| crate::onboarding::key_hint(&k))
                    .unwrap_or_default(),
                error: row.and_then(|k| k.3.clone()).unwrap_or_default(),
                server: server.get(a).is_some(),
                connected: row.is_some(),
                replacing: row.is_some() && replace == Some(a),
            }
        })
        .collect();
    let row = keys.iter().find(|k| k.0 == answers::ROUTER);
    if !hosted {
        views.push(AiKeyView {
            key: answers::ROUTER,
            name: "OpenRouter",
            icon: crate::icons::source("openrouter", 20),
            about: "Asks for every assistant above without its own key".into(),
            placeholder: "sk-or-...",
            help_url: "https://openrouter.ai/settings/keys",
            hint: row
                .and_then(|k| state.vault.decrypt(&k.1, &k.2).ok())
                .map(|k| crate::onboarding::key_hint(&k))
                .unwrap_or_default(),
            error: row.and_then(|k| k.3.clone()).unwrap_or_default(),
            server: server.router().is_some(),
            connected: row.is_some(),
            replacing: row.is_some() && q.replace.as_deref() == Some(answers::ROUTER),
        });
    }
    let paid = answers::paid(state, site_id).await?;
    let routed = server.router().is_some() || row.is_some();
    // Cost per question of each assistant that runs, through OpenRouter when it has no own key.
    let usable: Vec<f64> = Assistant::ALL
        .into_iter()
        .filter(|_| paid)
        .filter_map(|a| {
            if server.get(a).is_some() || keys.iter().any(|k| k.0 == a.as_str()) {
                Some(a.cost())
            } else {
                routed.then(|| a.router_cost())
            }
        })
        .collect();
    let n = questions.len();
    let cost = if hosted {
        String::new()
    } else if usable.is_empty() {
        "Each question costs about $0.011 on ChatGPT and Claude, $0.002 on Perplexity and $0.0002 on Gemini.".to_string()
    } else {
        let run = answers::run_cost(n, &usable);
        format!(
            "About {} a run, {} a month, for {} on {}, billed by each provider to its key.",
            cents(run),
            cents(run * answers::runs_per_month(every)),
            plural(n as u64, "question"),
            plural(usable.len() as u64, "assistant"),
        )
    };
    let today = OffsetDateTime::now_utc().unix_timestamp().div_euclid(86400);
    let left = if run_day >= today {
        (answers::MANUAL_PER_DAY - manual).max(0)
    } else {
        answers::MANUAL_PER_DAY
    };
    let now = OffsetDateTime::now_utc();
    let next = (run_day + every - today).max(0);
    let errors = answers::failures(&errors);
    let run = match last_run.and_then(|t| OffsetDateTime::from_unix_timestamp(t).ok()) {
        _ if !paid => "Mentions are included on paid plans.".into(),
        _ if usable.is_empty() && hosted => "AI answers are not set up on this server.".into(),
        _ if usable.is_empty() => format!("Add a key to start. Questions run every {often}."),
        Some(t) if failed => format!(
            "Runs every {often}. Last run failed {}: {errors}.",
            ago(t, now)
        ),
        Some(t) if next > 0 && next <= every => format!(
            "Runs every {often}. Last run {}; the next in {}.",
            ago(t, now),
            plural(next as u64, "day")
        ),
        Some(t) => format!("Runs every {often}. Last run {}.", ago(t, now)),
        None => format!("Runs every {often}. The first run starts once the site has visits."),
    };
    let run = if errors.is_empty() || failed {
        run
    } else {
        format!("{run} Failed: {errors}.")
    };
    Ok(AiSettings {
        keys: views,
        count: format!("{n} of {}", answers::MAX_QUESTIONS),
        questions,
        names,
        placeholder: answers::auto_names(domain, title.as_deref()),
        suggested,
        cost,
        run,
        every,
        frequencies: &answers::FREQUENCIES,
        can_run: !usable.is_empty() && left > 0,
        note: match q.saved.as_deref() {
            Some("ai") => "Saved. The next run asks these questions.",
            Some("ai-key") => "Key saved. It is stored encrypted and only sent to its provider.",
            Some("ai-run") => "Running now. Answers show on the dashboard in a few minutes.",
            _ => "",
        },
        error: match (typed, q.error.as_deref()) {
            (Some((q, _)), _) => {
                if q.len() < answers::MIN_QUESTIONS {
                    "Add at least 5 questions."
                } else {
                    ""
                }
            }
            (_, Some("ai-key")) => "Paste a key first.",
            (_, Some("ai-limit")) => {
                "Run now works once a day. The next weekly run starts on its own."
            }
            _ => "",
        },
    })
}

#[derive(Deserialize)]
pub struct AiKeyInput {
    provider: String,
    key: String,
}

/// Saves an assistant's API key on a self-hosted server, encrypted like payment keys.
pub async fn save_ai_key(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<AiKeyInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let server = match Assistant::parse(&input.provider) {
        Some(a) => state.config.ai_keys.get(a),
        None if input.provider == answers::ROUTER => state.config.ai_keys.router(),
        None => return StatusCode::BAD_REQUEST.into_response(),
    };
    if state.config.hosted || server.is_some() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let settings = app_path(&ctx.site.domain, "settings");
    let key = input.key.trim();
    if key.is_empty() {
        return Redirect::to(&format!("{settings}?error=ai-key#ai-answers")).into_response();
    }
    if let Err(err) = answers::save_key(&state, &ctx.site.id, &input.provider, key).await {
        tracing::error!(%err, "saving an AI key failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Redirect::to(&format!("{settings}?saved=ai-key#ai-answers")).into_response()
}

#[derive(Deserialize)]
pub struct AiRemoveInput {
    provider: String,
}

pub async fn remove_ai_key(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<AiRemoveInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    if let Err(err) = sqlx::query("DELETE FROM ai_keys WHERE site_id = ? AND provider = ?")
        .bind(&ctx.site.id)
        .bind(&input.provider)
        .execute(&state.db)
        .await
    {
        tracing::error!(%err, "removing an AI key failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Redirect::to(&format!(
        "{}#ai-answers",
        app_path(&ctx.site.domain, "settings")
    ))
    .into_response()
}

/// Saves 5 to 20 buyer questions, one per `q` field, and the names that count as a mention.
pub async fn save_ai(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<Vec<(String, String)>>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let field = |k: &str| -> Vec<String> {
        input
            .iter()
            .filter(|f| f.0 == k)
            .map(|f| f.1.replace(['\r', '\n'], " "))
            .collect()
    };
    let questions = answers::clean_questions(&field("q").join("\n"));
    let names: String = field("names").concat().chars().take(300).collect();
    if questions.len() < answers::MIN_QUESTIONS {
        return show(
            state,
            account,
            domain,
            SavedQuery::default(),
            Some((questions, names)),
        )
        .await;
    }
    let every = field("every")
        .concat()
        .parse()
        .unwrap_or(answers::EVERY_DAYS);
    let saved = match answers::save_settings(&state.db, &ctx.site.id, &questions, &names).await {
        Ok(()) => answers::save_every(&state.db, &ctx.site.id, every).await,
        Err(err) => Err(err),
    };
    if let Err(err) = saved {
        tracing::error!(%err, "saving AI questions failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Redirect::to(&format!(
        "{}?saved=ai#ai-answers",
        app_path(&ctx.site.domain, "settings")
    ))
    .into_response()
}

/// Starts a run now, once a day at most.
pub async fn run_ai(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let settings = app_path(&ctx.site.domain, "settings");
    let claimed = match answers::usable(&state, &ctx.site.id).await {
        Ok(k) if !k.is_empty() => answers::claim(&state.db, &ctx.site.id, true).await,
        Ok(_) => Ok(false),
        Err(err) => Err(err),
    };
    match claimed {
        Ok(true) => {
            let (bg, id) = (state.clone(), ctx.site.id.clone());
            tokio::spawn(async move {
                answers::run_site(&bg, &id, &|a| {
                    a.map_or(answers::ROUTER_BASE, Assistant::base).to_string()
                })
                .await
            });
            Redirect::to(&format!("{settings}?saved=ai-run#ai-answers")).into_response()
        }
        Ok(false) => Redirect::to(&format!("{settings}?error=ai-limit#ai-answers")).into_response(),
        Err(err) => {
            tracing::error!(%err, "starting an AI run failed");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// The account page: email, plan and API keys, which apply to every site.
pub async fn account_page(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Query(q): Query<SavedQuery>,
) -> Response {
    show_account(&state, &account, &domain, q, None).await
}

async fn show_account(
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
fn same_visit_domains(input: &str, domain: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn input(logo_url: &str, accent: &str) -> BrandInput {
        BrandInput {
            agency_name: "  Kettle and Co.  ".into(),
            logo_url: logo_url.into(),
            accent: accent.into(),
            footer: String::new(),
            powered_by: None,
        }
    }

    #[test]
    fn same_visit_domains_are_cleaned() {
        assert_eq!(
            same_visit_domains(
                "https://App.Example.net/x, docs.example.org\nwww.example.com app.example.com\n\nnot a domain app.example.net",
                "example.com"
            ),
            "app.example.net docs.example.org"
        );
        assert_eq!(same_visit_domains("", "example.com"), "");
    }

    #[test]
    fn brand_input_is_checked() {
        let b = clean_brand(input("https://kettle.co/logo.png", "#2F5BEA")).unwrap();
        assert_eq!(
            (b.agency_name.as_str(), b.accent.as_str()),
            ("Kettle and Co.", "#2f5bea")
        );
        assert!(clean_brand(input("", "")).is_ok());
        assert_eq!(
            clean_brand(input("javascript:alert(1)", "")).err(),
            Some("logo")
        );
        assert_eq!(
            clean_brand(input("http://kettle.co/a.png", "")).err(),
            Some("logo")
        );
        assert_eq!(clean_brand(input("", "red; x")).err(), Some("accent"));
        assert_eq!(clean_brand(input("", "#12345g")).err(), Some("accent"));
    }
}
