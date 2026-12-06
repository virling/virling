use super::*;

#[tokio::test]
async fn dashboard_and_payments_render() {
    let (_dir, state, store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    seed(&store, &site);
    crate::sync::rebuild_attribution(&state, Some(&site)).await;

    assert_eq!(
        call(&state, get("/app", Some(&cookie))).await.headers()["location"]
            .to_str()
            .unwrap(),
        "/app/example.com".to_string()
    );
    for query in [
        "",
        "?range=7d&channels=source&location=city",
        "?range=12m&channels=campaign&pages=before",
        "?channels=nope",
        "?from=2020-01-01&to=2099-01-01&chart=channel",
    ] {
        let res = call(
            &state,
            get(&format!("/app/example.com{query}"), Some(&cookie)),
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK, "{query}");
        let body = body_text(res).await;
        assert!(
            body.contains("$98") && body.contains(r#"class="chart rev"#),
            "{query}"
        );
    }
    for query in [
        "?view=goals",
        "?view=goals&gtab=goals",
        "?view=visitors&vtab=recent",
        "?view=payments",
        "?view=retention&ret=refunds",
        "?range=today&channel=Communities",
        "?country=DE&chart=total",
    ] {
        let res = call(
            &state,
            get(&format!("/app/example.com{query}"), Some(&cookie)),
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK, "{query}");
    }
    let body = body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await;
    assert!(body.contains("aria-label=\"Weekly email\"") && !body.contains("Client report"));
    let res = call(
        &state,
        form(
            "/app/example.com/account/plan",
            "account_type=agency".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(
        res.headers()["location"],
        "/app/example.com/account?saved=plan#plan"
    );
    let body = body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await;
    assert!(
        body.contains("aria-label=\"Client report\"")
            && !body.contains("aria-label=\"Weekly email\"")
    );
    assert!(
        body.contains("<span>Agency</span>"),
        "the menu shows the plan"
    );
    assert!(
        body.contains(r#"aria-current="true"><span>Last 7 days</span>"#),
        "the default range"
    );
    assert!(body.contains("<b>1 of 2</b> payments matched"));
    assert!(body.contains("1 payment from Stripe had no visitor ID"));
    assert!(body.contains("client_reference_id: req.cookies.virling_vid"));
    assert!(body.contains(r#"href="/app/example.com/setup/payments">Connect</a>"#));
    assert!(body.contains(r#"action="/app/example.com/setup/dismiss""#));
    let res = call(
        &state,
        form(
            "/app/example.com/setup/dismiss",
            String::new(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.headers()["location"], "/app/example.com");
    let hidden = body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await;
    assert!(!hidden.contains("Finish setting up"), "dismissed for good");
    let week = body_text(call(&state, get("/app/example.com?range=7d", Some(&cookie))).await).await;
    assert!(
        week.contains(r#"aria-current="true"><span>Last 7 days</span>"#),
        "label follows the range"
    );
    assert!(body.contains(r#"aria-label="Hacker News""#), "source logo");
    assert!(body.contains(r#"src="/assets/flags/de.svg""#) && body.contains("Germany"));
    assert!(body.contains(r#"href="/app/example.com?range=today""#));
    assert!(body.contains(r#"href="/app/example.com/payments""#));
    assert!(body.contains(r#"href="/app/example.com?range=30d""#));
    assert!(!body.contains("/app/sites/"));
    let social = body_text(
        call(
            &state,
            get("/app/example.com?channel=Communities", Some(&cookie)),
        )
        .await,
    )
    .await;
    assert!(
        social.contains("Channel <b>Communities</b>")
            && social.contains("Communities brought 1 visitor")
    );
    assert!(social.contains(r#"<a class="clear" href="/app/example.com">Clear all</a>"#));
    assert!(
        social.contains(r#"class="opt on" href="/app/example.com?channel=Communities""#),
        "the popup marks the chosen value"
    );
    assert!(body.contains(r#"data-fpane="fp-country""#) && body.contains("Search countries"));
    assert!(body.contains(r#"href="/app/example.com?channel=AI">AI visitors</a>"#));
    let goals =
        body_text(call(&state, get("/app/example.com?view=goals", Some(&cookie))).await).await;
    assert!(goals.contains("Visited the site") && goals.contains("Edit funnel steps"));
    let res = call(&state, get("/app/example.com/payments", Some(&cookie))).await;
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_text(res).await;
    assert!(body.contains("Someblog") || body.contains("someblog.dev"));
    assert!(body.contains("Unattributed"));
    assert!(body.contains("Net revenue") && body.contains("1 of 2 matched to a visit"));
    assert!(body.contains(r#"data-total="2""#), "drawer can count rows");
    let payer = crate::alias::Names::load(&state.db, &site, vec!["v:v1".into()])
        .await
        .unwrap()
        .get("v:v1")
        .name;
    assert!(body.contains(&payer) && body.contains(r#"class="heat""#));
    assert!(body.contains("Customer"));
    assert!(
        body.contains(r#"<span class="dim">Goal</span>Payment<svg"#),
        "the goal label has no count"
    );
    let q = payer.split(' ').next().unwrap().to_lowercase();
    let found = body_text(
        call(
            &state,
            get(&format!("/app/example.com/payments?q={q}"), Some(&cookie)),
        )
        .await,
    )
    .await;
    assert!(found.contains(&payer) && found.contains("Showing 1 to 1 of 1"));
    store
        .insert_events(&[Event {
            site_id: site.clone(),
            ts: time::OffsetDateTime::now_utc() - time::Duration::days(3),
            visitor_id: "v1".into(),
            session_id: "last".into(),
            kind: "goal".into(),
            name: Some("trial start".into()),
            path: "/signup".into(),
            referrer_host: None,
            utm_source: None,
            utm_medium: None,
            utm_campaign: None,
            utm_content: None,
            utm_term: None,
            channel: "Direct".into(),
            country: Some("DE".into()),
            device: "Desktop".into(),
            browser: "Firefox".into(),
            os: "macOS".into(),
            region: None,
            city: None,
            host: None,
            language: None,
            direct: None,
        }])
        .unwrap();
    let goals = body_text(
        call(
            &state,
            get("/app/example.com/payments?goal=trial+start", Some(&cookie)),
        )
        .await,
    )
    .await;
    assert!(goals.contains(r#"<span class="dim">Goal</span>trial start<svg"#));
    assert!(goals.contains(&payer));
    assert!(goals.contains("Someblog") || goals.contains("someblog.dev"));
    let unattributed = body_text(
        call(
            &state,
            get(
                "/app/example.com/payments?filter=unattributed",
                Some(&cookie),
            ),
        )
        .await,
    )
    .await;
    assert!(!unattributed.contains("/payments/stripe/pi_1\""));

    let mut req = get("/app/example.com/payments/stripe/pi_1", Some(&cookie));
    req.headers_mut().insert("x-drawer", "1".parse().unwrap());
    let drawer = body_text(call(&state, req).await).await;
    assert!(!drawer.contains("<html"), "drawer is a fragment");
    assert!(drawer.contains("Hacker News") && drawer.contains("Paid $49.00"));
    assert!(drawer.contains("Germany") && drawer.contains("Firefox on Desktop"));
    assert!(drawer.contains("2 visits") && drawer.contains(">v1</span>"));
    let full = call(
        &state,
        get("/app/example.com/payments/stripe/pi_2", Some(&cookie)),
    )
    .await;
    assert_eq!(full.status(), StatusCode::OK);
    assert!(body_text(full).await.contains("How to pass virling_vid"));
    assert_eq!(
        call(
            &state,
            get("/app/example.com/payments/stripe/nope", Some(&cookie)),
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn dashboard_cards_switch_tabs() {
    let (_dir, state, store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    seed(&store, &site);
    crate::sync::rebuild_attribution(&state, Some(&site)).await;
    let page = |q: &'static str| {
        let (state, cookie) = (state.clone(), cookie.clone());
        async move {
            let res = call(&state, get(&format!("/app/example.com{q}"), Some(&cookie))).await;
            assert_eq!(res.status(), StatusCode::OK, "{q}");
            body_text(res).await
        }
    };
    let home = page("").await;
    for text in [
        "Channel",
        "Referral",
        "First page of the visit",
        "0 online",
        "Expand all",
    ] {
        assert!(home.contains(text), "{text}");
    }
    assert!(home.contains(r#"href="/app/example.com?channels=source#channels""#));
    assert!(home.contains(r#"href="/app/example.com?pages=before#pages""#));
    assert!(
        home.contains(r#"href="/app/example.com?channel=Referral""#),
        "rows filter"
    );
    assert!(
        home.contains(r#"href="/app/example.com?source=someblog.dev""#),
        "kids filter"
    );
    let pays = page("?view=payments").await;
    assert!(pays.contains("The outlined step is the visit that gets the credit."));
    assert!(pays.contains(r#"class="d3-chip on""#), "credited visit");
    assert!(pays.contains(">/last</span>"), "last page before paying");
    let payer = crate::alias::Names::load(&state.db, &site, vec!["v:v1".into()])
        .await
        .unwrap()
        .get("v:v1")
        .name;
    assert!(pays.contains(&payer) && pays.contains("Germany"));
    let tabs = page("?channels=source&location=city&pages=before").await;
    assert!(tabs.contains("someblog.dev"));
    assert!(tabs.contains("Last page before checkout"));
    assert!(tabs.contains(r#"href="/app/example.com?channels=source&#38;location=city#pages""#));
}

#[tokio::test]
async fn short_links_redirect_with_tags_and_count_clicks() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let bad = form(
        "/app/example.com/links",
        "place=x&destination=https%3A%2F%2Fevil.com%2F".into(),
        Some(&cookie),
    );
    let res = call(&state, bad).await;
    assert!(
        res.headers()["location"]
            .to_str()
            .unwrap()
            .ends_with("?channels=campaign&link_error=destination#channels")
    );
    let ok = form(
        "/app/example.com/links",
        "place=x&destination=%2Fpricing&name=Day+3+post".into(),
        Some(&cookie),
    );
    let res = call(&state, ok).await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let ready = res.headers()["location"].to_str().unwrap().to_string();
    let slug: String = sqlx::query_scalar("SELECT slug FROM short_links")
        .fetch_one(&state.db)
        .await
        .unwrap();

    let click = Request::get(format!("/l/{slug}"))
        .header("user-agent", UA)
        .body(Body::empty())
        .unwrap();
    let res = call(&state, click).await;
    assert_eq!(res.status(), StatusCode::FOUND);
    assert_eq!(
        res.headers()["location"],
        format!(
            "https://example.com/pricing?utm_source=x.com&utm_medium=social&utm_campaign={slug}"
        )
        .as_str()
    );
    let bot = Request::get(format!("/l/{slug}"))
        .header("user-agent", "Googlebot/2.1")
        .body(Body::empty())
        .unwrap();
    assert_eq!(call(&state, bot).await.status(), StatusCode::FOUND);
    let clicks: i64 = sqlx::query_scalar("SELECT clicks FROM short_links")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(clicks, 1, "bots are not counted");
    assert_eq!(
        call(&state, get("/l/missing", None)).await.status(),
        StatusCode::NOT_FOUND
    );

    let body = body_text(call(&state, get(&ready, Some(&cookie))).await).await;
    assert!(body.contains("Link ready:") && body.contains(&format!("/l/{slug}")));
    assert!(body.contains("New tracked link"));
    let other = sign_in(&state, "other%40example.com").await;
    let id: String = sqlx::query_scalar("SELECT id FROM short_links")
        .fetch_one(&state.db)
        .await
        .unwrap();
    call(
        &state,
        form(
            "/app/example.com/links/delete",
            format!("id={id}"),
            Some(&other),
        ),
    )
    .await;
    call(
        &state,
        form(
            "/app/example.com/links/delete",
            format!("id={id}"),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(
        call(&state, get(&format!("/l/{slug}"), None))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn viewed_pricing_appears_after_any_pricing_page() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let goals = |tab: &'static str| {
        let (state, cookie) = (state.clone(), cookie.clone());
        async move {
            let uri = format!("/app/example.com?view=goals{tab}");
            body_text(call(&state, get(&uri, Some(&cookie))).await).await
        }
    };
    let hit = |path: &str| {
        format!(
            r#"{{"n":"pageview","u":"https://example.com{path}","s":"example.com","v":"0b7c2d1e-aaaa-bbbb-cccc-1234567890ab","w":1280}}"#
        )
    };
    assert_eq!(post(&state, &hit("/"), UA).await, StatusCode::ACCEPTED);
    assert!(!goals("&gtab=goals").await.contains("<b>Viewed pricing</b>"));
    assert_eq!(
        post(&state, &hit("/pricing/team"), UA).await,
        StatusCode::ACCEPTED
    );
    let list = goals("&gtab=goals").await;
    assert!(
        list.contains("Any page under /pricing, automatic"),
        "in the goals list"
    );
    assert!(list.contains("Viewed pricing (any page under /pricing) and Paid are tracked"));
    let funnel = goals("").await;
    assert!(
        funnel.contains("Any page under /pricing<"),
        "in the default funnel"
    );
    assert_eq!(
        post(&state, &hit("/pricing"), UA).await,
        StatusCode::ACCEPTED
    );
    let funnel = goals("").await;
    assert!(
        funnel.contains(
            r#"data-value="page:/pricing*" aria-selected="false">Viewed pricing</button>"#
        )
    );
    assert!(
        funnel.contains(
            r#"data-value="page:/pricing" aria-selected="false">Viewed /pricing</button>"#
        )
    );
}

/// `html` without what today or other tests change: preset hints and logo gradient numbers.
fn steady(html: &str) -> String {
    let mut hinted = String::new();
    let mut rest = html;
    while let Some(i) = rest.find(r#"<span class="hint">"#) {
        hinted.push_str(&rest[..i]);
        rest = &rest[i..];
        rest = &rest[rest.find("</span>").unwrap()..];
    }
    hinted.push_str(rest);
    let mut kept = String::new();
    let mut rest = hinted.as_str();
    while let Some(i) = rest.find(['#', '"']) {
        kept.push_str(&rest[..=i]);
        rest = &rest[i + 1..];
        let name = rest
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(rest.len());
        if rest[name..].starts_with('_') {
            kept.push_str(rest[..name].trim_end_matches(|c: char| c.is_ascii_digit()));
            rest = &rest[name..];
        }
    }
    kept.push_str(rest);
    kept
}

/// The dashboard HTML for fixed dates, with what follows today blanked out.
async fn overview_hashes() -> Vec<u64> {
    let (_dir, state, store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    let now = time::macros::datetime!(2025-06-30 12:00 UTC);
    let (mut events, payments, subscriptions) = crate::demo::seed(&site, now);
    // Other tests fetch favicons for the demo's hosts; hosts no test fetches keep their letter tiles.
    for e in &mut events {
        if let Some(h) = e
            .referrer_host
            .as_mut()
            .filter(|h| crate::icons::brand_slug(h).is_none())
        {
            *h = format!("{}.invalid", h.replace('.', "-"));
        }
    }
    store.insert_events(&events).unwrap();
    store.upsert_payments(&payments).unwrap();
    store
        .insert_reads(&crate::demo::reads(&events, &payments))
        .unwrap();
    store
        .replace_subscriptions(&site, "stripe", &subscriptions)
        .unwrap();
    crate::demo::seed_answers(&state.db, &site, now, &state.vault)
        .await
        .unwrap();
    crate::spend::save(&state.db, &site, "Paid 300\nFees 2.9% + 0.30")
        .await
        .unwrap();
    let set = |sql: &'static str| {
        let (db, site) = (state.db.clone(), site.clone());
        async move { sqlx::query(sql).bind(site).execute(&db).await.unwrap() }
    };
    set("INSERT INTO funnels (id, site_id, name, steps, created_at) VALUES ('funnel0', ?, 'Trial path', 'page:/pricing\ngoal:signup\ngoal:trial', 1)").await;
    set("INSERT INTO launches (site_id, name, channel, day, created_at) VALUES (?, 'New pricing page', '', '2025-06-10', 1)").await;
    crate::sync::rebuild_attribution(&state, Some(&site)).await;
    let account: String = sqlx::query_scalar("SELECT id FROM accounts")
        .fetch_one(&state.db)
        .await
        .unwrap();
    let empty = crate::sites::create_site(&state.db, &account, "empty.com", "UTC")
        .await
        .unwrap();
    let today = time::OffsetDateTime::now_utc().date().to_string();
    let fnv = |s: &str| {
        s.bytes().fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ b as u64).wrapping_mul(0x100000001b3)
        })
    };
    let june = "from=2025-06-01&to=2025-06-30";
    let mut out = Vec::new();
    let mut render = async |uri: String, cookie: Option<&str>| {
        let res = call(&state, get(&uri, cookie)).await;
        assert_eq!(res.status(), StatusCode::OK, "{uri}");
        let html = body_text(res)
            .await
            .replace(crate::assets::asset_v(), "")
            .replace(&today, "")
            .replace(&site, "")
            .replace(&empty, "");
        if let Ok(d) = std::env::var("DUMP") {
            std::fs::write(format!("{d}/{}.html", out.len()), steady(&html)).unwrap();
        }
        out.push(fnv(&steady(&html)));
    };
    for q in [
        june.to_string(),
        format!("{june}&compare=off&chart=channel&metric=revenue"),
        "from=2025-06-15&to=2025-06-15".into(),
        "from=2025-01-06&to=2025-06-29&chart=total&metric=conversion".into(),
        format!("{june}&cfrom=2025-04-01&cto=2025-04-30"),
        format!("{june}&channel=AI"),
        format!("{june}&country=!US&device=Mobile"),
        format!("{june}&spent_over=0&page=/pricing"),
        format!("{june}&source=google.com&visit=returning"),
        format!("{june}&channels=source&location=city&pages=before&ai=answers"),
        format!("{june}&goals=list&rd=buyers&ap=pages"),
        format!("{june}&view=goals"),
        format!("{june}&view=goals&gtab=goals"),
        format!("{june}&view=payments"),
        format!("{june}&view=retention&ret=refunds"),
    ] {
        render(format!("/app/example.com?{q}"), Some(&cookie)).await;
    }
    render(format!("/app/empty.com?{june}"), Some(&cookie)).await;
    sqlx::query("UPDATE sites SET cookieless = 1, track_revenue = 0")
        .execute(&state.db)
        .await
        .unwrap();
    render(format!("/app/empty.com?{june}"), Some(&cookie)).await;
    render(format!("/app/example.com?{june}"), Some(&cookie)).await;
    set("UPDATE sites SET public_dashboard = 1 WHERE id = ?").await;
    render(format!("/share/example.com?{june}"), None).await;
    set("UPDATE sites SET public_hide_revenue = 1 WHERE id = ?").await;
    render(format!("/share/example.com?{june}"), None).await;
    out
}

#[tokio::test]
async fn overview_renders_as_before() {
    assert_eq!(
        overview_hashes().await,
        [
            1428930069282718963,
            9406821570631892156,
            16409291991229603570,
            12403601125502933371,
            13368073470027883868,
            4760010896944495783,
            15654407036676273889,
            12874292682413613919,
            13848475863243235029,
            2619580904323777960,
            2703855901377262062,
            4192157987644131082,
            14127618654086579291,
            12911716475121809668,
            6640199890013041285,
            7888508880364009055,
            11512710248355693155,
            773065426828687497,
            2931081150842512488,
            9019859497810404306,
        ]
    );
}
