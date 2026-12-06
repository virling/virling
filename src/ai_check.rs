//! The free "Which AI names you?" checker: a domain and up to 3 buyer questions asked once to each assistant, stored at a shareable URL.

use std::net::SocketAddr;
use std::time::Duration;

use askama::Template;
use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;

use crate::answers::{self, Assistant, Reply};
use crate::app::AppState;

/// The only origin whose form may run a check.
pub const FORM_ORIGIN: &str = "https://virling.com";
/// Host Cloudflare must report for a Turnstile token solved on the form.
const FORM_HOST: &str = "virling.com";
const ACTION: &str = "ai-check";
/// Checks everyone together may run per UTC day.
pub const PER_DAY: i64 = 20;
/// Checks everyone together may run per UTC calendar month.
pub const PER_MONTH: i64 = 600;
pub const MAX_QUESTIONS: usize = 3;
pub const MIN_CHARS: usize = 10;
pub const MAX_CHARS: usize = 150;
pub const MAX_BODY: usize = 4096;
const ASK_TIMEOUT: Duration = Duration::from_secs(60);
const EXCERPT_CHARS: usize = 320;
const MAX_SOURCES: usize = 5;
const ID_LEN: usize = 24;

#[derive(Deserialize)]
pub struct Input {
    pub domain: String,
    pub questions: Vec<String>,
    #[serde(default)]
    pub token: String,
}

