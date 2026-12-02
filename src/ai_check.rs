use std::net::SocketAddr;

use askama::Template;
use axum::Form;
use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use time::OffsetDateTime;

use crate::answers::{self, Assistant, ROUTER_BASE};
use crate::app::{AppState, Config};

pub const PATH: &str = "/tools/ai-check";
const ACTION: &str = "ai_check";
const QUESTIONS: usize = 3;
const PER_DAY: i64 = 20;
const MAX_CHARS: usize = 200;
/// A check still without results after this long was cut off by a restart.
const STALE_SECS: i64 = 600;

/// On only with a monthly budget, Turnstile and a server-wide key, so every paid call is behind a bot check.
pub fn enabled(c: &Config) -> bool {
    c.ai_check_budget_usd.is_some() && c.turnstile.is_some() && !keys(c).is_empty()
}

/// Server-wide keys only: each assistant's own, else OpenRouter's, flagged true.
fn keys(c: &Config) -> Vec<(Assistant, String, bool)> {
    Assistant::ALL
        .into_iter()
        .filter_map(|a| match c.ai_keys.get(a) {
            Some(k) => Some((a, k.to_string(), false)),
            None => c.ai_keys.router().map(|k| (a, k.to_string(), true)),
        })
        .collect()
}

/// A bare lowercase domain from what a visitor typed, or None for anything else.
pub fn clean_domain(input: &str) -> Option<String> {
    let s = input.trim().to_ascii_lowercase();
    let s = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .unwrap_or(&s);
    let s = s.split(['/', '?', '#']).next()?;
    let s = s.strip_prefix("www.").unwrap_or(s);
    let ok = s.len() <= 253
        && s.contains('.')
        && s.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
        && s.rsplit('.')
            .next()
            .is_some_and(|t| t.chars().all(|c| c.is_ascii_alphabetic()));
    ok.then(|| s.to_string())
}

/// One line of plain text, 8 to 200 characters, or None.
pub fn clean_question(input: &str) -> Option<String> {
    let q = input
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (8..=MAX_CHARS).contains(&q.chars().count()).then_some(q)
}

#[derive(Template)]
#[template(path = "ai_check.html")]
struct CheckPage {
    turnstile: String,
    domain: String,
    questions: Vec<String>,
    error: Option<&'static str>,
    result: Option<Scorecard>,
}

struct Scorecard {
    url: String,
    domain: String,
    questions: Vec<String>,
    /// None while the assistants are still answering.
    rows: Option<Vec<Row>>,
    stale: bool,
}

#[derive(Serialize, Deserialize)]
struct Row {
    provider: String,
    /// Per question: whether the answer named the site, None when the assistant failed.
    named: Vec<Option<bool>>,
}

impl Row {
    fn name(&self) -> &'static str {
        Assistant::ALL
            .into_iter()
            .find(|a| a.as_str() == self.provider)
            .map_or("", Assistant::name)
    }

    fn line(&self) -> String {
        let answered = self.named.iter().flatten().count();
        let named = self.named.iter().flatten().filter(|n| **n).count();
        if answered == 0 {
            format!("{} did not answer", self.name())
        } else {
            format!("{} named you in {named} of {answered} answers", self.name())
        }
    }
}

impl Scorecard {
    fn summary(&self) -> String {
        let rows = self.rows.as_deref().unwrap_or_default();
        let lines: Vec<String> = rows.iter().map(Row::line).collect();
        lines.join(". ")
    }
}

fn render(p: CheckPage, cache: &'static str) -> Response {
    match p.render() {
        Ok(html) => ([(header::CACHE_CONTROL, cache)], Html(html)).into_response(),
        Err(err) => {
            tracing::error!(%err, "template render failed");
            (StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong").into_response()
        }
    }
}

fn site_key(state: &AppState) -> String {
    state
        .config
        .turnstile
        .as_ref()
        .map(|t| t.site_key.clone())
        .unwrap_or_default()
}

#[derive(Deserialize, Default)]
pub struct Prefill {
    domain: Option<String>,
    q1: Option<String>,
    q2: Option<String>,
    q3: Option<String>,
}

pub async fn form(State(state): State<AppState>, Query(p): Query<Prefill>) -> Response {
    let cut = |s: Option<String>| s.unwrap_or_default().chars().take(MAX_CHARS).collect();
    render(
        CheckPage {
            turnstile: site_key(&state),
            domain: cut(p.domain),
            questions: vec![cut(p.q1), cut(p.q2), cut(p.q3)],
            error: None,
            result: None,
        },
        "no-store",
    )
}

#[derive(Deserialize)]
pub struct CheckInput {
    domain: String,
    q1: String,
    q2: String,
    q3: String,
    #[serde(rename = "cf-turnstile-response")]
    turnstile: Option<String>,
}

fn today() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp().div_euclid(86400)
}

