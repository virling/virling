use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

use crate::app::{AppState, Config, router};
use crate::events::{DuckStore, Event, EventStore, Payment};
use crate::stats::{PaymentFilter, Period};

mod accounts;
mod alerts;
mod dashboard;
mod ingest;
mod onboarding;
mod pages;
mod reports;
mod settings;
mod views;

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
    let app =
        router(state.clone()).layer(MockConnectInfo(SocketAddr::from(([162, 158, 0, 7], 5555))));
    let req = Request::post("/api/event")
        .header("user-agent", ua)
        .header("cf-ipcountry", "de")
        .body(Body::from(body.to_string()))
        .unwrap();
    app.oneshot(req).await.unwrap().status()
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

fn get(uri: &str, cookie: Option<&str>) -> Request<Body> {
    let mut b = Request::get(uri);
    if let Some(c) = cookie {
        b = b.header("cookie", c);
    }
    b.body(Body::empty()).unwrap()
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

/// Two visits and a matched payment on the Wednesday of last full week, plus one unmatched payment.
fn seed_last_week(store: &DuckStore, site: &str) -> time::Date {
    let today = time::OffsetDateTime::now_utc().date();
    let monday = crate::dashboard::report::last_week(today);
    let at =
        time::PrimitiveDateTime::new(monday + time::Duration::days(2), time::macros::time!(12:00))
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
