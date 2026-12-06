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
mod tests;
