use super::*;

#[tokio::test]
async fn ingest_answers_busy_when_every_write_slot_is_taken() {
    let (_dir, state, store) = setup().await;
    let slots = state
        .writes
        .clone()
        .acquire_many_owned(crate::ingest::WRITES as u32)
        .await
        .unwrap();
    let body =
        r#"{"n":"pageview","u":"https://example.com/","s":"example.com","v":"vbusy0001","w":1280}"#;
    let app =
        router(state.clone()).layer(MockConnectInfo(SocketAddr::from(([162, 158, 0, 7], 5555))));
    let req = Request::post("/api/event")
        .header("user-agent", UA)
        .body(Body::from(body))
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(res.headers()["retry-after"], "1");
    assert_eq!(res.headers()["access-control-allow-origin"], "*");
    let site = site_id(&state).await;
    assert_eq!(store.count_events(&site).unwrap(), 0);
    drop(slots);
    assert_eq!(post(&state, body, UA).await, StatusCode::ACCEPTED);
    assert_eq!(store.count_events(&site).unwrap(), 1);
}

#[tokio::test]
async fn reads_carry_web_vitals_of_the_page_load() {
    let (_dir, state, store) = setup().await;
    let read = |path: &str, p: &str| {
        format!(
            r#"{{"n":"read","u":"https://example.com{path}","s":"example.com","v":"vvitals01","e":12,"x":40,"p":{p}}}"#
        )
    };
    for (path, p) in [
        ("/pricing", "[3120.6,248,90.4]"),
        ("/", "[0,0,0]"),
        ("/docs", "[1800,null,0]"),
        ("/blog", "\"fast\""),
    ] {
        post(&state, &read(path, p), UA).await;
    }
    let today = time::OffsetDateTime::now_utc().date();
    let period = Period {
        from: today,
        to: today,
        tz: "UTC".into(),
    };
    let site = site_id(&state).await;
    let speed = store.speed(&site, &period).unwrap();
    crate::speed::refresh(&state.db, &state.events)
        .await
        .unwrap();
    let card = crate::speed::stored(&state.db, &site).await.unwrap();
    assert_eq!(card, speed, "the stored card holds the same loads");
    let rows: Vec<(&str, Option<f64>, Option<f64>)> = speed
        .rows
        .iter()
        .map(|r| (r.path.as_str(), r.lcp, r.cls))
        .collect();
    assert_eq!(
        rows,
        [("/pricing", Some(3120.0), Some(90.0))],
        "no LCP, a null or a malformed value stores no vitals"
    );
    assert_eq!(store.reading(&site, &period).unwrap().len(), 3);
}

#[tokio::test]
async fn browser_errors_are_stored_scrubbed_capped_and_expire() {
    let (_dir, state, store) = setup().await;
    let site = site_id(&state).await;
    let err = |m: &str| {
        format!(
            r#"{{"n":"error","u":"https://example.com/app?id=7","s":"example.com","v":"verrors01","g":"{m}","f":"https://example.com/app.js?v=3","x":12}}"#
        )
    };
    let one = err("Failed https://api.x.com/a?token=s3cret for ann@x.com");
    assert_eq!(post(&state, &one, UA).await, StatusCode::ACCEPTED);
    let batch: Vec<String> = (0..8).map(|i| err(&format!("boom {i}"))).collect();
    post(&state, &format!("[{}]", batch.join(",")), UA).await;
    post(&state, &err(" "), UA).await;
    let rows = || -> Vec<(String, String, String, String, u32)> {
        let conn = store.conn_for_test();
        let mut stmt = conn
            .prepare(
                "SELECT visitor_id, path, message, source, line FROM js_errors ORDER BY message",
            )
            .unwrap();
        stmt.query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    };
    let stored = rows();
    assert_eq!(
        stored.len(),
        6,
        "one request stores at most 5 errors, a blank one none"
    );
    assert_eq!(
        stored[0],
        (
            "verrors01".into(),
            "/app".into(),
            "Failed https://api.x.com/a for [email]".into(),
            "https://example.com/app.js".into(),
            12
        )
    );
    assert_eq!(
        store.count_events(&site).unwrap(),
        0,
        "errors are not visits"
    );
    store
        .conn_for_test()
        .execute_batch(
            "UPDATE js_errors SET ts = now() - INTERVAL 31 DAY WHERE message LIKE 'boom%'",
        )
        .unwrap();
    post(&state, &err("later"), UA).await;
    assert_eq!(rows().len(), 2, "errors older than 30 days are dropped");
    store.purge_site(&site).unwrap();
    assert!(rows().is_empty());
}