/// Why a check did not run.
#[derive(Debug, PartialEq)]
pub enum Refused {
    Unavailable,
    Invalid(&'static str),
    NotHuman,
    IpUsed,
    DailyCap,
    MonthlyCap,
    NoAnswer,
    Broken,
}

impl Refused {
    fn status(&self) -> StatusCode {
        match self {
            Refused::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            Refused::Invalid(_) => StatusCode::BAD_REQUEST,
            Refused::NotHuman => StatusCode::FORBIDDEN,
            Refused::IpUsed | Refused::DailyCap | Refused::MonthlyCap => {
                StatusCode::TOO_MANY_REQUESTS
            }
            Refused::NoAnswer => StatusCode::BAD_GATEWAY,
            Refused::Broken => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn message(&self) -> &'static str {
        match self {
            Refused::Unavailable => "The checker is unavailable right now.",
            Refused::Invalid(m) => m,
            Refused::NotHuman => "Confirm you are human and try again.",
            Refused::IpUsed => "You have run today's free check. Try again tomorrow.",
            Refused::DailyCap => "Daily limit reached, try tomorrow.",
            Refused::MonthlyCap => "The free checker has reached its limit for this month.",
            Refused::NoAnswer => {
                "No assistant answered. Your free check was not used, try again in a few minutes."
            }
            Refused::Broken => "Something went wrong. Try again in a minute.",
        }
    }
}

impl From<sqlx::Error> for Refused {
    fn from(err: sqlx::Error) -> Self {
        tracing::error!(%err, "AI check failed");
        Refused::Broken
    }
}

/// One assistant's answer to one question, as stored.
#[derive(Debug, Serialize, Deserialize)]
pub struct Answer {
    pub question: String,
    pub answered: bool,
    pub named: bool,
    pub excerpt: String,
    pub sources: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Row {
    pub assistant: String,
    pub answers: Vec<Answer>,
}

/// A hostname such as example.com from what was typed; IPs, localhost and reserved names are refused.
pub fn clean_domain(input: &str) -> Option<String> {
    let d = crate::sites::normalize_domain(input)?;
    let tld = d.rsplit('.').next().unwrap_or_default();
    let ok = tld.len() >= 2
        && !tld.bytes().all(|b| b.is_ascii_digit())
        && !matches!(tld, "localhost" | "local" | "internal" | "test" | "invalid")
        && d.split('.')
            .all(|l| !l.starts_with('-') && !l.ends_with('-'));
    ok.then_some(d)
}

/// 1 to 3 distinct questions of 10 to 150 characters, with control and invisible characters removed.
pub fn clean_questions(input: &[String]) -> Result<Vec<String>, Refused> {
    let mut out: Vec<String> = Vec::new();
    for q in input {
        let q: String = q
            .chars()
            .filter(|c| {
                !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
            })
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let q = q.split_whitespace().collect::<Vec<_>>().join(" ");
        if q.is_empty() || out.contains(&q) {
            continue;
        }
        if !(MIN_CHARS..=MAX_CHARS).contains(&q.chars().count()) {
            return Err(Refused::Invalid(
                "Each question needs 10 to 150 characters.",
            ));
        }
        out.push(q);
    }
    if out.is_empty() || out.len() > MAX_QUESTIONS {
        return Err(Refused::Invalid("Enter one to three questions."));
    }
    Ok(out)
}

fn month_start() -> i64 {
    let d = OffsetDateTime::now_utc().date();
    d.replace_day(1)
        .expect("every month has a first day")
        .midnight()
        .assume_utc()
        .unix_timestamp()
        .div_euclid(86400)
}

/// The client IP hashed with a random salt kept for one day only; earlier days' salts and hashes are dropped.
async fn ip_key(db: &sqlx::SqlitePool, day: i64, ip: &str) -> sqlx::Result<String> {
    sqlx::query("DELETE FROM ai_check_salts WHERE day < ?")
        .bind(day)
        .execute(db)
        .await?;
    sqlx::query("DELETE FROM ai_check_ips WHERE day < ?")
        .bind(day)
        .execute(db)
        .await?;
    sqlx::query("INSERT OR IGNORE INTO ai_check_salts (day, salt) VALUES (?, ?)")
        .bind(day)
        .bind(crate::auth::random_token())
        .execute(db)
        .await?;
    let salt: String = sqlx::query_scalar("SELECT salt FROM ai_check_salts WHERE day = ?")
        .bind(day)
        .fetch_one(db)
        .await?;
    Ok(crate::auth::hash_token(&format!("{salt}{ip}")))
}

/// Counts one check against the daily and monthly caps in one statement, or says which cap is reached.
async fn take_global(db: &sqlx::SqlitePool, day: i64) -> sqlx::Result<Option<Refused>> {
    sqlx::query("INSERT OR IGNORE INTO ai_check_days (day, checks) VALUES (?, 0)")
        .bind(day)
        .execute(db)
        .await?;
    let done = sqlx::query(
        "UPDATE ai_check_days SET checks = checks + 1 WHERE day = ?1 AND checks < ?2
           AND (SELECT SUM(checks) FROM ai_check_days WHERE day >= ?3) < ?4",
    )
    .bind(day)
    .bind(PER_DAY)
    .bind(month_start())
    .bind(PER_MONTH)
    .execute(db)
    .await?;
    if done.rows_affected() == 1 {
        return Ok(None);
    }
    let today: i64 = sqlx::query_scalar("SELECT checks FROM ai_check_days WHERE day = ?")
        .bind(day)
        .fetch_one(db)
        .await?;
    Ok(Some(if today >= PER_DAY {
        Refused::DailyCap
    } else {
        Refused::MonthlyCap
    }))
}

/// Asks every question to every assistant at once through OpenRouter; a failed or slow answer is None.
async fn ask_each(
    state: &AppState,
    base: &str,
    key: &str,
    questions: &[String],
) -> Vec<(Assistant, usize, Option<Reply>)> {
    let mut set = tokio::task::JoinSet::new();
    for a in Assistant::ALL {
        for (i, q) in questions.iter().enumerate() {
            let (http, base, key, q) = (
                state.http.clone(),
                base.to_string(),
                key.to_string(),
                q.clone(),
            );
            set.spawn(async move {
                let asked = a.ask(&http, &base, &key, &q, true);
                let reply = match tokio::time::timeout(ASK_TIMEOUT, asked).await {
                    Ok(Ok(r)) if !r.text.trim().is_empty() => Some(r),
                    Ok(Ok(_)) => None,
                    Ok(Err(err)) => {
                        tracing::warn!(provider = a.as_str(), %err, "AI check answer failed");
                        None
                    }
                    Err(_) => {
                        tracing::warn!(provider = a.as_str(), "AI check answer timed out");
                        None
                    }
                };
                (a, i, reply)
            });
        }
    }
    set.join_all().await
}

/// Up to 320 characters of the answer around its first mention, or its start, on one line.
fn excerpt(text: &str, names: &[String]) -> String {
    let plain: String = answers::highlight(text, names)
        .into_iter()
        .map(|p| p.0)
        .collect();
    let flat = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    let before: usize = answers::highlight(&flat, names)
        .iter()
        .take_while(|p| !p.1)
        .map(|p| p.0.chars().count())
        .sum();
    let chars: Vec<char> = flat.chars().collect();
    let at = if before >= chars.len() { 0 } else { before };
    let start = at.saturating_sub(100);
    let end = (start + EXCERPT_CHARS).min(chars.len());
    let mut out: String = chars[start..end].iter().collect();
    if start > 0 {
        out = format!("...{}", out.trim_start());
    }
    if end < chars.len() {
        out = format!("{}...", out.trim_end());
    }
    out
}

/// Runs one check and stores it; the id of the stored result, or why it did not run.
pub async fn check(
    state: &AppState,
    base: &str,
    ip: &str,
    input: Input,
) -> Result<String, Refused> {
    let (Some(t), Some(key)) = (&state.config.turnstile, state.config.ai_keys.router()) else {
        return Err(Refused::Unavailable);
    };
    let domain = clean_domain(&input.domain)
        .ok_or(Refused::Invalid("Enter a domain such as example.com."))?;
    let questions = clean_questions(&input.questions)?;
    if !crate::auth::turnstile_ok(state, t, Some(&input.token), ip, ACTION, FORM_HOST).await {
        return Err(Refused::NotHuman);
    }
    let db = &state.db;
    let cost = questions.len() as f64 * Assistant::ALL.iter().map(|a| a.router_cost()).sum::<f64>();
    if let Some(budget) = state.config.ai_budget_usd
        && answers::spent(db).await? + cost > budget
    {
        return Err(Refused::MonthlyCap);
    }
    let day = answers::today();
    let hash = ip_key(db, day, ip).await?;
    let fresh = sqlx::query("INSERT OR IGNORE INTO ai_check_ips (day, ip_hash) VALUES (?, ?)")
        .bind(day)
        .bind(&hash)
        .execute(db)
        .await?;
    if fresh.rows_affected() == 0 {
        return Err(Refused::IpUsed);
    }
    let (key_ref, db_ref) = (&hash, db);
    let release = move || async move {
        sqlx::query("DELETE FROM ai_check_ips WHERE day = ? AND ip_hash = ?")
            .bind(day)
            .bind(key_ref)
            .execute(db_ref)
            .await
    };
    if let Some(cap) = take_global(db, day).await? {
        release().await?;
        return Err(cap);
    }
    let replies = ask_each(state, base, key, &questions).await;
    let names = answers::names("", &domain);
    let mut rows = Vec::new();
    for a in Assistant::ALL {
        let mut list = Vec::new();
        for (i, q) in questions.iter().enumerate() {
            let reply = replies
                .iter()
                .find(|r| r.0 == a && r.1 == i)
                .and_then(|r| r.2.as_ref());
            list.push(match reply {
                Some(r) => {
                    answers::add_spend(db, r.cost.unwrap_or(a.router_cost())).await?;
                    Answer {
                        question: q.clone(),
                        answered: true,
                        named: answers::analyze(r, &names, &domain).mentioned,
                        excerpt: excerpt(&r.text, &names),
                        sources: r.urls.iter().take(MAX_SOURCES).cloned().collect(),
                    }
                }
                None => Answer {
                    question: q.clone(),
                    answered: false,
                    named: false,
                    excerpt: String::new(),
                    sources: Vec::new(),
                },
            });
        }
        rows.push(Row {
            assistant: a.as_str().to_string(),
            answers: list,
        });
    }
    if !rows.iter().flat_map(|r| &r.answers).any(|a| a.answered) {
        release().await?;
        return Err(Refused::NoAnswer);
    }
    let id = crate::auth::random_token()[..ID_LEN].to_string();
    sqlx::query("INSERT INTO ai_checks (id, domain, results, created_at) VALUES (?, ?, ?, ?)")
        .bind(&id)
        .bind(&domain)
        .bind(serde_json::to_string(&rows).unwrap_or_default())
        .bind(OffsetDateTime::now_utc().unix_timestamp())
        .execute(db)
        .await?;
    Ok(id)
}

fn from_form(headers: &HeaderMap) -> bool {
    headers.get(header::ORIGIN).and_then(|o| o.to_str().ok()) == Some(FORM_ORIGIN)
}

fn json_reply(status: StatusCode, body: serde_json::Value) -> Response {
    (
        status,
        [
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, FORM_ORIGIN),
            (header::VARY, "Origin"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        Json(body),
    )
        .into_response()
}

/// The Turnstile site key the form renders, or 503 when the checker is not set up.
pub async fn settings(State(state): State<AppState>) -> Response {
    match (&state.config.turnstile, state.config.ai_keys.router()) {
        (Some(t), Some(_)) => json_reply(StatusCode::OK, json!({ "site_key": t.site_key })),
        _ => json_reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({ "error": Refused::Unavailable.message() }),
        ),
    }
}

/// Lets the form's origin, and no other, send its JSON POST.
pub async fn preflight(headers: HeaderMap) -> Response {
    if !from_form(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    (
        StatusCode::NO_CONTENT,
        [
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, FORM_ORIGIN),
            (header::ACCESS_CONTROL_ALLOW_METHODS, "GET, POST"),
            (header::ACCESS_CONTROL_ALLOW_HEADERS, "content-type"),
            (header::ACCESS_CONTROL_MAX_AGE, "600"),
            (header::VARY, "Origin"),
        ],
    )
        .into_response()
}

pub async fn submit(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Result<Json<Input>, JsonRejection>,
) -> Response {
    if !from_form(&headers) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(Json(input)) = body else {
        let bad = Refused::Invalid("Send a domain and one to three questions.");
        return json_reply(bad.status(), json!({ "error": bad.message() }));
    };
    let trust = state.config.trust_proxy;
    let ip = crate::ingest::client_ip(
        &headers,
        peer,
        trust,
        crate::ingest::via_cloudflare(peer.ip(), trust),
    )
    .to_string();
    match check(&state, answers::ROUTER_BASE, &ip, input).await {
        Ok(id) => json_reply(
            StatusCode::OK,
            json!({ "url": format!("{}/ai-check/{id}", state.config.base_url) }),
        ),
        Err(r) => json_reply(r.status(), json!({ "error": r.message() })),
    }
}

struct Shown {
    question: String,
    answered: bool,
    named: bool,
    pieces: Vec<(String, bool)>,
    /// (label, link when it is a web address)
    sources: Vec<(String, Option<String>)>,
}

struct Card {
    name: &'static str,
    icon: String,
    score: String,
    named: bool,
    answered: bool,
    answers: Vec<Shown>,
}

#[derive(Template)]
#[template(path = "ai_check.html")]
struct Page {
    title: String,
    desc: String,
    url: String,
    image: String,
    domain: String,
    day: String,
    cards: Vec<Card>,
    signup: String,
    tool: String,
}

/// (assistant, answers that named the domain, answers given), in the stored order.
fn scores(rows: &[Row]) -> Vec<(Assistant, usize, usize)> {
    rows.iter()
        .filter_map(|r| {
            let a = Assistant::parse(&r.assistant)?;
            let named = r.answers.iter().filter(|x| x.named).count();
            let answered = r.answers.iter().filter(|x| x.answered).count();
            Some((a, named, answered))
        })
        .collect()
}

/// The share title and description: the assistant that named the domain most, then every score.
pub fn headline(domain: &str, rows: &[Row]) -> (String, String) {
    let s = scores(rows);
    let plural = |n: usize| if n == 1 { "answer" } else { "answers" };
    let best = s
        .iter()
        .fold(None::<&(Assistant, usize, usize)>, |b, x| match b {
            Some(b) if b.1 >= x.1 => Some(b),
            _ => Some(x),
        });
    let title = match best {
        Some((a, named, answered)) if *named > 0 => format!(
            "{} named {domain} in {named} of {answered} {}",
            a.name(),
            plural(*answered)
        ),
        _ => format!("ChatGPT, Claude, Perplexity and Gemini did not name {domain}"),
    };
    let each: Vec<String> = s
        .iter()
        .map(|(a, named, answered)| {
            if *answered == 0 {
                format!("{} no answer", a.name())
            } else {
                format!("{} {named} of {answered}", a.name())
            }
        })
        .collect();
    let desc = format!(
        "Which AI names you? {}. A free check by Virling.",
        each.join(", ")
    );
    (title, desc)
}

fn source(s: &str) -> (String, Option<String>) {
    match url::Url::parse(s) {
        Ok(u) if matches!(u.scheme(), "http" | "https") && u.host_str().is_some() => (
            u.host_str()
                .unwrap_or_default()
                .trim_start_matches("www.")
                .to_string(),
            Some(s.to_string()),
        ),
        _ => (s.to_string(), None),
    }
}

/// A stored result; it only reads the database and never asks an assistant.
pub async fn page(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if id.len() != ID_LEN || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let row: Option<(String, String, i64)> =
        match sqlx::query_as("SELECT domain, results, created_at FROM ai_checks WHERE id = ?")
            .bind(&id)
            .fetch_optional(&state.db)
            .await
        {
            Ok(r) => r,
            Err(err) => {
                tracing::error!(%err, "reading an AI check failed");
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
        };
    let Some((domain, results, created_at)) = row else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let rows: Vec<Row> = serde_json::from_str(&results).unwrap_or_default();
    let (title, desc) = headline(&domain, &rows);
    let names = answers::names("", &domain);
    let scores = scores(&rows);
    let cards = rows
        .into_iter()
        .filter(|r| Assistant::parse(&r.assistant).is_some())
        .zip(scores)
        .map(|(r, (a, named, answered))| Card {
            name: a.name(),
            icon: crate::icons::source(a.logo(), 20),
            score: if answered == 0 {
                "No answer".to_string()
            } else {
                format!("{named} of {answered}")
            },
            named: named > 0,
            answered: answered > 0,
            answers: r
                .answers
                .into_iter()
                .map(|x| Shown {
                    pieces: answers::highlight(&x.excerpt, &names),
                    sources: x.sources.iter().map(|s| source(s)).collect(),
                    question: x.question,
                    answered: x.answered,
                    named: x.named,
                })
                .collect(),
        })
        .collect();
    let day = OffsetDateTime::from_unix_timestamp(created_at)
        .ok()
        .and_then(|t| {
            t.format(time::macros::format_description!(
                "[day padding:none] [month repr:short] [year]"
            ))
            .ok()
        })
        .unwrap_or_default();
    let base = &state.config.base_url;
    let page = Page {
        title,
        desc,
        url: format!("{base}/ai-check/{id}"),
        image: format!("{base}/assets/art/og-share.jpg"),
        domain,
        day,
        cards,
        signup: format!("{base}/login"),
        tool: format!("{FORM_ORIGIN}/tools/ai-visibility-checker"),
    };
    match page.render() {
        Ok(html) => Html(html).into_response(),
        Err(err) => {
            tracing::error!(%err, "rendering an AI check failed");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

#[cfg(test)]
mod tests;
