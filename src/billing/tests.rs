use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::Request;
use tower::ServiceExt;

use super::*;
use crate::app::Config;
use crate::mail::Mailer;

mod trials;

/// A made-up webhook secret for tests only; any 32 base64 chars work.
const FAKE_TEST_SECRET: &str = "FakeTestSecretForUnitTestsOnly00";
const NOV_1: i64 = 1793527200;
const DAY: i64 = 86400;

type Calls = Arc<Mutex<Vec<(String, String, Value)>>>;

/// A local stand-in for the Dodo API that records every request.
async fn mock() -> (String, Calls) {
    let calls: Calls = Arc::default();
    let seen = calls.clone();
    let app = axum::Router::new().fallback(move |req: Request<Body>| {
        let seen = seen.clone();
        async move {
            let method = req.method().to_string();
            let uri = req.uri().to_string();
            let bearer = req.headers()["authorization"].to_str().unwrap().to_string();
            let bytes = axum::body::to_bytes(req.into_body(), usize::MAX)
                .await
                .unwrap();
            let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            seen.lock().unwrap().push((method, uri.clone(), body));
            let reply = if uri.starts_with("/api/founders") {
                assert_eq!(bearer, "Bearer founders_test");
                match uri.as_str() {
                    "/api/founders?email=owner%40agency.com" => {
                        json!({ "founders": [{ "plan": "agency", "number": 7 }] })
                    }
                    _ => json!({ "founders": [] }),
                }
            } else if uri == "/checkouts" {
                assert_eq!(bearer, "Bearer test_key");
                json!({ "session_id": "cks_1", "checkout_url": "https://test.checkout.dodopayments.com/session/cks_1" })
            } else if uri.contains("customer-portal") {
                json!({ "link": "https://customer.dodopayments.com/portal/1" })
            } else {
                json!({})
            };
            axum::Json(reply)
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, calls)
}

struct T {
    _dir: tempfile::TempDir,
    state: AppState,
    account: String,
    cookie: String,
    calls: Calls,
}

async fn setup() -> T {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::open_sqlite(dir.path()).await.unwrap();
    let account = sites::find_or_create_account(&db, "owner@agency.com")
        .await
        .unwrap();
    sites::create_site(&db, &account, "agency.com", "UTC")
        .await
        .unwrap();
    let token = crate::auth::random_token();
    sqlx::query(
        "INSERT INTO sessions (token_hash, account_id, created_at, expires_at) VALUES (?, ?, 0, ?)",
    )
    .bind(crate::auth::hash_token(&token))
    .bind(&account)
    .bind(now() + 3600)
    .execute(&db)
    .await
    .unwrap();
    let (url, calls) = mock().await;
    let founders_url = format!("{url}/api/founders");
    let config = Config {
        marketing: false,
        app: true,
        trust_proxy: false,
        events_per_second: 200,
        base_url: "https://app.virling.com".into(),
        waitlist_from: String::new(),
        hosted: true,
        ai_keys: Default::default(),
        ai_budget_usd: None,
        mcp_url: None,
        turnstile: None,
        billing: Some(Dodo {
            api_url: url,
            api_key: "test_key".into(),
            webhook_secret: FAKE_TEST_SECRET.into(),
            personal: "pdt_personal".into(),
            agency: "pdt_agency".into(),
            seat: "adn_seat".into(),
            personal_old: Some("pdt_personal_19".into()),
            agency_old: Some("pdt_agency_79".into()),
            personal_founding: "pdt_personal_founding".into(),
            agency_founding: "pdt_agency_founding".into(),
            founders_url,
            founders_token: "founders_test".into(),
        }),
        self_track_site: None,
        appsumo: None,
    };
    let store =
        Arc::new(crate::events::DuckStore::open(&dir.path().join("events.duckdb")).unwrap());
    let state = AppState::new(
        config,
        db,
        store,
        Mailer::Capture(Default::default()),
        crate::crypto::Vault::load(dir.path(), None).unwrap(),
    );
    T {
        _dir: dir,
        state,
        account,
        cookie: format!("virling_session={token}"),
        calls,
    }
}

/// The documented subscription payload as `kind` at `at`, edited by `edit`.
fn hook(t: &T, kind: &str, at: i64, edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut v: Value = serde_json::from_str(include_str!(
        "../providers/fixtures/dodo_billing_subscription.json"
    ))
    .unwrap();
    v["type"] = json!(kind);
    v["timestamp"] = json!(rfc(at));
    v["data"]["metadata"]["account_id"] = json!(t.account);
    edit(&mut v["data"]);
    serde_json::to_vec(&v).unwrap()
}

fn rfc(ts: i64) -> String {
    OffsetDateTime::from_unix_timestamp(ts)
        .unwrap()
        .format(&Rfc3339)
        .unwrap()
}

async fn send(t: &T, id: &str, body: Vec<u8>) {
    apply(&t.state, id, &body).await.unwrap();
}

async fn plan_of(t: &T) -> (String, String) {
    sqlx::query_as("SELECT plan, account_type FROM accounts WHERE id = ?")
        .bind(&t.account)
        .fetch_one(&t.state.db)
        .await
        .unwrap()
}

async fn post(t: &T, path: &str, form: &str) -> axum::response::Response {
    crate::app::router(t.state.clone())
        .layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, 7], 5555))))
        .oneshot(
            Request::post(path)
                .header("cookie", &t.cookie)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(form.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn page(t: &T, path: &str) -> String {
    let res = crate::app::router(t.state.clone())
        .layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, 7], 5555))))
        .oneshot(
            Request::get(path)
                .header("cookie", &t.cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn mails(t: &T) -> Vec<(String, String, String)> {
    match &*t.state.mailer {
        Mailer::Capture(sent) => sent.lock().unwrap().clone(),
        _ => unreachable!(),
    }
}

fn encode(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = c
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= c.len() {
                A[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

#[test]
fn verifies_standard_webhooks_signatures() {
    let body = br#"{"test": 2432232314}"#;
    let (id, ts) = ("msg_p5jXN8AQM9LWM0D4loKWxJek", "1614265330");
    let sig = "v1,Hz8Ma++DC4x3pxZY5Wubp3yfJQ6GOX0UTf4qLGF5PXc=";
    let secret = &format!("whsec_{FAKE_TEST_SECRET}");
    assert!(verify(FAKE_TEST_SECRET, id, ts, body, sig, 1614265330));
    assert!(verify(secret, id, ts, body, sig, 1614265330));
    assert!(verify(
        secret,
        id,
        ts,
        body,
        &format!("v1,AAAA {sig}"),
        1614265400
    ));
    assert!(!verify(secret, id, ts, br#"{"test": 1}"#, sig, 1614265330));
    assert!(!verify(secret, "msg_other", ts, body, sig, 1614265330));
    assert!(
        !verify(secret, id, ts, body, sig, 1614265330 + 301),
        "stale"
    );
    assert!(!verify(secret, id, "nope", body, sig, 1614265330));
    assert!(!verify(secret, id, ts, body, "", 1614265330));
    assert_eq!(
        encode(&base64("Hz8Ma++DC4x3pxZY5Wubp3yfJQ6GOX0UTf4qLGF5PXc=").unwrap()),
        "Hz8Ma++DC4x3pxZY5Wubp3yfJQ6GOX0UTf4qLGF5PXc="
    );
}

#[test]
fn plans_follow_status_and_trial() {
    let ends = Some(NOV_1 + TRIAL_DAYS * DAY);
    assert_eq!(plan("active", ends, NOV_1), "trialing");
    assert_eq!(plan("active", ends, NOV_1 + TRIAL_DAYS * DAY), "paid");
    assert_eq!(plan("active", None, NOV_1), "paid");
    for s in ["on_hold", "past_due", "paused"] {
        assert_eq!(plan(s, ends, NOV_1), "past_due");
    }
    for s in ["cancelled", "expired", "failed"] {
        assert_eq!(plan(s, ends, NOV_1), "cancelled");
    }
    assert_eq!(days_left(NOV_1 + 9 * DAY - 60, NOV_1), 9);
    assert_eq!(days_left(NOV_1 - 1, NOV_1), 0);
    assert_eq!(price("agency", 2, false), 5700);
    assert_eq!(price("personal", 0, false), 900);
    assert_eq!(price("agency", 1, true), 3800);
    assert_eq!(price("personal", 0, true), 900);
}

#[tokio::test]
async fn webhook_endpoint_checks_the_signature() {
    let t = setup().await;
    let body = hook(&t, "subscription.active", NOV_1, |_| {});
    let ts = now().to_string();
    let mut msg = format!("msg_1.{ts}.").into_bytes();
    msg.extend_from_slice(&body);
    let key = base64(FAKE_TEST_SECRET).unwrap();
    let good = format!("v1,{}", encode(&crate::crypto::hmac_sha256(&key, &msg)));
    for (sig, want) in [
        ("v1,AAAA", StatusCode::UNAUTHORIZED),
        (good.as_str(), StatusCode::OK),
    ] {
        let res = crate::app::router(t.state.clone())
            .oneshot(
                Request::post("/api/webhooks/dodo")
                    .header("webhook-id", "msg_1")
                    .header("webhook-timestamp", &ts)
                    .header("webhook-signature", sig)
                    .body(Body::from(body.clone()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), want);
    }
    assert_eq!(plan_of(&t).await.0, "trialing");
}

#[tokio::test]
async fn sign_in_mentions_the_trial_only_where_plans_are_sold() {
    let t = setup().await;
    let res = crate::app::router(t.state.clone())
        .layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, 7], 5555))))
        .oneshot(Request::get("/login").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    assert!(
        String::from_utf8(bytes.to_vec())
            .unwrap()
            .contains("Plans start with 14 days free")
    );
    let mut state = t.state.clone();
    let mut config = (*state.config).clone();
    config.billing = None;
    state.config = Arc::new(config);
    let res = crate::app::router(state)
        .layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, 7], 5555))))
        .oneshot(Request::get("/login").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    assert!(
        !String::from_utf8(bytes.to_vec())
            .unwrap()
            .contains("14 days free")
    );
}