#[tokio::test]
async fn identify_keeps_only_a_hash_of_the_email() {
    let (_dir, state, _store) = setup().await;
    let mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36";
    let body = r#"{"n":"identify","u":"https://example.com/signup","s":"example.com","v":"vsignup01","m":" Ann@Example.com"}"#;
    assert_eq!(post(&state, body, mac).await, StatusCode::ACCEPTED);
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT visitor_id, email_hash FROM visitor_emails")
            .fetch_all(&state.db)
            .await
            .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "vsignup01");
    assert!(rows[0].1.len() == 64 && !rows[0].1.contains("ann"));
    let other = r#"{"n":"identify","u":"https://example.com/","s":"example.com","v":"vother01","m":"ann@example.com"}"#;
    assert_eq!(post(&state, other, mac).await, StatusCode::ACCEPTED);
    let owner: String = sqlx::query_scalar("SELECT visitor_id FROM visitor_emails")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(
        owner, "vsignup01",
        "a later identify cannot take the email over"
    );
}

#[tokio::test]
async fn oversized_site_names_are_dropped_and_not_cached() {
    let (_dir, state, _store) = setup().await;
    let long = "a".repeat(100_000);
    let body = format!(
        r#"{{"n":"pageview","u":"https://example.com/","s":"{long}","v":"vlong01","w":1440}}"#
    );
    post(&state, &body, UA).await;
    assert!(state.sites.by_domain(&state.db, &long).await.is_none());
    assert_eq!(
        state.sites.len(),
        0,
        "no cache entry for a name that cannot be a domain"
    );
}

#[tokio::test]
async fn automated_browsers_are_kept_out_of_visits() {
    let (_dir, state, store) = setup().await;
    let linux = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";
    let mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36";
    let page = |extra: &str, v: &str| {
        format!(
            r#"{{"n":"pageview","u":"https://example.com/","s":"example.com","v":"{v}"{extra}}}"#
        )
    };
    for (extra, v, ua) in [
        (r#","w":1280,"b":true"#, "vplaywright1", linux),
        (r#","w":0"#, "vnoscreen01", linux),
        (r#","w":800,"d":1"#, "vheadlessmac", mac),
    ] {
        assert_eq!(
            post(&state, &page(extra, v), ua).await,
            StatusCode::ACCEPTED
        );
    }
    assert!(store.dump().is_empty(), "flagged visits are not events");
    let site: String = sqlx::query_scalar("SELECT id FROM sites WHERE domain = 'example.com'")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(store.bots_filtered(&site, 30).unwrap(), 3);
    assert_eq!(
        post(&state, &page(r#","w":1280"#, "vlinuxdesk1"), linux).await,
        StatusCode::ACCEPTED
    );
    assert_eq!(
        post(&state, &page(r#","w":960,"d":1.5"#, "vzoomedmac1"), mac).await,
        StatusCode::ACCEPTED
    );
    assert_eq!(
        store.dump().len(),
        2,
        "a Linux desktop and a zoomed Mac count"
    );
}

#[tokio::test]
async fn time_zone_gives_the_country_when_no_header_does() {
    let (_dir, state, store) = setup().await;
    let hit = |path: &str, zone: &str| {
        format!(
            r#"{{"n":"pageview","u":"https://example.com/{path}","s":"example.com","w":1280,"z":"{zone}"}}"#
        )
    };
    assert_eq!(
        post(&state, &hit("a", "Asia/Calcutta"), UA).await,
        StatusCode::ACCEPTED
    );
    let direct = |body: String| {
        let app = router(state.clone())
            .layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, 9], 5555))));
        let req = Request::post("/api/event")
            .header("user-agent", UA)
            .body(Body::from(body))
            .unwrap();
        async move { app.oneshot(req).await.unwrap().status() }
    };
    for (path, zone) in [
        ("b", "Asia/Calcutta"),
        ("c", "Europe/Copenhagen"),
        ("d", "Mars/Base"),
    ] {
        assert_eq!(direct(hit(path, zone)).await, StatusCode::ACCEPTED);
    }
    let countries: Vec<(String, Option<String>)> =
        store.dump().into_iter().map(|r| (r.0, r.5)).collect();
    assert_eq!(
        countries,
        [
            ("/a".to_string(), Some("DE".to_string())),
            ("/b".to_string(), Some("IN".to_string())),
            ("/c".to_string(), Some("DK".to_string())),
            ("/d".to_string(), None),
        ],
        "the header wins, then the time zone, and an unknown zone gives none"
    );
}

#[tokio::test]
async fn revenuecat_webhook_checks_its_header() {
    let (_dir, state, store) = setup().await;
    let site = site_id(&state).await;
    let (key, key_nonce) = state.vault.encrypt("sk_fixture_key").unwrap();
    let (hook, hook_nonce) = state.vault.encrypt("rc_secret_1234").unwrap();
    sqlx::query(
        "INSERT INTO integrations (id, site_id, provider, key_ciphertext, key_nonce, created_at, webhook_ciphertext, webhook_nonce)
             VALUES ('rc', ?, 'revenuecat', ?, ?, 1, ?, ?)",
    )
    .bind(&site)
    .bind(key)
    .bind(key_nonce)
    .bind(hook)
    .bind(hook_nonce)
    .execute(&state.db)
    .await
    .unwrap();
    let body = include_str!("../providers/fixtures/revenuecat_webhook.json");
    let send = |auth: &'static str| {
        let app = router(state.clone())
            .layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, 9], 5555))));
        let req = Request::post(format!("/api/webhooks/revenuecat/{site}"))
            .header("authorization", auth)
            .body(Body::from(body))
            .unwrap();
        async move { app.oneshot(req).await.unwrap().status() }
    };
    assert_eq!(send("rc_secret_9999").await, StatusCode::UNAUTHORIZED);
    assert_eq!(send("rc_secret_1234").await, StatusCode::NO_CONTENT);
    let period = Period {
        from: time::macros::date!(2026 - 08 - 01),
        to: time::macros::date!(2026 - 08 - 31),
        tz: "UTC".into(),
    };
    let rows: Vec<(String, Option<String>)> = store
        .payment_list(&site, &period, PaymentFilter::All, 10, 0)
        .unwrap()
        .rows
        .into_iter()
        .map(|p| (p.provider_payment_id, p.visitor_id))
        .collect();
    assert_eq!(
        rows,
        [("170000123456789".to_string(), Some("vid_rc".to_string()))]
    );
}

