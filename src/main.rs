mod admin;
mod ai_check;
mod alerts;
mod alias;
mod almost;
mod animals;
mod answers;
mod api;
mod app;
mod appsumo;
mod assets;
mod auth;
mod badge;
mod bench;
mod billing;
mod cache;
mod channel;
mod chart;
mod crawlers;
mod crypto;
mod dashboard;
mod demo;
mod disposable;
mod events;
mod favicon;
mod flags;
mod fx;
mod globe;
mod html_md;
mod icons;
mod identify;
mod imported;
mod index;
mod ingest;
mod launches;
mod links;
mod live;
mod mail;
mod markdown;
mod mcp;
mod metrics;
mod oauth;
mod onboarding;
mod partners;
mod payback;
mod providers;
mod purge;
mod query;
mod reading;
mod retention;
mod retention_page;
mod sample;
mod settings;
mod setup_emails;
mod share_card;
mod sites;
mod speed;
mod spend;
mod stack;
mod stats;
mod support;
mod sync;
mod team;
mod telegram;
mod topay;
mod ua;
mod usage;
mod verdict;
mod visitor_pages;
mod visitors;
mod waitlist;
mod waitlist_copy;
mod webhooks;
mod why;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use clap::{Parser, Subcommand};
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};

use crate::app::{AppState, Config};
use crate::cache::Cached;
use crate::events::DuckStore;

#[derive(Parser)]
#[command(name = "virling", version, about = "Revenue analytics in one binary")]
struct Cli {
    /// Directory for the SQLite and DuckDB files
    #[arg(
        long,
        env = "VIRLING_DATA",
        default_value = "./virling-data",
        global = true
    )]
    data_dir: PathBuf,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the server (default)
    Serve(Box<ServeArgs>),
    /// Add a site to track
    AddSite {
        domain: String,
        /// Owner email; the account is created if it does not exist
        #[arg(long)]
        owner: String,
        #[arg(long, default_value = "UTC")]
        timezone: String,
    },
    #[command(
        about = query::ABOUT,
        long_about = query::LONG_ABOUT,
        after_help = query::EXAMPLES
    )]
    Query(query::QueryArgs),
    /// Import daily traffic from an unzipped Plausible CSV export, as history before tracking began
    ImportPlausible {
        /// The site's domain in Virling
        domain: String,
        /// Folder holding the imported_*.csv files
        dir: PathBuf,
    },
    /// Import daily traffic from Google Analytics 4 CSV exports, as history before tracking began
    ImportGa {
        /// The site's domain in Virling
        domain: String,
        /// Folder holding the exported .csv files
        dir: PathBuf,
    },
    /// Render the sample-data demo to static HTML
    #[command(hide = true)]
    Demo {
        out: PathBuf,
        /// Seed OUT as a data directory to serve instead of exporting pages
        #[arg(long)]
        data: bool,
        /// Owner of the seeded site with --data
        #[arg(long, default_value = "maya.chen@tallybird.app")]
        email: String,
    },
    /// Time every page, API endpoint, MCP tool and ingest on the data dir, seeding the demo when empty
    #[command(hide = true)]
    Bench(bench::BenchArgs),
}

#[derive(Parser)]
struct ServeArgs {
    #[arg(long, env = "VIRLING_ADDR", default_value = "0.0.0.0:8080")]
    addr: SocketAddr,
    /// Serve the hosted marketing pages and waitlist
    #[arg(long, env = "VIRLING_MARKETING")]
    marketing: bool,
    /// Serve sign-in and the app (off during the waitlist phase)
    #[arg(long, env = "VIRLING_APP")]
    app: bool,
    /// Run as the hosted service: Agency teams can add seats past the 3 included
    #[arg(long, env = "VIRLING_HOSTED")]
    hosted: bool,
    /// 64 hex chars used to encrypt payment-provider keys. Unset: a key file is created in the data dir.
    #[arg(long, env = "VIRLING_SECRET_KEY", hide_env_values = true)]
    secret_key: Option<String>,
    /// Trust X-Forwarded-For from a reverse proxy
    #[arg(long, env = "VIRLING_TRUST_PROXY")]
    trust_proxy: bool,
    #[arg(long, env = "VIRLING_EVENTS_PER_SECOND", default_value_t = 200)]
    events_per_second: u32,
    /// Public URL of this server, used in sign-in links and script snippets
    #[arg(
        long,
        env = "VIRLING_BASE_URL",
        default_value = "http://localhost:8080"
    )]
    base_url: String,
    /// Separate https origin that serves only the MCP endpoint, such as https://mcp.example.com
    #[arg(long, env = "VIRLING_MCP_URL")]
    mcp_url: Option<String>,
    /// SMTP URL for sign-in emails, e.g. smtps://api_token:TOKEN@smtp.mx.cloudflare.net:465. Unset: links are logged.
    #[arg(long, env = "VIRLING_SMTP_URL", hide_env_values = true)]
    smtp_url: Option<String>,
    /// Cloudflare Turnstile site key for the sign-in form and the free AI checker; needs the secret too
    #[arg(long, env = "VIRLING_TURNSTILE_SITE_KEY")]
    turnstile_site_key: Option<String>,
    /// Cloudflare Turnstile secret key; needs the site key too
    #[arg(long, env = "VIRLING_TURNSTILE_SECRET", hide_env_values = true)]
    turnstile_secret: Option<String>,
    /// Site, such as virling.com, whose Virling script the sign-in page loads
    #[arg(long, env = "VIRLING_SELF_TRACK_SITE")]
    self_track_site: Option<String>,
    #[arg(
        long,
        env = "VIRLING_MAIL_FROM",
        default_value = "Virling <login@virling.com>"
    )]
    mail_from: String,
    /// Sender for waitlist confirmations; replies go here
    #[arg(
        long,
        env = "VIRLING_WAITLIST_FROM",
        default_value = "Rahul at Virling <hello@virling.com>"
    )]
    waitlist_from: String,
    /// URL of the website's applications feed, listed in the admin panel
    #[arg(long, env = "VIRLING_APPLICATIONS_URL")]
    applications_url: Option<String>,
    /// Bearer token for the applications feed
    #[arg(long, env = "VIRLING_APPLICATIONS_TOKEN", hide_env_values = true)]
    applications_token: Option<String>,
    /// OpenAI key for AI answers on every site
    #[arg(long, env = "VIRLING_OPENAI_KEY", hide_env_values = true)]
    openai_key: Option<String>,
    /// Anthropic key for AI answers on every site
    #[arg(long, env = "VIRLING_ANTHROPIC_KEY", hide_env_values = true)]
    anthropic_key: Option<String>,
    /// Perplexity key for AI answers on every site
    #[arg(long, env = "VIRLING_PERPLEXITY_KEY", hide_env_values = true)]
    perplexity_key: Option<String>,
    /// Google Gemini key for AI answers on every site
    #[arg(long, env = "VIRLING_GEMINI_KEY", hide_env_values = true)]
    gemini_key: Option<String>,
    /// OpenRouter key for AI answers on every site, used for each assistant without its own key
    #[arg(long, env = "VIRLING_OPENROUTER_KEY", hide_env_values = true)]
    openrouter_key: Option<String>,
    /// Estimated USD a month after which AI answer runs pause
    #[arg(long, env = "VIRLING_AI_ANSWERS_BUDGET_USD")]
    ai_answers_budget_usd: Option<f64>,
    /// Dodo Payments API key for the hosted plans; needs --hosted and the product IDs below
    #[arg(long, env = "VIRLING_DODO_API_KEY", hide_env_values = true)]
    dodo_api_key: Option<String>,
    /// https://test.dodopayments.com for test mode
    #[arg(
        long,
        env = "VIRLING_DODO_API_URL",
        default_value = "https://live.dodopayments.com"
    )]
    dodo_api_url: String,
    /// Signing secret of the Dodo webhook pointed at /api/webhooks/dodo
    #[arg(long, env = "VIRLING_DODO_WEBHOOK_SECRET", hide_env_values = true)]
    dodo_webhook_secret: Option<String>,
    #[arg(long, env = "VIRLING_DODO_PERSONAL_PRODUCT")]
    dodo_personal_product: Option<String>,
    #[arg(long, env = "VIRLING_DODO_AGENCY_PRODUCT")]
    dodo_agency_product: Option<String>,
    /// Personal at the old $19 price, whose subscribers move to the new price at renewal
    #[arg(long, env = "VIRLING_DODO_PERSONAL_OLD_PRODUCT")]
    dodo_personal_old_product: Option<String>,
    /// Agency at the old $79 price, whose subscribers move to the new price at renewal
    #[arg(long, env = "VIRLING_DODO_AGENCY_OLD_PRODUCT")]
    dodo_agency_old_product: Option<String>,
    /// Add-on billed for each Agency user past the 3 included
    #[arg(long, env = "VIRLING_DODO_SEAT_ADDON")]
    dodo_seat_addon: Option<String>,
    /// Personal at the founding price, $9 a month
    #[arg(long, env = "VIRLING_DODO_PERSONAL_FOUNDING_PRODUCT")]
    dodo_personal_founding_product: Option<String>,
    /// Agency at the founding price, $29 a month
    #[arg(long, env = "VIRLING_DODO_AGENCY_FOUNDING_PRODUCT")]
    dodo_agency_founding_product: Option<String>,
    /// virling.com lookup of founding pre-orders by email
    #[arg(
        long,
        env = "VIRLING_FOUNDERS_URL",
        default_value = "https://virling.com/api/founders"
    )]
    founders_url: String,
    /// Bearer token for the founders lookup, the worker's FOUNDERS_TOKEN
    #[arg(long, env = "VIRLING_FOUNDERS_TOKEN", hide_env_values = true)]
    founders_token: Option<String>,
    /// AppSumo partner API key, which signs its webhooks; needs --hosted and the OAuth keys below
    #[arg(long, env = "VIRLING_APPSUMO_API_KEY", hide_env_values = true)]
    appsumo_api_key: Option<String>,
    #[arg(long, env = "VIRLING_APPSUMO_CLIENT_ID")]
    appsumo_client_id: Option<String>,
    #[arg(long, env = "VIRLING_APPSUMO_CLIENT_SECRET", hide_env_values = true)]
    appsumo_client_secret: Option<String>,
    /// AppSumo tier number sold as the Personal lifetime plan
    #[arg(long, env = "VIRLING_APPSUMO_PERSONAL_TIER", default_value_t = 1)]
    appsumo_personal_tier: i64,
    /// AppSumo tier number sold as the Agency lifetime plan
    #[arg(long, env = "VIRLING_APPSUMO_AGENCY_TIER", default_value_t = 2)]
    appsumo_agency_tier: i64,
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[allow(unsafe_code)]
unsafe extern "C" {
    fn mallopt(param: i32, value: i32) -> i32;
}

fn main() -> anyhow::Result<()> {
    // M_ARENA_MAX = 2: glibc's per-thread arenas otherwise keep freed memory, about doubling RSS under load.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    #[allow(unsafe_code)]
    unsafe {
        mallopt(-8, 2);
    }
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(start())
}

