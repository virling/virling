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
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::body::Body;
    use axum::extract::connect_info::MockConnectInfo;
    use axum::http::Request;
    use serde_json::Value;
    use tower::ServiceExt;

    use super::*;
    use crate::answers::ServerKeys;
    use crate::app::{Config, Turnstile};

    const SITE: &str = "tallybird.app";

    fn fixture(name: &str) -> Value {
        let path = format!(
            "{}/src/answers/fixtures/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// Confirms "good" for the checker form; "bad" fails and "login" is a token from the sign-in form.
    async fn siteverify() -> String {
        let app = axum::Router::new().route(
            "/",
            axum::routing::post(|Json(b): Json<Value>| async move {
                let action = if b["response"] == "login" {
                    "login"
                } else {
                    ACTION
                };
                Json(json!({
                    "success": b["response"] != "bad",
                    "action": action,
                    "hostname": FORM_HOST,
                }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        url
    }

    /// OpenRouter with the recorded replies; Perplexity fails on a question that says so, a wrong key always fails.
    async fn router_mock() -> (String, Arc<AtomicUsize>, Arc<std::sync::Mutex<Vec<Value>>>) {
        use axum::http::{HeaderMap, StatusCode};
        let calls = Arc::new(AtomicUsize::new(0));
        let bodies = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (count, seen) = (calls.clone(), bodies.clone());
        let app = axum::Router::new().route(
            "/v1/chat/completions",
            axum::routing::post(move |h: HeaderMap, Json(body): Json<Value>| {
                let (count, seen) = (count.clone(), seen.clone());
                async move {
                    count.fetch_add(1, Ordering::Relaxed);
                    seen.lock().unwrap().push(body.clone());
                    let model = body["model"].as_str().unwrap_or_default().to_string();
                    let q = body["messages"][0]["content"].as_str().unwrap_or_default();
                    if h["authorization"] != "Bearer sk-or-test"
                        || (model.starts_with("perplexity") && q.contains("perplexity down"))
                    {
                        return (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(json!({ "error": { "message": "down" } })),
                        );
                    }
                    let file = match model.split('/').next() {
                        Some("perplexity") => "openrouter-sonar",
                        Some("google") => "openrouter-gemini",
                        _ => "openrouter-chatgpt",
                    };
                    (StatusCode::OK, Json(fixture(file)))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (base, calls, bodies)
    }

    async fn setup(key: &str) -> (crate::api::tests::Fixture, AppState) {
        let f = crate::api::tests::fixture().await;
        let state = AppState {
            config: Arc::new(Config {
                turnstile: Some(Turnstile {
                    site_key: "site-key".into(),
                    secret: "secret".into(),
                    verify_url: siteverify().await,
                }),
                ai_keys: ServerKeys([None, None, None, None], Some(key.into())),
                ..(*f.state.config).clone()
            }),
            ..f.state.clone()
        };
        (f, state)
    }

    fn input(token: &str, questions: &[&str]) -> Input {
        Input {
            domain: format!("https://www.{SITE}/pricing"),
            questions: questions.iter().map(|q| q.to_string()).collect(),
            token: token.into(),
        }
    }

    async fn count(db: &sqlx::SqlitePool, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(db).await.unwrap()
    }

    #[test]
    fn inputs_are_validated() {
        let long = format!("{}.com", "a".repeat(250));
        assert_eq!(
            clean_domain("https://www.Tallybird.app/pricing?x=1").as_deref(),
            Some(SITE)
        );
        assert_eq!(
            clean_domain("shop.example.co.uk").as_deref(),
            Some("shop.example.co.uk")
        );
        for bad in [
            "localhost",
            "app.localhost",
            "127.0.0.1",
            "http://10.0.0.1/admin",
            "[::1]",
            "example.com:8080",
            "user@example.com",
            "-bad.com",
            "nodot",
            "",
            long.as_str(),
        ] {
            assert_eq!(clean_domain(bad), None, "{bad}");
        }
        let qs = |v: &[&str]| clean_questions(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(
            qs(&[
                "  Best invoicing\napp\u{0}  for\u{202e} freelancers? ",
                "",
                "Best invoicing app for freelancers?"
            ]),
            Ok(vec!["Best invoicing app for freelancers?".to_string()]),
            "control characters go, blanks and repeats are skipped"
        );
        assert!(qs(&["Too short"]).is_err());
        assert!(qs(&["a".repeat(151).as_str()]).is_err());
        assert!(
            qs(&["é".repeat(150).as_str()]).is_ok(),
            "characters, not bytes"
        );
        assert!(qs(&[]).is_err());
        assert!(
            qs(&[
                "Question one here?",
                "Question two here?",
                "Question three here?",
                "Question four here?"
            ])
            .is_err()
        );
    }

    #[tokio::test]
    async fn turnstile_failure_stops_before_any_provider_call() {
        let (_f, state) = setup("sk-or-test").await;
        let (base, calls, _) = router_mock().await;
        for token in ["bad", "", "login"] {
            let out = check(
                &state,
                &base,
                "198.51.100.4",
                input(token, &["Best invoicing app for freelancers?"]),
            )
            .await;
            assert_eq!(out, Err(Refused::NotHuman), "{token:?}");
        }
        let down = AppState {
            config: Arc::new(Config {
                turnstile: Some(Turnstile {
                    site_key: "site-key".into(),
                    secret: "secret".into(),
                    verify_url: "http://127.0.0.1:1/".into(),
                }),
                ..(*state.config).clone()
            }),
            ..state.clone()
        };
        let out = check(
            &down,
            &base,
            "198.51.100.4",
            input("good", &["Best invoicing app for freelancers?"]),
        )
        .await;
        assert_eq!(out, Err(Refused::NotHuman));
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        assert_eq!(
            count(&state.db, "SELECT COUNT(*) FROM ai_check_ips").await,
            0
        );
        assert_eq!(
            count(&state.db, "SELECT COUNT(*) FROM ai_check_days").await,
            0
        );
    }

    #[tokio::test]
    async fn without_keys_the_checker_refuses() {
        let (f, state) = setup("sk-or-test").await;
        let (base, calls, _) = router_mock().await;
        let no_router = AppState {
            config: Arc::new(Config {
                ai_keys: Default::default(),
                ..(*state.config).clone()
            }),
            ..state.clone()
        };
        for s in [&f.state, &no_router] {
            let out = check(
                s,
                &base,
                "198.51.100.4",
                input("good", &["Best invoicing app for freelancers?"]),
            )
            .await;
            assert_eq!(out, Err(Refused::Unavailable));
        }
        assert_eq!(calls.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn one_check_per_ip_per_day() {
        let (_f, state) = setup("sk-or-test").await;
        let (base, calls, bodies) = router_mock().await;
        let q = "Best invoicing app for freelancers?";
        assert!(
            check(&state, &base, "198.51.100.4", input("good", &[q]))
                .await
                .is_ok()
        );
        assert_eq!(
            calls.load(Ordering::Relaxed),
            4,
            "one question to four assistants"
        );
        for b in bodies.lock().unwrap().iter() {
            assert_eq!(
                b["messages"],
                json!([{ "role": "user", "content": q }]),
                "only the question is sent"
            );
        }
        let again = check(&state, &base, "198.51.100.4", input("good", &[q])).await;
        assert_eq!(again, Err(Refused::IpUsed));
        assert_eq!(calls.load(Ordering::Relaxed), 4);
        assert!(
            check(&state, &base, "198.51.100.5", input("good", &[q]))
                .await
                .is_ok()
        );
        let hashes: Vec<String> = sqlx::query_scalar("SELECT ip_hash FROM ai_check_ips")
            .fetch_all(&state.db)
            .await
            .unwrap();
        assert_eq!(hashes.len(), 2);
        assert!(hashes.iter().all(|h| !h.contains("198.51")), "no raw IPs");
        assert_eq!(
            count(&state.db, "SELECT checks FROM ai_check_days").await,
            2
        );
    }

    #[tokio::test]
    async fn the_daily_and_monthly_caps_stop_checks() {
        let (_f, state) = setup("sk-or-test").await;
        let (base, calls, _) = router_mock().await;
        let db = &state.db;
        let today = answers::today();
        sqlx::query("INSERT INTO ai_check_days (day, checks) VALUES (?, ?)")
            .bind(today)
            .bind(PER_DAY)
            .execute(db)
            .await
            .unwrap();
        let q = ["Best invoicing app for freelancers?"];
        let out = check(&state, &base, "198.51.100.4", input("good", &q)).await;
        assert_eq!(out, Err(Refused::DailyCap));
        assert_eq!(
            out.unwrap_err().message(),
            "Daily limit reached, try tomorrow."
        );
        sqlx::query("UPDATE ai_check_days SET checks = 0 WHERE day = ?")
            .bind(today)
            .execute(db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO ai_check_days (day, checks) VALUES (?, ?)")
            .bind(today + 1)
            .bind(PER_MONTH)
            .execute(db)
            .await
            .unwrap();
        let out = check(&state, &base, "198.51.100.4", input("good", &q)).await;
        assert_eq!(out, Err(Refused::MonthlyCap));
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        assert_eq!(
            count(db, "SELECT COUNT(*) FROM ai_check_ips").await,
            0,
            "a refused check keeps the IP's slot"
        );
    }

    #[tokio::test]
    async fn a_failed_assistant_shows_no_answer_and_a_failed_check_keeps_the_slot() {
        let (_f, state) = setup("sk-or-test").await;
        let (base, _, _) = router_mock().await;
        let id = check(
            &state,
            &base,
            "198.51.100.4",
            input(
                "good",
                &[
                    "Best invoicing app? perplexity down",
                    "Cheapest invoicing app for agencies?",
                ],
            ),
        )
        .await
        .unwrap();
        let results: String = sqlx::query_scalar("SELECT results FROM ai_checks WHERE id = ?")
            .bind(&id)
            .fetch_one(&state.db)
            .await
            .unwrap();
        let rows: Vec<Row> = serde_json::from_str(&results).unwrap();
        let p = rows.iter().find(|r| r.assistant == "perplexity").unwrap();
        assert_eq!(
            p.answers.iter().map(|a| a.answered).collect::<Vec<_>>(),
            [false, true]
        );
        let c = rows.iter().find(|r| r.assistant == "openai").unwrap();
        assert!(
            c.answers
                .iter()
                .all(|a| a.answered && a.named && !a.excerpt.is_empty())
        );

        let (_g, broken) = setup("sk-or-wrong").await;
        let q = ["Best invoicing app for freelancers?"];
        for _ in 0..2 {
            let out = check(&broken, &base, "198.51.100.4", input("good", &q)).await;
            assert_eq!(out, Err(Refused::NoAnswer), "the IP slot is free again");
        }
        assert_eq!(
            count(&broken.db, "SELECT checks FROM ai_check_days").await,
            2,
            "still counted against the caps"
        );
        assert_eq!(count(&broken.db, "SELECT COUNT(*) FROM ai_checks").await, 0);
    }

    #[tokio::test]
    async fn viewing_a_result_makes_no_provider_call() {
        let (_f, state) = setup("sk-or-test").await;
        let (base, calls, _) = router_mock().await;
        let id = check(
            &state,
            &base,
            "198.51.100.4",
            input("good", &["Best invoicing app for freelancers?"]),
        )
        .await
        .unwrap();
        let before = calls.load(Ordering::Relaxed);
        let res = crate::app::router(state.clone())
            .oneshot(
                Request::get(format!("/ai-check/{id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let page = String::from_utf8(
            axum::body::to_bytes(res.into_body(), 1 << 20)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(page.contains(r#"<meta property="og:title" content="ChatGPT named tallybird.app in 1 of 1 answer">"#), "{page}");
        assert!(page.contains("Perplexity 0 of 1"));
        assert!(page.contains("Track this every week with Virling"));
        assert_eq!(calls.load(Ordering::Relaxed), before);
        let missing = crate::app::router(state.clone())
            .oneshot(
                Request::get(format!("/ai-check/{}", "0".repeat(ID_LEN)))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn only_the_form_origin_may_post() {
        let (f, state) = setup("sk-or-test").await;
        let send = |s: &AppState, req: Request<Body>| {
            crate::app::router(s.clone())
                .layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, 7], 5555))))
                .oneshot(req)
        };
        let post = |origin: Option<&str>| {
            let mut r = Request::post("/api/ai-check").header("content-type", "application/json");
            if let Some(o) = origin {
                r = r.header("origin", o);
            }
            r.body(Body::from(r#"{"domain":"tallybird.app","questions":["Best invoicing app for freelancers?"],"token":"bad"}"#)).unwrap()
        };
        for origin in [
            None,
            Some("https://evil.example"),
            Some("http://localhost:8080"),
        ] {
            let res = send(&state, post(origin)).await.unwrap();
            assert_eq!(res.status(), StatusCode::FORBIDDEN, "{origin:?}");
        }
        let res = send(&state, post(Some(FORM_ORIGIN))).await.unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN, "a bad token");
        assert_eq!(res.headers()["access-control-allow-origin"], FORM_ORIGIN);
        let res = send(&f.state, post(Some(FORM_ORIGIN))).await.unwrap();
        assert_eq!(
            res.status(),
            StatusCode::SERVICE_UNAVAILABLE,
            "fails closed without Turnstile"
        );
        let big = Request::post("/api/ai-check")
            .header("content-type", "application/json")
            .header("origin", FORM_ORIGIN)
            .body(Body::from(format!(
                r#"{{"domain":"{}"}}"#,
                "a".repeat(MAX_BODY)
            )))
            .unwrap();
        assert!(send(&state, big).await.unwrap().status().is_client_error());
        let pre = |origin: &str| {
            Request::options("/api/ai-check")
                .header("origin", origin)
                .header("access-control-request-method", "POST")
                .body(Body::empty())
                .unwrap()
        };
        let ok = send(&state, pre(FORM_ORIGIN)).await.unwrap();
        assert_eq!(ok.status(), StatusCode::NO_CONTENT);
        assert_eq!(ok.headers()["access-control-allow-origin"], FORM_ORIGIN);
        assert_eq!(
            send(&state, pre("https://evil.example"))
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        let get = || Request::get("/api/ai-check").body(Body::empty()).unwrap();
        let on = send(&state, get()).await.unwrap();
        assert_eq!(on.status(), StatusCode::OK);
        let off = send(&f.state, get()).await.unwrap();
        assert_eq!(off.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = axum::body::to_bytes(on.into_body(), 1 << 16).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({ "site_key": "site-key" })
        );
    }
}