fn month_start() -> i64 {
    today() - i64::from(OffsetDateTime::now_utc().day()) + 1
}

/// Stores a new check if this IP has none today, today has room and the month's budget covers it.
async fn claim(
    db: &SqlitePool,
    id: &str,
    ip_hash: &str,
    domain: &str,
    questions: &[String],
    usd: f64,
    budget: f64,
) -> sqlx::Result<bool> {
    let done = sqlx::query(
        "INSERT INTO ai_checks (id, day, ip_hash, domain, questions, usd, created_at)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7
         WHERE NOT EXISTS (SELECT 1 FROM ai_checks WHERE day = ?2 AND ip_hash = ?3)
           AND (SELECT COUNT(*) FROM ai_checks WHERE day = ?2) < ?8
           AND (SELECT COALESCE(SUM(usd), 0) FROM ai_checks WHERE day >= ?9) + ?6 <= ?10",
    )
    .bind(id)
    .bind(today())
    .bind(ip_hash)
    .bind(domain)
    .bind(serde_json::to_string(questions).unwrap_or_default())
    .bind(usd)
    .bind(OffsetDateTime::now_utc().unix_timestamp())
    .bind(PER_DAY)
    .bind(month_start())
    .bind(budget)
    .execute(db)
    .await?;
    Ok(done.rows_affected() == 1)
}

pub async fn start(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(input): Form<CheckInput>,
) -> Response {
    let raw = [&input.q1, &input.q2, &input.q3];
    let again = |error| {
        render(
            CheckPage {
                turnstile: site_key(&state),
                domain: input.domain.chars().take(MAX_CHARS).collect(),
                questions: raw
                    .iter()
                    .map(|q| q.chars().take(MAX_CHARS).collect())
                    .collect(),
                error: Some(error),
                result: None,
            },
            "no-store",
        )
    };
    let (Some(budget), Some(t)) = (state.config.ai_check_budget_usd, &state.config.turnstile)
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(domain) = clean_domain(&input.domain) else {
        return again("Enter a domain such as example.com.");
    };
    let mut questions: Vec<String> = Vec::new();
    for q in raw {
        match clean_question(q) {
            Some(q) if !questions.contains(&q) => questions.push(q),
            _ => return again("Enter three different questions, each 8 to 200 characters."),
        }
    }
    let trust = state.config.trust_proxy;
    let ip = crate::ingest::client_ip(
        &headers,
        peer,
        trust,
        crate::ingest::via_cloudflare(peer.ip(), trust),
    )
    .to_string();
    if !crate::auth::human_for(&state, input.turnstile.as_deref(), &ip, ACTION).await {
        return again("Confirm you are human and try again.");
    }
    let ip_hash: String = crate::crypto::hmac_sha256(
        t.secret.as_bytes(),
        format!("{ACTION}:{}:{ip}", today()).as_bytes(),
    )
    .iter()
    .map(|b| format!("{b:02x}"))
    .collect();
    let keys = keys(&state.config);
    let usd: f64 = keys
        .iter()
        .map(|(a, _, router)| if *router { a.router_cost() } else { a.cost() })
        .sum::<f64>()
        * QUESTIONS as f64;
    let id = crate::auth::random_token()[..24].to_string();
    match claim(&state.db, &id, &ip_hash, &domain, &questions, usd, budget).await {
        Ok(true) => {}
        Ok(false) => {
            let mine: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM ai_checks WHERE day = ? AND ip_hash = ?)",
            )
            .bind(today())
            .bind(&ip_hash)
            .fetch_one(&state.db)
            .await
            .unwrap_or(false);
            return again(if mine {
                "You already ran a free check today. Try again tomorrow."
            } else {
                "Today's free checks are used up. Try again tomorrow."
            });
        }
        Err(err) => {
            tracing::error!(%err, "AI check claim failed");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    }
    tokio::spawn(run(state.clone(), id.clone(), domain, questions, keys));
    Redirect::to(&format!("{PATH}/{id}")).into_response()
}

