use super::*;

#[tokio::test]
async fn connect_with_invalid_key_shows_error() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let uri = "/app/example.com/setup/payments".to_string();
    let page = call(&state, get(&uri, Some(&cookie))).await;
    assert_eq!(page.status(), StatusCode::OK);
    let body = body_text(page).await;
    assert!(body.contains("Restricted key"));
    for name in [
        "Stripe",
        "Dodo Payments",
        "Polar",
        "Lemon Squeezy",
        "Creem",
        "RevenueCat",
        "Paddle",
        "WooCommerce",
        "Shopify",
    ] {
        assert!(
            body.contains(&format!(r#"aria-label="{name}""#)),
            "{name} logo"
        );
    }
    assert!(!body.contains(" api key"), "the label reads API key");
    let res = call(
        &state,
        form(
            &uri,
            "provider=stripe&key=sk_live_abc".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_text(res).await;
    assert!(
        body.contains("Use a restricted read-only key"),
        "check_key error is shown"
    );
    assert!(!body.contains("sk_live_abc"), "the key is never sent back");
    assert!(
        body.contains(r#"<p class="field-err" id="key-err" role="alert" data-key-err>"#),
        "the error sits under the field"
    );
    assert!(!body.contains(r#"class="alert""#));
    assert!(
        body.contains(r#"name="store""#),
        "WooCommerce asks for the store"
    );
    for store in ["", "http%3A%2F%2Fshop.example.com", "not+a+url"] {
        let body = body_text(
            call(
                &state,
                form(
                    &uri,
                    format!("provider=woocommerce&key=ck_a%3Acs_b&store={store}"),
                    Some(&cookie),
                ),
            )
            .await,
        )
        .await;
        assert!(body.contains("starting with https://"), "{store}");
    }
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM integrations")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn setup_copy_has_no_issue_references() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    for step in ["script", "revenue", "payments", "checkout"] {
        let uri = format!("/app/example.com/setup/{step}");
        let body = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
        assert!(!body.to_lowercase().contains("issue #"), "{step}");
    }
}

#[tokio::test]
async fn settings_controls_are_switches_and_radio_groups() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = body_text(call(&state, get("/app/example.com/settings", Some(&cookie))).await).await;
    assert_eq!(site.matches(r#"type="checkbox" role="switch""#).count(), 6);
    assert_eq!(site.matches(r#"type="checkbox""#).count(), 6);
    for label in ["model-label", "cookie-label"] {
        assert!(site.contains(&format!(
            r#"<div class="seg" role="radiogroup" aria-labelledby="{label}">"#
        )));
    }
    let account =
        body_text(call(&state, get("/app/example.com/account", Some(&cookie))).await).await;
    assert!(
        account.contains(r#"<div class="seg" role="radiogroup" aria-labelledby="plan-label">"#)
    );
    assert!(!account.contains(r#"<div class="seg">"#) && !site.contains(r#"<div class="seg">"#));
}

#[tokio::test]
async fn account_settings_hold_email_plan_and_keys() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = body_text(call(&state, get("/app/example.com/settings", Some(&cookie))).await).await;
    assert!(site.contains(r#"href="/app/example.com/account">Account settings</a>"#));
    assert!(!site.contains("API keys") && !site.contains("account_type"));
    let page = call(&state, get("/app/example.com/account", Some(&cookie))).await;
    assert_eq!(page.status(), StatusCode::OK);
    let body = body_text(page).await;
    assert!(body.contains(r#"aria-current="page">Account settings</a>"#));
    assert!(body.contains(r#"<span class="mono">me@example.com</span>"#));
    assert!(body.contains(r#"value="personal" checked"#));
    assert!(
        body.contains("<span>Personal</span>"),
        "the menu shows the plan"
    );
    assert!(body.contains("API keys") && body.contains("/account/api-keys"));
    assert!(!body.contains("Self-hosted") && !body.contains("type=\"password\""));
}

#[tokio::test]
async fn every_page_shares_the_date_range() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    for page in ["", "/visitors", "/payments", "/retention"] {
        let uri = format!("/app/example.com{page}?range=30d&compare=off");
        let body = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
        for want in [
            ">Yesterday<",
            ">This month<",
            "Custom range",
            "Compare to previous period",
            r#"aria-checked="false""#,
            "in the last 30 days",
            r#"href="/app/example.com/visitors?range=30d&#38;compare=off""#,
            r#"href="/app/example.com/payments?range=30d&#38;compare=off""#,
            r#"href="/app/example.com?range=30d&#38;compare=off""#,
        ] {
            if page == "/visitors" && want == "in the last 30 days" {
                continue;
            }
            assert!(body.contains(want), "{page}: {want}");
        }
        assert!(!body.contains("Revenue against the previous period"));
    }
    let uri = "/app/example.com/payments?from=2026-01-02&to=2026-01-09";
    let body = body_text(call(&state, get(uri, Some(&cookie))).await).await;
    assert!(body.contains("Jan 2 to 9"), "custom range label");
    assert!(
        body.contains(r#"href="/app/example.com/retention?from=2026-01-02&#38;to=2026-01-09""#)
    );
    assert!(body.contains("visitors Jan 2 to 9") || body.contains("visitor Jan 2 to 9"));
}

#[tokio::test]
async fn one_ai_card_shows_crawlers_and_assistants() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let empty = body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await;
    assert!(empty.contains("<b>No AI activity yet</b>"));
    assert!(!empty.contains("<h2>AI crawlers</h2>") && !empty.contains("<h2>AI assistants</h2>"));
    let site = site_id(&state).await;
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    crate::crawlers::count(&state.db, &site, "PerplexityBot", "/pricing", now)
        .await
        .unwrap();
    let body = body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await;
    assert!(body.contains("<span class=\"num pg\">Pages read</span>"));
    assert!(body.contains("<b>Perplexity</b></span>"));
    assert!(body.contains(">PerplexityBot</span>"));
    assert!(
        !body.contains("<b>Perplexity</b><span>"),
        "bot names show once"
    );
    assert!(!body.contains("<b>No AI activity yet</b>"));
}

#[tokio::test]
async fn hosted_mentions_need_a_paid_plan() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let hosted = AppState {
        config: Arc::new(Config {
            hosted: true,
            ai_keys: crate::answers::ServerKeys([Some("sk-test".into()), None, None, None], None),
            ..(*state.config).clone()
        }),
        ..state.clone()
    };
    let page = |s: AppState| {
        let cookie = cookie.clone();
        async move { body_text(call(&s, get("/app/example.com/settings", Some(&cookie))).await).await }
    };
    let gated = "Mentions are included on paid plans.";
    let run_now = r#"formaction="/app/example.com/settings/ai/run" disabled>Run now"#;
    let own = page(state.clone()).await;
    assert!(!own.contains(gated), "self-hosted is not gated");
    let free = page(hosted.clone()).await;
    assert!(free.contains(gated) && free.contains(run_now));
    let res = call(
        &hosted,
        form(
            "/app/example.com/settings/ai/run",
            String::new(),
            Some(&cookie),
        ),
    )
    .await;
    assert!(
        res.headers()["location"]
            .to_str()
            .unwrap()
            .contains("error=ai-limit")
    );
    sqlx::query("UPDATE accounts SET plan = 'founding'")
        .execute(&state.db)
        .await
        .unwrap();
    let paid = page(hosted).await;
    assert!(!paid.contains(gated) && !paid.contains(run_now));
}

#[tokio::test]
async fn one_pageview_counts_as_one() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let vid = "0b7c2d1e-aaaa-bbbb-cccc-1234567890ab";
    let hit = format!(
        r#"{{"n":"pageview","u":"https://example.com/","s":"example.com","v":"{vid}","w":1280}}"#
    );
    assert_eq!(post(&state, &hit, UA).await, StatusCode::ACCEPTED);
    let uri = format!("/app/example.com/visitors/{vid}");
    let body = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
    assert!(
        body.contains(r#"<span class="k">Pageviews</span><b>1</b>"#),
        "{body}"
    );
}

#[tokio::test]
async fn timezone_defaults_to_the_browser_and_can_change() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let form_page = body_text(call(&state, get("/app/setup", Some(&cookie))).await).await;
    assert!(
        form_page.contains("data-tz-auto"),
        "the browser zone fills in"
    );
    let zone = |domain: &'static str| {
        let db = state.db.clone();
        async move {
            sqlx::query_scalar::<_, String>("SELECT timezone FROM sites WHERE domain = ?")
                .bind(domain)
                .fetch_one(&db)
                .await
                .unwrap()
        }
    };
    for (domain, tz, want) in [
        ("dublin.dev", "Europe%2FDublin", "Europe/Dublin"),
        ("nowhere.dev", "Not%2FA_Zone", "UTC"),
        ("dots.dev", "..%2Fetc", "UTC"),
    ] {
        let body = format!("domain={domain}&timezone={tz}");
        call(&state, form("/app/setup", body, Some(&cookie))).await;
        assert_eq!(zone(domain).await, want, "{domain}");
    }
    let page = body_text(call(&state, get("/app/example.com/settings", Some(&cookie))).await).await;
    assert!(page.contains("re-buckets every chart"));
    assert!(page.contains(r#"name="timezone" value="UTC""#));
    let res = call(
        &state,
        form(
            "/app/example.com/settings/timezone",
            "timezone=Asia%2FKolkata".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(
        res.headers()["location"],
        "/app/example.com/settings?saved=timezone#timezone"
    );
    assert_eq!(zone("example.com").await, "Asia/Kolkata");
    let res = call(
        &state,
        form(
            "/app/example.com/settings/timezone",
            "timezone=Mars%2FOlympus".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let dublin =
        body_text(call(&state, get("/app/dublin.dev/settings", Some(&cookie))).await).await;
    assert!(dublin.contains(r#"data-value="Europe/Dublin" aria-selected="true""#));
}

#[tokio::test]
async fn stepper_links_done_steps_from_saved_data() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let page = |path: &'static str| {
        let (state, cookie) = (state.clone(), cookie.clone());
        async move {
            let uri = format!("/app/example.com/setup/{path}");
            body_text(call(&state, get(&uri, Some(&cookie))).await).await
        }
    };
    let script = page("script").await;
    assert!(script.contains(r#"<a href="/app/example.com/settings"><span>&#10003;</span>Site"#));
    assert!(script.contains(r#"<li class="on" aria-current="step"><span>2</span>Script"#));
    assert!(!script.contains(r#"href="/app/example.com/setup/revenue"><span>"#));
    let site = site_id(&state).await;
    connect_fake(&state, &site, "stripe", "rk_test_abcdefgh1234").await;
    let checkout = page("checkout").await;
    assert!(
        checkout
            .contains(r#"<a href="/app/example.com/setup/revenue"><span>&#10003;</span>Revenue"#),
        "going back keeps the Revenue checkmark"
    );
    assert!(checkout.contains("<span>2</span>Script"), "no pageview yet");
    let payments = page("payments").await;
    assert!(
        payments.contains(r#"<li class="on" aria-current="step"><span>&#10003;</span>Revenue"#)
    );
}

#[tokio::test]
async fn revenue_off_hides_revenue_cards_tabs_and_steps() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let batch = r#"[{"n":"pageview","u":"https://example.com/","s":"example.com","v":"vrevoff1","w":1440}]"#;
    assert_eq!(post(&state, batch, UA).await, StatusCode::ACCEPTED);
    let page = |uri: &'static str| {
        let (state, cookie) = (state.clone(), cookie.clone());
        async move { body_text(call(&state, get(uri, Some(&cookie))).await).await }
    };
    let send = |uri: &'static str, body: &'static str| {
        let (state, cookie) = (state.clone(), cookie.clone());
        async move { call(&state, form(uri, body.into(), Some(&cookie))).await }
    };
    let shown = |dash: &str| {
        [
            r#"<span class="k">Revenue</span>"#,
            ">Paying customers</a>",
            r#"<a href="/app/example.com/payments""#,
        ]
        .map(|s| dash.contains(s))
    };
    assert_eq!(shown(&page("/app/example.com").await), [true; 3]);
    send("/app/example.com/setup/revenue", "track=no").await;
    let dash = page("/app/example.com").await;
    assert_eq!(shown(&dash), [false; 3], "revenue off");
    assert!(dash.contains(r#"<span class="k">Visitors</span>"#));
    let script = page("/app/example.com/setup/script").await;
    assert!(!script.contains("Revenue</li>") && !script.contains("Checkout</li>"));
    send("/app/example.com/settings/revenue", "track_revenue=on").await;
    assert_eq!(shown(&page("/app/example.com").await), [true; 3]);
    assert!(
        page("/app/example.com/setup/script")
            .await
            .contains("Checkout</li>")
    );
}

#[tokio::test]
async fn revenue_choice_hides_and_brings_back_payment_prompts() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let page = |uri: &'static str| {
        let (state, cookie) = (state.clone(), cookie.clone());
        async move { body_text(call(&state, get(uri, Some(&cookie))).await).await }
    };
    let send = |uri: &'static str, body: &'static str| {
        let (state, cookie) = (state.clone(), cookie.clone());
        async move {
            let res = call(&state, form(uri, body.into(), Some(&cookie))).await;
            res.headers()["location"].to_str().unwrap().to_string()
        }
    };
    let connect = r#"href="/app/example.com/setup/payments">Connect</a>"#;
    assert!(
        page("/app/example.com/setup/script")
            .await
            .contains(r#"href="/app/example.com/setup/payments" data-stack-next>Continue</a>"#)
    );
    assert!(page("/app/example.com").await.contains(connect));
    let ask = page("/app/example.com/setup/revenue").await;
    assert!(ask.contains("Track revenue?"));
    assert!(
        ask.contains(r#"value="yes" checked"#),
        "existing sites default to yes"
    );
    assert_eq!(
        send("/app/example.com/setup/revenue", "track=no").await,
        "/app/example.com"
    );
    let dash = page("/app/example.com").await;
    assert!(!dash.contains(connect) && !dash.contains("Payments not connected"));
    assert!(!dash.contains("Link checkout"));
    let settings = page("/app/example.com/settings").await;
    assert!(settings.contains(r#"id="track_revenue" name="track_revenue"><span>"#));
    assert_eq!(
        send("/app/example.com/settings/revenue", "track_revenue=on").await,
        "/app/example.com/setup/payments"
    );
    assert!(page("/app/example.com").await.contains(connect));
    assert_eq!(
        send(
            "/app/example.com/setup/revenue",
            "track=yes&provider=paddle"
        )
        .await,
        "/app/example.com/setup/payments?provider=paddle"
    );
}

#[tokio::test]
async fn add_site_step_asks_track_revenue() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let page = |uri: &'static str| {
        let (state, cookie) = (state.clone(), cookie.clone());
        async move { body_text(call(&state, get(uri, Some(&cookie))).await).await }
    };
    let ask = page("/app/setup").await;
    assert!(ask.contains("Track revenue?"));
    assert!(ask.contains(r#"value="yes" checked"#), "defaults to yes");
    let stored = |domain: &'static str| {
        let db = state.db.clone();
        async move {
            sqlx::query_scalar::<_, bool>("SELECT track_revenue FROM sites WHERE domain = ?")
                .bind(domain)
                .fetch_one(&db)
                .await
                .unwrap()
        }
    };
    for body in [
        "domain=yes.dev&timezone=UTC&track=yes",
        "domain=no.dev&timezone=UTC&track=no",
    ] {
        call(&state, form("/app/setup", body.into(), Some(&cookie))).await;
    }
    assert!(stored("yes.dev").await);
    assert!(!stored("no.dev").await);
    let connect = r#"href="/app/no.dev/setup/payments">Connect</a>"#;
    let dash = page("/app/no.dev").await;
    assert!(!dash.contains(connect) && !dash.contains("Link checkout"));
    let script = page("/app/no.dev/setup/script").await;
    assert!(!script.contains("Revenue</li>") && !script.contains("Checkout</li>"));
    assert!(script.contains(r#"<a class="btn lg" href="/app/no.dev">Continue</a>"#));
    assert!(
        page("/app/yes.dev")
            .await
            .contains(r#"href="/app/yes.dev/setup/payments">Connect</a>"#)
    );
    let script = page("/app/yes.dev/setup/script").await;
    assert!(script.contains("Revenue</li>") && script.contains("Checkout</li>"));
    assert!(!script.contains("Payments</li>"));
}

#[tokio::test]
async fn script_step_shows_the_visit_the_dashboard_shows() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let phone = r#"{"n":"pageview","u":"https://example.com/","s":"example.com","v":"0b7c2d1e-aaaa-bbbb-cccc-1234567890ab","w":390}"#;
    let turned = r#"{"n":"pageview","u":"https://example.com/pricing","s":"example.com","v":"0b7c2d1e-aaaa-bbbb-cccc-1234567890ab","w":1280}"#;
    assert_eq!(post(&state, phone, UA).await, StatusCode::ACCEPTED);
    assert_eq!(post(&state, turned, UA).await, StatusCode::ACCEPTED);
    let got =
        body_text(call(&state, get("/app/example.com/latest-event", Some(&cookie))).await).await;
    assert!(
        got.contains(r#""device":"Mobile""#) && got.contains(r#""path":"/""#),
        "{got}"
    );
    assert!(got.contains(r#""online":1"#), "{got}");
}

#[tokio::test]
async fn nextjs_snippets_cover_both_routers() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let page =
        body_text(call(&state, get("/app/example.com/setup/script", Some(&cookie))).await).await;
    for id in ["p-next", "p-next-pages"] {
        let start = page.find(&format!(r#"<pre id="{id}""#)).unwrap();
        let pre = &page[start..start + page[start..].find("</pre>").unwrap()];
        assert!(pre.contains(r#"strategy="afterInteractive""#), "{id}");
        assert!(
            pre.contains("next/script") && !pre.contains("defer"),
            "{id}"
        );
    }
    assert!(page.contains("// app/layout.tsx") && page.contains("// pages/_app.tsx"));
}

#[test]
fn api_docs_paths_match_the_router() {
    let routes = include_str!("../app/routes.rs");
    let docs = include_str!("../../docs/src/reference/api.md");
    let mut documented = Vec::new();
    for line in docs.lines() {
        let Some(path) = line
            .strip_prefix("## GET ")
            .or_else(|| line.strip_prefix("## POST "))
        else {
            continue;
        };
        assert!(
            path.starts_with('`') && path.ends_with('`'),
            "{line}: braces at the end of a heading are read as attributes"
        );
        let path = path.trim_matches('`');
        assert!(
            routes.contains(&format!("\"{path}\"")),
            "{path} is not routed"
        );
        documented.push(path);
    }
    for routed in routes.split('"').filter(|s| s.starts_with("/api/v1/")) {
        assert!(documented.contains(&routed), "{routed} is not documented");
    }
}

#[test]
fn card_tabs_reserve_the_tallest_panel() {
    let css = include_str!("../../assets/app.css");
    assert!(css.contains(".d3-bc > .d3-panel { grid-area: 2 / 1; }"));
    assert!(css.contains(".d3-bc > .d3-panel[hidden] { display: flex; visibility: hidden; }"));
}
