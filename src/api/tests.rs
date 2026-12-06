use std::sync::Arc;

use axum::body::Body;
use axum::http::Request;
use serde_json::Value;
use tower::ServiceExt;

use super::*;
use crate::app::{Config, router};
use crate::events::{DuckStore, Event, EventStore, Payment};

pub(crate) struct Fixture {
    _dir: tempfile::TempDir,
    pub state: AppState,
    pub key: String,
    pub account: String,
}

fn event(site: &str, visitor: &str, session: &str, ts: OffsetDateTime, path: &str) -> Event {
    Event {
        site_id: site.into(),
        ts,
        visitor_id: visitor.into(),
        session_id: session.into(),
        kind: "pageview".into(),
        name: None,
        path: path.into(),
        referrer_host: Some("chatgpt.com".into()),
        utm_source: None,
        utm_medium: None,
        utm_campaign: Some("launch".into()),
        utm_content: None,
        utm_term: None,
        channel: "AI".into(),
        country: Some("DE".into()),
        device: "Desktop".into(),
        browser: "Firefox".into(),
        os: "macOS".into(),
        region: None,
        city: None,
        host: None,
        language: None,
        direct: None,
    }
}

/// example.com with one paying visitor from ChatGPT, plus another account's other.com.
pub(crate) async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::open_sqlite(dir.path()).await.unwrap();
    let account = sites::find_or_create_account(&db, "me@example.com")
        .await
        .unwrap();
    let site = sites::create_site(&db, &account, "example.com", "UTC")
        .await
        .unwrap();
    let other = sites::find_or_create_account(&db, "other@example.com")
        .await
        .unwrap();
    let other_site = sites::create_site(&db, &other, "other.com", "UTC")
        .await
        .unwrap();
    let store = Arc::new(DuckStore::open(&dir.path().join("events.duckdb")).unwrap());
    let t = OffsetDateTime::now_utc() - Duration::days(2);
    store
        .insert_events(&[
            event(&site, "v1", "s1", t, "/"),
            event(&site, "v1", "s1", t + Duration::minutes(1), "/pricing"),
            event(&site, "v2", "s2", t, "/"),
            event(&other_site, "v9", "s9", t, "/"),
        ])
        .unwrap();
    store
        .upsert_payments(&[Payment {
            site_id: site.clone(),
            provider: "stripe".into(),
            provider_payment_id: "pi_1".into(),
            ts: t + Duration::minutes(2),
            amount: 4900,
            currency: "usd".into(),
            amount_usd: Some(49.0),
            refunded: 0,
            status: "paid".into(),
            visitor_id: Some("v1".into()),
            customer_id: Some("cus_1".into()),
            is_renewal: false,
            plan: None,
        }])
        .unwrap();
    store
        .rebuild_attribution(&site, "last_non_direct", 90)
        .unwrap();
    let config = Config {
        marketing: false,
        app: true,
        trust_proxy: false,
        events_per_second: 200,
        base_url: "http://localhost:8080".into(),
        mcp_url: None,
        waitlist_from: "Virling <hello@virling.com>".into(),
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
        db.clone(),
        store,
        crate::mail::Mailer::Capture(Default::default()),
        crate::crypto::Vault::load(dir.path(), None).unwrap(),
    );
    let key = create_key(&db, &account, "test").await.unwrap();
    Fixture {
        _dir: dir,
        state,
        key,
        account,
    }
}