/// Asks every question to every keyed assistant at once and stores whether each answer names the site.
async fn run(
    state: AppState,
    id: String,
    domain: String,
    questions: Vec<String>,
    keys: Vec<(Assistant, String, bool)>,
) {
    let names = answers::names("", &domain);
    let mut set = tokio::task::JoinSet::new();
    for (i, (a, key, router)) in keys.iter().enumerate() {
        for (j, q) in questions.iter().enumerate() {
            let (http, url, key, q, router, a) = (
                state.http.clone(),
                if *router { ROUTER_BASE } else { a.base() },
                key.clone(),
                q.clone(),
                *router,
                *a,
            );
            set.spawn(async move { (i, j, a.ask(&http, &url, &key, &q, router).await) });
        }
    }
    let mut rows: Vec<Row> = keys
        .iter()
        .map(|(a, _, _)| Row {
            provider: a.as_str().to_string(),
            named: vec![None; questions.len()],
        })
        .collect();
    while let Some(Ok((i, j, reply))) = set.join_next().await {
        match reply {
            Ok(r) => rows[i].named[j] = Some(answers::analyze(&r, &names, &domain).mentioned),
            Err(err) => tracing::warn!(provider = rows[i].provider, %err, "AI check answer failed"),
        }
    }
    let saved = sqlx::query("UPDATE ai_checks SET results = ? WHERE id = ?")
        .bind(serde_json::to_string(&rows).unwrap_or_default())
        .bind(&id)
        .execute(&state.db)
        .await;
    if let Err(err) = saved {
        tracing::error!(%err, "AI check save failed");
    }
}

type CheckRow = (String, String, Option<String>, i64);

/// A stored scorecard; viewing it never asks an assistant.
pub async fn result(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if id.len() != 24 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let row: Option<CheckRow> = match sqlx::query_as(
        "SELECT domain, questions, results, created_at FROM ai_checks WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(r) => r,
        Err(err) => {
            tracing::error!(%err, "AI check load failed");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let Some((domain, questions, results, created_at)) = row else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let rows: Option<Vec<Row>> = results.and_then(|r| serde_json::from_str(&r).ok());
    let stale =
        rows.is_none() && OffsetDateTime::now_utc().unix_timestamp() - created_at > STALE_SECS;
    let cache = if rows.is_some() || stale {
        "public, max-age=86400"
    } else {
        "no-store"
    };
    render(
        CheckPage {
            turnstile: String::new(),
            domain: String::new(),
            questions: Vec::new(),
            error: None,
            result: Some(Scorecard {
                url: format!("{}{PATH}/{id}", state.config.base_url),
                domain,
                questions: serde_json::from_str(&questions).unwrap_or_default(),
                rows,
                stale,
            }),
        },
        cache,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domains_are_locked_down() {
        assert_eq!(
            clean_domain(" https://www.Example.com/pricing?x=1"),
            Some("example.com".into())
        );
        assert_eq!(
            clean_domain("shop.example.co.uk"),
            Some("shop.example.co.uk".into())
        );
        assert_eq!(clean_domain("localhost"), None);
        assert_eq!(clean_domain("127.0.0.1"), None);
        assert_eq!(clean_domain("example.com:8080"), None);
        assert_eq!(clean_domain("<b>.com"), None);
        assert_eq!(clean_domain("-bad.com"), None);
    }

    #[test]
    fn questions_are_one_plain_line() {
        assert_eq!(
            clean_question("  best\n\tinvoicing \u{0}app  for freelancers? "),
            Some("best invoicing app for freelancers?".into())
        );
        assert_eq!(clean_question("short"), None);
        assert_eq!(clean_question(&"a".repeat(201)), None);
    }

    #[test]
    fn rows_read_as_a_scorecard() {
        let row = |named| Row {
            provider: "anthropic".into(),
            named,
        };
        assert_eq!(
            row(vec![Some(true), Some(false), Some(true)]).line(),
            "Claude named you in 2 of 3 answers"
        );
        assert_eq!(
            row(vec![Some(true), None, Some(false)]).line(),
            "Claude named you in 1 of 2 answers"
        );
        assert_eq!(row(vec![None, None, None]).line(), "Claude did not answer");
    }

    #[tokio::test]
    async fn claims_hold_the_ip_day_and_budget_limits() {
        let f = crate::api::tests::fixture().await;
        let db = &f.state.db;
        let q = vec!["a".to_string()];
        assert!(claim(db, "a", "ip1", "x.com", &q, 0.1, 1.0).await.unwrap());
        assert!(
            !claim(db, "b", "ip1", "y.com", &q, 0.1, 1.0).await.unwrap(),
            "one per IP a day"
        );
        assert!(
            !claim(db, "c", "ip2", "x.com", &q, 0.95, 1.0).await.unwrap(),
            "the month's budget holds"
        );
        for i in 1..PER_DAY {
            assert!(
                claim(
                    db,
                    &format!("d{i}"),
                    &format!("n{i}"),
                    "x.com",
                    &q,
                    0.0,
                    1.0
                )
                .await
                .unwrap()
            );
        }
        assert!(
            !claim(db, "e", "last", "x.com", &q, 0.0, 1.0).await.unwrap(),
            "20 a day server-wide"
        );
    }
}