#[tokio::test]
async fn checkout_carries_the_signup_visitor() {
    let t = setup().await;
    sqlx::query("UPDATE accounts SET vid = 'vmarketing12' WHERE id = ?")
        .bind(&t.account)
        .execute(&t.state.db)
        .await
        .unwrap();
    post(&t, "/app/agency.com/account/billing", "plan=agency").await;
    let (_, _, body) = t.calls.lock().unwrap()[0].clone();
    assert_eq!(body["metadata"]["virling_vid"], "vmarketing12");
    assert_eq!(body["metadata"]["account_id"], json!(t.account));
}

#[tokio::test]
async fn checkout_falls_back_to_the_visitor_cookie() {
    let t = setup().await;
    crate::app::router(t.state.clone())
        .layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, 7], 5555))))
        .oneshot(
            Request::post("/app/agency.com/account/billing")
                .header("cookie", format!("{}; virling_vid=vcookie12345", t.cookie))
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("plan=agency"))
                .unwrap(),
        )
        .await
        .unwrap();
    let (_, _, body) = t.calls.lock().unwrap()[0].clone();
    assert_eq!(body["metadata"]["virling_vid"], "vcookie12345");
    let saved: Option<String> = sqlx::query_scalar("SELECT vid FROM accounts WHERE id = ?")
        .bind(&t.account)
        .fetch_one(&t.state.db)
        .await
        .unwrap();
    assert_eq!(saved.as_deref(), Some("vcookie12345"));
}

