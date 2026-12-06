use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::Request;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

use super::*;
use crate::app::{Config, router};
use crate::events::DuckStore;

mod flows;

const ADMIN: &str = "boss@example.com";

struct Fixture {
    _dir: tempfile::TempDir,
    state: AppState,
    admin: String,
    user: String,
    user_cookie: String,
    site: String,
}

fn cookie_of(token: &str) -> String {
    format!("{SESSION_COOKIE}={token}")
}

async fn session(state: &AppState, email: &str) -> (String, String) {
    let id = crate::sites::find_or_create_account(&state.db, email)
        .await
        .unwrap();
    let token = random_token();
    sqlx::query(
        "INSERT INTO sessions (token_hash, account_id, created_at, expires_at) VALUES (?, ?, ?, ?)",
    )
    .bind(hash_token(&token))
    .bind(&id)
    .bind(now())
    .bind(now() + 3600)
    .execute(&state.db)
    .await
    .unwrap();
    (id, token)
}

async fn setup() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::open_sqlite(dir.path()).await.unwrap();
    let store = Arc::new(DuckStore::open(&dir.path().join("events.duckdb")).unwrap());
    let config = Config {
        marketing: false,
        app: true,
        trust_proxy: false,
        events_per_second: 200,
        base_url: "http://localhost:8080".into(),
        mcp_url: None,
        waitlist_from: "Virling <hello@virling.com>".into(),
        hosted: true,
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
        store,
        crate::mail::Mailer::Capture(Default::default()),
        crate::crypto::Vault::load(dir.path(), None).unwrap(),
    );
    for email in [ADMIN, "second@example.com"] {
        sqlx::query("INSERT INTO admins (email, created_at) VALUES (?, ?)")
            .bind(email)
            .bind(now())
            .execute(&state.db)
            .await
            .unwrap();
    }
    let (_, admin) = session(&state, ADMIN).await;
    let (user, token) = session(&state, "me@example.com").await;
    let site = crate::sites::create_site(&state.db, &user, "example.com", "UTC")
        .await
        .unwrap();
    Fixture {
        _dir: dir,
        state,
        admin,
        user,
        user_cookie: cookie_of(&token),
        site,
    }
}

fn csrf(token: &str) -> String {
    hash_token(&format!("admin-csrf:{token}"))
}

async fn send(state: &AppState, req: Request<Body>) -> Response {
    router(state.clone())
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 5555))))
        .oneshot(req)
        .await
        .unwrap()
}

/// Every call gets a fresh rate limit window unless a test shares the state itself.
async fn call(state: &AppState, req: Request<Body>) -> Response {
    let state = AppState {
        limiter: Arc::default(),
        ..state.clone()
    };
    send(&state, req).await
}

fn get(uri: &str, token: Option<&str>) -> Request<Body> {
    let mut req = Request::get(uri);
    if let Some(t) = token {
        req = req.header("cookie", cookie_of(t));
    }
    req.body(Body::empty()).unwrap()
}

fn post(uri: &str, cookie: &str, origin: Option<&str>, body: String) -> Request<Body> {
    let mut req = Request::post(uri)
        .header("cookie", cookie)
        .header("content-type", "application/x-www-form-urlencoded");
    if let Some(o) = origin {
        req = req.header("origin", o);
    }
    req.body(Body::from(body)).unwrap()
}

/// An admin POST from the app's own origin with the right token.
fn change(uri: &str, token: &str, fields: &str) -> Request<Body> {
    post(
        uri,
        &cookie_of(token),
        Some("http://localhost:8080"),
        format!("csrf={}&{fields}", csrf(token)),
    )
}

async fn text(res: Response) -> String {
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    String::from_utf8_lossy(&bytes).into_owned()
}

#[tokio::test]
async fn signed_in_users_skip_the_sign_in_page() {
    let f = setup().await;
    let user = f
        .user_cookie
        .trim_start_matches("virling_session=")
        .to_string();
    let res = call(&f.state, get("/login?vid=abc", Some(&user))).await;
    assert_eq!(location(&res), "/app");
    let res = call(&f.state, get("/login", None)).await;
    assert_eq!(res.status(), StatusCode::OK);
}