async fn get(state: &AppState, uri: &str, key: Option<&str>) -> (StatusCode, Value) {
    let mut req = Request::get(uri);
    if let Some(k) = key {
        req = req.header("authorization", format!("Bearer {k}"));
    }
    let res = router(state.clone())
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn annotations_are_added_with_a_key() {
    let f = fixture().await;
    let post = |body: &'static str, key: &str| {
        Request::post("/api/v1/sites/example.com/annotations")
            .header("authorization", format!("Bearer {key}"))
            .header("content-type", "application/json")
            .body(Body::from(body))
            .unwrap()
    };
    let app = router(f.state.clone());
    let ok = app
        .clone()
        .oneshot(post(r#"{"name":"Deploy 2.1","day":"2026-10-01"}"#, &f.key))
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    let bad = app
        .clone()
        .oneshot(post(r#"{"name":"Deploy","day":"soon"}"#, &f.key))
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    let anon = app
        .oneshot(post(r#"{"name":"Deploy","day":"2026-10-01"}"#, "vk_nope"))
        .await
        .unwrap();
    assert_eq!(anon.status(), StatusCode::UNAUTHORIZED);
    let site: String = sqlx::query_scalar("SELECT id FROM sites WHERE domain = 'example.com'")
        .fetch_one(&f.state.db)
        .await
        .unwrap();
    let day = |s| crate::dashboard::daterange::parse_day(s).unwrap();
    let notes = crate::launches::between(&f.state.db, &site, day("2026-09-30"), day("2026-10-01"))
        .await
        .unwrap();
    assert_eq!(notes, vec![(day("2026-10-01"), "Deploy 2.1".to_string())]);
}

#[tokio::test]
async fn ai_answers_join_mentions_live_reads_and_revenue() {
    use crate::answers::{self, Assistant, Found};
    let f = fixture().await;
    let db = &f.state.db;
    let site: String = sqlx::query_scalar("SELECT id FROM sites WHERE domain = 'example.com'")
        .fetch_one(db)
        .await
        .unwrap();
    let today = OffsetDateTime::now_utc().unix_timestamp().div_euclid(86400);
    let mut conn = db.acquire().await.unwrap();
    for (q, mentioned) in [("Best tool?", true), ("Cheapest tool?", false)] {
        let found = Found {
            mentioned,
            position: mentioned.then_some(2),
            named: 4,
            cited: if mentioned {
                vec!["/pricing".into()]
            } else {
                Vec::new()
            },
        };
        answers::save(
            &mut conn,
            &site,
            today,
            Assistant::ChatGpt,
            q,
            &found,
            "Acme, then Example",
        )
        .await
        .unwrap();
    }
    drop(conn);
    answers::save_key(&f.state, &site, Assistant::ChatGpt.as_str(), "sk-test")
        .await
        .unwrap();
    crate::crawlers::count(
        db,
        &site,
        "ChatGPT-User",
        "/pricing",
        OffsetDateTime::now_utc().unix_timestamp(),
    )
    .await
    .unwrap();
    let (code, body) = get(
        &f.state,
        "/api/v1/sites/example.com/ai-answers?range=7d",
        Some(&f.key),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    let gpt = &body["assistants"][0];
    assert_eq!(gpt["assistant"], "ChatGPT");
    assert_eq!(gpt["keyed"], true);
    assert_eq!(
        (gpt["answers"].as_i64(), gpt["mentioned"].as_i64()),
        (Some(2), Some(1))
    );
    assert_eq!(gpt["mention_rate"], 0.5);
    assert_eq!(gpt["used_in_answers"], 1);
    assert_eq!(gpt["cited_pages"][0]["page"], "/pricing");
    assert_eq!(gpt["opened_pages"][0], "/pricing");
    assert_eq!(gpt["questions"][0]["question"], "Best tool?");
    assert_eq!(gpt["questions"][0]["latest"]["position"], 2);
    assert_eq!(body["assistants"][3]["answers"], 0);
    assert!(body["assistants"][3]["mention_rate"].is_null());
    let (code, _) = get(&f.state, "/api/v1/sites/other.com/ai-answers", Some(&f.key)).await;
    assert_eq!(code, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn requires_a_valid_unrevoked_key() {
    let f = fixture().await;
    let (code, body) = get(&f.state, "/api/v1/sites", None).await;
    assert_eq!(code, StatusCode::UNAUTHORIZED);
    assert!(body["error"].as_str().unwrap().contains("Bearer"));
    let (code, _) = get(&f.state, "/api/v1/sites", Some("vk_nope")).await;
    assert_eq!(code, StatusCode::UNAUTHORIZED);
    let (code, _) = get(&f.state, "/api/v1/sites", Some(&f.key)).await;
    assert_eq!(code, StatusCode::OK);

    let keys = list_keys(&f.state.db, &f.account).await.unwrap();
    assert_eq!(keys.len(), 1);
    assert!(f.key.starts_with(&keys[0].prefix));
    let stored: String = sqlx::query_scalar("SELECT key_hash FROM api_keys")
        .fetch_one(&f.state.db)
        .await
        .unwrap();
    assert_eq!(stored, hash_token(&f.key));
    revoke_key(&f.state.db, "someone-else", &keys[0].id)
        .await
        .unwrap();
    assert_eq!(
        get(&f.state, "/api/v1/sites", Some(&f.key)).await.0,
        StatusCode::OK
    );
    revoke_key(&f.state.db, &f.account, &keys[0].id)
        .await
        .unwrap();
    let (code, _) = get(&f.state, "/api/v1/sites", Some(&f.key)).await;
    assert_eq!(code, StatusCode::UNAUTHORIZED);
    assert!(list_keys(&f.state.db, &f.account).await.unwrap().is_empty());
}

#[tokio::test]
async fn other_accounts_sites_are_not_found() {
    let f = fixture().await;
    for path in [
        "overview",
        "breakdown/channel",
        "payments",
        "retention",
        "visitors/v9",
    ] {
        let (code, body) = get(
            &f.state,
            &format!("/api/v1/sites/other.com/{path}"),
            Some(&f.key),
        )
        .await;
        assert_eq!(code, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(body["error"], "site not found");
    }
}

#[tokio::test]
async fn lists_the_accounts_sites() {
    let f = fixture().await;
    let (code, body) = get(&f.state, "/api/v1/sites", Some(&f.key)).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        body,
        serde_json::json!({"sites": [{"domain": "example.com", "timezone": "UTC"}]})
    );
}

#[tokio::test]
async fn overview_has_totals_and_change() {
    let f = fixture().await;
    let (code, body) = get(
        &f.state,
        "/api/v1/sites/example.com/overview?range=7d",
        Some(&f.key),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["site"], "example.com");
    assert_eq!(body["range"]["timezone"], "UTC");
    let c = &body["current"];
    assert_eq!(
        (c["visitors"].as_u64(), c["payments"].as_u64()),
        (Some(2), Some(1))
    );
    assert_eq!(c["revenue_usd"], 49.0);
    assert_eq!(c["conversion"], 0.5);
    assert_eq!(c["revenue_per_visitor"], 24.5);
    assert_eq!(body["previous"]["visitors"], 0);
    assert!(body["change"]["visitors"].is_null());
    assert!(body["change"].get("revenue_per_visitor").is_some());
}

#[tokio::test]
async fn ranges_are_checked() {
    let f = fixture().await;
    let today = OffsetDateTime::now_utc().date();
    let uri = format!(
        "/api/v1/sites/example.com/overview?from={}&to={today}",
        today - Duration::days(9)
    );
    let (code, body) = get(&f.state, &uri, Some(&f.key)).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(body["range"]["to"], today.to_string());
    assert_eq!(body["current"]["visitors"], 2);
    assert_eq!(
        body["previous_range"]["to"],
        (today - Duration::days(10)).to_string()
    );
    for bad in [
        "range=5d",
        "from=2026-01-01",
        "from=2026-02-01&to=2026-01-01",
        "from=x&to=y",
    ] {
        let (code, body) = get(
            &f.state,
            &format!("/api/v1/sites/example.com/overview?{bad}"),
            Some(&f.key),
        )
        .await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{bad}");
        assert!(body["error"].is_string());
    }
}

#[tokio::test]
async fn breakdowns_carry_revenue() {
    let f = fixture().await;
    let (code, body) = get(
        &f.state,
        "/api/v1/sites/example.com/breakdown/channel",
        Some(&f.key),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(body["dimension"], "channel");
    let row = &body["rows"][0];
    assert_eq!(row["key"], "AI");
    assert_eq!(
        (row["visitors"].as_u64(), row["payments"].as_u64()),
        (Some(2), Some(1))
    );
    assert_eq!(row["revenue_usd"], 49.0);
    for dim in DIMENSIONS.map(|d| d.0) {
        let (code, body) = get(
            &f.state,
            &format!("/api/v1/sites/example.com/breakdown/{dim}?limit=1"),
            Some(&f.key),
        )
        .await;
        assert_eq!(code, StatusCode::OK, "{dim}");
        assert!(body["rows"].as_array().unwrap().len() <= 1, "{dim}");
        assert!(body["total"].as_u64().unwrap() >= 1, "{dim}");
    }
    let (_, body) = get(
        &f.state,
        "/api/v1/sites/example.com/breakdown/page",
        Some(&f.key),
    )
    .await;
    assert_eq!(body["total"], 2);
    let (code, body) = get(
        &f.state,
        "/api/v1/sites/example.com/breakdown/planet",
        Some(&f.key),
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("landing_page"));
}

#[tokio::test]
async fn payments_list_their_touch() {
    let f = fixture().await;
    let (code, body) = get(
        &f.state,
        "/api/v1/sites/example.com/payments?limit=5&filter=attributed",
        Some(&f.key),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        (body["total"].as_u64(), body["limit"].as_u64()),
        (Some(1), Some(5))
    );
    let p = &body["rows"][0];
    assert_eq!(p["provider_payment_id"], "pi_1");
    assert_eq!(p["net_usd"], 49.0);
    assert_eq!(p["visitor"], "v1");
    assert_eq!(p["touch"]["source"], "ChatGPT");
    assert_eq!(p["touch"]["campaign"], "launch");
    assert!(p["ts"].as_str().unwrap().ends_with('Z'));
    let (_, body) = get(
        &f.state,
        "/api/v1/sites/example.com/payments?filter=unattributed",
        Some(&f.key),
    )
    .await;
    assert_eq!(body["total"], 0);
    let (code, _) = get(
        &f.state,
        "/api/v1/sites/example.com/payments?filter=big",
        Some(&f.key),
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn retention_counts_customers_by_first_channel() {
    let f = fixture().await;
    let (code, body) = get(
        &f.state,
        "/api/v1/sites/example.com/retention?range=30d",
        Some(&f.key),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["site"], "example.com");
    assert_eq!(
        (body["days_of_data"].as_i64(), body["day_one"].as_bool()),
        (Some(1), Some(true))
    );
    let t = &body["total"];
    assert_eq!(
        (t["customers"].as_u64(), t["still_paying"].as_u64()),
        (Some(1), Some(1))
    );
    assert_eq!(t["net_ltv_usd"], 49.0);
    assert!(t["churn_30d"].is_null());
    let ch = &body["channels"][0];
    assert_eq!(
        (ch["key"].as_str(), ch["label"].as_str()),
        (Some("AI"), Some("AI"))
    );
    assert_eq!(ch["share_still_paying"], 1.0);
    assert_eq!(body["referrers"][0]["label"], "ChatGPT");
    assert_eq!(body["referrers"][0]["key"], "chatgpt.com");
    assert_eq!(body["campaigns"][0]["key"], "launch");
    assert!(body["headline"].is_null());
    assert_eq!(body["status_sources"][0]["provider"], "stripe");
    let (code, _) = get(
        &f.state,
        "/api/v1/sites/example.com/retention?range=5d",
        Some(&f.key),
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn visitor_timeline_shows_visits_and_payments() {
    let f = fixture().await;
    let (code, body) = get(
        &f.state,
        "/api/v1/sites/example.com/visitors/v1",
        Some(&f.key),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(body["visitor_id"], "v1");
    let visit = &body["entries"][0];
    assert_eq!(visit["type"], "visit");
    assert_eq!(visit["source"], "ChatGPT");
    let steps: Vec<&str> = visit["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["type"].as_str().unwrap())
        .collect();
    assert_eq!(steps, ["page", "page", "exit", "payment"]);
    assert_eq!(body["payments"][0]["amount"], 4900);
    let (code, _) = get(
        &f.state,
        "/api/v1/sites/example.com/visitors/nobody",
        Some(&f.key),
    )
    .await;
    assert_eq!(code, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn settings_create_show_once_and_revoke() {
    let f = fixture().await;
    let session = random_token();
    sqlx::query(
        "INSERT INTO sessions (token_hash, account_id, created_at, expires_at) VALUES (?, ?, 0, ?)",
    )
    .bind(hash_token(&session))
    .bind(&f.account)
    .bind(now() + 3600)
    .execute(&f.state.db)
    .await
    .unwrap();
    let send = |req: axum::http::request::Builder, body: String| {
        let app = router(f.state.clone());
        let req = req
            .header("cookie", format!("virling_session={session}"))
            .header("content-type", "application/x-www-form-urlencoded")
            .body(Body::from(body))
            .unwrap();
        async move {
            let res = app.oneshot(req).await.unwrap();
            let status = res.status();
            let bytes = axum::body::to_bytes(res.into_body(), 1 << 22)
                .await
                .unwrap();
            (status, String::from_utf8(bytes.to_vec()).unwrap())
        }
    };
    let (code, html) = send(
        Request::post("/app/example.com/account/api-keys"),
        "name=Laptop".into(),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    let keys = list_keys(&f.state.db, &f.account).await.unwrap();
    let laptop = keys.iter().find(|k| k.name == "Laptop").unwrap();
    let start = html.find(&laptop.prefix).unwrap();
    let shown = &html[start..start + KEY_PREFIX.len() + 64];
    assert!(key_account(&f.state.db, shown).await.is_some());
    let (_, html) = send(Request::get("/app/example.com/account"), String::new()).await;
    assert!(html.contains("Laptop") && !html.contains(shown));
    let (code, _) = send(
        Request::post("/app/example.com/account/api-keys/revoke"),
        format!("id={}", laptop.id),
    )
    .await;
    assert_eq!(code, StatusCode::SEE_OTHER);
    assert!(key_account(&f.state.db, shown).await.is_none());
    assert!(key_account(&f.state.db, &f.key).await.is_some());
}