#[tokio::test]
async fn lemonsqueezy_webhook_attaches_the_visitor() {
    let (_dir, state, store) = setup().await;
    let site = site_id(&state).await;
    let secret = "whsec_fixture_1234";
    let (key, key_nonce) = state.vault.encrypt("ls_fixture_key").unwrap();
    let (hook, hook_nonce) = state.vault.encrypt(secret).unwrap();
    sqlx::query(
        "INSERT INTO integrations (id, site_id, provider, key_ciphertext, key_nonce, created_at, webhook_ciphertext, webhook_nonce)
             VALUES ('ls', ?, 'lemonsqueezy', ?, ?, 1, ?, ?)",
    )
    .bind(&site)
    .bind(key)
    .bind(key_nonce)
    .bind(hook)
    .bind(hook_nonce)
    .execute(&state.db)
    .await
    .unwrap();
    let body = include_str!("../providers/fixtures/lemonsqueezy_webhook_order.json");
    let send = |site: String, signature: String| {
        let app = router(state.clone())
            .layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, 9], 5555))));
        let req = Request::post(format!("/api/webhooks/lemonsqueezy/{site}"))
            .header("x-signature", signature)
            .body(Body::from(body))
            .unwrap();
        async move { app.oneshot(req).await.unwrap().status() }
    };
    let signed = crate::providers::lemonsqueezy::signature(secret, body.as_bytes());
    assert_eq!(
        send(site.clone(), "0".repeat(64)).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send("other".into(), signed.clone()).await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(send(site.clone(), signed).await, StatusCode::NO_CONTENT);

    let period = Period {
        from: time::macros::date!(2026 - 10 - 01),
        to: time::macros::date!(2026 - 10 - 31),
        tz: "UTC".into(),
    };
    let visitor = || {
        store
            .payment_list(&site, &period, PaymentFilter::All, 10, 0)
            .unwrap()
            .rows
            .into_iter()
            .map(|p| (p.provider_payment_id, p.visitor_id))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        visitor(),
        [("order_104".to_string(), Some("v_8c1f2e".to_string()))]
    );
    let body: serde_json::Value = serde_json::from_str(body).unwrap();
    let without_custom_data = serde_json::json!({ "meta": {}, "data": body["data"] });
    let polled =
        crate::providers::lemonsqueezy::webhook_payment(without_custom_data.to_string().as_bytes())
            .unwrap()
            .unwrap();
    assert_eq!(polled.visitor_id, None);
    store
        .upsert_payments(&[Payment {
            site_id: site.clone(),
            provider: "lemonsqueezy".into(),
            provider_payment_id: polled.provider_payment_id,
            ts: polled.ts,
            amount: polled.amount,
            currency: polled.currency,
            amount_usd: None,
            refunded: polled.refunded,
            status: polled.status,
            visitor_id: polled.visitor_id,
            customer_id: polled.customer_id,
            is_renewal: polled.is_renewal,
            plan: polled.plan,
        }])
        .unwrap();
    assert_eq!(
        visitor(),
        [("order_104".to_string(), Some("v_8c1f2e".to_string()))],
        "a poll without custom data keeps the webhook's visitor"
    );
}

