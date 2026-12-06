use super::*;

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
    let page = body_text(call(&state, get("/app/example.com/settings", Some(&cookie))).await).await;
    assert!(page.contains("127.0.0.1") && page.contains("whsec_test"));
}