#[tokio::test]
async fn trial_starts_with_a_card_and_converts_on_day_15() {
    let t = setup().await;
    let res = post(&t, "/app/agency.com/account/billing", "plan=agency").await;
    assert_eq!(
        res.headers()["location"],
        "https://test.checkout.dodopayments.com/session/cks_1"
    );
    let (method, uri, body) = t.calls.lock().unwrap()[0].clone();
    assert_eq!((method.as_str(), uri.as_str()), ("POST", "/checkouts"));
    assert_eq!(
        body["product_cart"][0]["product_id"], "pdt_agency",
        "founding spots are closed to new customers"
    );
    assert!(body["product_cart"][0].get("addons").is_none());
    assert_eq!(body["subscription_data"]["trial_period_days"], 14);
    assert_eq!(body["customer"]["email"], "owner@agency.com");
    assert_eq!(body["metadata"]["account_id"], json!(t.account));
    assert!(body["metadata"].get("virling_vid").is_none());
    assert_eq!(
        body["return_url"],
        "https://app.virling.com/app/agency.com/account?billing=started#plan"
    );

    send(&t, "msg_1", hook(&t, "subscription.active", NOV_1, |_| {})).await;
    assert_eq!(plan_of(&t).await, ("trialing".into(), "agency".into()));
    let b = load(&t.state.db, &t.account).await.unwrap().unwrap();
    assert_eq!(b.trial_ends_at, Some(NOV_1 + 14 * DAY));
    let v = view(&t.state.db, &t.account, NOV_1 + 5 * DAY)
        .await
        .unwrap();
    assert_eq!(v.state, "trial");
    assert_eq!(v.headline, "Agency trial, 9 days left");
    assert_eq!(
        v.detail,
        "First charge $39 on November 15, 2026. Cancel anytime before then and nothing is charged."
    );

    let renewed = hook(&t, "subscription.renewed", NOV_1 + 14 * DAY, |d| {
        d["next_billing_date"] = json!("2026-12-15T10:00:00Z");
        d["previous_billing_date"] = json!("2026-11-15T10:00:00Z");
    });
    send(&t, "msg_2", renewed).await;
    assert_eq!(plan_of(&t).await.0, "paid");
    let v = view(&t.state.db, &t.account, NOV_1 + 15 * DAY)
        .await
        .unwrap();
    assert_eq!(v.headline, "Agency, $39 a month");
    assert_eq!(v.detail, "Renews on December 15, 2026.");

    let again = post(&t, "/app/agency.com/account/billing", "plan=agency").await;
    assert_eq!(again.headers()["location"], "/app/agency.com/account#plan");
    assert_eq!(
        t.calls.lock().unwrap().len(),
        1,
        "no second checkout while subscribed"
    );
}