async fn start() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let cli = Cli::parse();
    if let Some(Command::Demo { out, data, email }) = &cli.command {
        return if *data {
            demo::data(out, email).await
        } else {
            demo::export(out).await
        };
    }
    if let Some(Command::Bench(args)) = cli.command {
        return bench::run(&cli.data_dir, args).await;
    }
    if let Some(Command::Query(args)) = cli.command {
        match query::run(args).await {
            Ok(out) => print!("{out}"),
            Err(err) => {
                eprintln!("error: {err:#}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    std::fs::create_dir_all(&cli.data_dir)
        .with_context(|| format!("creating {}", cli.data_dir.display()))?;
    let db = open_sqlite(&cli.data_dir).await?;

    let command = match cli.command {
        Some(c) => c,
        None => Command::Serve(Box::new(ServeArgs::parse_from(["serve"]))),
    };
    match command {
        Command::Serve(args) => {
            let billing = match args.dodo_api_key {
                Some(api_key) if args.hosted => {
                    let need = |v: Option<String>, flag: &str| {
                        v.with_context(|| format!("--dodo-api-key needs {flag}"))
                    };
                    Some(billing::Dodo {
                        api_url: args.dodo_api_url.trim_end_matches('/').to_string(),
                        api_key,
                        webhook_secret: need(args.dodo_webhook_secret, "--dodo-webhook-secret")?,
                        personal: need(args.dodo_personal_product, "--dodo-personal-product")?,
                        agency: need(args.dodo_agency_product, "--dodo-agency-product")?,
                        seat: need(args.dodo_seat_addon, "--dodo-seat-addon")?,
                        personal_old: args.dodo_personal_old_product,
                        agency_old: args.dodo_agency_old_product,
                        personal_founding: need(
                            args.dodo_personal_founding_product,
                            "--dodo-personal-founding-product",
                        )?,
                        agency_founding: need(
                            args.dodo_agency_founding_product,
                            "--dodo-agency-founding-product",
                        )?,
                        founders_url: args.founders_url,
                        founders_token: need(args.founders_token, "--founders-token")?,
                    })
                }
                Some(_) => anyhow::bail!("--dodo-api-key needs --hosted"),
                None => None,
            };
            let appsumo = match (args.appsumo_api_key, args.hosted) {
                (Some(api_key), true) => Some(appsumo::AppSumo {
                    api_key,
                    client_id: args.appsumo_client_id.unwrap_or_else(|| {
                        tracing::warn!(
                            "AppSumo redemption is off until --appsumo-client-id is set"
                        );
                        String::new()
                    }),
                    client_secret: args.appsumo_client_secret.unwrap_or_default(),
                    personal_tier: args.appsumo_personal_tier,
                    agency_tier: args.appsumo_agency_tier,
                    oauth_url: "https://appsumo.com".into(),
                    api_url: "https://api.licensing.appsumo.com".into(),
                }),
                (Some(_), false) => anyhow::bail!("--appsumo-api-key needs --hosted"),
                (None, _) => None,
            };
            let events = Cached::new(DuckStore::open(&cli.data_dir.join("events.duckdb"))?);
            let config = Config {
                marketing: args.marketing,
                app: args.app,
                trust_proxy: args.trust_proxy,
                events_per_second: args.events_per_second,
                base_url: args.base_url.trim_end_matches('/').to_string(),
                mcp_url: args
                    .mcp_url
                    .map(|u| u.trim_end_matches('/').to_string())
                    .map(|u| match url::Url::parse(&u) {
                        Ok(p) if p.scheme() == "https" && p.path() == "/" => Ok(u),
                        _ => Err(anyhow::anyhow!(
                            "VIRLING_MCP_URL must be an https origin without a path"
                        )),
                    })
                    .transpose()?,
                waitlist_from: args.waitlist_from,
                hosted: args.hosted,
                ai_keys: answers::ServerKeys(
                    [
                        args.openai_key,
                        args.anthropic_key,
                        args.perplexity_key,
                        args.gemini_key,
                    ],
                    args.openrouter_key,
                ),
                ai_budget_usd: args.ai_answers_budget_usd,
                turnstile: args.turnstile_site_key.zip(args.turnstile_secret).map(
                    |(site_key, secret)| app::Turnstile {
                        site_key,
                        secret,
                        verify_url: auth::TURNSTILE_VERIFY_URL.into(),
                    },
                ),
                billing,
                appsumo,
                self_track_site: args.self_track_site.filter(|s| !s.trim().is_empty()),
            };
            let mailer = mail::Mailer::new(args.smtp_url.as_deref(), &args.mail_from)?;
            let vault = crypto::Vault::load(&cli.data_dir, args.secret_key.as_deref())?;
            let app_enabled = config.app;
            let mut state = AppState::new(config, db, Arc::new(events), mailer, vault);
            state.admin = Arc::new(admin::Settings::new(
                args.applications_url,
                args.applications_token,
            ));
            if app_enabled {
                tokio::spawn(sync::run(state.clone()));
                tokio::spawn(telegram::run(state.clone()));
                tokio::spawn(webhooks::run(state.clone()));
                tokio::spawn(alerts::run(state.clone()));
                tokio::spawn(speed::run(state.clone()));
                if state.config.hosted {
                    tokio::spawn(setup_emails::run(state.clone()));
                }
                tokio::spawn(answers::run(state.clone()));
                favicon::spawn_sources(state.clone());
                tokio::spawn(dashboard::schedule::run(state.clone()));
                if state.config.billing.is_some() {
                    tokio::spawn(billing::run(state.clone()));
                }
                if state.config.hosted {
                    tokio::spawn(usage::run(state.clone()));
                }
            }
            let listener = tokio::net::TcpListener::bind(args.addr)
                .await
                .with_context(|| format!("binding {}", args.addr))?;
            tracing::info!(
                "listening on http://{}, data in {}",
                args.addr,
                cli.data_dir.display()
            );
            axum::serve(
                listener,
                app::router(state).into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(async {
                tokio::signal::ctrl_c().await.ok();
            })
            .await?;
        }
        Command::AddSite {
            domain,
            owner,
            timezone,
        } => {
            let domain = sites::normalize_domain(&domain).context("not a valid domain")?;
            let owner = owner.trim().to_ascii_lowercase();
            anyhow::ensure!(waitlist::valid_email(&owner), "not a valid email");
            let account = sites::find_or_create_account(&db, &owner).await?;
            sites::create_site(&db, &account, &domain, &timezone).await?;
            println!(
                "Added {domain}. Script tag:\n<script defer src=\"https://YOUR-VIRLING-HOST/v.js\" data-site=\"{domain}\"></script>"
            );
        }
        Command::ImportPlausible { domain, dir } => {
            let rows = imported::plausible(&dir)?;
            anyhow::ensure!(
                !rows.is_empty(),
                "no imported_*.csv files in {}",
                dir.display()
            );
            import_history(&db, &cli.data_dir, &domain, rows).await?
        }
        Command::ImportGa { domain, dir } => {
            let (rows, skipped) = imported::google_analytics(&dir)?;
            for why in &skipped {
                eprintln!("skipped {why}");
            }
            anyhow::ensure!(
                !rows.is_empty(),
                "no Google Analytics CSV export with a Date column in {}",
                dir.display()
            );
            import_history(&db, &cli.data_dir, &domain, rows).await?
        }
        Command::Demo { .. } | Command::Query(_) | Command::Bench(_) => {
            unreachable!("handled before the data dir is opened")
        }
    }
    Ok(())
}

/// Replaces a site's imported history with `rows` and says how many daily rows were kept.
async fn import_history(
    db: &SqlitePool,
    data_dir: &std::path::Path,
    domain: &str,
    rows: Vec<imported::Imported>,
) -> anyhow::Result<()> {
    let domain = sites::normalize_domain(domain).context("not a valid domain")?;
    let site: String = sqlx::query_scalar("SELECT id FROM sites WHERE domain = ?")
        .bind(&domain)
        .fetch_optional(db)
        .await?
        .with_context(|| format!("no site {domain}; add it first"))?;
    let events = DuckStore::open(&data_dir.join("events.duckdb"))?;
    let kept = events.replace_imported(&site, &rows)?;
    println!("Imported {kept} daily rows for {domain}.");
    Ok(())
}

async fn open_sqlite(dir: &std::path::Path) -> anyhow::Result<SqlitePool> {
    let options = SqliteConnectOptions::new()
        .filename(dir.join("virling.sqlite"))
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::sync::Arc;

    use axum::body::Body;
    use axum::extract::connect_info::MockConnectInfo;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    use crate::app::{AppState, Config, router};
    use crate::events::{DuckStore, Event, EventStore, Payment};
    use crate::stats::{PaymentFilter, Period};

    const UA: &str = "Mozilla/5.0 (Macintosh) AppleWebKit/605 Version/17.0 Safari/605.1";

    async fn setup() -> (tempfile::TempDir, AppState, Arc<DuckStore>) {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::open_sqlite(dir.path()).await.unwrap();
        let account = crate::sites::find_or_create_account(&db, "me@example.com")
            .await
            .unwrap();
        crate::sites::create_site(&db, &account, "example.com", "UTC")
            .await
            .unwrap();
        let store = Arc::new(DuckStore::open(&dir.path().join("events.duckdb")).unwrap());
        let config = Config {
            marketing: true,
            app: true,
            trust_proxy: false,
            events_per_second: 200,
            base_url: "http://localhost:8080".into(),
            mcp_url: None,
            waitlist_from: "Rahul at Virling <hello@virling.com>".into(),
            hosted: false,
            ai_keys: Default::default(),
            ai_budget_usd: None,
            turnstile: None,
            billing: None,
            self_track_site: None,
            appsumo: None,
        };
        let state = AppState::new(
            config,
            db,
            store.clone(),
            crate::mail::Mailer::Capture(Default::default()),
            crate::crypto::Vault::load(dir.path(), None).unwrap(),
        );
        (dir, state, store)
    }

    async fn post(state: &AppState, body: &str, ua: &str) -> StatusCode {
        let app = router(state.clone())
            .layer(MockConnectInfo(SocketAddr::from(([162, 158, 0, 7], 5555))));
        let req = Request::post("/api/event")
            .header("user-agent", ua)
            .header("cf-ipcountry", "de")
            .body(Body::from(body.to_string()))
            .unwrap();
        app.oneshot(req).await.unwrap().status()
    }

    #[tokio::test]
    async fn ingest_answers_busy_when_every_write_slot_is_taken() {
        let (_dir, state, store) = setup().await;
        let slots = state
            .writes
            .clone()
            .acquire_many_owned(crate::ingest::WRITES as u32)
            .await
            .unwrap();
        let body = r#"{"n":"pageview","u":"https://example.com/","s":"example.com","v":"vbusy0001","w":1280}"#;
        let app = router(state.clone())
            .layer(MockConnectInfo(SocketAddr::from(([162, 158, 0, 7], 5555))));
        let req = Request::post("/api/event")
            .header("user-agent", UA)
            .body(Body::from(body))
            .unwrap();
        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(res.headers()["retry-after"], "1");
        assert_eq!(res.headers()["access-control-allow-origin"], "*");
        let site = site_id(&state).await;
        assert_eq!(store.count_events(&site).unwrap(), 0);
        drop(slots);
        assert_eq!(post(&state, body, UA).await, StatusCode::ACCEPTED);
        assert_eq!(store.count_events(&site).unwrap(), 1);
    }

    #[tokio::test]
    async fn reads_carry_web_vitals_of_the_page_load() {
        let (_dir, state, store) = setup().await;
        let read = |path: &str, p: &str| {
            format!(
                r#"{{"n":"read","u":"https://example.com{path}","s":"example.com","v":"vvitals01","e":12,"x":40,"p":{p}}}"#
            )
        };
        for (path, p) in [
            ("/pricing", "[3120.6,248,90.4]"),
            ("/", "[0,0,0]"),
            ("/docs", "[1800,null,0]"),
            ("/blog", "\"fast\""),
        ] {
            post(&state, &read(path, p), UA).await;
        }
        let today = time::OffsetDateTime::now_utc().date();
        let period = Period {
            from: today,
            to: today,
            tz: "UTC".into(),
        };
        let site = site_id(&state).await;
        let speed = store.speed(&site, &period).unwrap();
        crate::speed::refresh(&state.db, &state.events)
            .await
            .unwrap();
        let card = crate::speed::stored(&state.db, &site).await.unwrap();
        assert_eq!(card, speed, "the stored card holds the same loads");
        let rows: Vec<(&str, Option<f64>, Option<f64>)> = speed
            .rows
            .iter()
            .map(|r| (r.path.as_str(), r.lcp, r.cls))
            .collect();
        assert_eq!(
            rows,
            [("/pricing", Some(3120.0), Some(90.0))],
            "no LCP, a null or a malformed value stores no vitals"
        );
        assert_eq!(store.reading(&site, &period).unwrap().len(), 3);
    }

    #[tokio::test]
    async fn browser_errors_are_stored_scrubbed_capped_and_expire() {
        let (_dir, state, store) = setup().await;
        let site = site_id(&state).await;
        let err = |m: &str| {
            format!(
                r#"{{"n":"error","u":"https://example.com/app?id=7","s":"example.com","v":"verrors01","g":"{m}","f":"https://example.com/app.js?v=3","x":12}}"#
            )
        };
        let one = err("Failed https://api.x.com/a?token=s3cret for ann@x.com");
        assert_eq!(post(&state, &one, UA).await, StatusCode::ACCEPTED);
        let batch: Vec<String> = (0..8).map(|i| err(&format!("boom {i}"))).collect();
        post(&state, &format!("[{}]", batch.join(",")), UA).await;
        post(&state, &err(" "), UA).await;
        let rows = || -> Vec<(String, String, String, String, u32)> {
            let conn = store.conn_for_test();
            let mut stmt = conn
                .prepare("SELECT visitor_id, path, message, source, line FROM js_errors ORDER BY message")
                .unwrap();
            stmt.query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect()
        };
        let stored = rows();
        assert_eq!(
            stored.len(),
            6,
            "one request stores at most 5 errors, a blank one none"
        );
        assert_eq!(
            stored[0],
            (
                "verrors01".into(),
                "/app".into(),
                "Failed https://api.x.com/a for [email]".into(),
                "https://example.com/app.js".into(),
                12
            )
        );
        assert_eq!(
            store.count_events(&site).unwrap(),
            0,
            "errors are not visits"
        );
        store
            .conn_for_test()
            .execute_batch(
                "UPDATE js_errors SET ts = now() - INTERVAL 31 DAY WHERE message LIKE 'boom%'",
            )
            .unwrap();
        post(&state, &err("later"), UA).await;
        assert_eq!(rows().len(), 2, "errors older than 30 days are dropped");
        store.purge_site(&site).unwrap();
        assert!(rows().is_empty());
    }

    #[tokio::test]
    async fn identify_keeps_only_a_hash_of_the_email() {
        let (_dir, state, _store) = setup().await;
        let mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36";
        let body = r#"{"n":"identify","u":"https://example.com/signup","s":"example.com","v":"vsignup01","m":" Ann@Example.com"}"#;
        assert_eq!(post(&state, body, mac).await, StatusCode::ACCEPTED);
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT visitor_id, email_hash FROM visitor_emails")
                .fetch_all(&state.db)
                .await
                .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "vsignup01");
        assert!(rows[0].1.len() == 64 && !rows[0].1.contains("ann"));
        let other = r#"{"n":"identify","u":"https://example.com/","s":"example.com","v":"vother01","m":"ann@example.com"}"#;
        assert_eq!(post(&state, other, mac).await, StatusCode::ACCEPTED);
        let owner: String = sqlx::query_scalar("SELECT visitor_id FROM visitor_emails")
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert_eq!(
            owner, "vsignup01",
            "a later identify cannot take the email over"
        );
    }

    #[tokio::test]
    async fn oversized_site_names_are_dropped_and_not_cached() {
        let (_dir, state, _store) = setup().await;
        let long = "a".repeat(100_000);
        let body = format!(
            r#"{{"n":"pageview","u":"https://example.com/","s":"{long}","v":"vlong01","w":1440}}"#
        );
        post(&state, &body, UA).await;
        assert!(state.sites.by_domain(&state.db, &long).await.is_none());
        assert_eq!(
            state.sites.len(),
            0,
            "no cache entry for a name that cannot be a domain"
        );
    }

    #[tokio::test]
    async fn automated_browsers_are_kept_out_of_visits() {
        let (_dir, state, store) = setup().await;
        let linux = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";
        let mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36";
        let page = |extra: &str, v: &str| {
            format!(
                r#"{{"n":"pageview","u":"https://example.com/","s":"example.com","v":"{v}"{extra}}}"#
            )
        };
        for (extra, v, ua) in [
            (r#","w":1280,"b":true"#, "vplaywright1", linux),
            (r#","w":0"#, "vnoscreen01", linux),
            (r#","w":800,"d":1"#, "vheadlessmac", mac),
        ] {
            assert_eq!(
                post(&state, &page(extra, v), ua).await,
                StatusCode::ACCEPTED
            );
        }
        assert!(store.dump().is_empty(), "flagged visits are not events");
        let site: String = sqlx::query_scalar("SELECT id FROM sites WHERE domain = 'example.com'")
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert_eq!(store.bots_filtered(&site, 30).unwrap(), 3);
        assert_eq!(
            post(&state, &page(r#","w":1280"#, "vlinuxdesk1"), linux).await,
            StatusCode::ACCEPTED
        );
        assert_eq!(
            post(&state, &page(r#","w":960,"d":1.5"#, "vzoomedmac1"), mac).await,
            StatusCode::ACCEPTED
        );
        assert_eq!(
            store.dump().len(),
            2,
            "a Linux desktop and a zoomed Mac count"
        );
    }

    #[tokio::test]
    async fn time_zone_gives_the_country_when_no_header_does() {
        let (_dir, state, store) = setup().await;
        let hit = |path: &str, zone: &str| {
            format!(
                r#"{{"n":"pageview","u":"https://example.com/{path}","s":"example.com","w":1280,"z":"{zone}"}}"#
            )
        };
        assert_eq!(
            post(&state, &hit("a", "Asia/Calcutta"), UA).await,
            StatusCode::ACCEPTED
        );
        let direct = |body: String| {
            let app = router(state.clone())
                .layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, 9], 5555))));
            let req = Request::post("/api/event")
                .header("user-agent", UA)
                .body(Body::from(body))
                .unwrap();
            async move { app.oneshot(req).await.unwrap().status() }
        };
        for (path, zone) in [
            ("b", "Asia/Calcutta"),
            ("c", "Europe/Copenhagen"),
            ("d", "Mars/Base"),
        ] {
            assert_eq!(direct(hit(path, zone)).await, StatusCode::ACCEPTED);
        }
        let countries: Vec<(String, Option<String>)> =
            store.dump().into_iter().map(|r| (r.0, r.5)).collect();
        assert_eq!(
            countries,
            [
                ("/a".to_string(), Some("DE".to_string())),
                ("/b".to_string(), Some("IN".to_string())),
                ("/c".to_string(), Some("DK".to_string())),
                ("/d".to_string(), None),
            ],
            "the header wins, then the time zone, and an unknown zone gives none"
        );
    }

    #[tokio::test]
    async fn revenuecat_webhook_checks_its_header() {
        let (_dir, state, store) = setup().await;
        let site = site_id(&state).await;
        let (key, key_nonce) = state.vault.encrypt("sk_fixture_key").unwrap();
        let (hook, hook_nonce) = state.vault.encrypt("rc_secret_1234").unwrap();
        sqlx::query(
            "INSERT INTO integrations (id, site_id, provider, key_ciphertext, key_nonce, created_at, webhook_ciphertext, webhook_nonce)
             VALUES ('rc', ?, 'revenuecat', ?, ?, 1, ?, ?)",
        )
        .bind(&site)
        .bind(key)
        .bind(key_nonce)
        .bind(hook)
        .bind(hook_nonce)
        .execute(&state.db)
        .await
        .unwrap();
        let body = include_str!("providers/fixtures/revenuecat_webhook.json");
        let send = |auth: &'static str| {
            let app = router(state.clone())
                .layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, 9], 5555))));
            let req = Request::post(format!("/api/webhooks/revenuecat/{site}"))
                .header("authorization", auth)
                .body(Body::from(body))
                .unwrap();
            async move { app.oneshot(req).await.unwrap().status() }
        };
        assert_eq!(send("rc_secret_9999").await, StatusCode::UNAUTHORIZED);
        assert_eq!(send("rc_secret_1234").await, StatusCode::NO_CONTENT);
        let period = Period {
            from: time::macros::date!(2026 - 08 - 01),
            to: time::macros::date!(2026 - 08 - 31),
            tz: "UTC".into(),
        };
        let rows: Vec<(String, Option<String>)> = store
            .payment_list(&site, &period, PaymentFilter::All, 10, 0)
            .unwrap()
            .rows
            .into_iter()
            .map(|p| (p.provider_payment_id, p.visitor_id))
            .collect();
        assert_eq!(
            rows,
            [("170000123456789".to_string(), Some("vid_rc".to_string()))]
        );
    }

    #[tokio::test]
    async fn lemonsqueezy_webhook_attaches_the_visitor() {
        let (_dir, state, store) = setup().await;
        let site = site_id(&state).await;
        let secret = "whsec_fixture_1234";
        let (key, key_nonce) = state.vault.encrypt("ls_fixture_key").unwrap();
        let (hook, hook_nonce) = state.vault.encrypt(secret).unwrap();
        sqlx::query(
            "INSERT INTO integrations (id, site_id, provider, key_ciphertext, key_nonce, created_at, webhook_ciphertext, webhook_nonce)
             VALUES ('ls', ?, 'lemonsqueezy', ?, ?, 1, ?, ?)",
        )
        .bind(&site)
        .bind(key)
        .bind(key_nonce)
        .bind(hook)
        .bind(hook_nonce)
        .execute(&state.db)
        .await
        .unwrap();
        let body = include_str!("providers/fixtures/lemonsqueezy_webhook_order.json");
        let send = |site: String, signature: String| {
            let app = router(state.clone())
                .layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, 9], 5555))));
            let req = Request::post(format!("/api/webhooks/lemonsqueezy/{site}"))
                .header("x-signature", signature)
                .body(Body::from(body))
                .unwrap();
            async move { app.oneshot(req).await.unwrap().status() }
        };
        let signed = crate::providers::lemonsqueezy::signature(secret, body.as_bytes());
        assert_eq!(
            send(site.clone(), "0".repeat(64)).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            send("other".into(), signed.clone()).await,
            StatusCode::NOT_FOUND
        );
        assert_eq!(send(site.clone(), signed).await, StatusCode::NO_CONTENT);

        let period = Period {
            from: time::macros::date!(2026 - 10 - 01),
            to: time::macros::date!(2026 - 10 - 31),
            tz: "UTC".into(),
        };
        let visitor = || {
            store
                .payment_list(&site, &period, PaymentFilter::All, 10, 0)
                .unwrap()
                .rows
                .into_iter()
                .map(|p| (p.provider_payment_id, p.visitor_id))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            visitor(),
            [("order_104".to_string(), Some("v_8c1f2e".to_string()))]
        );
        let body: serde_json::Value = serde_json::from_str(body).unwrap();
        let without_custom_data = serde_json::json!({ "meta": {}, "data": body["data"] });
        let polled = crate::providers::lemonsqueezy::webhook_payment(
            without_custom_data.to_string().as_bytes(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(polled.visitor_id, None);
        store
            .upsert_payments(&[Payment {
                site_id: site.clone(),
                provider: "lemonsqueezy".into(),
                provider_payment_id: polled.provider_payment_id,
                ts: polled.ts,
                amount: polled.amount,
                currency: polled.currency,
                amount_usd: None,
                refunded: polled.refunded,
                status: polled.status,
                visitor_id: polled.visitor_id,
                customer_id: polled.customer_id,
                is_renewal: polled.is_renewal,
                plan: polled.plan,
            }])
            .unwrap();
        assert_eq!(
            visitor(),
            [("order_104".to_string(), Some("v_8c1f2e".to_string()))],
            "a poll without custom data keeps the webhook's visitor"
        );
    }

    #[tokio::test]
    async fn tagged_ai_source_stands_in_for_missing_referrer() {
        let (_dir, state, store) = setup().await;
        let body = r#"{"n":"pageview","u":"https://example.com/?utm_source=chatgpt.com","s":"example.com","w":800}"#;
        assert_eq!(post(&state, body, UA).await, StatusCode::ACCEPTED);
        let rows = store.dump();
        assert_eq!(
            (rows[0].1.as_str(), rows[0].2.as_deref()),
            ("AI", Some("chatgpt.com"))
        );
    }

    #[tokio::test]
    async fn ai_crawlers_count_as_crawler_hits_not_visitors() {
        let (_dir, state, store) = setup().await;
        let body =
            r#"{"n":"pageview","u":"https://example.com/pricing","s":"example.com","w":800}"#;
        let ua = "Mozilla/5.0 (compatible; ClaudeBot/1.0; +claudebot@anthropic.com)";
        assert_eq!(post(&state, body, ua).await, StatusCode::ACCEPTED);
        assert_eq!(
            post(&state, body, "Googlebot/2.1").await,
            StatusCode::ACCEPTED
        );
        assert!(store.dump().is_empty());
        let hits: Vec<(String, String, i64)> =
            sqlx::query_as("SELECT bot, path, hits FROM crawler_pages")
                .fetch_all(&state.db)
                .await
                .unwrap();
        assert_eq!(hits, [("ClaudeBot".into(), "/pricing".into(), 1)]);
    }

    #[tokio::test]
    async fn records_exits_and_leaves_inside_a_session() {
        let (_dir, state, store) = setup().await;
        let vid = "0b7c2d1e-aaaa-bbbb-cccc-1234567890ab";
        let ev = |n: &str, g: &str| {
            format!(
                r#"{{"n":"{n}","u":"https://example.com/docs","s":"example.com","v":"{vid}","w":1440,"g":"{g}"}}"#
            )
        };
        // Without a live session, exits and leaves are dropped.
        assert_eq!(
            post(&state, &ev("leave", ""), UA).await,
            StatusCode::ACCEPTED
        );
        assert_eq!(
            post(&state, &ev("pageview", ""), UA).await,
            StatusCode::ACCEPTED
        );
        for (n, g) in [
            ("exit", "https://github.com/virling/virling?tab=readme#top"),
            ("exit", "https://www.example.com/pricing"),
            ("exit", "mailto:hi@example.com"),
            ("exit", ""),
            ("leave", ""),
        ] {
            assert_eq!(post(&state, &ev(n, g), UA).await, StatusCode::ACCEPTED);
        }
        let rows = store.dump();
        let kinds: Vec<(&str, Option<&str>)> = rows
            .iter()
            .map(|r| (r.3.as_str(), r.4.as_deref()))
            .collect();
        assert_eq!(
            kinds,
            [
                ("pageview", None),
                ("exit", Some("github.com/virling/virling")),
                ("leave", None)
            ],
            "same-site, non-web and empty exits are dropped: {rows:?}"
        );
    }

    #[tokio::test]
    async fn consent_keeps_the_visit_under_one_id() {
        let (_dir, state, store) = setup().await;
        sqlx::query("UPDATE sites SET cookieless = 1, consent = 1 WHERE domain = 'example.com'")
            .execute(&state.db)
            .await
            .unwrap();
        let page = |path: &str, v: &str| {
            format!(
                r#"{{"n":"pageview","u":"https://example.com{path}","s":"example.com","w":1440{v}}}"#
            )
        };
        let consent = || async {
            let app = router(state.clone())
                .layer(MockConnectInfo(SocketAddr::from(([162, 158, 0, 7], 5555))));
            let req = Request::get("/api/event?consent=example.com")
                .header("user-agent", UA)
                .body(Body::empty())
                .unwrap();
            let res = app.oneshot(req).await.unwrap();
            assert_eq!(
                res.headers()["content-type"],
                "text/javascript; charset=utf-8"
            );
            body_text(res).await
        };
        assert_eq!(post(&state, &page("/", ""), UA).await, StatusCode::ACCEPTED);
        let js = consent().await;
        let id = js.split('"').nth(1).unwrap().to_string();
        assert!(id.starts_with("c-") && js.contains("virling_vid="), "{js}");
        let v = format!(r#","v":"{id}""#);
        assert_eq!(
            post(&state, &page("/pricing", &v), UA).await,
            StatusCode::ACCEPTED
        );
        let rows: Vec<(String, String)> = {
            let conn = store.conn_for_test();
            let mut stmt = conn
                .prepare("SELECT visitor_id, session_id FROM events ORDER BY ts")
                .unwrap();
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], rows[1], "same visitor and visit across consent");
        assert_eq!(rows[0].0, id);

        sqlx::query("UPDATE sites SET consent = 0 WHERE domain = 'example.com'")
            .execute(&state.db)
            .await
            .unwrap();
        state.sites.invalidate("example.com");
        assert_eq!(consent().await, "", "plain cookieless sets nothing");
    }

    #[tokio::test]
    async fn ingests_and_classifies_events() {
        let (_dir, state, store) = setup().await;
        let vid = "0b7c2d1e-aaaa-bbbb-cccc-1234567890ab";
        let batch = format!(
            r#"[
            {{"n":"pageview","u":"https://www.example.com/pricing?utm_source=newsletter&utm_medium=email","r":"https://mail.google.com/","s":"example.com","v":"{vid}","w":1440}},
            {{"n":"pageview","u":"https://example.com/","r":"https://news.ycombinator.com/item?id=1","s":"example.com","v":"{vid}","w":390}},
            {{"n":"goal","u":"https://example.com/signup","r":"https://example.com/","s":"example.com","v":"{vid}","w":390,"g":"signup"}},
            {{"n":"pageview","u":"https://evil.io/","s":"example.com","w":390}},
            {{"n":"pageview","u":"https://other.com/","s":"other.com","w":390}},
            {{"n":"goal","u":"https://example.com/","s":"example.com","w":390}}
        ]"#
        );
        assert_eq!(post(&state, &batch, UA).await, StatusCode::ACCEPTED);
        assert_eq!(post(&state, r#"{"n":"pageview","u":"https://example.com/docs","r":"https://chatgpt.com/","s":"example.com","w":800}"#, UA).await, StatusCode::ACCEPTED);
        assert_eq!(
            post(
                &state,
                r#"{"n":"pageview","u":"https://example.com/","s":"example.com"}"#,
                "Googlebot/2.1"
            )
            .await,
            StatusCode::ACCEPTED
        );
        assert_eq!(post(&state, "nope", UA).await, StatusCode::BAD_REQUEST);

        let rows = store.dump();
        assert_eq!(
            rows.len(),
            4,
            "foreign host, unknown site, nameless goal and bot are dropped: {rows:?}"
        );
        let by_path = |p: &str| rows.iter().find(|r| r.0 == p).unwrap().clone();

        let pricing = by_path("/pricing");
        assert_eq!(
            (pricing.1.as_str(), pricing.5.as_deref(), pricing.6.as_str()),
            ("Email", Some("DE"), "Desktop")
        );
        let home = by_path("/");
        assert_eq!(
            (home.1.as_str(), home.2.as_deref(), home.6.as_str()),
            ("Communities", Some("news.ycombinator.com"), "Mobile")
        );
        let goal = by_path("/signup");
        assert_eq!(
            (
                goal.1.as_str(),
                goal.2.as_deref(),
                goal.3.as_str(),
                goal.4.as_deref()
            ),
            ("Direct", None, "goal", Some("signup"))
        );
        let docs = by_path("/docs");
        assert_eq!((docs.1.as_str(), docs.6.as_str()), ("AI", "Tablet"));
        assert!(
            docs.7.starts_with("c-"),
            "no visitor ID falls back to a cookieless hash"
        );
        let site_id: String =
            sqlx::query_scalar("SELECT id FROM sites WHERE domain = 'example.com'")
                .fetch_one(&state.db)
                .await
                .unwrap();
        assert_eq!(store.count_events(&site_id).unwrap(), 4);
    }

    #[tokio::test]
    async fn waitlist_dedupes_and_validates() {
        let (_dir, state, _store) = setup().await;
        let send = |body: &'static str| {
            let app = router(state.clone());
            async move {
                let req = Request::post("/api/waitlist")
                    .header("content-type", "application/json")
                    .body(Body::from(body))
                    .unwrap();
                app.oneshot(req).await.unwrap().status()
            }
        };
        assert_eq!(
            send(r#"{"email":"A@b.co","wedge":"agency","clients":"6 to 15 clients"}"#).await,
            StatusCode::OK
        );
        assert_eq!(
            send(r#"{"email":"a@b.co","wedge":"agency"}"#).await,
            StatusCode::OK
        );
        assert_eq!(
            send(r#"{"email":"bad","wedge":"agency"}"#).await,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            send(r#"{"email":"a@b.co","wedge":"other"}"#).await,
            StatusCode::BAD_REQUEST
        );
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM waitlist")
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert_eq!(n, 1);
    }

    fn sent(state: &AppState) -> Vec<(String, String, String)> {
        match &*state.mailer {
            crate::mail::Mailer::Capture(m) => m.lock().unwrap().clone(),
            _ => unreachable!(),
        }
    }

    async fn make_agency(state: &AppState) {
        sqlx::query("UPDATE accounts SET account_type = 'agency'")
            .execute(&state.db)
            .await
            .unwrap();
    }

    fn link_in(text: &str, prefix: &str) -> String {
        let start = text.find(prefix).expect("link in email");
        text[start..].split_whitespace().next().unwrap().to_string()
    }

    async fn call(state: &AppState, req: Request<Body>) -> axum::response::Response {
        router(state.clone())
            .layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, 7], 5555))))
            .oneshot(req)
            .await
            .unwrap()
    }

    async fn body_text(res: axum::response::Response) -> String {
        String::from_utf8(
            axum::body::to_bytes(res.into_body(), 1 << 20)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap()
    }

    fn form(uri: &str, body: String, cookie: Option<&str>) -> Request<Body> {
        let mut b = Request::post(uri).header("content-type", "application/x-www-form-urlencoded");
        if let Some(c) = cookie {
            b = b.header("cookie", c);
        }
        b.body(Body::from(body)).unwrap()
    }

    #[tokio::test]
    async fn pages_cannot_be_framed_except_share_pages() {
        let (_dir, state, _store) = setup().await;
        let res = call(&state, get("/login", None)).await;
        assert!(
            res.headers()["content-security-policy"]
                .to_str()
                .unwrap()
                .contains("frame-ancestors 'none'")
        );
        assert_eq!(res.headers()["x-content-type-options"], "nosniff");
        let res = call(&state, get("/share/example.com/globe", None)).await;
        assert!(!res.headers().contains_key("content-security-policy"));
    }

    #[tokio::test]
    async fn sign_in_forms_posted_from_another_site_are_refused() {
        let (_dir, state, _store) = setup().await;
        for (name, value) in [
            ("origin", "https://evil.example"),
            ("sec-fetch-site", "cross-site"),
        ] {
            for path in ["/auth/verify", "/invite"] {
                let req = Request::post(path)
                    .header("content-type", "application/x-www-form-urlencoded")
                    .header(name, value)
                    .body(Body::from("token=abc"))
                    .unwrap();
                assert_eq!(
                    call(&state, req).await.status(),
                    StatusCode::FORBIDDEN,
                    "{path} {name}"
                );
            }
        }
    }

    fn get(uri: &str, cookie: Option<&str>) -> Request<Body> {
        let mut b = Request::get(uri);
        if let Some(c) = cookie {
            b = b.header("cookie", c);
        }
        b.body(Body::empty()).unwrap()
    }

    #[tokio::test]
    async fn unknown_pages_get_an_error_page_only_in_a_browser() {
        let (_dir, state, _store) = setup().await;
        let mut page = get("/no-such-page", None);
        page.headers_mut()
            .insert("accept", "text/html,*/*".parse().unwrap());
        let res = call(&state, page).await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        assert!(body_text(res).await.contains("Page not found"));
        let res = call(&state, get("/no-such-page", None)).await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        assert_eq!(body_text(res).await, "");
    }

    #[tokio::test]
    async fn magic_link_sign_in_and_onboarding() {
        let (_dir, state, _store) = setup().await;

        assert_eq!(
            call(&state, get("/app", None)).await.headers()["location"],
            "/login"
        );
        let res = call(
            &state,
            form("/login", "email=New%40Founder.dev".into(), None),
        )
        .await;
        assert!(body_text(res).await.contains("Check your email"));
        let mails = sent(&state);
        assert_eq!(mails.len(), 1);
        assert_eq!(mails[0].0, "new@founder.dev");
        let link = link_in(&mails[0].2, "http://localhost:8080/auth/verify?token=");
        let token = link.split("token=").nth(1).unwrap().to_string();

        let confirm = call(&state, get(&format!("/auth/verify?token={token}"), None)).await;
        assert!(
            body_text(confirm)
                .await
                .contains("Continue as new@founder.dev"),
            "GET only shows a confirm button"
        );

        let res = call(&state, form("/auth/verify", format!("token={token}"), None)).await;
        assert_eq!(res.status(), StatusCode::SEE_OTHER);
        let set_cookie = res.headers()["set-cookie"].to_str().unwrap().to_string();
        assert!(set_cookie.contains("HttpOnly") && set_cookie.contains("SameSite=Lax"));
        let cookie = set_cookie.split(';').next().unwrap().to_string();

        let reused = call(&state, form("/auth/verify", format!("token={token}"), None)).await;
        assert!(
            body_text(reused)
                .await
                .contains("expired or was already used"),
            "links work once"
        );

        assert_eq!(
            call(&state, get("/app", Some(&cookie))).await.headers()["location"],
            "/app/setup"
        );
        let bad = call(
            &state,
            form(
                "/app/setup",
                "domain=not+a+domain&timezone=UTC".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert!(body_text(bad).await.contains("Enter a domain"));
        let res = call(
            &state,
            form(
                "/app/setup",
                "domain=https%3A%2F%2Fwww.founder.dev%2F&timezone=Asia%2FKolkata".into(),
                Some(&cookie),
            ),
        )
        .await;
        let script_url = res.headers()["location"].to_str().unwrap().to_string();
        assert!(script_url.ends_with("/setup/script"));
        let page = body_text(call(&state, get(&script_url, Some(&cookie))).await).await;
        assert!(page.contains("data-site=\"founder.dev\""));

        let latest = script_url.replace("/setup/script", "/latest-event");
        assert_eq!(
            body_text(call(&state, get(&latest, Some(&cookie))).await).await,
            "null"
        );
        let ev = r#"{"n":"pageview","u":"https://founder.dev/pricing","r":"https://news.ycombinator.com/","s":"founder.dev","v":"0b7c2d1e-aaaa-bbbb-cccc-1234567890ab","w":1440}"#;
        assert_eq!(post(&state, ev, UA).await, StatusCode::ACCEPTED);
        let got = body_text(call(&state, get(&latest, Some(&cookie))).await).await;
        assert!(
            got.contains("/pricing") && got.contains("news.ycombinator.com"),
            "{got}"
        );

        assert_eq!(
            call(&state, get(&latest, None)).await.headers()["location"],
            "/login"
        );
        let res = call(&state, form("/logout", String::new(), Some(&cookie))).await;
        assert!(
            res.headers()["set-cookie"]
                .to_str()
                .unwrap()
                .contains("Max-Age=0")
        );
        assert_eq!(
            call(&state, get("/app", Some(&cookie))).await.headers()["location"],
            "/login"
        );
    }

    #[tokio::test]
    async fn flags_and_art_are_served() {
        let (_dir, state, _store) = setup().await;
        for (uri, status, kind) in [
            ("/assets/flags/de.svg", StatusCode::OK, "image/svg+xml"),
            ("/assets/flags/zz.svg", StatusCode::NOT_FOUND, ""),
            ("/assets/flags/de", StatusCode::NOT_FOUND, ""),
            (
                "/assets/art/03-empty-payments.jpg",
                StatusCode::OK,
                "image/jpeg",
            ),
            ("/assets/art/nope.jpg", StatusCode::NOT_FOUND, ""),
        ] {
            let res = call(&state, get(uri, None)).await;
            assert_eq!(res.status(), status, "{uri}");
            if !kind.is_empty() {
                assert_eq!(res.headers()["content-type"], kind);
            }
        }
    }

    #[tokio::test]
    async fn app_routes_are_off_unless_enabled() {
        let (_dir, mut state, _store) = setup().await;
        let mut config = (*state.config).clone();
        config.app = false;
        state.config = Arc::new(config);
        assert_eq!(
            call(&state, get("/login", None)).await.status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            call(&state, get("/app", None)).await.status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            call(&state, get("/r/abc", None)).await.status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(call(&state, get("/", None)).await.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn sign_in_links_are_rate_limited() {
        let (_dir, state, _store) = setup().await;
        for _ in 0..7 {
            call(&state, form("/login", "email=a%40b.co".into(), None)).await;
        }
        assert_eq!(sent(&state).len(), 5);
    }

    #[tokio::test]
    async fn sign_in_links_are_rate_limited_per_ip() {
        let (_dir, state, _store) = setup().await;
        for i in 0..7 {
            call(&state, form("/login", format!("email=u{i}%40b.co"), None)).await;
        }
        assert_eq!(sent(&state).len(), 5);
    }

    async fn with_turnstile(state: &AppState, verify_url: String) -> AppState {
        AppState {
            config: Arc::new(Config {
                turnstile: Some(crate::app::Turnstile {
                    site_key: "site-key".into(),
                    secret: "secret".into(),
                    verify_url,
                }),
                ..(*state.config).clone()
            }),
            ..state.clone()
        }
    }

    async fn fake_siteverify() -> String {
        let app = axum::Router::new().route(
            "/",
            axum::routing::post(|axum::Json(b): axum::Json<serde_json::Value>| async move {
                let (action, hostname) = match b["response"].as_str() {
                    Some("wrong-action") => ("logout", "localhost"),
                    Some("wrong-host") => ("login", "evil.example"),
                    _ => ("login", "localhost"),
                };
                let success = b["response"] != "bad";
                if b["response"] == "no-fields" {
                    return axum::Json(serde_json::json!({ "success": true }));
                }
                axum::Json(serde_json::json!({
                    "success": success,
                    "action": action,
                    "hostname": hostname,
                }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        url
    }

    #[tokio::test]
    async fn turnstile_is_off_by_default() {
        let (_dir, state, _store) = setup().await;
        let page = body_text(call(&state, get("/login", None)).await).await;
        assert!(!page.contains("cf-turnstile"));
        call(&state, form("/login", "email=a%40b.co".into(), None)).await;
        assert_eq!(sent(&state).len(), 1);
    }

    #[tokio::test]
    async fn turnstile_accepts_a_valid_token() {
        let (_dir, state, _store) = setup().await;
        let state = with_turnstile(&state, fake_siteverify().await).await;
        let page = body_text(call(&state, get("/login", None)).await).await;
        assert!(page.contains(r#"data-sitekey="site-key""#));
        assert!(!page.contains("secret"));
        let body = "email=a%40b.co&cf-turnstile-response=good".to_string();
        let res = body_text(call(&state, form("/login", body, None)).await).await;
        assert!(res.contains("Check your email"));
        assert_eq!(sent(&state).len(), 1);
    }

    #[tokio::test]
    async fn turnstile_rejects_bad_missing_and_unreachable() {
        let (_dir, state, _store) = setup().await;
        let live = with_turnstile(&state, fake_siteverify().await).await;
        let down = with_turnstile(&state, "http://127.0.0.1:1/".into()).await;
        for (state, body) in [
            (&live, "email=a%40b.co&cf-turnstile-response=bad"),
            (&live, "email=a%40b.co"),
            (&live, "email=a%40b.co&cf-turnstile-response=wrong-action"),
            (&live, "email=a%40b.co&cf-turnstile-response=wrong-host"),
            (&live, "email=a%40b.co&cf-turnstile-response=no-fields"),
            (&down, "email=a%40b.co&cf-turnstile-response=good"),
        ] {
            let res = body_text(call(state, form("/login", body.into(), None)).await).await;
            assert!(res.contains("Confirm you are human"));
        }
        assert!(sent(&state).is_empty());
    }

    #[tokio::test]
    async fn waitlist_sends_one_confirmation_with_working_leave_link() {
        let (_dir, state, _store) = setup().await;
        let join = |body: &'static str| {
            Request::post("/api/waitlist")
                .header("content-type", "application/json")
                .body(Body::from(body))
                .unwrap()
        };
        call(
            &state,
            join(r#"{"email":"Agency@Shop.io","wedge":"agency"}"#),
        )
        .await;
        call(
            &state,
            join(r#"{"email":"agency@shop.io","wedge":"agency"}"#),
        )
        .await;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let mails = sent(&state);
        assert_eq!(mails.len(), 1, "duplicates get no second email");
        assert_eq!(mails[0].0, "agency@shop.io");
        assert!(mails[0].1.contains("agencies") && mails[0].2.contains("$39 a month"));
        let leave = link_in(&mails[0].2, "http://localhost:8080/waitlist/leave?token=")
            .replace("http://localhost:8080", "");
        assert!(
            body_text(call(&state, get(&leave, None)).await)
                .await
                .contains("left the waitlist")
        );
        assert!(
            body_text(call(&state, get(&leave, None)).await)
                .await
                .contains("Nothing to remove")
        );
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM waitlist")
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert_eq!(n, 0);
    }

    async fn sign_in(state: &AppState, email: &str) -> String {
        call(state, form("/login", format!("email={email}"), None)).await;
        let mails = sent(state);
        let link = link_in(
            &mails.last().unwrap().2,
            "http://localhost:8080/auth/verify?token=",
        );
        let token = link.split("token=").nth(1).unwrap().to_string();
        let res = call(state, form("/auth/verify", format!("token={token}"), None)).await;
        let set_cookie = res.headers()["set-cookie"].to_str().unwrap();
        set_cookie.split(';').next().unwrap().to_string()
    }

    #[tokio::test]
    async fn sign_out_everywhere_else_keeps_this_browser() {
        let (_dir, state, _store) = setup().await;
        let here = sign_in(&state, "a%40b.co").await;
        let there = sign_in(&state, "a%40b.co").await;
        let res = call(
            &state,
            form(
                "/app/example.com/account/sessions",
                String::new(),
                Some(&here),
            ),
        )
        .await;
        assert_eq!(res.status(), StatusCode::SEE_OTHER);
        let left: Vec<String> = sqlx::query_scalar("SELECT token_hash FROM sessions")
            .fetch_all(&state.db)
            .await
            .unwrap();
        let token = |c: &str| crate::auth::hash_token(c.split_once('=').unwrap().1);
        assert_eq!(left, vec![token(&here)]);
        assert_ne!(token(&here), token(&there));
    }

    #[tokio::test]
    async fn signup_keeps_the_visitor_it_came_from() {
        let (_dir, state, _store) = setup().await;
        let page = body_text(call(&state, get("/login?vid=vsite1234567", None)).await).await;
        assert!(page.contains(r#"name="vid" value="vsite1234567""#));
        let bad = body_text(call(&state, get("/login?vid=bad%21id%21", None)).await).await;
        assert!(!bad.contains(r#"name="vid""#), "an invalid ID is dropped");
        let sign_up = |email: &'static str, vid: &'static str, cookie: Option<&'static str>| {
            let state = state.clone();
            async move {
                call(
                    &state,
                    form("/login", format!("email={email}&vid={vid}"), None),
                )
                .await;
                let link = link_in(
                    &sent(&state).last().unwrap().2,
                    "http://localhost:8080/auth/verify?token=",
                );
                let token = link.split("token=").nth(1).unwrap().to_string();
                call(
                    &state,
                    form("/auth/verify", format!("token={token}"), cookie),
                )
                .await;
            }
        };
        let vid = |email: &'static str| {
            let db = state.db.clone();
            async move {
                sqlx::query_scalar::<_, Option<String>>("SELECT vid FROM accounts WHERE email = ?")
                    .bind(email)
                    .fetch_one(&db)
                    .await
                    .unwrap()
            }
        };
        sign_up(
            "new%40example.com",
            "vsite1234567",
            Some("virling_vid=vcookie12345"),
        )
        .await;
        assert_eq!(
            vid("new@example.com").await.as_deref(),
            Some("vsite1234567")
        );
        sign_up("new%40example.com", "vother123456", None).await;
        assert_eq!(
            vid("new@example.com").await.as_deref(),
            Some("vsite1234567"),
            "never overwritten"
        );
        sign_up("me%40example.com", "vsite1234567", None).await;
        assert_eq!(
            vid("me@example.com").await,
            None,
            "an existing account is not tagged"
        );
        sign_up(
            "cookie%40example.com",
            "bad%21",
            Some("virling_vid=vcookie12345"),
        )
        .await;
        assert_eq!(
            vid("cookie@example.com").await.as_deref(),
            Some("vcookie12345")
        );
        sign_up("plain%40example.com", "", Some("virling_vid=bad!")).await;
        assert_eq!(vid("plain@example.com").await, None);
    }

    #[tokio::test]
    async fn agency_sites_group_by_client() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let account: String =
            sqlx::query_scalar("SELECT id FROM accounts WHERE email = 'me@example.com'")
                .fetch_one(&state.db)
                .await
                .unwrap();
        sqlx::query("UPDATE accounts SET account_type = 'agency' WHERE id = ?")
            .bind(&account)
            .execute(&state.db)
            .await
            .unwrap();
        crate::sites::create_site(&state.db, &account, "acme-shop.com", "UTC")
            .await
            .unwrap();
        crate::sites::create_site(&state.db, &account, "acme-blog.com", "UTC")
            .await
            .unwrap();
        for site in ["acme-shop.com", "acme-blog.com"] {
            let res = call(
                &state,
                form(
                    &format!("/app/{site}/settings/client"),
                    "client=+Acme+Inc+".into(),
                    Some(&cookie),
                ),
            )
            .await;
            assert_eq!(res.status(), StatusCode::SEE_OTHER);
        }
        let saved: Option<String> =
            sqlx::query_scalar("SELECT client FROM sites WHERE domain = 'acme-shop.com'")
                .fetch_one(&state.db)
                .await
                .unwrap();
        assert_eq!(saved.as_deref(), Some("Acme Inc"));
        let page =
            body_text(call(&state, get("/app/example.com/clients", Some(&cookie))).await).await;
        let acme = page
            .find("<span>Acme Inc</span>")
            .expect("a group per client");
        let none = page
            .find("<span>No client</span>")
            .expect("sites without a client");
        assert!(acme < none, "named clients come first");
        assert!(
            page[acme..none].contains("acme-shop.com")
                && page[acme..none].contains("acme-blog.com")
        );
        assert!(page[none..].contains("example.com"));
        assert_eq!(
            page.matches(r#"<span class="menu-group">Acme Inc</span>"#)
                .count(),
            1
        );
        assert!(page.contains(r#"href="/app/example.com/clients">All clients</a>"#));
    }

    async fn site_id(state: &AppState) -> String {
        sqlx::query_scalar("SELECT id FROM sites WHERE domain = 'example.com'")
            .fetch_one(&state.db)
            .await
            .unwrap()
    }

    /// Two visits by one visitor (social, then referral) and a payment a day later.
    fn seed(store: &DuckStore, site: &str) {
        let now = time::OffsetDateTime::now_utc();
        let visit = |session: &str, days: i64, channel: &str, host: &str| Event {
            site_id: site.into(),
            ts: now - time::Duration::days(days),
            visitor_id: "v1".into(),
            session_id: session.into(),
            kind: "pageview".into(),
            name: None,
            path: format!("/{session}"),
            referrer_host: Some(host.into()),
            utm_source: None,
            utm_medium: None,
            utm_campaign: None,
            utm_content: None,
            utm_term: None,
            channel: channel.into(),
            country: Some("DE".into()),
            device: "Desktop".into(),
            browser: "Firefox".into(),
            os: "macOS".into(),
            region: None,
            city: None,
            host: None,
            language: None,
            direct: None,
        };
        store
            .insert_events(&[
                visit("first", 5, "Communities", "news.ycombinator.com"),
                visit("last", 3, "Referral", "someblog.dev"),
            ])
            .unwrap();
        let pay = |id: &str, visitor: Option<&str>| Payment {
            site_id: site.into(),
            provider: "stripe".into(),
            provider_payment_id: id.into(),
            ts: now - time::Duration::days(2),
            amount: 4900,
            currency: "usd".into(),
            amount_usd: Some(49.0),
            refunded: 0,
            status: "paid".into(),
            visitor_id: visitor.map(Into::into),
            customer_id: None,
            is_renewal: false,
            plan: None,
        };
        store
            .upsert_payments(&[pay("pi_1", Some("v1")), pay("pi_2", None)])
            .unwrap();
    }

    fn credited(store: &DuckStore, site: &str) -> Option<String> {
        let today = time::OffsetDateTime::now_utc().date();
        let period = Period {
            from: today - time::Duration::days(30),
            to: today,
            tz: "UTC".into(),
        };
        store
            .payment_list(site, &period, PaymentFilter::Attributed, 10, 0)
            .unwrap()
            .rows
            .first()
            .and_then(|p| p.touch.as_ref().map(|t| t.session_id.clone()))
    }

    #[tokio::test]
    async fn connect_with_invalid_key_shows_error() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let uri = "/app/example.com/setup/payments".to_string();
        let page = call(&state, get(&uri, Some(&cookie))).await;
        assert_eq!(page.status(), StatusCode::OK);
        let body = body_text(page).await;
        assert!(body.contains("Restricted key"));
        for name in [
            "Stripe",
            "Dodo Payments",
            "Polar",
            "Lemon Squeezy",
            "Creem",
            "RevenueCat",
            "Paddle",
            "WooCommerce",
            "Shopify",
        ] {
            assert!(
                body.contains(&format!(r#"aria-label="{name}""#)),
                "{name} logo"
            );
        }
        assert!(!body.contains(" api key"), "the label reads API key");
        let res = call(
            &state,
            form(
                &uri,
                "provider=stripe&key=sk_live_abc".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK);
        let body = body_text(res).await;
        assert!(
            body.contains("Use a restricted read-only key"),
            "check_key error is shown"
        );
        assert!(!body.contains("sk_live_abc"), "the key is never sent back");
        assert!(
            body.contains(r#"<p class="field-err" id="key-err" role="alert" data-key-err>"#),
            "the error sits under the field"
        );
        assert!(!body.contains(r#"class="alert""#));
        assert!(
            body.contains(r#"name="store""#),
            "WooCommerce asks for the store"
        );
        for store in ["", "http%3A%2F%2Fshop.example.com", "not+a+url"] {
            let body = body_text(
                call(
                    &state,
                    form(
                        &uri,
                        format!("provider=woocommerce&key=ck_a%3Acs_b&store={store}"),
                        Some(&cookie),
                    ),
                )
                .await,
            )
            .await;
            assert!(body.contains("starting with https://"), "{store}");
        }
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM integrations")
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert_eq!(n, 0);
    }

    #[tokio::test]
    async fn setup_copy_has_no_issue_references() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        for step in ["script", "revenue", "payments", "checkout"] {
            let uri = format!("/app/example.com/setup/{step}");
            let body = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
            assert!(!body.to_lowercase().contains("issue #"), "{step}");
        }
    }

    #[tokio::test]
    async fn settings_controls_are_switches_and_radio_groups() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site =
            body_text(call(&state, get("/app/example.com/settings", Some(&cookie))).await).await;
        assert_eq!(site.matches(r#"type="checkbox" role="switch""#).count(), 6);
        assert_eq!(site.matches(r#"type="checkbox""#).count(), 6);
        for label in ["model-label", "cookie-label"] {
            assert!(site.contains(&format!(
                r#"<div class="seg" role="radiogroup" aria-labelledby="{label}">"#
            )));
        }
        let account =
            body_text(call(&state, get("/app/example.com/account", Some(&cookie))).await).await;
        assert!(
            account.contains(r#"<div class="seg" role="radiogroup" aria-labelledby="plan-label">"#)
        );
        assert!(
            !account.contains(r#"<div class="seg">"#) && !site.contains(r#"<div class="seg">"#)
        );
    }

    #[tokio::test]
    async fn account_settings_hold_email_plan_and_keys() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site =
            body_text(call(&state, get("/app/example.com/settings", Some(&cookie))).await).await;
        assert!(site.contains(r#"href="/app/example.com/account">Account settings</a>"#));
        assert!(!site.contains("API keys") && !site.contains("account_type"));
        let page = call(&state, get("/app/example.com/account", Some(&cookie))).await;
        assert_eq!(page.status(), StatusCode::OK);
        let body = body_text(page).await;
        assert!(body.contains(r#"aria-current="page">Account settings</a>"#));
        assert!(body.contains(r#"<span class="mono">me@example.com</span>"#));
        assert!(body.contains(r#"value="personal" checked"#));
        assert!(
            body.contains("<span>Personal</span>"),
            "the menu shows the plan"
        );
        assert!(body.contains("API keys") && body.contains("/account/api-keys"));
        assert!(!body.contains("Self-hosted") && !body.contains("type=\"password\""));
    }

    #[tokio::test]
    async fn every_page_shares_the_date_range() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        for page in ["", "/visitors", "/payments", "/retention"] {
            let uri = format!("/app/example.com{page}?range=30d&compare=off");
            let body = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
            for want in [
                ">Yesterday<",
                ">This month<",
                "Custom range",
                "Compare to previous period",
                r#"aria-checked="false""#,
                "in the last 30 days",
                r#"href="/app/example.com/visitors?range=30d&#38;compare=off""#,
                r#"href="/app/example.com/payments?range=30d&#38;compare=off""#,
                r#"href="/app/example.com?range=30d&#38;compare=off""#,
            ] {
                if page == "/visitors" && want == "in the last 30 days" {
                    continue;
                }
                assert!(body.contains(want), "{page}: {want}");
            }
            assert!(!body.contains("Revenue against the previous period"));
        }
        let uri = "/app/example.com/payments?from=2026-01-02&to=2026-01-09";
        let body = body_text(call(&state, get(uri, Some(&cookie))).await).await;
        assert!(body.contains("Jan 2 to 9"), "custom range label");
        assert!(
            body.contains(r#"href="/app/example.com/retention?from=2026-01-02&#38;to=2026-01-09""#)
        );
        assert!(body.contains("visitors Jan 2 to 9") || body.contains("visitor Jan 2 to 9"));
    }

    #[tokio::test]
    async fn one_ai_card_shows_crawlers_and_assistants() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let empty = body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await;
        assert!(empty.contains("<b>No AI activity yet</b>"));
        assert!(
            !empty.contains("<h2>AI crawlers</h2>") && !empty.contains("<h2>AI assistants</h2>")
        );
        let site = site_id(&state).await;
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        crate::crawlers::count(&state.db, &site, "PerplexityBot", "/pricing", now)
            .await
            .unwrap();
        let body = body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await;
        assert!(body.contains("<span class=\"num pg\">Pages read</span>"));
        assert!(body.contains("<b>Perplexity</b></span>"));
        assert!(body.contains(">PerplexityBot</span>"));
        assert!(
            !body.contains("<b>Perplexity</b><span>"),
            "bot names show once"
        );
        assert!(!body.contains("<b>No AI activity yet</b>"));
    }

    #[tokio::test]
    async fn hosted_mentions_need_a_paid_plan() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let hosted = AppState {
            config: Arc::new(Config {
                hosted: true,
                ai_keys: crate::answers::ServerKeys(
                    [Some("sk-test".into()), None, None, None],
                    None,
                ),
                ..(*state.config).clone()
            }),
            ..state.clone()
        };
        let page = |s: AppState| {
            let cookie = cookie.clone();
            async move {
                body_text(call(&s, get("/app/example.com/settings", Some(&cookie))).await).await
            }
        };
        let gated = "Mentions are included on paid plans.";
        let run_now = r#"formaction="/app/example.com/settings/ai/run" disabled>Run now"#;
        let own = page(state.clone()).await;
        assert!(!own.contains(gated), "self-hosted is not gated");
        let free = page(hosted.clone()).await;
        assert!(free.contains(gated) && free.contains(run_now));
        let res = call(
            &hosted,
            form(
                "/app/example.com/settings/ai/run",
                String::new(),
                Some(&cookie),
            ),
        )
        .await;
        assert!(
            res.headers()["location"]
                .to_str()
                .unwrap()
                .contains("error=ai-limit")
        );
        sqlx::query("UPDATE accounts SET plan = 'founding'")
            .execute(&state.db)
            .await
            .unwrap();
        let paid = page(hosted).await;
        assert!(!paid.contains(gated) && !paid.contains(run_now));
    }

    #[tokio::test]
    async fn one_pageview_counts_as_one() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let vid = "0b7c2d1e-aaaa-bbbb-cccc-1234567890ab";
        let hit = format!(
            r#"{{"n":"pageview","u":"https://example.com/","s":"example.com","v":"{vid}","w":1280}}"#
        );
        assert_eq!(post(&state, &hit, UA).await, StatusCode::ACCEPTED);
        let uri = format!("/app/example.com/visitors/{vid}");
        let body = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
        assert!(
            body.contains(r#"<span class="k">Pageviews</span><b>1</b>"#),
            "{body}"
        );
    }

    #[tokio::test]
    async fn timezone_defaults_to_the_browser_and_can_change() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let form_page = body_text(call(&state, get("/app/setup", Some(&cookie))).await).await;
        assert!(
            form_page.contains("data-tz-auto"),
            "the browser zone fills in"
        );
        let zone = |domain: &'static str| {
            let db = state.db.clone();
            async move {
                sqlx::query_scalar::<_, String>("SELECT timezone FROM sites WHERE domain = ?")
                    .bind(domain)
                    .fetch_one(&db)
                    .await
                    .unwrap()
            }
        };
        for (domain, tz, want) in [
            ("dublin.dev", "Europe%2FDublin", "Europe/Dublin"),
            ("nowhere.dev", "Not%2FA_Zone", "UTC"),
            ("dots.dev", "..%2Fetc", "UTC"),
        ] {
            let body = format!("domain={domain}&timezone={tz}");
            call(&state, form("/app/setup", body, Some(&cookie))).await;
            assert_eq!(zone(domain).await, want, "{domain}");
        }
        let page =
            body_text(call(&state, get("/app/example.com/settings", Some(&cookie))).await).await;
        assert!(page.contains("re-buckets every chart"));
        assert!(page.contains(r#"name="timezone" value="UTC""#));
        let res = call(
            &state,
            form(
                "/app/example.com/settings/timezone",
                "timezone=Asia%2FKolkata".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(
            res.headers()["location"],
            "/app/example.com/settings?saved=timezone#timezone"
        );
        assert_eq!(zone("example.com").await, "Asia/Kolkata");
        let res = call(
            &state,
            form(
                "/app/example.com/settings/timezone",
                "timezone=Mars%2FOlympus".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
        let dublin =
            body_text(call(&state, get("/app/dublin.dev/settings", Some(&cookie))).await).await;
        assert!(dublin.contains(r#"data-value="Europe/Dublin" aria-selected="true""#));
    }

    #[tokio::test]
    async fn stepper_links_done_steps_from_saved_data() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let page = |path: &'static str| {
            let (state, cookie) = (state.clone(), cookie.clone());
            async move {
                let uri = format!("/app/example.com/setup/{path}");
                body_text(call(&state, get(&uri, Some(&cookie))).await).await
            }
        };
        let script = page("script").await;
        assert!(
            script.contains(r#"<a href="/app/example.com/settings"><span>&#10003;</span>Site"#)
        );
        assert!(script.contains(r#"<li class="on" aria-current="step"><span>2</span>Script"#));
        assert!(!script.contains(r#"href="/app/example.com/setup/revenue"><span>"#));
        let site = site_id(&state).await;
        connect_fake(&state, &site, "stripe", "rk_test_abcdefgh1234").await;
        let checkout = page("checkout").await;
        assert!(
            checkout.contains(
                r#"<a href="/app/example.com/setup/revenue"><span>&#10003;</span>Revenue"#
            ),
            "going back keeps the Revenue checkmark"
        );
        assert!(checkout.contains("<span>2</span>Script"), "no pageview yet");
        let payments = page("payments").await;
        assert!(
            payments.contains(r#"<li class="on" aria-current="step"><span>&#10003;</span>Revenue"#)
        );
    }

    #[tokio::test]
    async fn revenue_off_hides_revenue_cards_tabs_and_steps() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let batch = r#"[{"n":"pageview","u":"https://example.com/","s":"example.com","v":"vrevoff1","w":1440}]"#;
        assert_eq!(post(&state, batch, UA).await, StatusCode::ACCEPTED);
        let page = |uri: &'static str| {
            let (state, cookie) = (state.clone(), cookie.clone());
            async move { body_text(call(&state, get(uri, Some(&cookie))).await).await }
        };
        let send = |uri: &'static str, body: &'static str| {
            let (state, cookie) = (state.clone(), cookie.clone());
            async move { call(&state, form(uri, body.into(), Some(&cookie))).await }
        };
        let shown = |dash: &str| {
            [
                r#"<span class="k">Revenue</span>"#,
                ">Paying customers</a>",
                r#"<a href="/app/example.com/payments""#,
            ]
            .map(|s| dash.contains(s))
        };
        assert_eq!(shown(&page("/app/example.com").await), [true; 3]);
        send("/app/example.com/setup/revenue", "track=no").await;
        let dash = page("/app/example.com").await;
        assert_eq!(shown(&dash), [false; 3], "revenue off");
        assert!(dash.contains(r#"<span class="k">Visitors</span>"#));
        let script = page("/app/example.com/setup/script").await;
        assert!(!script.contains("Revenue</li>") && !script.contains("Checkout</li>"));
        send("/app/example.com/settings/revenue", "track_revenue=on").await;
        assert_eq!(shown(&page("/app/example.com").await), [true; 3]);
        assert!(
            page("/app/example.com/setup/script")
                .await
                .contains("Checkout</li>")
        );
    }

    #[tokio::test]
    async fn revenue_choice_hides_and_brings_back_payment_prompts() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let page = |uri: &'static str| {
            let (state, cookie) = (state.clone(), cookie.clone());
            async move { body_text(call(&state, get(uri, Some(&cookie))).await).await }
        };
        let send = |uri: &'static str, body: &'static str| {
            let (state, cookie) = (state.clone(), cookie.clone());
            async move {
                let res = call(&state, form(uri, body.into(), Some(&cookie))).await;
                res.headers()["location"].to_str().unwrap().to_string()
            }
        };
        let connect = r#"href="/app/example.com/setup/payments">Connect</a>"#;
        assert!(
            page("/app/example.com/setup/script")
                .await
                .contains(r#"href="/app/example.com/setup/payments" data-stack-next>Continue</a>"#)
        );
        assert!(page("/app/example.com").await.contains(connect));
        let ask = page("/app/example.com/setup/revenue").await;
        assert!(ask.contains("Track revenue?"));
        assert!(
            ask.contains(r#"value="yes" checked"#),
            "existing sites default to yes"
        );
        assert_eq!(
            send("/app/example.com/setup/revenue", "track=no").await,
            "/app/example.com"
        );
        let dash = page("/app/example.com").await;
        assert!(!dash.contains(connect) && !dash.contains("Payments not connected"));
        assert!(!dash.contains("Link checkout"));
        let settings = page("/app/example.com/settings").await;
        assert!(settings.contains(r#"id="track_revenue" name="track_revenue"><span>"#));
        assert_eq!(
            send("/app/example.com/settings/revenue", "track_revenue=on").await,
            "/app/example.com/setup/payments"
        );
        assert!(page("/app/example.com").await.contains(connect));
        assert_eq!(
            send(
                "/app/example.com/setup/revenue",
                "track=yes&provider=paddle"
            )
            .await,
            "/app/example.com/setup/payments?provider=paddle"
        );
    }

    #[tokio::test]
    async fn add_site_step_asks_track_revenue() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let page = |uri: &'static str| {
            let (state, cookie) = (state.clone(), cookie.clone());
            async move { body_text(call(&state, get(uri, Some(&cookie))).await).await }
        };
        let ask = page("/app/setup").await;
        assert!(ask.contains("Track revenue?"));
        assert!(ask.contains(r#"value="yes" checked"#), "defaults to yes");
        let stored = |domain: &'static str| {
            let db = state.db.clone();
            async move {
                sqlx::query_scalar::<_, bool>("SELECT track_revenue FROM sites WHERE domain = ?")
                    .bind(domain)
                    .fetch_one(&db)
                    .await
                    .unwrap()
            }
        };
        for body in [
            "domain=yes.dev&timezone=UTC&track=yes",
            "domain=no.dev&timezone=UTC&track=no",
        ] {
            call(&state, form("/app/setup", body.into(), Some(&cookie))).await;
        }
        assert!(stored("yes.dev").await);
        assert!(!stored("no.dev").await);
        let connect = r#"href="/app/no.dev/setup/payments">Connect</a>"#;
        let dash = page("/app/no.dev").await;
        assert!(!dash.contains(connect) && !dash.contains("Link checkout"));
        let script = page("/app/no.dev/setup/script").await;
        assert!(!script.contains("Revenue</li>") && !script.contains("Checkout</li>"));
        assert!(script.contains(r#"<a class="btn lg" href="/app/no.dev">Continue</a>"#));
        assert!(
            page("/app/yes.dev")
                .await
                .contains(r#"href="/app/yes.dev/setup/payments">Connect</a>"#)
        );
        let script = page("/app/yes.dev/setup/script").await;
        assert!(script.contains("Revenue</li>") && script.contains("Checkout</li>"));
        assert!(!script.contains("Payments</li>"));
    }

    #[tokio::test]
    async fn script_step_shows_the_visit_the_dashboard_shows() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let phone = r#"{"n":"pageview","u":"https://example.com/","s":"example.com","v":"0b7c2d1e-aaaa-bbbb-cccc-1234567890ab","w":390}"#;
        let turned = r#"{"n":"pageview","u":"https://example.com/pricing","s":"example.com","v":"0b7c2d1e-aaaa-bbbb-cccc-1234567890ab","w":1280}"#;
        assert_eq!(post(&state, phone, UA).await, StatusCode::ACCEPTED);
        assert_eq!(post(&state, turned, UA).await, StatusCode::ACCEPTED);
        let got =
            body_text(call(&state, get("/app/example.com/latest-event", Some(&cookie))).await)
                .await;
        assert!(
            got.contains(r#""device":"Mobile""#) && got.contains(r#""path":"/""#),
            "{got}"
        );
        assert!(got.contains(r#""online":1"#), "{got}");
    }

    #[tokio::test]
    async fn nextjs_snippets_cover_both_routers() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let page =
            body_text(call(&state, get("/app/example.com/setup/script", Some(&cookie))).await)
                .await;
        for id in ["p-next", "p-next-pages"] {
            let start = page.find(&format!(r#"<pre id="{id}""#)).unwrap();
            let pre = &page[start..start + page[start..].find("</pre>").unwrap()];
            assert!(pre.contains(r#"strategy="afterInteractive""#), "{id}");
            assert!(
                pre.contains("next/script") && !pre.contains("defer"),
                "{id}"
            );
        }
        assert!(page.contains("// app/layout.tsx") && page.contains("// pages/_app.tsx"));
    }

    #[test]
    fn api_docs_paths_match_the_router() {
        let routes = include_str!("app.rs");
        let docs = include_str!("../docs/src/reference/api.md");
        let mut documented = Vec::new();
        for line in docs.lines() {
            let Some(path) = line
                .strip_prefix("## GET ")
                .or_else(|| line.strip_prefix("## POST "))
            else {
                continue;
            };
            assert!(
                path.starts_with('`') && path.ends_with('`'),
                "{line}: braces at the end of a heading are read as attributes"
            );
            let path = path.trim_matches('`');
            assert!(
                routes.contains(&format!("\"{path}\"")),
                "{path} is not routed"
            );
            documented.push(path);
        }
        for routed in routes.split('"').filter(|s| s.starts_with("/api/v1/")) {
            assert!(documented.contains(&routed), "{routed} is not documented");
        }
    }

    #[test]
    fn card_tabs_reserve_the_tallest_panel() {
        let css = include_str!("../assets/app.css");
        assert!(css.contains(".d3-bc > .d3-panel { grid-area: 2 / 1; }"));
        assert!(css.contains(".d3-bc > .d3-panel[hidden] { display: flex; visibility: hidden; }"));
    }

    #[tokio::test]
    async fn before_paying_has_its_own_empty_message() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let body = body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await;
        assert!(body.contains(
            "<b>No payments matched to visits yet</b><span>Pages people view before paying will show here.</span>"
        ));
        assert!(
            body.contains("You will see which pages people land on"),
            "Landing page keeps its message"
        );
    }

    #[tokio::test]
    async fn the_dashboard_compares_any_two_ranges() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let today = time::OffsetDateTime::now_utc().date();
        let (a, b) = (
            today - time::Duration::days(40),
            today - time::Duration::days(34),
        );
        let url = format!("/app/example.com?cfrom={a}&cto={b}");
        let body = body_text(call(&state, get(&url, Some(&cookie))).await).await;
        let label = crate::dashboard::daterange::span(a, b);
        assert!(body.contains(&format!("<span class=\"dim\">vs {label}</span>")));
        assert!(body.contains(&format!("compare={a}..{b}")) && body.contains("name=\"cfrom\""));
    }

    #[tokio::test]
    async fn live_counts_open_tabs_and_wakes_the_dashboard() {
        let (dir, state, _store) = setup().await;
        let cached =
            crate::cache::Cached::new(DuckStore::open(&dir.path().join("c.duckdb")).unwrap());
        let state = AppState {
            events: Arc::new(cached),
            ..state
        };
        let cookie = sign_in(&state, "me%40example.com").await;
        let hit = |n: &str| {
            format!(
                r#"{{"n":"{n}","u":"https://example.com/","s":"example.com","v":"0b7c2d1e-aaaa-bbbb-cccc-1234567890ab","w":1280}}"#
            )
        };
        let version = |since: String| {
            let (state, cookie) = (state.clone(), cookie.clone());
            async move {
                let uri = format!("/app/example.com/live?since={since}");
                let body = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
                serde_json::from_str::<serde_json::Value>(&body).unwrap()["v"]
                    .as_str()
                    .unwrap()
                    .to_string()
            }
        };
        let v0 = version(String::new()).await;
        let waiting = tokio::spawn(version(v0.clone()));
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!waiting.is_finished(), "waits for a change");
        assert_eq!(
            post(&state, &hit("pageview"), UA).await,
            StatusCode::ACCEPTED
        );
        let v1 = tokio::time::timeout(std::time::Duration::from_secs(2), waiting)
            .await
            .expect("a pageview wakes the poll")
            .unwrap();
        assert_ne!(v1, v0);
        let pill = || {
            let (state, cookie) = (state.clone(), cookie.clone());
            async move { body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await }
        };
        assert!(pill().await.contains("1 online"));
        assert_eq!(post(&state, &hit("ping"), UA).await, StatusCode::ACCEPTED);
        assert_eq!(version(String::new()).await, v1, "a ping is not stored");
        assert_eq!(post(&state, &hit("leave"), UA).await, StatusCode::ACCEPTED);
        assert!(pill().await.contains("0 online"));
        let other = call(&state, get("/app/other.com/live", Some(&cookie))).await;
        assert_eq!(other.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn globe_lists_live_visitors_payments_and_revenue_by_country() {
        let (_dir, state, store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        seed(&store, &site);
        let now = time::OffsetDateTime::now_utc();
        store
            .insert_events(&[Event {
                site_id: site.clone(),
                ts: now,
                visitor_id: "live1".into(),
                session_id: "live-s".into(),
                kind: "pageview".into(),
                name: None,
                path: "/pricing".into(),
                referrer_host: Some("news.ycombinator.com".into()),
                utm_source: None,
                utm_medium: None,
                utm_campaign: None,
                utm_content: None,
                utm_term: None,
                channel: "Communities".into(),
                country: Some("FR".into()),
                device: "Mobile".into(),
                browser: "Safari".into(),
                os: "iOS".into(),
                region: None,
                city: None,
                host: None,
                language: None,
                direct: None,
            }])
            .unwrap();
        crate::sync::rebuild_attribution(&state, Some(&site)).await;
        state.presence.seen(&site, "live1");
        let data = async |uri: &str| -> serde_json::Value {
            let res = call(&state, get(uri, Some(&cookie))).await;
            assert_eq!(res.status(), StatusCode::OK);
            serde_json::from_str(&body_text(res).await).unwrap()
        };
        let g = data("/app/example.com/globe/data").await;
        assert_eq!(g["online"], 1);
        let live = &g["visitors"][0];
        assert_eq!(g["visitors"].as_array().unwrap().len(), 1);
        assert_eq!(
            (live["cc"].as_str(), live["page"].as_str()),
            (Some("FR"), Some("/pricing"))
        );
        assert_eq!(live["place"], "France");
        assert!(
            g["faces"][live["face"].as_u64().unwrap() as usize]
                .as_str()
                .unwrap()
                .starts_with("<svg")
        );
        let pay = &g["payments"][0];
        assert_eq!(
            (pay["amt"].as_str(), pay["cc"].as_str(), pay["vid"].as_str()),
            (Some("$49.00"), Some("DE"), Some("v1"))
        );
        let steps = g["journeys"]["v1"].as_array().unwrap();
        assert_eq!(steps[0][0], "from");
        assert_eq!(steps.last().unwrap()[0], "pay");
        let de = g["countries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["cc"] == "DE")
            .unwrap();
        assert!(de["visitors"].as_u64().unwrap() > 0);
        let page =
            body_text(call(&state, get("/app/example.com/globe", Some(&cookie))).await).await;
        assert!(page.contains(r#"id="globe-data""#) && page.contains(r#"aria-current="page">"#));
        assert!(page.contains(r#"data-outline="/assets/globe/countries.json""#));
        for uri in ["/app/other.com/globe", "/app/other.com/globe/data"] {
            assert_eq!(
                call(&state, get(uri, Some(&cookie))).await.status(),
                StatusCode::NOT_FOUND
            );
        }
        assert_eq!(
            call(&state, get("/app/example.com/globe/data", None))
                .await
                .status(),
            StatusCode::SEE_OTHER
        );
    }

    #[tokio::test]
    async fn public_badge_shows_top_channels_only_when_shared() {
        let (_dir, state, store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        seed(&store, &site);
        crate::sync::rebuild_attribution(&state, Some(&site)).await;
        let uri = "/share/example.com/badge.svg";
        assert_eq!(
            call(&state, get(uri, None)).await.status(),
            StatusCode::NOT_FOUND
        );
        let set = async |sql: &'static str| {
            sqlx::query(sql).execute(&state.db).await.unwrap();
        };
        set("UPDATE sites SET public_dashboard = 1").await;
        let res = call(&state, get(uri, None)).await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()["content-type"], "image/svg+xml");
        assert!(
            res.headers()["cache-control"]
                .to_str()
                .unwrap()
                .starts_with("public")
        );
        let svg = body_text(res).await;
        assert!(svg.starts_with("<svg") && svg.contains(">$49<"));
        set("UPDATE sites SET public_hide_revenue = 1").await;
        let svg = body_text(call(&state, get(uri, None)).await).await;
        assert!(svg.contains(">100%<") && !svg.contains('$'));
        let settings = call(&state, get("/app/example.com/settings", Some(&cookie))).await;
        assert!(body_text(settings).await.contains(uri));
        set("UPDATE sites SET sample_data = 1").await;
        assert_eq!(
            call(&state, get(uri, None)).await.status(),
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn globe_outline_is_a_cacheable_static_file_with_valid_shapes() {
        let (_dir, state, _store) = setup().await;
        let res = call(&state, get("/assets/globe/countries.json", None)).await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()["content-type"], "application/json");
        assert!(
            res.headers()["cache-control"]
                .to_str()
                .unwrap()
                .contains("max-age=604800")
        );
        let o: serde_json::Value = serde_json::from_str(&body_text(res).await).unwrap();
        let pts = o["pts"].as_object().unwrap();
        for (cc, p) in pts {
            let (lon, lat) = (p[0].as_f64().unwrap(), p[1].as_f64().unwrap());
            assert!(lon.abs() <= 180.0 && lat.abs() <= 90.0, "{cc}");
            assert!(crate::flags::lookup(cc).is_some(), "{cc}");
        }
        for shape in o["shapes"].as_array().unwrap() {
            assert!(pts.contains_key(shape[0].as_str().unwrap()));
            for ring in shape[1].as_array().unwrap() {
                let flat: Vec<i64> = ring
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|n| n.as_i64().unwrap())
                    .collect();
                assert!(flat.len() >= 6 && flat.len().is_multiple_of(2));
                let (mut x, mut y) = (0, 0);
                for c in flat.chunks(2) {
                    x += c[0];
                    y += c[1];
                    assert!(x.abs() <= 1800 && y.abs() <= 900);
                }
            }
        }
        assert!(pts.len() >= 190, "centroids for the known countries");
        let lib = call(&state, get("/assets/vendor/three-r170.module.min.js", None)).await;
        assert_eq!(lib.status(), StatusCode::OK);
        assert!(
            lib.headers()["cache-control"]
                .to_str()
                .unwrap()
                .contains("immutable")
        );
        let src = body_text(lib).await;
        assert!(src.contains("SPDX-License-Identifier: MIT"));
        let page = call(&state, get("/assets/globe.js", None)).await;
        assert!(body_text(page).await.contains("root.dataset.three"));
    }

    #[tokio::test]
    async fn app_pages_mark_the_parts_the_poll_refreshes() {
        let (_dir, state, store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        seed(&store, &site);
        crate::sync::rebuild_attribution(&state, Some(&site)).await;
        let page = |uri: &'static str| {
            let (state, cookie) = (state.clone(), cookie.clone());
            async move {
                let body = body_text(call(&state, get(uri, Some(&cookie))).await).await;
                let mut ids: Vec<&str> = body
                    .split(" id=\"")
                    .skip(1)
                    .filter_map(|s| s.split('"').next())
                    .collect();
                let n = ids.len();
                ids.sort_unstable();
                ids.dedup();
                assert_eq!(ids.len(), n, "{uri} repeats an id");
                assert!(body.contains(r#"<body class="app" data-poll="/app/example.com/live">"#));
                body
            }
        };
        let dash = page("/app/example.com").await;
        for part in ["d3-live", "kpis", "revenue", "cards", "usage"] {
            assert!(
                dash.contains(&format!(r#"id="{part}" data-sync"#)),
                "dashboard refreshes {part}"
            );
        }
        let visitors = page("/app/example.com/visitors").await;
        assert!(visitors.contains(r#"id="live-pill" data-sync"#));
        assert!(visitors.contains(r#"id="showing" data-sync"#));
        assert!(visitors.contains(r#"id="vis-rows" data-sync"#));
        for uri in [
            "/app/example.com/visitors?sort=visits",
            "/app/example.com/visitors?page=2",
        ] {
            let body = page(uri).await;
            assert!(
                !body.contains(r#"id="vis-rows""#),
                "{uri} keeps its rows in place"
            );
        }
        let payments = page("/app/example.com/payments").await;
        assert!(payments.contains(r#"id="pay-sum" data-sync"#));
        assert!(payments.contains(r#"id="pay-rows" data-sync"#));
        assert!(
            !page("/app/example.com/payments?page=2")
                .await
                .contains(r#"id="pay-rows""#)
        );
    }

    #[tokio::test]
    async fn team_seats_follow_the_plan() {
        let (_dir, state, _store) = setup().await;
        let owner = sign_in(&state, "me%40example.com").await;
        let invite = |email: &str, confirm: bool| {
            let (state, owner) = (state.clone(), owner.clone());
            let body = format!("email={email}{}", if confirm { "&confirm=1" } else { "" });
            async move {
                let res = call(
                    &state,
                    form("/app/example.com/account/team", body, Some(&owner)),
                )
                .await;
                res.headers()["location"].to_str().unwrap().to_string()
            }
        };
        let page = |cookie: String| {
            let state = state.clone();
            async move {
                body_text(call(&state, get("/app/example.com/account", Some(&cookie))).await).await
            }
        };
        assert!(
            page(owner.clone())
                .await
                .contains("Teams are part of the Agency plan.")
        );
        assert!(
            invite("a%40team.io", false)
                .await
                .ends_with("team=limit#team"),
            "personal is owner only"
        );

        make_agency(&state).await;
        assert!(
            invite("a%40team.io", false)
                .await
                .ends_with("saved=invite#team")
        );
        assert!(
            invite("a%40team.io", false)
                .await
                .ends_with("team=taken#team")
        );
        assert!(
            invite("b%40team.io", false)
                .await
                .ends_with("saved=invite#team")
        );
        let full = page(owner.clone()).await;
        assert!(full.contains("3 of 3 included"));
        assert!(full.contains("Teams larger than 3 use the hosted Agency plan."));
        assert!(
            invite("c%40team.io", false)
                .await
                .ends_with("team=limit#team"),
            "self-hosted caps at 3"
        );

        let hosted = AppState {
            config: Arc::new(Config {
                hosted: true,
                ..(*state.config).clone()
            }),
            ..state.clone()
        };
        let res = call(
            &hosted,
            form(
                "/app/example.com/account/team",
                "email=c%40team.io".into(),
                Some(&owner),
            ),
        )
        .await;
        let ask = res.headers()["location"].to_str().unwrap().to_string();
        assert!(ask.ends_with("add=c%40team.io#team"), "{ask}");
        let confirm = body_text(call(&hosted, get(&ask, Some(&owner))).await).await;
        assert!(confirm.contains("Each extra seat is $9/month."));
        let res = call(
            &hosted,
            form(
                "/app/example.com/account/team",
                "email=c%40team.io&confirm=1".into(),
                Some(&owner),
            ),
        )
        .await;
        assert!(
            res.headers()["location"]
                .to_str()
                .unwrap()
                .ends_with("saved=invite#team")
        );
        let seats = || async {
            sqlx::query_scalar::<_, i64>(
                "SELECT seats FROM accounts WHERE email = 'me@example.com'",
            )
            .fetch_one(&state.db)
            .await
            .unwrap()
        };
        assert_eq!(seats().await, 4);
        assert!(
            page(owner.clone())
                .await
                .contains("4 users: 3 included, 1 extra at $9/month each")
        );

        let mails = sent(&state);
        let (_, subject, text) = mails.iter().find(|(to, _, _)| to == "a@team.io").unwrap();
        assert_eq!(subject, "You're invited to a Virling team");
        let token = link_in(text, "http://localhost:8080/invite?token=")
            .split("token=")
            .nth(1)
            .unwrap()
            .to_string();
        let join =
            body_text(call(&state, get(&format!("/invite?token={token}"), None)).await).await;
        assert!(join.contains("Join the team as a@team.io"));
        let res = call(&state, form("/invite", format!("token={token}"), None)).await;
        let member = res.headers()["set-cookie"]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();
        let dash = call(&state, get("/app/example.com", Some(&member))).await;
        assert_eq!(
            dash.status(),
            StatusCode::OK,
            "members see the team's sites"
        );
        let (url, url_nonce) = state.vault.encrypt("https://hooks.example/v").unwrap();
        let (secret, secret_nonce) = state.vault.encrypt("whsec_member").unwrap();
        sqlx::query("INSERT INTO webhooks (site_id, url_ciphertext, url_nonce, secret_ciphertext, secret_nonce, host, sent_until, goals_until) SELECT id, ?, ?, ?, ?, 'hooks.example', 0, 0 FROM sites WHERE domain = 'example.com'")
            .bind(url)
            .bind(url_nonce)
            .bind(secret)
            .bind(secret_nonce)
            .execute(&state.db)
            .await
            .unwrap();
        let settings = |cookie: String| {
            let state = state.clone();
            async move {
                body_text(call(&state, get("/app/example.com/settings", Some(&cookie))).await).await
            }
        };
        assert!(settings(owner.clone()).await.contains("whsec_member"));
        let shown = settings(member.clone()).await;
        assert!(shown.contains("hooks.example") && !shown.contains("whsec_member"));
        let mine = page(member.clone()).await;
        assert!(
            mine.contains("a@team.io")
                && !mine.contains("id=\"plan\"")
                && !mine.contains("id=\"api\"")
        );
        let plan = call(
            &state,
            form(
                "/app/example.com/account/plan",
                "account_type=personal".into(),
                Some(&member),
            ),
        )
        .await;
        assert_eq!(plan.status(), StatusCode::FORBIDDEN);
        let again = call(&state, form("/invite", format!("token={token}"), None)).await;
        assert!(
            body_text(again).await.contains("expired or was revoked"),
            "an invite works once"
        );
        assert_eq!(seats().await, 4, "a joined invite is still one seat");

        let id: String = sqlx::query_scalar("SELECT account_id FROM members")
            .fetch_one(&state.db)
            .await
            .unwrap();
        call(
            &state,
            form(
                "/app/example.com/account/team/remove",
                format!("id={id}"),
                Some(&owner),
            ),
        )
        .await;
        let out = call(&state, get("/app/example.com", Some(&member))).await;
        assert_eq!(
            out.headers()["location"],
            "/login",
            "removal ends their sessions"
        );
        assert_eq!(seats().await, 3);
        let invite_id: String =
            sqlx::query_scalar("SELECT id FROM invites WHERE email = 'b@team.io'")
                .fetch_one(&state.db)
                .await
                .unwrap();
        call(
            &state,
            form(
                "/app/example.com/account/team/revoke",
                format!("id={invite_id}"),
                Some(&owner),
            ),
        )
        .await;
        assert_eq!(seats().await, 2);
    }

    #[tokio::test]
    async fn theme_choice_is_set_on_the_page() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let pick = |theme: &'static str| {
            let (state, cookie) = (state.clone(), cookie.clone());
            async move {
                let body = format!("theme={theme}");
                call(
                    &state,
                    form("/app/example.com/account/theme", body, Some(&cookie)),
                )
                .await
                .status()
            }
        };
        let page = || {
            let (state, cookie) = (state.clone(), cookie.clone());
            async move { body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await }
        };
        assert!(
            page().await.contains(r#"<html lang="en">"#),
            "auto follows the system"
        );
        assert_eq!(pick("dark").await, StatusCode::SEE_OTHER);
        assert!(
            page()
                .await
                .contains(r#"<html lang="en" data-theme="dark">"#)
        );
        let account =
            body_text(call(&state, get("/app/example.com/account", Some(&cookie))).await).await;
        assert!(account.contains(r#"value="dark" checked"#));
        assert_eq!(pick("neon").await, StatusCode::BAD_REQUEST);
        pick("auto").await;
        assert!(page().await.contains(r#"<html lang="en">"#));
    }

    async fn connect_fake(state: &AppState, site: &str, provider: &str, key: &str) {
        let (ciphertext, nonce) = state.vault.encrypt(key).unwrap();
        sqlx::query(
            "INSERT INTO integrations (id, site_id, provider, key_ciphertext, key_nonce, last_synced_at, last_error, created_at)
             VALUES (?, ?, ?, ?, ?, 1, 'Dodo Payments returned HTTP 400', 1)",
        )
        .bind(provider)
        .bind(site)
        .bind(provider)
        .bind(ciphertext)
        .bind(nonce)
        .execute(&state.db)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn product_filter_clears_payments_it_will_reimport() {
        let (_dir, state, store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        connect_fake(&state, &site, "dodo", "fake_test_value_1234").await;
        let now = time::OffsetDateTime::now_utc();
        let pay = |id: &str, days: i64| Payment {
            site_id: site.clone(),
            provider: "dodo".into(),
            provider_payment_id: id.into(),
            ts: now - time::Duration::days(days),
            amount: 2900,
            currency: "usd".into(),
            amount_usd: Some(29.0),
            refunded: 0,
            status: "paid".into(),
            visitor_id: None,
            customer_id: None,
            is_renewal: false,
            plan: None,
        };
        store
            .upsert_payments(&[pay("pay_recent", 3), pay("pay_old", 200)])
            .unwrap();
        call(
            &state,
            form(
                "/app/example.com/settings/products",
                "provider=dodo&products=pdt_a".into(),
                Some(&cookie),
            ),
        )
        .await;
        let period = Period {
            from: (now - time::Duration::days(365)).date(),
            to: now.date(),
            tz: "UTC".into(),
        };
        let ids: Vec<String> = store
            .payment_list(&site, &period, PaymentFilter::All, 10, 0)
            .unwrap()
            .rows
            .into_iter()
            .map(|p| p.provider_payment_id)
            .collect();
        assert_eq!(ids, ["pay_old"], "only the re-imported window is cleared");
    }

    #[tokio::test]
    async fn dodo_connection_keeps_a_product_list() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        connect_fake(&state, &site, "dodo", "fake_test_value_1234").await;
        connect_fake(&state, &site, "stripe", "fake_test_value_1234").await;
        let settings = "/app/example.com/settings";
        let res = call(
            &state,
            form(
                "/app/example.com/settings/products",
                "provider=dodo&products=pdt_a%2C+pdt_b%2C+pdt_a".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(res.status(), StatusCode::SEE_OTHER);
        let saved: Option<String> = sqlx::query_scalar(
            "SELECT products FROM integrations WHERE site_id = ? AND provider = 'dodo'",
        )
        .bind(&site)
        .fetch_one(&state.db)
        .await
        .unwrap();
        assert_eq!(saved.as_deref(), Some("pdt_a,pdt_b"));
        let body = body_text(call(&state, get(settings, Some(&cookie))).await).await;
        assert!(body.contains(r#"name="products" value="pdt_a, pdt_b""#));
        assert_eq!(
            body.matches(r#"name="products""#).count(),
            1,
            "only Dodo has the field"
        );
        call(
            &state,
            form(
                "/app/example.com/settings/products",
                "provider=dodo&products=".into(),
                Some(&cookie),
            ),
        )
        .await;
        let cleared: Option<String> = sqlx::query_scalar(
            "SELECT products FROM integrations WHERE site_id = ? AND provider = 'dodo'",
        )
        .bind(&site)
        .fetch_one(&state.db)
        .await
        .unwrap();
        assert_eq!(cleared, None, "empty imports every product");
    }

    #[tokio::test]
    async fn healthy_key_with_no_payments_is_flagged() {
        let (_dir, state, store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        connect_fake(&state, &site, "dodo", "fake_test_value_1234").await;
        sqlx::query("UPDATE integrations SET last_error = NULL WHERE site_id = ?")
            .bind(&site)
            .execute(&state.db)
            .await
            .unwrap();
        let settings = "/app/example.com/settings";
        let warning = "No payments found with this key yet";
        let body = body_text(call(&state, get(settings, Some(&cookie))).await).await;
        assert!(body.contains(warning));
        store
            .upsert_payments(&[Payment {
                site_id: site.clone(),
                provider: "dodo".into(),
                provider_payment_id: "pay_1".into(),
                ts: time::OffsetDateTime::now_utc(),
                amount: 2900,
                currency: "usd".into(),
                amount_usd: Some(29.0),
                refunded: 0,
                status: "paid".into(),
                visitor_id: None,
                customer_id: None,
                is_renewal: false,
                plan: None,
            }])
            .unwrap();
        let body = body_text(call(&state, get(settings, Some(&cookie))).await).await;
        assert!(!body.contains(warning));
    }

    #[tokio::test]
    async fn connected_provider_shows_a_row_not_a_key_field() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        connect_fake(&state, &site, "dodo", "dodo_test_HIDDENhidden9xQ2").await;
        let uri = "/app/example.com/setup/payments".to_string();
        let body = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
        assert!(body.contains(r#"data-connected="dodo""#));
        assert!(body.contains(r#"Key ending <span class="mono">9xQ2</span>"#));
        assert!(
            !body.contains("HIDDEN"),
            "only the last four characters are shown"
        );
        assert!(
            body.contains("Dodo Payments returned HTTP 400"),
            "last error is shown"
        );
        assert!(
            body.contains(r#"<span class="badge bad">Error</span>"#),
            "a failing key is not shown as connected"
        );
        assert!(body.contains(">Manage</a>"));
        assert!(
            !body.contains(">Add<"),
            "a connected provider never shows Add"
        );
        assert!(
            !body.contains(r#"data-provider="dodo""#),
            "no key form for dodo"
        );
        assert!(
            body.contains(r#"data-provider="stripe""#),
            "others can still connect"
        );
    }

    #[tokio::test]
    async fn replace_key_reveals_the_form() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        connect_fake(&state, &site, "dodo", "dodo_test_HIDDENhidden9xQ2").await;
        let uri = "/app/example.com/setup/payments".to_string();
        let res = call(
            &state,
            get(&format!("{uri}?provider=dodo&replace=1"), Some(&cookie)),
        )
        .await;
        let body = body_text(res).await;
        assert!(
            body.contains(r#"data-provider="dodo""#),
            "replace reveals the form"
        );
        assert!(body.contains(r#"value="dodo" checked"#));
        assert!(body.contains("Save new key"));
        assert!(!body.contains("HIDDEN"));

        for p in [
            "stripe",
            "polar",
            "lemonsqueezy",
            "creem",
            "revenuecat",
            "paddle",
            "woocommerce",
            "shopify",
        ] {
            connect_fake(&state, &site, p, "fake_test_value_1234").await;
        }
        let body = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
        assert!(
            !body.contains(r#"name="key""#),
            "no key inputs when all are connected"
        );

        let res = call(
            &state,
            form(
                "/app/example.com/settings/disconnect",
                "provider=dodo&back=setup".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(res.headers()["location"], uri.as_str());
        let body = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
        assert!(
            body.contains(r#"data-provider="dodo""#),
            "a disconnected provider gets its form back"
        );

        let settings = "/app/example.com/settings";
        let body = body_text(call(&state, get(settings, Some(&cookie))).await).await;
        assert!(
            body.contains(r#"href="/app/example.com/setup/payments?provider=stripe&amp;replace=1">Replace key</a>"#),
            "settings links each connection to replacing its key"
        );
        let res = call(
            &state,
            form(
                "/app/example.com/settings/disconnect",
                "provider=stripe".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(
            res.headers()["location"],
            "/app/example.com/settings#payments"
        );
    }

    #[tokio::test]
    async fn settings_change_persists_and_rebuilds() {
        let (_dir, state, store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        seed(&store, &site);
        crate::sync::rebuild_attribution(&state, Some(&site)).await;
        assert_eq!(credited(&store, &site).as_deref(), Some("last"));

        let uri = "/app/example.com/settings".to_string();
        let res = call(
            &state,
            form(
                &uri,
                "model=first_touch&window_days=30&cookieless=on".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(res.status(), StatusCode::SEE_OTHER);
        let row: (String, i64, bool) = sqlx::query_as(
            "SELECT attribution_model, window_days, cookieless FROM sites WHERE id = ?",
        )
        .bind(&site)
        .fetch_one(&state.db)
        .await
        .unwrap();
        assert_eq!(row, ("first_touch".into(), 30, true));
        assert_eq!(credited(&store, &site).as_deref(), Some("first"));

        let page = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
        assert!(page.contains("data-cookieless") && page.contains("30 days"));
        call(
            &state,
            form(
                &uri,
                "model=first_touch&window_days=30&cookieless=consent".into(),
                Some(&cookie),
            ),
        )
        .await;
        let modes: (bool, bool) =
            sqlx::query_as("SELECT cookieless, consent FROM sites WHERE id = ?")
                .bind(&site)
                .fetch_one(&state.db)
                .await
                .unwrap();
        assert_eq!(modes, (true, true));
        let page = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
        assert!(page.contains(r#"value="consent" checked"#));
        let bad = call(
            &state,
            form(&uri, "model=linear&window_days=30".into(), Some(&cookie)),
        )
        .await;
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn dashboard_and_payments_render() {
        let (_dir, state, store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        seed(&store, &site);
        crate::sync::rebuild_attribution(&state, Some(&site)).await;

        assert_eq!(
            call(&state, get("/app", Some(&cookie))).await.headers()["location"]
                .to_str()
                .unwrap(),
            "/app/example.com".to_string()
        );
        for query in [
            "",
            "?range=7d&channels=source&location=city",
            "?range=12m&channels=campaign&pages=before",
            "?channels=nope",
            "?from=2020-01-01&to=2099-01-01&chart=channel",
        ] {
            let res = call(
                &state,
                get(&format!("/app/example.com{query}"), Some(&cookie)),
            )
            .await;
            assert_eq!(res.status(), StatusCode::OK, "{query}");
            let body = body_text(res).await;
            assert!(
                body.contains("$98") && body.contains(r#"class="chart rev"#),
                "{query}"
            );
        }
        for query in [
            "?view=goals",
            "?view=goals&gtab=goals",
            "?view=visitors&vtab=recent",
            "?view=payments",
            "?view=retention&ret=refunds",
            "?range=today&channel=Communities",
            "?country=DE&chart=total",
        ] {
            let res = call(
                &state,
                get(&format!("/app/example.com{query}"), Some(&cookie)),
            )
            .await;
            assert_eq!(res.status(), StatusCode::OK, "{query}");
        }
        let body = body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await;
        assert!(body.contains("aria-label=\"Weekly email\"") && !body.contains("Client report"));
        let res = call(
            &state,
            form(
                "/app/example.com/account/plan",
                "account_type=agency".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(
            res.headers()["location"],
            "/app/example.com/account?saved=plan#plan"
        );
        let body = body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await;
        assert!(
            body.contains("aria-label=\"Client report\"")
                && !body.contains("aria-label=\"Weekly email\"")
        );
        assert!(
            body.contains("<span>Agency</span>"),
            "the menu shows the plan"
        );
        assert!(
            body.contains(r#"aria-current="true"><span>Last 7 days</span>"#),
            "the default range"
        );
        assert!(body.contains("<b>1 of 2</b> payments matched"));
        assert!(body.contains("1 payment from Stripe had no visitor ID"));
        assert!(body.contains("client_reference_id: req.cookies.virling_vid"));
        assert!(body.contains(r#"href="/app/example.com/setup/payments">Connect</a>"#));
        assert!(body.contains(r#"action="/app/example.com/setup/dismiss""#));
        let res = call(
            &state,
            form(
                "/app/example.com/setup/dismiss",
                String::new(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(res.headers()["location"], "/app/example.com");
        let hidden = body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await;
        assert!(!hidden.contains("Finish setting up"), "dismissed for good");
        let week =
            body_text(call(&state, get("/app/example.com?range=7d", Some(&cookie))).await).await;
        assert!(
            week.contains(r#"aria-current="true"><span>Last 7 days</span>"#),
            "label follows the range"
        );
        assert!(body.contains(r#"aria-label="Hacker News""#), "source logo");
        assert!(body.contains(r#"src="/assets/flags/de.svg""#) && body.contains("Germany"));
        assert!(body.contains(r#"href="/app/example.com?range=today""#));
        assert!(body.contains(r#"href="/app/example.com/payments""#));
        assert!(body.contains(r#"href="/app/example.com?range=30d""#));
        assert!(!body.contains("/app/sites/"));
        let social = body_text(
            call(
                &state,
                get("/app/example.com?channel=Communities", Some(&cookie)),
            )
            .await,
        )
        .await;
        assert!(
            social.contains("Channel <b>Communities</b>")
                && social.contains("Communities brought 1 visitor")
        );
        assert!(social.contains(r#"<a class="clear" href="/app/example.com">Clear all</a>"#));
        assert!(
            social.contains(r#"class="opt on" href="/app/example.com?channel=Communities""#),
            "the popup marks the chosen value"
        );
        assert!(body.contains(r#"data-fpane="fp-country""#) && body.contains("Search countries"));
        assert!(body.contains(r#"href="/app/example.com?channel=AI">AI visitors</a>"#));
        let goals =
            body_text(call(&state, get("/app/example.com?view=goals", Some(&cookie))).await).await;
        assert!(goals.contains("Visited the site") && goals.contains("Edit funnel steps"));
        let res = call(&state, get("/app/example.com/payments", Some(&cookie))).await;
        assert_eq!(res.status(), StatusCode::OK);
        let body = body_text(res).await;
        assert!(body.contains("Someblog") || body.contains("someblog.dev"));
        assert!(body.contains("Unattributed"));
        assert!(body.contains("Net revenue") && body.contains("1 of 2 matched to a visit"));
        assert!(body.contains(r#"data-total="2""#), "drawer can count rows");
        let payer = crate::alias::Names::load(&state.db, &site, vec!["v:v1".into()])
            .await
            .unwrap()
            .get("v:v1")
            .name;
        assert!(body.contains(&payer) && body.contains(r#"class="heat""#));
        assert!(body.contains("Customer"));
        assert!(
            body.contains(r#"<span class="dim">Goal</span>Payment<svg"#),
            "the goal label has no count"
        );
        let q = payer.split(' ').next().unwrap().to_lowercase();
        let found = body_text(
            call(
                &state,
                get(&format!("/app/example.com/payments?q={q}"), Some(&cookie)),
            )
            .await,
        )
        .await;
        assert!(found.contains(&payer) && found.contains("Showing 1 to 1 of 1"));
        store
            .insert_events(&[Event {
                site_id: site.clone(),
                ts: time::OffsetDateTime::now_utc() - time::Duration::days(3),
                visitor_id: "v1".into(),
                session_id: "last".into(),
                kind: "goal".into(),
                name: Some("trial start".into()),
                path: "/signup".into(),
                referrer_host: None,
                utm_source: None,
                utm_medium: None,
                utm_campaign: None,
                utm_content: None,
                utm_term: None,
                channel: "Direct".into(),
                country: Some("DE".into()),
                device: "Desktop".into(),
                browser: "Firefox".into(),
                os: "macOS".into(),
                region: None,
                city: None,
                host: None,
                language: None,
                direct: None,
            }])
            .unwrap();
        let goals = body_text(
            call(
                &state,
                get("/app/example.com/payments?goal=trial+start", Some(&cookie)),
            )
            .await,
        )
        .await;
        assert!(goals.contains(r#"<span class="dim">Goal</span>trial start<svg"#));
        assert!(goals.contains(&payer));
        assert!(goals.contains("Someblog") || goals.contains("someblog.dev"));
        let unattributed = body_text(
            call(
                &state,
                get(
                    "/app/example.com/payments?filter=unattributed",
                    Some(&cookie),
                ),
            )
            .await,
        )
        .await;
        assert!(!unattributed.contains("/payments/stripe/pi_1\""));

        let mut req = get("/app/example.com/payments/stripe/pi_1", Some(&cookie));
        req.headers_mut().insert("x-drawer", "1".parse().unwrap());
        let drawer = body_text(call(&state, req).await).await;
        assert!(!drawer.contains("<html"), "drawer is a fragment");
        assert!(drawer.contains("Hacker News") && drawer.contains("Paid $49.00"));
        assert!(drawer.contains("Germany") && drawer.contains("Firefox on Desktop"));
        assert!(drawer.contains("2 visits") && drawer.contains(">v1</span>"));
        let full = call(
            &state,
            get("/app/example.com/payments/stripe/pi_2", Some(&cookie)),
        )
        .await;
        assert_eq!(full.status(), StatusCode::OK);
        assert!(body_text(full).await.contains("How to pass virling_vid"));
        assert_eq!(
            call(
                &state,
                get("/app/example.com/payments/stripe/nope", Some(&cookie)),
            )
            .await
            .status(),
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn dashboard_cards_switch_tabs() {
        let (_dir, state, store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        seed(&store, &site);
        crate::sync::rebuild_attribution(&state, Some(&site)).await;
        let page = |q: &'static str| {
            let (state, cookie) = (state.clone(), cookie.clone());
            async move {
                let res = call(&state, get(&format!("/app/example.com{q}"), Some(&cookie))).await;
                assert_eq!(res.status(), StatusCode::OK, "{q}");
                body_text(res).await
            }
        };
        let home = page("").await;
        for text in [
            "Channel",
            "Referral",
            "First page of the visit",
            "0 online",
            "Expand all",
        ] {
            assert!(home.contains(text), "{text}");
        }
        assert!(home.contains(r#"href="/app/example.com?channels=source#channels""#));
        assert!(home.contains(r#"href="/app/example.com?pages=before#pages""#));
        assert!(
            home.contains(r#"href="/app/example.com?channel=Referral""#),
            "rows filter"
        );
        assert!(
            home.contains(r#"href="/app/example.com?source=someblog.dev""#),
            "kids filter"
        );
        let pays = page("?view=payments").await;
        assert!(pays.contains("The outlined step is the visit that gets the credit."));
        assert!(pays.contains(r#"class="d3-chip on""#), "credited visit");
        assert!(pays.contains(">/last</span>"), "last page before paying");
        let payer = crate::alias::Names::load(&state.db, &site, vec!["v:v1".into()])
            .await
            .unwrap()
            .get("v:v1")
            .name;
        assert!(pays.contains(&payer) && pays.contains("Germany"));
        let tabs = page("?channels=source&location=city&pages=before").await;
        assert!(tabs.contains("someblog.dev"));
        assert!(tabs.contains("Last page before checkout"));
        assert!(
            tabs.contains(r#"href="/app/example.com?channels=source&#38;location=city#pages""#)
        );
    }

    #[tokio::test]
    async fn short_links_redirect_with_tags_and_count_clicks() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let bad = form(
            "/app/example.com/links",
            "place=x&destination=https%3A%2F%2Fevil.com%2F".into(),
            Some(&cookie),
        );
        let res = call(&state, bad).await;
        assert!(
            res.headers()["location"]
                .to_str()
                .unwrap()
                .ends_with("?channels=campaign&link_error=destination#channels")
        );
        let ok = form(
            "/app/example.com/links",
            "place=x&destination=%2Fpricing&name=Day+3+post".into(),
            Some(&cookie),
        );
        let res = call(&state, ok).await;
        assert_eq!(res.status(), StatusCode::SEE_OTHER);
        let ready = res.headers()["location"].to_str().unwrap().to_string();
        let slug: String = sqlx::query_scalar("SELECT slug FROM short_links")
            .fetch_one(&state.db)
            .await
            .unwrap();

        let click = Request::get(format!("/l/{slug}"))
            .header("user-agent", UA)
            .body(Body::empty())
            .unwrap();
        let res = call(&state, click).await;
        assert_eq!(res.status(), StatusCode::FOUND);
        assert_eq!(
            res.headers()["location"],
            format!(
                "https://example.com/pricing?utm_source=x.com&utm_medium=social&utm_campaign={slug}"
            )
            .as_str()
        );
        let bot = Request::get(format!("/l/{slug}"))
            .header("user-agent", "Googlebot/2.1")
            .body(Body::empty())
            .unwrap();
        assert_eq!(call(&state, bot).await.status(), StatusCode::FOUND);
        let clicks: i64 = sqlx::query_scalar("SELECT clicks FROM short_links")
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert_eq!(clicks, 1, "bots are not counted");
        assert_eq!(
            call(&state, get("/l/missing", None)).await.status(),
            StatusCode::NOT_FOUND
        );

        let body = body_text(call(&state, get(&ready, Some(&cookie))).await).await;
        assert!(body.contains("Link ready:") && body.contains(&format!("/l/{slug}")));
        assert!(body.contains("New tracked link"));
        let other = sign_in(&state, "other%40example.com").await;
        let id: String = sqlx::query_scalar("SELECT id FROM short_links")
            .fetch_one(&state.db)
            .await
            .unwrap();
        call(
            &state,
            form(
                "/app/example.com/links/delete",
                format!("id={id}"),
                Some(&other),
            ),
        )
        .await;
        call(
            &state,
            form(
                "/app/example.com/links/delete",
                format!("id={id}"),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(
            call(&state, get(&format!("/l/{slug}"), None))
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn viewed_pricing_appears_after_any_pricing_page() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let goals = |tab: &'static str| {
            let (state, cookie) = (state.clone(), cookie.clone());
            async move {
                let uri = format!("/app/example.com?view=goals{tab}");
                body_text(call(&state, get(&uri, Some(&cookie))).await).await
            }
        };
        let hit = |path: &str| {
            format!(
                r#"{{"n":"pageview","u":"https://example.com{path}","s":"example.com","v":"0b7c2d1e-aaaa-bbbb-cccc-1234567890ab","w":1280}}"#
            )
        };
        assert_eq!(post(&state, &hit("/"), UA).await, StatusCode::ACCEPTED);
        assert!(!goals("&gtab=goals").await.contains("<b>Viewed pricing</b>"));
        assert_eq!(
            post(&state, &hit("/pricing/team"), UA).await,
            StatusCode::ACCEPTED
        );
        let list = goals("&gtab=goals").await;
        assert!(
            list.contains("Any page under /pricing, automatic"),
            "in the goals list"
        );
        assert!(list.contains("Viewed pricing (any page under /pricing) and Paid are tracked"));
        let funnel = goals("").await;
        assert!(
            funnel.contains("Any page under /pricing<"),
            "in the default funnel"
        );
        assert_eq!(
            post(&state, &hit("/pricing"), UA).await,
            StatusCode::ACCEPTED
        );
        let funnel = goals("").await;
        assert!(funnel.contains(
            r#"data-value="page:/pricing*" aria-selected="false">Viewed pricing</button>"#
        ));
        assert!(funnel.contains(
            r#"data-value="page:/pricing" aria-selected="false">Viewed /pricing</button>"#
        ));
    }

    #[tokio::test]
    async fn saved_funnels_save_rename_and_delete() {
        let (_dir, state, store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        seed(&store, &site);
        let res = call(
            &state,
            form(
                "/app/example.com/funnels",
                "view=goals&range=30d&s1=page%3A%2Fpricing&s2=goal%3Asignup&s3=&fname=Trial+path"
                    .into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(res.status(), StatusCode::SEE_OTHER);
        let (id, steps): (String, String) = sqlx::query_as("SELECT id, steps FROM funnels")
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert_eq!(steps, "page:/pricing\ngoal:signup");
        assert_eq!(
            res.headers()["location"],
            format!("/app/example.com?range=30d&view=goals&funnel={id}#goals").as_str()
        );
        let page = |q: String| {
            let (state, cookie) = (state.clone(), cookie.clone());
            async move {
                body_text(
                    call(
                        &state,
                        get(&format!("/app/example.com?view=goals{q}"), Some(&cookie)),
                    )
                    .await,
                )
                .await
            }
        };
        let body = page(String::new()).await;
        assert!(body.contains(">Suggested</a>") && body.contains(">Trial path</a>"));
        let body = page(format!("&funnel={id}")).await;
        assert!(body.contains(r#"aria-current="true">Trial path</a>"#));
        assert!(body.contains("<b>Signup</b>") && body.contains(r#"value="Trial path""#));
        let body = page(format!("&funnel={id}&s1=goal%3Asignup")).await;
        assert!(!body.contains("<b>Viewed pricing</b>"), "URL steps win");

        let other = sign_in(&state, "other%40example.com").await;
        let rename = format!("view=goals&funnel={id}&s1=page%3A%2Fpricing&fname=Pricing+only");
        call(
            &state,
            form("/app/example.com/funnels", rename.clone(), Some(&other)),
        )
        .await;
        call(
            &state,
            form("/app/example.com/funnels", rename, Some(&cookie)),
        )
        .await;
        let (name, steps): (String, String) = sqlx::query_as("SELECT name, steps FROM funnels")
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert_eq!(
            (name.as_str(), steps.as_str()),
            ("Pricing only", "page:/pricing")
        );

        let res = call(
            &state,
            form(
                "/app/example.com/funnels/delete",
                format!("view=goals&funnel={id}"),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(
            res.headers()["location"],
            "/app/example.com?view=goals#goals"
        );
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM funnels")
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert_eq!(left, 0);
    }

    #[tokio::test]
    async fn segments_save_apply_and_scope_the_report() {
        let (_dir, state, store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        seed(&store, &site);
        let res = call(
            &state,
            form(
                "/app/example.com/segments",
                "range=30d&country=US&channel=AI&bogus=1&name=AI+in+the+US".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(
            res.headers()["location"],
            "/app/example.com?range=30d&channel=AI&country=US"
        );
        let (id, filters): (String, String) = sqlx::query_as("SELECT id, filters FROM segments")
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert_eq!(filters, "channel=AI\ncountry=US");
        let page = |q: &'static str| {
            let (state, cookie) = (state.clone(), cookie.clone());
            async move { body_text(call(&state, get(q, Some(&cookie))).await).await }
        };
        let body = page("/app/example.com?view=payments").await;
        assert!(
            body.contains(">AI in the US</a>") && !body.contains("aria-current=\"true\">AI in")
        );
        let body = page("/app/example.com?country=US&channel=AI").await;
        assert!(body.contains(r#"aria-current="true">AI in the US</a>"#));
        assert!(body.contains("Delete view") && !body.contains("Save as view"));

        let other = sign_in(&state, "other%40example.com").await;
        let pick = format!("segment={id}");
        call(
            &state,
            form(
                "/app/example.com/report/segment",
                pick.clone(),
                Some(&other),
            ),
        )
        .await;
        let body = page("/app/example.com/report").await;
        assert!(
            !body.contains("Segment: AI in the US"),
            "only the owner picks"
        );
        call(
            &state,
            form("/app/example.com/report/segment", pick, Some(&cookie)),
        )
        .await;
        let body = page("/app/example.com/report").await;
        assert!(body.contains("Segment: AI in the US"));
        assert!(body.contains(r#"aria-current="true">AI in the US</button>"#));

        call(
            &state,
            form(
                "/app/example.com/segments/delete",
                format!("segment={id}"),
                Some(&cookie),
            ),
        )
        .await;
        let body = page("/app/example.com/report").await;
        assert!(
            !body.contains("AI in the US"),
            "a deleted segment leaves the report"
        );

        let body = page("/app/example.com").await;
        assert!(
            body.contains(r#"data-open="nv">New view</button>"#) && body.contains("+ Add rule")
        );
        call(
            &state,
            form(
                "/app/example.com/segments",
                "team=1&channel=AI&name=Mine".into(),
                Some(&cookie),
            ),
        )
        .await;
        let shared: bool = sqlx::query_scalar("SELECT shared FROM segments WHERE name = 'Mine'")
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert!(!shared, "unticked Share with my team keeps it private");
        assert!(page("/app/example.com").await.contains(">Mine</a>"));
        let others = crate::dashboard::segments::list(&state.db, &site, "someone-else")
            .await
            .unwrap();
        assert!(
            others.iter().all(|s| s.name != "Mine"),
            "hidden from the team"
        );
        let res = call(
            &state,
            get(
                "/app/example.com/segments/preview?range=30d&channel=AI",
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK);
        let json: serde_json::Value = serde_json::from_str(&body_text(res).await).unwrap();
        assert_eq!(json["when"], "in the last 30 days");
        assert!(
            json["customers"].as_str().unwrap().ends_with("customer")
                || json["customers"].as_str().unwrap().ends_with("customers")
        );
    }

    #[tokio::test]
    async fn visitors_and_timeline_render() {
        let (_dir, state, store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        seed(&store, &site);
        let exit = Event {
            kind: "exit".into(),
            name: Some("github.com/virling/virling".into()),
            path: "/last".into(),
            referrer_host: None,
            utm_source: None,
            utm_medium: None,
            utm_campaign: None,
            utm_content: None,
            utm_term: None,
            channel: "Direct".into(),
            country: None,
            device: "Desktop".into(),
            browser: "Firefox".into(),
            os: "macOS".into(),
            region: None,
            city: None,
            host: None,
            language: None,
            direct: None,
            site_id: site.clone(),
            ts: time::OffsetDateTime::now_utc() - time::Duration::days(3)
                + time::Duration::minutes(2),
            visitor_id: "v1".into(),
            session_id: "last".into(),
        };
        store.insert_events(&[exit]).unwrap();
        crate::sync::rebuild_attribution(&state, Some(&site)).await;
        let label = crate::alias::Names::load(&state.db, &site, vec!["v:v1".into()])
            .await
            .unwrap()
            .get("v:v1")
            .name;

        let body =
            body_text(call(&state, get("/app/example.com/visitors", Some(&cookie))).await).await;
        assert!(body.contains(&label) && body.contains(r#"href="/app/example.com/visitors/v1""#));
        assert!(body.contains("github.com/virling/virling") && body.contains("/last"));
        assert!(
            body.contains(r#"aria-label="Hacker News""#),
            "first source logo"
        );
        assert!(body.contains("$49"));
        for query in [
            "?exit=page",
            "?paid=no",
            "?channel=Direct",
            "?source=nope.dev&range=7d",
        ] {
            let res = call(
                &state,
                get(&format!("/app/example.com/visitors{query}"), Some(&cookie)),
            )
            .await;
            assert_eq!(res.status(), StatusCode::OK, "{query}");
            assert!(
                body_text(res).await.contains("No visitors match"),
                "{query}"
            );
        }
        let hn = body_text(
            call(
                &state,
                get(
                    "/app/example.com/visitors?source=news.ycombinator.com&exit=link&paid=yes",
                    Some(&cookie),
                ),
            )
            .await,
        )
        .await;
        assert!(hn.contains(&label) && hn.contains("Clear filters"));

        let res = call(&state, get("/app/example.com/visitors/v1", Some(&cookie))).await;
        assert_eq!(res.status(), StatusCode::OK);
        let t = body_text(res).await;
        assert!(t.contains("Visit 1") && t.contains("Visit 2"));
        assert!(t.contains("Clicked out to") && t.contains("github.com/virling/virling"));
        assert!(t.contains("Left from") && t.contains("/first"));
        assert!(t.contains("Paid $49.00") && t.contains("/payments/stripe/pi_1"));
        assert!(
            !t.contains(r#"<b class="zero">$0</b>"#),
            "a paying visitor keeps the revenue color"
        );
        assert!(t.contains("2m 00s"), "time on page from the exit click");
        assert_eq!(
            call(
                &state,
                get("/app/example.com/visitors/nobody", Some(&cookie))
            )
            .await
            .status(),
            StatusCode::NOT_FOUND
        );

        let pays =
            body_text(call(&state, get("/app/example.com/payments", Some(&cookie))).await).await;
        assert!(pays.contains(&format!(
            r#"<a class="vis-link" href="/app/example.com/visitors/v1" title="Visitor timeline"><b>{label}</b></a>"#
        )));
        let dash = body_text(
            call(
                &state,
                get(
                    "/app/example.com?view=visitors&vtab=customers",
                    Some(&cookie),
                ),
            )
            .await,
        )
        .await;
        assert!(dash.contains(r#"href="/app/example.com/visitors/v1""#));
        let mut req = get("/app/example.com/payments/stripe/pi_1", Some(&cookie));
        req.headers_mut().insert("x-drawer", "1".parse().unwrap());
        let drawer = body_text(call(&state, req).await).await;
        assert!(drawer.contains(r#"class="j-visitor" href="/app/example.com/visitors/v1""#));
    }

    /// Two visits and a matched payment on the Wednesday of last full week, plus one unmatched payment.
    fn seed_last_week(store: &DuckStore, site: &str) -> time::Date {
        let today = time::OffsetDateTime::now_utc().date();
        let monday = crate::dashboard::report::last_week(today);
        let at = time::PrimitiveDateTime::new(
            monday + time::Duration::days(2),
            time::macros::time!(12:00),
        )
        .assume_utc();
        let visit = |session: &str, visitor: &str, channel: &str, host: &str| Event {
            site_id: site.into(),
            ts: at,
            visitor_id: visitor.into(),
            session_id: session.into(),
            kind: "pageview".into(),
            name: None,
            path: "/pricing".into(),
            referrer_host: Some(host.into()),
            utm_source: None,
            utm_medium: None,
            utm_campaign: None,
            utm_content: None,
            utm_term: None,
            channel: channel.into(),
            country: Some("DE".into()),
            device: "Desktop".into(),
            browser: "Firefox".into(),
            os: "macOS".into(),
            region: None,
            city: None,
            host: None,
            language: None,
            direct: None,
        };
        store
            .insert_events(&[
                visit("s1", "v1", "AI", "chatgpt.com"),
                visit("s2", "v2", "Organic search", "google.com"),
            ])
            .unwrap();
        let pay = |id: &str, visitor: Option<&str>| Payment {
            site_id: site.into(),
            provider: "stripe".into(),
            provider_payment_id: id.into(),
            ts: at + time::Duration::hours(1),
            amount: 4900,
            currency: "usd".into(),
            amount_usd: Some(49.0),
            refunded: 0,
            status: "paid".into(),
            visitor_id: visitor.map(Into::into),
            customer_id: None,
            is_renewal: false,
            plan: None,
        };
        store
            .upsert_payments(&[pay("pi_1", Some("v1")), pay("pi_2", None)])
            .unwrap();
        monday
    }

    #[tokio::test]
    async fn client_report_renders() {
        let (_dir, state, store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        make_agency(&state).await;
        let site = site_id(&state).await;
        let monday = seed_last_week(&store, &site);
        crate::sync::rebuild_attribution(&state, Some(&site)).await;
        let res = call(&state, get("/app/example.com/report", Some(&cookie))).await;
        assert_eq!(res.status(), StatusCode::OK);
        let body = body_text(res).await;
        let week = crate::dashboard::report::week_label(monday);
        assert!(body.contains(&week) && body.contains("Weekly revenue report"));
        assert!(
            body.contains("The week in one line") && body.contains("Revenue was $98 this week.")
        );
        assert!(body.contains("New customers") && body.contains("Revenue per visitor"));
        assert!(body.contains("Revenue by day") && body.contains(r#"class="r2-chart""#));
        assert!(body.contains("Where the money came from") && body.contains("chatgpt.com"));
        assert!(body.contains("Pages that sold") && body.contains("/pricing"));
        assert!(body.contains("$49 from 1 payment had no matched visit"));
        assert!(
            body.contains("[Your note to the client."),
            "placeholder in the app"
        );
        assert!(
            body.contains("Edit note")
                && body.contains("Download PDF")
                && body.contains("Send to client")
        );
        assert!(body.contains("The weekly email is off") && body.contains("Set up branding"));
        assert!(body.contains("Powered by <b>virling</b>"), "on by default");
        let older = monday - time::Duration::days(7);
        assert!(body.contains(&format!(r#"href="/app/example.com/report?week={older}""#)));
        let empty = body_text(
            call(
                &state,
                get(
                    &format!("/app/example.com/report?week={older}"),
                    Some(&cookie),
                ),
            )
            .await,
        )
        .await;
        assert!(empty.contains("No visits or payments this week."));

        let uri = "/app/example.com/settings/report";
        let bad = call(
            &state,
            form(
                uri,
                "agency_name=Kettle&logo_url=&accent=red&footer=".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(
            bad.headers()["location"],
            "/app/example.com/settings?error=accent#report"
        );
        let res = call(
            &state,
            form(
                uri,
                "agency_name=Kettle+and+Co.&logo_url=https%3A%2F%2Fkettle.co%2Flogo.png&accent=%23123ABC&footer=hello%40kettle.co&powered_by=on".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(res.status(), StatusCode::SEE_OTHER);
        let page = body_text(
            call(
                &state,
                get("/app/example.com/settings?saved=report", Some(&cookie)),
            )
            .await,
        )
        .await;
        assert!(page.contains(r#"value="Kettle and Co.""#) && page.contains("Saved. The report"));
        assert!(page.contains("Show Powered by Virling on reports"));
        let note = call(
            &state,
            form(
                "/app/example.com/report/note",
                "note=Shipped+the+pricing+page.&week=".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(
            note.headers()["location"],
            "/app/example.com/report?saved=note"
        );
        let body =
            body_text(call(&state, get("/app/example.com/report", Some(&cookie))).await).await;
        assert!(body.contains(r#"style="--accent:#123ABC""#));
        assert!(body.contains(r#"src="https://kettle.co/logo.png""#));
        assert!(body.contains("hello@kettle.co") && !body.contains("Set up branding"));
        assert!(
            body.contains("A note from Kettle and Co.")
                && body.contains("Shipped the pricing page.")
        );
        let saved = body_text(
            call(
                &state,
                get("/app/example.com/report?saved=note", Some(&cookie)),
            )
            .await,
        )
        .await;
        assert!(saved.contains("Saved your note."));

        let other = sign_in(&state, "other%40example.com").await;
        let link = || async {
            let page =
                body_text(call(&state, get("/app/example.com/settings", Some(&cookie))).await)
                    .await;
            page.find("http://localhost:8080/r/")
                .map(|i| page[i + 21..i + 21 + 67].to_string())
        };
        assert_eq!(link().await, None);
        let share = "/app/example.com/settings/share";
        call(&state, form(share, String::new(), Some(&cookie))).await;
        let first = link().await.unwrap();
        let res = call(&state, get(&first, None)).await;
        assert_eq!(res.status(), StatusCode::OK);
        let public = body_text(res).await;
        assert!(public.contains("Kettle and Co.") && public.contains("$98"));
        assert!(public.contains("Shipped the pricing page.") && !public.contains("Edit note"));
        assert_eq!(
            public.to_lowercase().matches("virling").count(),
            1,
            "only the Powered by line"
        );
        assert!(public.contains("Powered by <b>virling</b>"));
        assert!(public.contains(&format!(r#"href="{first}?week={older}""#)));
        call(
            &state,
            form(
                uri,
                "agency_name=Kettle+and+Co.&logo_url=&accent=&footer=".into(),
                Some(&cookie),
            ),
        )
        .await;
        let public = body_text(call(&state, get(&first, None)).await).await;
        assert!(
            !public.to_lowercase().contains("virling"),
            "no Virling branding with the line off"
        );
        assert_eq!(
            call(&state, form(share, String::new(), Some(&other)))
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
        call(&state, form(share, String::new(), Some(&cookie))).await;
        let second = link().await.unwrap();
        assert_ne!(first, second);
        assert_eq!(
            call(&state, get(&first, None)).await.status(),
            StatusCode::NOT_FOUND
        );
        call(
            &state,
            form(
                "/app/example.com/settings/unshare",
                String::new(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(link().await, None);
        assert_eq!(
            call(&state, get(&second, None)).await.status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            call(&state, get("/app/example.com/report", Some(&other)))
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn alert_emails_go_out_once() {
        let (_dir, state, store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        let now = time::OffsetDateTime::now_utc();
        let page = call(&state, get("/app/example.com/settings", Some(&cookie))).await;
        assert!(body_text(page).await.contains("Email alerts"));
        let path = "/app/example.com/settings/alerts";
        let res = call(
            &state,
            form(path, "sales=on&digest=on&hour=0".into(), Some(&cookie)),
        )
        .await;
        assert_eq!(
            res.headers()["location"],
            "/app/example.com/settings?saved=alerts#alerts"
        );
        let before = sent(&state).len();
        assert_eq!(
            crate::alerts::tick(&state, now).await.unwrap(),
            0,
            "nothing new yet"
        );
        store
            .upsert_payments(&[Payment {
                site_id: site.clone(),
                provider: "stripe".into(),
                provider_payment_id: "pi_alert".into(),
                ts: now + time::Duration::minutes(1),
                amount: 4900,
                currency: "usd".into(),
                amount_usd: Some(49.0),
                refunded: 0,
                status: "paid".into(),
                visitor_id: None,
                customer_id: None,
                is_renewal: false,
                plan: None,
            }])
            .unwrap();
        let later = now + time::Duration::minutes(2);
        assert_eq!(crate::alerts::tick(&state, later).await.unwrap(), 1);
        assert_eq!(
            crate::alerts::tick(&state, later).await.unwrap(),
            0,
            "never twice"
        );
        let mail = sent(&state);
        assert_eq!(mail.len(), before + 1);
        assert_eq!(mail[before].0, "me@example.com");
        assert!(mail[before].1.contains("New sale on example.com: $49"));
        sqlx::query("UPDATE email_alerts SET sales = 0, digest_day = 0")
            .execute(&state.db)
            .await
            .unwrap();
        let tomorrow = now + time::Duration::days(1);
        assert_eq!(crate::alerts::tick(&state, tomorrow).await.unwrap(), 1);
        assert_eq!(
            crate::alerts::tick(&state, tomorrow).await.unwrap(),
            0,
            "one digest a day"
        );
        assert!(
            sent(&state)
                .last()
                .unwrap()
                .1
                .starts_with("Yesterday on example.com")
        );
    }

    #[tokio::test]
    async fn change_alerts_check_once_a_day_and_stay_quiet_without_a_change() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let path = "/app/example.com/settings/alerts";
        call(
            &state,
            form(path, "changes=on&hour=0".into(), Some(&cookie)),
        )
        .await;
        let page = call(&state, get("/app/example.com/settings", Some(&cookie))).await;
        assert!(body_text(page).await.contains(r#"name="changes" checked"#));
        let before = sent(&state).len();
        let tomorrow = time::OffsetDateTime::now_utc() + time::Duration::days(1);
        assert_eq!(crate::alerts::tick(&state, tomorrow).await.unwrap(), 0);
        assert_eq!(sent(&state).len(), before);
        let day: i64 = sqlx::query_scalar("SELECT changes_day FROM email_alerts")
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert_eq!(day, i64::from(tomorrow.date().to_julian_day()));
    }

    #[tokio::test]
    async fn setup_reminders_go_out_once_each_for_new_sites() {
        let (_dir, state, _store) = setup().await;
        let now = time::OffsetDateTime::now_utc();
        let tick = || crate::setup_emails::tick(&state, now);
        assert_eq!(tick().await.unwrap(), 0, "a new site gets a day");
        let aged = |days: i64| {
            sqlx::query("UPDATE sites SET created_at = ?")
                .bind(
                    (now - time::Duration::days(days))
                        .unix_timestamp()
                        .to_string(),
                )
                .execute(&state.db)
        };
        aged(30).await.unwrap();
        assert_eq!(tick().await.unwrap(), 0, "an old site is left alone");
        aged(2).await.unwrap();
        let before = sent(&state).len();
        assert_eq!(tick().await.unwrap(), 1);
        assert_eq!(tick().await.unwrap(), 0, "never twice");
        let batch = r#"[{"n":"pageview","u":"https://example.com/","s":"example.com","v":"vsetup01","w":1440}]"#;
        assert_eq!(post(&state, batch, UA).await, StatusCode::ACCEPTED);
        let revenue = |on: bool| {
            sqlx::query("UPDATE sites SET track_revenue = ?")
                .bind(on)
                .execute(&state.db)
        };
        revenue(false).await.unwrap();
        assert_eq!(tick().await.unwrap(), 0, "no payments reminder when off");
        revenue(true).await.unwrap();
        assert_eq!(
            tick().await.unwrap(),
            1,
            "visits arrived, payments are next"
        );
        assert_eq!(tick().await.unwrap(), 0);
        let mail = sent(&state);
        assert_eq!(mail[before].1, "Add the script to see your first visit");
        assert_eq!(
            mail[before + 1].1,
            "Connect payments to see which channels pay"
        );
    }

    #[tokio::test]
    async fn notify_posts_to_the_site_webhook_when_it_has_one() {
        type Got = Arc<std::sync::Mutex<Vec<String>>>;
        let (_dir, mut state, _store) = setup().await;
        let site = site_id(&state).await;
        let data = serde_json::json!({ "changes": [] });
        let send = |state: AppState, data: serde_json::Value, site: String| async move {
            crate::webhooks::notify(
                &state,
                &site,
                "example.com",
                "alert.unusual_change",
                data,
                "x",
            )
            .await
            .unwrap()
        };
        send(state.clone(), data.clone(), site.clone()).await;
        let got: Got = Default::default();
        let sink = got.clone();
        let hook = axum::Router::new().route(
            "/hook",
            axum::routing::post(move |h: axum::http::HeaderMap| {
                let sink = sink.clone();
                async move {
                    let kind = h["virling-event"].to_str().unwrap().to_string();
                    sink.lock().unwrap().push(kind);
                    StatusCode::OK
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, hook).await.unwrap() });
        state.favicons = reqwest::Client::new();
        let (uc, un) = state.vault.encrypt(&format!("http://{addr}/hook")).unwrap();
        let (sc, sn) = state.vault.encrypt("whsec_test").unwrap();
        sqlx::query(
            "INSERT INTO webhooks (site_id, url_ciphertext, url_nonce, secret_ciphertext, secret_nonce, host, sent_until, goals_until)
             VALUES (?, ?, ?, ?, ?, '127.0.0.1', 0, 0)",
        )
        .bind(&site)
        .bind(uc)
        .bind(un)
        .bind(sc)
        .bind(sn)
        .execute(&state.db)
        .await
        .unwrap();
        send(state.clone(), data, site).await;
        assert_eq!(*got.lock().unwrap(), ["alert.unusual_change"]);
    }

    #[tokio::test]
    async fn webhooks_send_signed_payments_and_goals_once() {
        type Got = Arc<std::sync::Mutex<Vec<(String, String, String)>>>;
        let (_dir, mut state, store) = setup().await;
        let site = site_id(&state).await;
        let got: Got = Default::default();
        let sink = got.clone();
        let hook = axum::Router::new().route(
            "/hook",
            axum::routing::post(move |h: axum::http::HeaderMap, body: String| {
                let sink = sink.clone();
                async move {
                    let head = |k: &str| h[k].to_str().unwrap().to_string();
                    let row = (head("virling-event"), head("virling-signature"), body);
                    sink.lock().unwrap().push(row);
                    StatusCode::OK
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, hook).await.unwrap() });
        state.favicons = reqwest::Client::new();
        let (uc, un) = state.vault.encrypt(&format!("http://{addr}/hook")).unwrap();
        let (sc, sn) = state.vault.encrypt("whsec_test").unwrap();
        let start = time::OffsetDateTime::now_utc() - time::Duration::minutes(5);
        sqlx::query(
            "INSERT INTO webhooks (site_id, url_ciphertext, url_nonce, secret_ciphertext, secret_nonce, host, sent_until, goals_until)
             VALUES (?, ?, ?, ?, ?, '127.0.0.1', ?, ?)",
        )
        .bind(&site)
        .bind(uc)
        .bind(un)
        .bind(sc)
        .bind(sn)
        .bind(start.unix_timestamp())
        .bind((start.unix_timestamp_nanos() / 1000) as i64)
        .execute(&state.db)
        .await
        .unwrap();
        let vid = "0b7c2d1e-aaaa-bbbb-cccc-1234567890ab";
        let batch = format!(
            r#"[{{"n":"pageview","u":"https://example.com/","r":"https://chatgpt.com/","s":"example.com","v":"{vid}","w":1440}},
            {{"n":"goal","u":"https://example.com/signup","s":"example.com","v":"{vid}","w":1440,"g":"signup"}}]"#
        );
        assert_eq!(post(&state, &batch, UA).await, StatusCode::ACCEPTED);
        store
            .upsert_payments(&[Payment {
                site_id: site.clone(),
                provider: "stripe".into(),
                provider_payment_id: "pi_hook".into(),
                ts: time::OffsetDateTime::now_utc() + time::Duration::seconds(1),
                amount: 4900,
                currency: "usd".into(),
                amount_usd: Some(49.0),
                refunded: 0,
                status: "paid".into(),
                visitor_id: Some(vid.into()),
                customer_id: None,
                is_renewal: false,
                plan: None,
            }])
            .unwrap();
        crate::sync::rebuild_attribution(&state, Some(&site)).await;
        crate::webhooks::tick(&state).await.unwrap();
        crate::webhooks::tick(&state).await.unwrap();
        let got = got.lock().unwrap().clone();
        let kinds: Vec<&str> = got.iter().map(|g| g.0.as_str()).collect();
        assert_eq!(kinds, ["payment.attributed", "goal.completed"], "each once");
        for (_, sig, body) in &got {
            let t: i64 = sig[2..sig.find(',').unwrap()].parse().unwrap();
            assert_eq!(*sig, crate::webhooks::signature("whsec_test", t, body));
        }
        let pay: serde_json::Value = serde_json::from_str(&got[0].2).unwrap();
        assert_eq!(pay["site"], "example.com");
        assert_eq!(pay["data"]["channel"], "AI");
        assert_eq!(pay["data"]["amount"], 4900);
        let goal: serde_json::Value = serde_json::from_str(&got[1].2).unwrap();
        assert_eq!(goal["data"]["goal"], "signup");
        assert_eq!(goal["data"]["visitor_id"], vid);

        let cookie = sign_in(&state, "me%40example.com").await;
        for private in [
            "https%3A%2F%2F10.0.0.5%2Fhook",
            "https%3A%2F%2F%5B%3A%3A1%5D%2F",
        ] {
            let res = call(
                &state,
                form(
                    "/app/example.com/settings/webhook",
                    format!("url={private}"),
                    Some(&cookie),
                ),
            )
            .await;
            assert_eq!(
                res.headers()["location"],
                "/app/example.com/settings?error=webhook#webhooks",
                "a private IP is refused"
            );
        }
        let plain = "url=http%3A%2F%2Fexample.com%2Fhook".to_string();
        let res = call(
            &state,
            form("/app/example.com/settings/webhook", plain, Some(&cookie)),
        )
        .await;
        assert_eq!(
            res.headers()["location"],
            "/app/example.com/settings?error=webhook#webhooks"
        );
        let page =
            body_text(call(&state, get("/app/example.com/settings", Some(&cookie))).await).await;
        assert!(page.contains("127.0.0.1") && page.contains("whsec_test"));
    }

    #[tokio::test]
    async fn manual_report_sends_are_limited_per_hour() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        make_agency(&state).await;
        let send = "/app/example.com/report/send";
        for _ in 0..5 {
            let res = call(&state, form(send, "week=".into(), Some(&cookie))).await;
            assert_eq!(
                res.headers()["location"],
                "/app/example.com/report?error=none"
            );
        }
        let res = call(&state, form(send, "week=".into(), Some(&cookie))).await;
        assert_eq!(
            res.headers()["location"],
            "/app/example.com/report?error=limit"
        );
    }

    #[tokio::test]
    async fn weekly_report_goes_out_once_per_week() {
        use crate::dashboard::schedule;
        let (_dir, state, store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        make_agency(&state).await;
        let site = site_id(&state).await;
        let monday = seed_last_week(&store, &site);
        crate::sync::rebuild_attribution(&state, Some(&site)).await;
        let before = sent(&state).len();
        let send = "/app/example.com/report/send";
        let res = call(&state, form(send, "week=".into(), Some(&cookie))).await;
        assert_eq!(
            res.headers()["location"],
            "/app/example.com/report?error=none"
        );
        let path = "/app/example.com/report/schedule";
        let bad = call(
            &state,
            form(
                path,
                "on=on&weekday=0&minute=540&recipients=nope&week=".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(
            bad.headers()["location"],
            "/app/example.com/report?error=recipients"
        );
        let ok = call(
            &state,
            form(
                path,
                "on=on&weekday=0&minute=540&recipients=client%40kettle.co%0Aops%40kettle.co&week="
                    .into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(
            ok.headers()["location"],
            "/app/example.com/report?saved=schedule"
        );
        let page =
            body_text(call(&state, get("/app/example.com/report", Some(&cookie))).await).await;
        assert!(page.contains("Sent every Monday at 9:00 to <b>client@kettle.co</b> and 1 more."));

        // Saved just now, so this week's send time is still ahead or already skipped.
        let (s, _) = schedule::load(&state.db, &site).await.unwrap();
        assert_eq!(s.recipients, ["client@kettle.co", "ops@kettle.co"]);
        sqlx::query("UPDATE report_brands SET send_from = 0 WHERE site_id = ?")
            .bind(&site)
            .execute(&state.db)
            .await
            .unwrap();
        let at = time::PrimitiveDateTime::new(
            monday + time::Duration::days(7),
            time::macros::time!(9:01),
        )
        .assume_utc();
        assert_eq!(schedule::tick(&state, at).await.unwrap(), 1);
        assert_eq!(
            schedule::tick(&state, at).await.unwrap(),
            0,
            "never twice for a week"
        );
        assert_eq!(
            schedule::tick(&state, at + time::Duration::hours(30))
                .await
                .unwrap(),
            0
        );
        let mails = sent(&state);
        assert_eq!(mails.len(), before + 2);
        let (to, subject, text) = &mails[before];
        assert_eq!(to, "client@kettle.co");
        assert!(subject.starts_with("Weekly revenue report for example.com"));
        assert!(
            text.contains("Revenue was $98 this week.")
                && text.contains("http://localhost:8080/r/")
        );
        let sent_at: Option<i64> =
            sqlx::query_scalar("SELECT sent_at FROM report_sends WHERE site_id = ? AND week = ?")
                .bind(&site)
                .bind(monday.to_string())
                .fetch_one(&state.db)
                .await
                .unwrap();
        assert!(sent_at.is_some());

        let res = call(&state, form(send, "week=".into(), Some(&cookie))).await;
        assert_eq!(res.headers()["location"], "/app/example.com/report?sent=2");
        assert_eq!(
            sent(&state).len(),
            before + 4,
            "sending by hand always goes out"
        );
        let page =
            body_text(call(&state, get("/app/example.com/report?sent=2", Some(&cookie))).await)
                .await;
        assert!(page.contains("Sent the report to 2 people."));
    }

    #[tokio::test]
    async fn weekly_report_posts_to_slack() {
        use crate::dashboard::schedule;
        let (_dir, state, store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        make_agency(&state).await;
        let site = site_id(&state).await;
        let monday = seed_last_week(&store, &site);
        crate::sync::rebuild_attribution(&state, Some(&site)).await;
        let path = "/app/example.com/report/schedule";
        let bad = call(
            &state,
            form(
                path,
                "on=on&weekday=0&minute=540&recipients=&slack=https%3A%2F%2Fexample.com%2Fhook&week="
                    .into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(
            bad.headers()["location"],
            "/app/example.com/report?error=slack"
        );
        let ok = call(
            &state,
            form(
                path,
                "on=on&weekday=0&minute=540&recipients=&slack=https%3A%2F%2Fhooks.slack.com%2Fservices%2FT1%2FB1%2Fx&week="
                    .into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(
            ok.headers()["location"],
            "/app/example.com/report?saved=schedule",
            "Slack alone is enough"
        );
        let page =
            body_text(call(&state, get("/app/example.com/report", Some(&cookie))).await).await;
        assert!(page.contains("Sent every Monday at 9:00 to <b>Slack</b>."));

        let posts: Arc<std::sync::Mutex<Vec<serde_json::Value>>> = Arc::default();
        let seen = posts.clone();
        let app = axum::Router::new().fallback(move |body: axum::body::Bytes| {
            let seen = seen.clone();
            async move {
                seen.lock()
                    .unwrap()
                    .push(serde_json::from_slice(&body).unwrap());
                "ok"
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/hook", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        schedule::set_slack(&state, &site, Some(&url))
            .await
            .unwrap();
        sqlx::query("UPDATE report_brands SET send_from = 0 WHERE site_id = ?")
            .bind(&site)
            .execute(&state.db)
            .await
            .unwrap();
        let before = sent(&state).len();
        let at = time::PrimitiveDateTime::new(
            monday + time::Duration::days(7),
            time::macros::time!(9:01),
        )
        .assume_utc();
        assert_eq!(schedule::tick(&state, at).await.unwrap(), 1);
        assert_eq!(sent(&state).len(), before, "no email without recipients");
        let posts = posts.lock().unwrap();
        let text = posts[0]["text"].as_str().unwrap();
        assert!(
            text.starts_with("*Weekly report for example.com*"),
            "{text}"
        );
        assert!(text.contains("|Open the full report>"));
    }

    #[tokio::test]
    async fn personal_plan_gets_a_weekly_email_to_itself() {
        use crate::dashboard::schedule;
        let (_dir, state, store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        let monday = seed_last_week(&store, &site);
        crate::sync::rebuild_attribution(&state, Some(&site)).await;
        // An agency that switched to Personal keeps its old client recipients and branding.
        sqlx::query("INSERT INTO report_brands (site_id, agency_name, note, recipients) VALUES (?, 'Kettle', 'Hi there', 'client@kettle.co')")
            .bind(&site)
            .execute(&state.db)
            .await
            .unwrap();
        let page =
            body_text(call(&state, get("/app/example.com/report", Some(&cookie))).await).await;
        assert!(
            page.contains("<b>Weekly email</b>")
                && page.contains(r#"<div class="r2-name">virling</div>"#)
        );
        for gone in [
            "Send to client",
            "Edit note",
            "Kettle",
            "Hi there",
            "client@kettle.co",
            "Powered by",
        ] {
            assert!(!page.contains(gone), "{gone}");
        }
        let settings =
            body_text(call(&state, get("/app/example.com/settings", Some(&cookie))).await).await;
        assert!(!settings.contains("Agency name") && !settings.contains("Client link"));
        let ok = call(
            &state,
            form(
                "/app/example.com/report/schedule",
                "on=on&weekday=0&minute=540&recipients=&week=".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(
            ok.headers()["location"],
            "/app/example.com/report?saved=schedule"
        );
        let (s, _) = schedule::load(&state.db, &site).await.unwrap();
        assert_eq!(s.recipients, ["me@example.com"]);
        sqlx::query("UPDATE report_brands SET send_from = 0, recipients = 'client@kettle.co' WHERE site_id = ?")
            .bind(&site)
            .execute(&state.db)
            .await
            .unwrap();
        let before = sent(&state).len();
        let at = time::PrimitiveDateTime::new(
            monday + time::Duration::days(7),
            time::macros::time!(9:00),
        )
        .assume_utc()
        .max(time::OffsetDateTime::now_utc());
        assert_eq!(
            schedule::tick(&state, at + time::Duration::minutes(1))
                .await
                .unwrap(),
            1
        );
        let mails = sent(&state);
        assert_eq!(mails.len(), before + 1);
        let (to, _, text) = &mails[before];
        assert_eq!(to, "me@example.com", "never the old client");
        assert!(!text.contains("Kettle") && !text.contains("Hi there"));
    }

    #[tokio::test]
    async fn report_email_renders_with_our_icons() {
        let (_dir, state, store) = setup().await;
        let site = site_id(&state).await;
        make_agency(&state).await;
        let monday = seed_last_week(&store, &site);
        crate::sync::rebuild_attribution(&state, Some(&site)).await;
        let s: crate::sites::Site = sqlx::query_as(
            "SELECT id, domain, timezone, cookieless, same_visit, return_minutes, sample_data, ignore_ips, track_revenue FROM sites WHERE id = ?",
        )
        .bind(&site)
        .fetch_one(&state.db)
        .await
        .unwrap();
        let r = crate::dashboard::report::view(&state, &s, monday, false)
            .await
            .unwrap();
        let (subject, text, html) =
            crate::dashboard::schedule::email(&r, "https://app.example", "https://app.example/r/t")
                .unwrap();
        assert!(subject.contains("example.com"));
        assert!(html.contains(r#"src="https://app.example/assets/icons/chatgpt.svg""#));
        assert!(
            html.contains("Open the full report")
                && html.contains(r#"href="https://app.example/r/t""#)
        );
        assert!(html.contains("Revenue was $98 this week.") && html.contains("Powered by"));
        assert!(
            !html.contains("<svg") && !html.contains("<script"),
            "no inline SVG or scripts in email"
        );
        assert!(text.contains("Where the money came from"));
        let icon = call(&state, get("/assets/icons/chatgpt.svg", None)).await;
        assert_eq!(icon.status(), StatusCode::OK);
        let glyph = call(&state, get("/assets/icons/glyph-direct.svg", None)).await;
        assert_eq!(glyph.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn empty_dashboard_waits_for_the_first_visit() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        connect_fake(&state, &site, "dodo", "dodo_test_key_1234").await;
        let body = body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await;
        assert!(body.contains("Waiting for your first visitor"));
        assert!(body.contains("Waiting for the first pageview"));
        assert!(body.contains("Dodo Payments, read-only key"));
        assert!(body.contains(r#"data-site=&#34;example.com&#34;"#));
        assert!(body.contains("after the first visit and payment"));
        let payments =
            body_text(call(&state, get("/app/example.com/payments", Some(&cookie))).await).await;
        assert!(
            payments.contains("No payments yet") && payments.contains("Dodo Payments is connected")
        );
    }

    #[tokio::test]
    async fn old_site_urls_redirect_to_the_domain() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        for (old, new) in [
            (
                "dashboard?pages=visitors",
                "/app/example.com?pages=visitors",
            ),
            (
                "payments/stripe/pi_1",
                "/app/example.com/payments/stripe/pi_1",
            ),
            ("settings", "/app/example.com/settings"),
        ] {
            let res = call(
                &state,
                get(&format!("/app/sites/{site}/{old}"), Some(&cookie)),
            )
            .await;
            assert_eq!(res.status(), StatusCode::PERMANENT_REDIRECT, "{old}");
            assert_eq!(res.headers()["location"], new, "{old}");
        }
        let other = sign_in(&state, "other%40example.com").await;
        let res = call(
            &state,
            get(&format!("/app/sites/{site}/dashboard"), Some(&other)),
        )
        .await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn favicon_replaces_the_letter_once_cached() {
        let (_dir, state, _store) = setup().await;
        let cookie = sign_in(&state, "me%40example.com").await;
        let site = site_id(&state).await;
        let page = || async {
            body_text(call(&state, get("/app/example.com/settings", Some(&cookie))).await).await
        };
        assert!(page().await.contains(r#"<span class="favicon">E</span>"#));
        let failed = "INSERT INTO site_icons (site_id, content_type, body, fetched_at) VALUES (?, NULL, NULL, 5)";
        sqlx::query(failed)
            .bind(&site)
            .execute(&state.db)
            .await
            .unwrap();
        assert!(
            page().await.contains(r#"<span class="favicon">E</span>"#),
            "failed fetch keeps the letter"
        );
        sqlx::query(
            "UPDATE site_icons SET content_type = 'image/svg+xml', body = ? WHERE site_id = ?",
        )
        .bind(b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec())
        .bind(&site)
        .execute(&state.db)
        .await
        .unwrap();
        assert!(
            page()
                .await
                .contains(r#"<img class="favicon" src="/app/example.com/icon?v=5""#)
        );
        let res = call(&state, get("/app/example.com/icon", Some(&cookie))).await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()["content-type"], "image/svg+xml");
        assert!(
            res.headers()["content-security-policy"]
                .to_str()
                .unwrap()
                .contains("sandbox")
        );
        let other = sign_in(&state, "other%40example.com").await;
        let res = call(&state, get("/app/example.com/icon", Some(&other))).await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn source_icons_are_served_without_sign_in() {
        let (_dir, state, _store) = setup().await;
        sqlx::query("INSERT INTO source_icons VALUES ('someblog.dev', 'image/png', ?, 5)")
            .bind(b"PNG".to_vec())
            .execute(&state.db)
            .await
            .unwrap();
        let res = call(&state, get("/source-icons/someblog.dev?v=5", None)).await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()["content-type"], "image/png");
        assert_eq!(res.headers()["x-content-type-options"], "nosniff");
        assert!(
            res.headers()["content-security-policy"]
                .to_str()
                .unwrap()
                .contains("sandbox")
        );
        assert_eq!(body_text(res).await, "PNG");
        for path in ["/source-icons/other.dev", "/source-icons/127.0.0.1"] {
            assert_eq!(
                call(&state, get(path, None)).await.status(),
                StatusCode::NOT_FOUND
            );
        }
    }

    #[tokio::test]
    async fn other_accounts_cannot_open_a_site() {
        let (_dir, state, _store) = setup().await;
        let site = site_id(&state).await;
        let cookie = sign_in(&state, "other%40example.com").await;
        for path in [
            "dashboard",
            "payments",
            "payments/stripe/pi_1",
            "settings",
            "setup/payments",
            "setup/checkout",
            "setup/script",
            "latest-event",
        ] {
            let res = call(
                &state,
                get(&format!("/app/example.com/{path}"), Some(&cookie)),
            )
            .await;
            assert_eq!(res.status(), StatusCode::NOT_FOUND, "{path}");
        }
        let res = call(
            &state,
            form(
                "/app/example.com/settings",
                "model=first_touch&window_days=30".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        let res = call(
            &state,
            form(
                "/app/example.com/settings/disconnect",
                "provider=stripe".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        let res = call(
            &state,
            form(
                "/app/example.com/setup/dismiss",
                String::new(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        let model: String = sqlx::query_scalar("SELECT attribution_model FROM sites WHERE id = ?")
            .bind(&site)
            .fetch_one(&state.db)
            .await
            .unwrap();
        assert_eq!(model, "last_non_direct");
    }
}