#[tokio::test]
async fn tagged_ai_source_stands_in_for_missing_referrer() {
    let (_dir, state, store) = setup().await;
    let body = r#"{"n":"pageview","u":"https://example.com/?utm_source=chatgpt.com","s":"example.com","w":800}"#;
    assert_eq!(post(&state, body, UA).await, StatusCode::ACCEPTED);
    let rows = store.dump();
    assert_eq!(
        (rows[0].1.as_str(), rows[0].2.as_deref()),
        ("AI", Some("chatgpt.com"))
    );
}

#[tokio::test]
async fn ai_crawlers_count_as_crawler_hits_not_visitors() {
    let (_dir, state, store) = setup().await;
    let body = r#"{"n":"pageview","u":"https://example.com/pricing","s":"example.com","w":800}"#;
    let ua = "Mozilla/5.0 (compatible; ClaudeBot/1.0; +claudebot@anthropic.com)";
    assert_eq!(post(&state, body, ua).await, StatusCode::ACCEPTED);
    assert_eq!(
        post(&state, body, "Googlebot/2.1").await,
        StatusCode::ACCEPTED
    );
    assert!(store.dump().is_empty());
    let hits: Vec<(String, String, i64)> =
        sqlx::query_as("SELECT bot, path, hits FROM crawler_pages")
            .fetch_all(&state.db)
            .await
            .unwrap();
    assert_eq!(hits, [("ClaudeBot".into(), "/pricing".into(), 1)]);
}

#[tokio::test]
async fn records_exits_and_leaves_inside_a_session() {
    let (_dir, state, store) = setup().await;
    let vid = "0b7c2d1e-aaaa-bbbb-cccc-1234567890ab";
    let ev = |n: &str, g: &str| {
        format!(
            r#"{{"n":"{n}","u":"https://example.com/docs","s":"example.com","v":"{vid}","w":1440,"g":"{g}"}}"#
        )
    };
    // Without a live session, exits and leaves are dropped.
    assert_eq!(
        post(&state, &ev("leave", ""), UA).await,
        StatusCode::ACCEPTED
    );
    assert_eq!(
        post(&state, &ev("pageview", ""), UA).await,
        StatusCode::ACCEPTED
    );
    for (n, g) in [
        ("exit", "https://github.com/virling/virling?tab=readme#top"),
        ("exit", "https://www.example.com/pricing"),
        ("exit", "mailto:hi@example.com"),
        ("exit", ""),
        ("leave", ""),
    ] {
        assert_eq!(post(&state, &ev(n, g), UA).await, StatusCode::ACCEPTED);
    }
    let rows = store.dump();
    let kinds: Vec<(&str, Option<&str>)> = rows
        .iter()
        .map(|r| (r.3.as_str(), r.4.as_deref()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("pageview", None),
            ("exit", Some("github.com/virling/virling")),
            ("leave", None)
        ],
        "same-site, non-web and empty exits are dropped: {rows:?}"
    );
}