fn location(res: &Response) -> String {
    res.headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

async fn audit_actions(state: &AppState) -> Vec<(String, String, String)> {
    sqlx::query_as("SELECT admin, action, target FROM audit_log ORDER BY id")
        .fetch_all(&state.db)
        .await
        .unwrap()
}

/// Serves `body` with `status` to every request and records the raw requests.
async fn mock(status: &'static str, body: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = seen.clone();
    tokio::spawn(async move {
        loop {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 16384];
            let mut n = 0;
            loop {
                let read = sock.read(&mut buf[n..]).await.unwrap();
                n += read;
                let raw = String::from_utf8_lossy(&buf[..n]).into_owned();
                let Some(end) = raw.find("\r\n\r\n") else {
                    if read == 0 {
                        break;
                    }
                    continue;
                };
                let len = raw[..end]
                    .to_ascii_lowercase()
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length: ").map(str::to_string))
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                if n >= end + 4 + len || read == 0 {
                    break;
                }
            }
            record
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&buf[..n]).into_owned());
            let reply = format!(
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            sock.write_all(reply.as_bytes()).await.unwrap();
        }
    });
    (url, seen)
}

#[tokio::test]
async fn only_listed_admins_get_in() {
    let f = setup().await;
    let user = f.user_cookie.trim_start_matches("virling_session=");
    for path in [
        "/admin",
        "/admin/accounts",
        "/admin/audit",
        "/admin/applications",
    ] {
        assert_eq!(
            call(&f.state, get(path, None)).await.status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            call(&f.state, get(path, Some(user))).await.status(),
            StatusCode::NOT_FOUND
        );
        let res = call(&f.state, get(path, Some(&f.admin))).await;
        assert_eq!(res.status(), StatusCode::OK, "{path}");
        assert_eq!(res.headers()["cache-control"], "no-store");
    }
    let forged = post(
        "/admin/accounts/x/suspend",
        &cookie_of(user),
        Some("http://localhost:8080"),
        "csrf=x&value=on".into(),
    );
    assert_eq!(call(&f.state, forged).await.status(), StatusCode::NOT_FOUND);
    sqlx::query("DELETE FROM admins WHERE email = ?")
        .bind(ADMIN)
        .execute(&f.state.db)
        .await
        .unwrap();
    assert_eq!(
        call(&f.state, get("/admin", Some(&f.admin))).await.status(),
        StatusCode::NOT_FOUND
    );
    sqlx::query("INSERT INTO admins (email, created_at) VALUES (?, 0)")
        .bind(ADMIN)
        .execute(&f.state.db)
        .await
        .unwrap();
    sqlx::query("UPDATE accounts SET suspended_at = 1 WHERE email = ?")
        .bind(ADMIN)
        .execute(&f.state.db)
        .await
        .unwrap();
    assert_eq!(
        call(&f.state, get("/admin", Some(&f.admin))).await.status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn metrics_are_for_admins_only() {
    let f = setup().await;
    let user = Request::get("/metrics")
        .header("cookie", &f.user_cookie)
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&f.state, user).await.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        send(&f.state, get("/metrics", None)).await.status(),
        StatusCode::NOT_FOUND
    );
    let res = send(&f.state, get("/metrics", Some(&f.admin))).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert!(
        res.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/plain")
    );
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    assert!(
        text.contains("virling_http_responses_total{class=\"4xx\"} 2"),
        "{text}"
    );
    assert!(text.contains("# TYPE virling_ingest_events_total counter"));
    assert!(text.contains("virling_http_request_duration_seconds_count 2"));
}