#[tokio::test]
async fn old_prices_move_down_at_renewal_with_an_email() {
    let t = setup().await;
    let old = hook(&t, "subscription.renewed", NOV_1, |d| {
        d["product_id"] = json!("pdt_agency_79");
        d["addons"] = json!([{ "addon_id": "adn_seat", "quantity": 1 }]);
        d["next_billing_date"] = json!("2026-12-01T10:00:00Z");
    });
    send(&t, "msg_1", old).await;
    assert_eq!(plan_of(&t).await, ("paid".into(), "agency".into()));
    let mut state = t.state.clone();
    let mut config = (*state.config).clone();
    config.billing.as_mut().unwrap().agency_old = None;
    state.config = Arc::new(config);
    reprice(&state).await.unwrap();
    assert!(t.calls.lock().unwrap().is_empty(), "not set up yet");
    reprice(&t.state).await.unwrap();
    let (method, uri, body) = t.calls.lock().unwrap()[0].clone();
    assert_eq!(
        (method.as_str(), uri.as_str()),
        ("POST", "/subscriptions/sub_fixture/change-plan")
    );
    assert_eq!(body["product_id"], "pdt_agency");
    assert_eq!(
        body["addons"],
        json!([{ "addon_id": "adn_seat", "quantity": 1 }])
    );
    assert_eq!(body["proration_billing_mode"], "do_not_bill");
    let sent = mails(&t);
    assert_eq!(sent.len(), 1);
    let (to, subject, text) = &sent[0];
    assert_eq!(to, "owner@agency.com");
    assert_eq!(subject, "Virling Agency now costs $48 a month");
    assert!(text.contains("instead of $88."), "{text}");
    assert!(text.contains("on December 1, 2026, is $48"), "{text}");
    reprice(&t.state).await.unwrap();
    assert_eq!(t.calls.lock().unwrap().len(), 1, "moved once");
    assert_eq!(mails(&t).len(), 1);
}

#[tokio::test]
async fn founders_keep_their_price_after_cancelling() {
    let t = setup().await;
    let founding = hook(&t, "subscription.cancelled", NOV_1, |d| {
        d["product_id"] = json!("pdt_personal_founding");
        d["status"] = json!("cancelled");
    });
    send(&t, "msg_1", founding).await;
    post(&t, "/app/agency.com/account/billing", "plan=personal").await;
    post(&t, "/app/agency.com/account/billing", "plan=agency").await;
    let calls = t.calls.lock().unwrap().clone();
    assert_eq!(
        calls[0].2["product_cart"][0]["product_id"],
        "pdt_personal_founding"
    );
    assert_eq!(calls[1].2["product_cart"][0]["product_id"], "pdt_agency");
}