#[tokio::test]
async fn consent_keeps_the_visit_under_one_id() {
    let (_dir, state, store) = setup().await;
    sqlx::query("UPDATE sites SET cookieless = 1, consent = 1 WHERE domain = 'example.com'")
        .execute(&state.db)
        .await
        .unwrap();
    let page = |path: &str, v: &str| {
        format!(
            r#"{{"n":"pageview","u":"https://example.com{path}","s":"example.com","w":1440{v}}}"#
        )
    };
    let consent = || async {
        let app = router(state.clone())
            .layer(MockConnectInfo(SocketAddr::from(([162, 158, 0, 7], 5555))));
        let req = Request::get("/api/event?consent=example.com")
            .header("user-agent", UA)
            .body(Body::empty())
            .unwrap();
        let res = app.oneshot(req).await.unwrap();
        assert_eq!(
            res.headers()["content-type"],
            "text/javascript; charset=utf-8"
        );
        body_text(res).await
    };
    assert_eq!(post(&state, &page("/", ""), UA).await, StatusCode::ACCEPTED);
    let js = consent().await;
    let id = js.split('"').nth(1).unwrap().to_string();
    assert!(id.starts_with("c-") && js.contains("virling_vid="), "{js}");
    let v = format!(r#","v":"{id}""#);
    assert_eq!(
        post(&state, &page("/pricing", &v), UA).await,
        StatusCode::ACCEPTED
    );
    let rows: Vec<(String, String)> = {
        let conn = store.conn_for_test();
        let mut stmt = conn
            .prepare("SELECT visitor_id, session_id FROM events ORDER BY ts")
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0], rows[1], "same visitor and visit across consent");
    assert_eq!(rows[0].0, id);

    sqlx::query("UPDATE sites SET consent = 0 WHERE domain = 'example.com'")
        .execute(&state.db)
        .await
        .unwrap();
    state.sites.invalidate("example.com");
    assert_eq!(consent().await, "", "plain cookieless sets nothing");
}

#[tokio::test]
async fn ingests_and_classifies_events() {
    let (_dir, state, store) = setup().await;
    let vid = "0b7c2d1e-aaaa-bbbb-cccc-1234567890ab";
    let batch = format!(
        r#"[
            {{"n":"pageview","u":"https://www.example.com/pricing?utm_source=newsletter&utm_medium=email","r":"https://mail.google.com/","s":"example.com","v":"{vid}","w":1440}},
            {{"n":"pageview","u":"https://example.com/","r":"https://news.ycombinator.com/item?id=1","s":"example.com","v":"{vid}","w":390}},
            {{"n":"goal","u":"https://example.com/signup","r":"https://example.com/","s":"example.com","v":"{vid}","w":390,"g":"signup"}},
            {{"n":"pageview","u":"https://evil.io/","s":"example.com","w":390}},
            {{"n":"pageview","u":"https://other.com/","s":"other.com","w":390}},
            {{"n":"goal","u":"https://example.com/","s":"example.com","w":390}}
        ]"#
    );
    assert_eq!(post(&state, &batch, UA).await, StatusCode::ACCEPTED);
    assert_eq!(post(&state, r#"{"n":"pageview","u":"https://example.com/docs","r":"https://chatgpt.com/","s":"example.com","w":800}"#, UA).await, StatusCode::ACCEPTED);
    assert_eq!(
        post(
            &state,
            r#"{"n":"pageview","u":"https://example.com/","s":"example.com"}"#,
            "Googlebot/2.1"
        )
        .await,
        StatusCode::ACCEPTED
    );
    assert_eq!(post(&state, "nope", UA).await, StatusCode::BAD_REQUEST);

    let rows = store.dump();
    assert_eq!(
        rows.len(),
        4,
        "foreign host, unknown site, nameless goal and bot are dropped: {rows:?}"
    );
    let by_path = |p: &str| rows.iter().find(|r| r.0 == p).unwrap().clone();

    let pricing = by_path("/pricing");
    assert_eq!(
        (pricing.1.as_str(), pricing.5.as_deref(), pricing.6.as_str()),
        ("Email", Some("DE"), "Desktop")
    );
    let home = by_path("/");
    assert_eq!(
        (home.1.as_str(), home.2.as_deref(), home.6.as_str()),
        ("Communities", Some("news.ycombinator.com"), "Mobile")
    );
    let goal = by_path("/signup");
    assert_eq!(
        (
            goal.1.as_str(),
            goal.2.as_deref(),
            goal.3.as_str(),
            goal.4.as_deref()
        ),
        ("Direct", None, "goal", Some("signup"))
    );
    let docs = by_path("/docs");
    assert_eq!((docs.1.as_str(), docs.6.as_str()), ("AI", "Tablet"));
    assert!(
        docs.7.starts_with("c-"),
        "no visitor ID falls back to a cookieless hash"
    );
    let site_id: String = sqlx::query_scalar("SELECT id FROM sites WHERE domain = 'example.com'")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(store.count_events(&site_id).unwrap(), 4);
}
