use super::*;

#[tokio::test]
async fn before_paying_has_its_own_empty_message() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let body = body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await;
    assert!(body.contains(
        "<b>No payments matched to visits yet</b><span>Pages people view before paying will show here.</span>"
    ));
    assert!(
        body.contains("You will see which pages people land on"),
        "Landing page keeps its message"
    );
}

#[tokio::test]
async fn the_dashboard_compares_any_two_ranges() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let today = time::OffsetDateTime::now_utc().date();
    let (a, b) = (
        today - time::Duration::days(40),
        today - time::Duration::days(34),
    );
    let url = format!("/app/example.com?cfrom={a}&cto={b}");
    let body = body_text(call(&state, get(&url, Some(&cookie))).await).await;
    let label = crate::dashboard::daterange::span(a, b);
    assert!(body.contains(&format!("<span class=\"dim\">vs {label}</span>")));
    assert!(body.contains(&format!("compare={a}..{b}")) && body.contains("name=\"cfrom\""));
}

#[tokio::test]
async fn live_counts_open_tabs_and_wakes_the_dashboard() {
    let (dir, state, _store) = setup().await;
    let cached = crate::cache::Cached::new(DuckStore::open(&dir.path().join("c.duckdb")).unwrap());
    let state = AppState {
        events: Arc::new(cached),
        ..state
    };
    let cookie = sign_in(&state, "me%40example.com").await;
    let hit = |n: &str| {
        format!(
            r#"{{"n":"{n}","u":"https://example.com/","s":"example.com","v":"0b7c2d1e-aaaa-bbbb-cccc-1234567890ab","w":1280}}"#
        )
    };
    let version = |since: String| {
        let (state, cookie) = (state.clone(), cookie.clone());
        async move {
            let uri = format!("/app/example.com/live?since={since}");
            let body = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
            serde_json::from_str::<serde_json::Value>(&body).unwrap()["v"]
                .as_str()
                .unwrap()
                .to_string()
        }
    };
    let v0 = version(String::new()).await;
    let waiting = tokio::spawn(version(v0.clone()));
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(!waiting.is_finished(), "waits for a change");
    assert_eq!(
        post(&state, &hit("pageview"), UA).await,
        StatusCode::ACCEPTED
    );
    let v1 = tokio::time::timeout(std::time::Duration::from_secs(2), waiting)
        .await
        .expect("a pageview wakes the poll")
        .unwrap();
    assert_ne!(v1, v0);
    let pill = || {
        let (state, cookie) = (state.clone(), cookie.clone());
        async move {
            let body = body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await;
            let tile = body.split("Online now").nth(1).unwrap();
            tile.split("</b>").next().unwrap().to_string()
        }
    };
    assert!(pill().await.ends_with(">1"));
    assert_eq!(post(&state, &hit("ping"), UA).await, StatusCode::ACCEPTED);
    assert_eq!(version(String::new()).await, v1, "a ping is not stored");
    assert_eq!(post(&state, &hit("leave"), UA).await, StatusCode::ACCEPTED);
    assert!(pill().await.ends_with(">0"));
    let other = call(&state, get("/app/other.com/live", Some(&cookie))).await;
    assert_eq!(other.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn globe_lists_live_visitors_payments_and_revenue_by_country() {
    let (_dir, state, store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    seed(&store, &site);
    let now = time::OffsetDateTime::now_utc();
    store
        .insert_events(&[Event {
            site_id: site.clone(),
            ts: now,
            visitor_id: "live1".into(),
            session_id: "live-s".into(),
            kind: "pageview".into(),
            name: None,
            path: "/pricing".into(),
            referrer_host: Some("news.ycombinator.com".into()),
            utm_source: None,
            utm_medium: None,
            utm_campaign: None,
            utm_content: None,
            utm_term: None,
            channel: "Communities".into(),
            country: Some("FR".into()),
            device: "Mobile".into(),
            browser: "Safari".into(),
            os: "iOS".into(),
            region: None,
            city: None,
            host: None,
            language: None,
            direct: None,
        }])
        .unwrap();
    crate::sync::rebuild_attribution(&state, Some(&site)).await;
    state.presence.seen(&site, "live1");
    let data = async |uri: &str| -> serde_json::Value {
        let res = call(&state, get(uri, Some(&cookie))).await;
        assert_eq!(res.status(), StatusCode::OK);
        serde_json::from_str(&body_text(res).await).unwrap()
    };
    let g = data("/app/example.com/globe/data").await;
    assert_eq!(g["online"], 1);
    let live = &g["visitors"][0];
    assert_eq!(g["visitors"].as_array().unwrap().len(), 1);
    assert_eq!(
        (live["cc"].as_str(), live["page"].as_str()),
        (Some("FR"), Some("/pricing"))
    );
    assert_eq!(live["place"], "France");
    assert!(
        g["faces"][live["face"].as_u64().unwrap() as usize]
            .as_str()
            .unwrap()
            .starts_with("<svg")
    );
    let pay = &g["payments"][0];
    assert_eq!(
        (pay["amt"].as_str(), pay["cc"].as_str(), pay["vid"].as_str()),
        (Some("$49.00"), Some("DE"), Some("v1"))
    );
    let steps = g["journeys"]["v1"].as_array().unwrap();
    assert_eq!(steps[0][0], "from");
    assert_eq!(steps.last().unwrap()[0], "pay");
    let de = g["countries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["cc"] == "DE")
        .unwrap();
    assert!(de["visitors"].as_u64().unwrap() > 0);
    let page = body_text(call(&state, get("/app/example.com/globe", Some(&cookie))).await).await;
    assert!(page.contains(r#"id="globe-data""#) && page.contains(r#"aria-current="page">"#));
    assert!(page.contains(r#"data-outline="/assets/globe/countries.json""#));
    for uri in ["/app/other.com/globe", "/app/other.com/globe/data"] {
        assert_eq!(
            call(&state, get(uri, Some(&cookie))).await.status(),
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        call(&state, get("/app/example.com/globe/data", None))
            .await
            .status(),
        StatusCode::SEE_OTHER
    );
}

#[tokio::test]
async fn public_badge_shows_top_channels_only_when_shared() {
    let (_dir, state, store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    seed(&store, &site);
    crate::sync::rebuild_attribution(&state, Some(&site)).await;
    let uri = "/share/example.com/badge.svg";
    assert_eq!(
        call(&state, get(uri, None)).await.status(),
        StatusCode::NOT_FOUND
    );
    let set = async |sql: &'static str| {
        sqlx::query(sql).execute(&state.db).await.unwrap();
    };
    set("UPDATE sites SET public_dashboard = 1").await;
    let res = call(&state, get(uri, None)).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["content-type"], "image/svg+xml");
    assert!(
        res.headers()["cache-control"]
            .to_str()
            .unwrap()
            .starts_with("public")
    );
    let svg = body_text(res).await;
    assert!(svg.starts_with("<svg") && svg.contains(">$49<"));
    set("UPDATE sites SET public_hide_revenue = 1").await;
    let svg = body_text(call(&state, get(uri, None)).await).await;
    assert!(svg.contains(">100%<") && !svg.contains('$'));
    let settings = call(&state, get("/app/example.com/settings", Some(&cookie))).await;
    assert!(body_text(settings).await.contains(uri));
    set("UPDATE sites SET sample_data = 1").await;
    assert_eq!(
        call(&state, get(uri, None)).await.status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn globe_outline_is_a_cacheable_static_file_with_valid_shapes() {
    let (_dir, state, _store) = setup().await;
    let res = call(&state, get("/assets/globe/countries.json", None)).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["content-type"], "application/json");
    assert!(
        res.headers()["cache-control"]
            .to_str()
            .unwrap()
            .contains("max-age=604800")
    );
    let o: serde_json::Value = serde_json::from_str(&body_text(res).await).unwrap();
    let pts = o["pts"].as_object().unwrap();
    for (cc, p) in pts {
        let (lon, lat) = (p[0].as_f64().unwrap(), p[1].as_f64().unwrap());
        assert!(lon.abs() <= 180.0 && lat.abs() <= 90.0, "{cc}");
        assert!(crate::flags::lookup(cc).is_some(), "{cc}");
    }
    for shape in o["shapes"].as_array().unwrap() {
        assert!(pts.contains_key(shape[0].as_str().unwrap()));
        for ring in shape[1].as_array().unwrap() {
            let flat: Vec<i64> = ring
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n.as_i64().unwrap())
                .collect();
            assert!(flat.len() >= 6 && flat.len().is_multiple_of(2));
            let (mut x, mut y) = (0, 0);
            for c in flat.chunks(2) {
                x += c[0];
                y += c[1];
                assert!(x.abs() <= 1800 && y.abs() <= 900);
            }
        }
    }
    assert!(pts.len() >= 190, "centroids for the known countries");
    let lib = call(&state, get("/assets/vendor/three-r170.module.min.js", None)).await;
    assert_eq!(lib.status(), StatusCode::OK);
    assert!(
        lib.headers()["cache-control"]
            .to_str()
            .unwrap()
            .contains("immutable")
    );
    let src = body_text(lib).await;
    assert!(src.contains("SPDX-License-Identifier: MIT"));
    let page = call(&state, get("/assets/globe.js", None)).await;
    assert!(body_text(page).await.contains("root.dataset.three"));
}

#[tokio::test]
async fn app_pages_mark_the_parts_the_poll_refreshes() {
    let (_dir, state, store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    seed(&store, &site);
    crate::sync::rebuild_attribution(&state, Some(&site)).await;
    let page = |uri: &'static str| {
        let (state, cookie) = (state.clone(), cookie.clone());
        async move {
            let body = body_text(call(&state, get(uri, Some(&cookie))).await).await;
            let mut ids: Vec<&str> = body
                .split(" id=\"")
                .skip(1)
                .filter_map(|s| s.split('"').next())
                .collect();
            let n = ids.len();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), n, "{uri} repeats an id");
            assert!(body.contains(r#"<body class="app" data-poll="/app/example.com/live">"#));
            body
        }
    };
    let dash = page("/app/example.com").await;
    for part in ["kpis", "revenue", "cards", "usage"] {
        assert!(
            dash.contains(&format!(r#"id="{part}" data-sync"#)),
            "dashboard refreshes {part}"
        );
    }
    let visitors = page("/app/example.com/visitors").await;
    assert!(visitors.contains(r#"id="live-pill" data-sync"#));
    assert!(visitors.contains(r#"id="showing" data-sync"#));
    assert!(visitors.contains(r#"id="vis-rows" data-sync"#));
    for uri in [
        "/app/example.com/visitors?sort=visits",
        "/app/example.com/visitors?page=2",
    ] {
        let body = page(uri).await;
        assert!(
            !body.contains(r#"id="vis-rows""#),
            "{uri} keeps its rows in place"
        );
    }
    let payments = page("/app/example.com/payments").await;
    assert!(payments.contains(r#"id="pay-sum" data-sync"#));
    assert!(payments.contains(r#"id="pay-rows" data-sync"#));
    assert!(
        !page("/app/example.com/payments?page=2")
            .await
            .contains(r#"id="pay-rows""#)
    );
}

#[tokio::test]
async fn empty_dashboard_waits_for_the_first_visit() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    connect_fake(&state, &site, "dodo", "dodo_test_key_1234").await;
    let body = body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await;
    assert!(body.contains("Waiting for your first visitor"));
    assert!(body.contains("Waiting for the first pageview"));
    assert!(body.contains("Dodo Payments, read-only key"));
    assert!(body.contains(r#"data-site=&#34;example.com&#34;"#));
    assert!(body.contains("after the first visit and payment"));
    let payments =
        body_text(call(&state, get("/app/example.com/payments", Some(&cookie))).await).await;
    assert!(
        payments.contains("No payments yet") && payments.contains("Dodo Payments is connected")
    );
}

#[tokio::test]
async fn old_site_urls_redirect_to_the_domain() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    for (old, new) in [
        (
            "dashboard?pages=visitors",
            "/app/example.com?pages=visitors",
        ),
        (
            "payments/stripe/pi_1",
            "/app/example.com/payments/stripe/pi_1",
        ),
        ("settings", "/app/example.com/settings"),
    ] {
        let res = call(
            &state,
            get(&format!("/app/sites/{site}/{old}"), Some(&cookie)),
        )
        .await;
        assert_eq!(res.status(), StatusCode::PERMANENT_REDIRECT, "{old}");
        assert_eq!(res.headers()["location"], new, "{old}");
    }
    let other = sign_in(&state, "other%40example.com").await;
    let res = call(
        &state,
        get(&format!("/app/sites/{site}/dashboard"), Some(&other)),
    )
    .await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn favicon_replaces_the_letter_once_cached() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    let page = || async {
        body_text(call(&state, get("/app/example.com/settings", Some(&cookie))).await).await
    };
    assert!(page().await.contains(r#"<span class="favicon">E</span>"#));
    let failed = "INSERT INTO site_icons (site_id, content_type, body, fetched_at) VALUES (?, NULL, NULL, 5)";
    sqlx::query(failed)
        .bind(&site)
        .execute(&state.db)
        .await
        .unwrap();
    assert!(
        page().await.contains(r#"<span class="favicon">E</span>"#),
        "failed fetch keeps the letter"
    );
    sqlx::query("UPDATE site_icons SET content_type = 'image/svg+xml', body = ? WHERE site_id = ?")
        .bind(b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec())
        .bind(&site)
        .execute(&state.db)
        .await
        .unwrap();
    assert!(
        page()
            .await
            .contains(r#"<img class="favicon" src="/app/example.com/icon?v=5""#)
    );
    let res = call(&state, get("/app/example.com/icon", Some(&cookie))).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["content-type"], "image/svg+xml");
    assert!(
        res.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("sandbox")
    );
    let other = sign_in(&state, "other%40example.com").await;
    let res = call(&state, get("/app/example.com/icon", Some(&other))).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn source_icons_are_served_without_sign_in() {
    let (_dir, state, _store) = setup().await;
    sqlx::query("INSERT INTO source_icons VALUES ('someblog.dev', 'image/png', ?, 5)")
        .bind(b"PNG".to_vec())
        .execute(&state.db)
        .await
        .unwrap();
    let res = call(&state, get("/source-icons/someblog.dev?v=5", None)).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()["content-type"], "image/png");
    assert_eq!(res.headers()["x-content-type-options"], "nosniff");
    assert!(
        res.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("sandbox")
    );
    assert_eq!(body_text(res).await, "PNG");
    for path in ["/source-icons/other.dev", "/source-icons/127.0.0.1"] {
        assert_eq!(
            call(&state, get(path, None)).await.status(),
            StatusCode::NOT_FOUND
        );
    }
}

#[tokio::test]
async fn other_accounts_cannot_open_a_site() {
    let (_dir, state, _store) = setup().await;
    let site = site_id(&state).await;
    let cookie = sign_in(&state, "other%40example.com").await;
    for path in [
        "dashboard",
        "payments",
        "payments/stripe/pi_1",
        "settings",
        "setup/payments",
        "setup/checkout",
        "setup/script",
        "latest-event",
    ] {
        let res = call(
            &state,
            get(&format!("/app/example.com/{path}"), Some(&cookie)),
        )
        .await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND, "{path}");
    }
    let res = call(
        &state,
        form(
            "/app/example.com/settings",
            "model=first_touch&window_days=30".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let res = call(
        &state,
        form(
            "/app/example.com/settings/disconnect",
            "provider=stripe".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let res = call(
        &state,
        form(
            "/app/example.com/setup/dismiss",
            String::new(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let model: String = sqlx::query_scalar("SELECT attribution_model FROM sites WHERE id = ?")
        .bind(&site)
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(model, "last_non_direct");
}