#[tokio::test]
async fn cancel_before_day_15_charges_nothing() {
    let t = setup().await;
    send(&t, "msg_1", hook(&t, "subscription.active", NOV_1, |_| {})).await;
    let res = post(&t, "/app/agency.com/account/billing/cancel", "").await;
    assert_eq!(res.headers()["location"], "/app/agency.com/account#plan");
    let (method, uri, body) = t.calls.lock().unwrap()[0].clone();
    assert_eq!(
        (method.as_str(), uri.as_str()),
        ("PATCH", "/subscriptions/sub_fixture")
    );
    assert_eq!(body, json!({ "cancel_at_next_billing_date": true }));
    let v = view(&t.state.db, &t.account, NOV_1 + DAY).await.unwrap();
    assert!(v.cancelling);
    assert_eq!(
        v.detail,
        "Ends on November 15, 2026. Nothing will be charged."
    );
    remind(&t.state, NOV_1 + 12 * DAY).await.unwrap();
    assert!(mails(&t).is_empty(), "no reminder after cancelling");

    let updated = hook(&t, "subscription.updated", NOV_1 + DAY, |d| {
        d["cancel_at_next_billing_date"] = json!(true);
    });
    send(&t, "msg_2", updated).await;
    assert_eq!(plan_of(&t).await.0, "trialing", "the trial runs to its end");
    let ended = hook(&t, "subscription.cancelled", NOV_1 + 14 * DAY, |d| {
        d["status"] = json!("cancelled");
        d["cancel_at_next_billing_date"] = json!(true);
    });
    send(&t, "msg_3", ended).await;
    assert_eq!(plan_of(&t).await.0, "cancelled");

    sqlx::query("UPDATE accounts SET trial_ends_at = ? WHERE id = ?")
        .bind(NOV_1 + 14 * DAY)
        .bind(&t.account)
        .execute(&t.state.db)
        .await
        .unwrap();
    let v = view(&t.state.db, &t.account, NOV_1 + 15 * DAY)
        .await
        .unwrap();
    assert_eq!(
        (v.state, v.headline.as_str(), v.button),
        ("none", "Your trial has ended", "Add card")
    );
    post(&t, "/app/agency.com/account/billing", "plan=personal").await;
    let (_, uri, body) = t.calls.lock().unwrap()[1].clone();
    assert_eq!(uri, "/checkouts");
    assert_eq!(
        body["subscription_data"]["trial_period_days"], 0,
        "one trial per account"
    );
    assert_eq!(body["product_cart"][0]["product_id"], "pdt_personal");
}

#[tokio::test]
async fn reminds_three_days_before_the_first_charge() {
    let t = setup().await;
    send(&t, "msg_1", hook(&t, "subscription.active", NOV_1, |_| {})).await;
    remind(&t.state, NOV_1 + 10 * DAY).await.unwrap();
    assert!(mails(&t).is_empty());
    remind(&t.state, NOV_1 + 11 * DAY).await.unwrap();
    remind(&t.state, NOV_1 + 12 * DAY).await.unwrap();
    let sent = mails(&t);
    assert_eq!(sent.len(), 1);
    let (to, subject, text) = &sent[0];
    assert_eq!(to, "owner@agency.com");
    assert_eq!(subject, "Your Virling trial ends on November 15, 2026");
    assert!(text.contains("charged $39 for the first month"), "{text}");
    assert!(text.contains("https://app.virling.com/app/agency.com/account#plan"));
}

#[tokio::test]
async fn failed_payment_is_past_due_until_paid() {
    let t = setup().await;
    send(&t, "msg_1", hook(&t, "subscription.active", NOV_1, |_| {})).await;
    let held = hook(&t, "subscription.on_hold", NOV_1 + 14 * DAY, |d| {
        d["status"] = json!("on_hold");
    });
    send(&t, "msg_2", held.clone()).await;
    assert_eq!(plan_of(&t).await.0, "past_due");
    let v = view(&t.state.db, &t.account, NOV_1 + 14 * DAY)
        .await
        .unwrap();
    assert_eq!(v.headline, "Agency, payment failed");
    assert!(
        page(&t, "/app/agency.com/account")
            .await
            .contains("Update card")
    );

    let stale = hook(&t, "subscription.active", NOV_1 + DAY, |_| {});
    send(&t, "msg_3", stale).await;
    assert_eq!(plan_of(&t).await.0, "past_due", "older events are skipped");
    let paid = hook(&t, "subscription.active", NOV_1 + 15 * DAY, |d| {
        d["next_billing_date"] = json!("2026-12-16T10:00:00Z");
    });
    send(&t, "msg_2", paid.clone()).await;
    assert_eq!(
        plan_of(&t).await.0,
        "past_due",
        "a repeated webhook id is applied once"
    );
    send(&t, "msg_4", paid).await;
    assert_eq!(plan_of(&t).await.0, "paid");
}