#[tokio::test]
async fn changes_need_the_same_origin_and_token() {
    let f = setup().await;
    let uri = format!("/admin/accounts/{}/plan", f.user);
    let body = format!("csrf={}&value=founding", csrf(&f.admin));
    let origins = [None, Some("https://evil.example"), Some("null")];
    for origin in origins {
        let res = call(
            &f.state,
            post(&uri, &cookie_of(&f.admin), origin, body.clone()),
        )
        .await;
        assert_eq!(res.status(), StatusCode::FORBIDDEN, "{origin:?}");
    }
    let fetch = Request::post(&uri)
        .header("cookie", cookie_of(&f.admin))
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from("csrf=wrong&value=founding"))
        .unwrap();
    assert_eq!(
        call(&f.state, fetch).await.status(),
        StatusCode::BAD_REQUEST
    );
    let plan = || async {
        sqlx::query_scalar::<_, String>("SELECT plan FROM accounts WHERE id = ?")
            .bind(&f.user)
            .fetch_one(&f.state.db)
            .await
            .unwrap()
    };
    assert_eq!(plan().await, "self_hosted");
    assert!(!crate::answers::paid(&f.state, &f.site).await.unwrap());
    let bad = change(&uri, &f.admin, "value=gold");
    assert_eq!(call(&f.state, bad).await.status(), StatusCode::BAD_REQUEST);
    let res = call(&f.state, change(&uri, &f.admin, "value=comped")).await;
    assert!(location(&res).ends_with("?n=plan"));
    assert_eq!(plan().await, "comped");
    assert!(
        crate::answers::paid(&f.state, &f.site).await.unwrap(),
        "free access unlocks paid features"
    );
    assert_eq!(
        audit_actions(&f.state).await,
        [(
            ADMIN.to_string(),
            "plan".to_string(),
            "me@example.com".to_string()
        )]
    );
    let page = text(call(&f.state, get("/admin/audit", Some(&f.admin))).await).await;
    assert!(page.contains("comped") && page.contains("me@example.com"));
}

#[tokio::test]
async fn suspended_accounts_are_locked_out() {
    let f = setup().await;
    let key = crate::api::create_key(&f.state.db, &f.user, "ci")
        .await
        .unwrap();
    let user = f
        .user_cookie
        .trim_start_matches("virling_session=")
        .to_string();
    let open = call(&f.state, get("/app/example.com", Some(&user))).await;
    assert_eq!(open.status(), StatusCode::OK);
    let uri = format!("/admin/accounts/{}/suspend", f.user);
    let res = call(&f.state, change(&uri, &f.admin, "value=on")).await;
    assert!(location(&res).ends_with("?n=suspended"));
    let shut = call(&f.state, get("/app/example.com", Some(&user))).await;
    assert_eq!(location(&shut), "/login");
    assert!(crate::api::key_account(&f.state.db, &key).await.is_none());
    let (again, token) = session(&f.state, "me@example.com").await;
    assert_eq!(again, f.user);
    assert_eq!(
        location(&call(&f.state, get("/app/example.com", Some(&token))).await),
        "/login"
    );
    call(&f.state, change(&uri, &f.admin, "value=off")).await;
    assert_eq!(
        call(&f.state, get("/app/example.com", Some(&token)))
            .await
            .status(),
        StatusCode::OK
    );
    assert!(crate::api::key_account(&f.state.db, &key).await.is_some());
    let actions: Vec<String> = audit_actions(&f.state)
        .await
        .into_iter()
        .map(|a| a.1)
        .collect();
    assert_eq!(actions, ["suspend", "unsuspend"]);
}

#[tokio::test]
async fn admins_cannot_be_suspended_or_impersonated() {
    let f = setup().await;
    let (other, _) = session(&f.state, "second@example.com").await;
    for (path, fields) in [
        ("suspend", "value=on"),
        ("sign-in", ""),
        ("delete", "confirm=second%40example.com"),
    ] {
        let uri = format!("/admin/accounts/{other}/{path}");
        let res = call(&f.state, change(&uri, &f.admin, fields)).await;
        assert!(location(&res).ends_with("?n=admin"), "{path}");
    }
    let open: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sessions WHERE impersonator IS NOT NULL")
            .fetch_one(&f.state.db)
            .await
            .unwrap();
    assert_eq!(open, 0);
    let alive: i64 =
        sqlx::query_scalar("SELECT count(*) FROM accounts WHERE id = ? AND suspended_at IS NULL")
            .bind(&other)
            .fetch_one(&f.state.db)
            .await
            .unwrap();
    assert_eq!(alive, 1);
    assert!(audit_actions(&f.state).await.is_empty());
}
