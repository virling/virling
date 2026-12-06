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
    assert!(
        page.contains(
            r#"<meta property="og:title" content="ChatGPT named tallybird.app in 1 of 1 answer">"#
        ),
        "{page}"
    );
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