#[tokio::test]
async fn seats_and_plan_changes_reach_dodo() {
    let t = setup().await;
    send(&t, "msg_1", hook(&t, "subscription.active", NOV_1, |_| {})).await;
    sqlx::query("UPDATE accounts SET seats = 5 WHERE id = ?")
        .bind(&t.account)
        .execute(&t.state.db)
        .await
        .unwrap();
    sync_seats(t.state.clone(), t.account.clone()).await;
    let (method, uri, body) = t.calls.lock().unwrap()[0].clone();
    assert_eq!(
        (method.as_str(), uri.as_str()),
        ("POST", "/subscriptions/sub_fixture/change-plan")
    );
    assert_eq!(body["product_id"], "pdt_agency");
    assert_eq!(
        body["addons"],
        json!([{ "addon_id": "adn_seat", "quantity": 2 }])
    );
    assert_eq!(body["proration_billing_mode"], "prorated_immediately");

    let changed = hook(&t, "subscription.plan_changed", NOV_1 + DAY, |d| {
        d["addons"] = json!([{ "addon_id": "adn_seat", "quantity": 2 }]);
    });
    send(&t, "msg_2", changed).await;
    let b = load(&t.state.db, &t.account).await.unwrap().unwrap();
    assert_eq!(b.extra_seats, 2);
    sync_seats(t.state.clone(), t.account.clone()).await;
    assert_eq!(t.calls.lock().unwrap().len(), 1, "seats already billed");

    sqlx::query("UPDATE accounts SET seats = 1 WHERE id = ?")
        .bind(&t.account)
        .execute(&t.state.db)
        .await
        .unwrap();
    post(&t, "/app/agency.com/account/plan", "account_type=personal").await;
    let (_, uri, body) = t.calls.lock().unwrap()[1].clone();
    assert_eq!(uri, "/subscriptions/sub_fixture/change-plan");
    assert_eq!(body["product_id"], "pdt_personal");
    assert_eq!(body["addons"], json!([]));
    let moved = hook(&t, "subscription.plan_changed", NOV_1 + 2 * DAY, |d| {
        d["product_id"] = json!("pdt_personal");
    });
    send(&t, "msg_3", moved).await;
    assert_eq!(plan_of(&t).await, ("trialing".into(), "personal".into()));
}

#[tokio::test]
async fn trial_banner_and_account_section() {
    let t = setup().await;
    let fresh = page(&t, "/app/agency.com/account").await;
    assert!(fresh.contains("Free trial, 14 days left"), "{fresh}");
    assert!(fresh.contains("No card needed until"));
    assert!(fresh.contains("Add card"));
    sqlx::query(
        "INSERT INTO billing (account_id, subscription_id, customer_id, status, product, trial_ends_at, event_at)
             VALUES (?, 'sub_1', 'cus_1', 'active', 'personal', ?, 0)",
    )
    .bind(&t.account)
    .bind(now() + 9 * DAY - 60)
    .execute(&t.state.db)
    .await
    .unwrap();
    let dash = page(&t, "/app/agency.com/settings").await;
    assert!(!dash.contains("days left"), "{dash}");
    let account = page(&t, "/app/agency.com/account").await;
    assert!(account.contains("Personal trial, 9 days left"));
    assert!(account.contains("Cancel trial"));
    post(&t, "/app/agency.com/account/billing/portal", "").await;
    let (_, uri, _) = t.calls.lock().unwrap()[0].clone();
    assert!(uri.starts_with(
        "/customers/cus_1/customer-portal/session?return_url=https%3A%2F%2Fapp.virling.com"
    ));
}
