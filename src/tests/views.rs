use super::*;

#[tokio::test]
async fn saved_funnels_save_rename_and_delete() {
    let (_dir, state, store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    seed(&store, &site);
    let res = call(
        &state,
        form(
            "/app/example.com/funnels",
            "view=goals&range=30d&s1=page%3A%2Fpricing&s2=goal%3Asignup&s3=&fname=Trial+path"
                .into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let (id, steps): (String, String) = sqlx::query_as("SELECT id, steps FROM funnels")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(steps, "page:/pricing\ngoal:signup");
    assert_eq!(
        res.headers()["location"],
        format!("/app/example.com?range=30d&view=goals&funnel={id}#goals").as_str()
    );
    let page = |q: String| {
        let (state, cookie) = (state.clone(), cookie.clone());
        async move {
            body_text(
                call(
                    &state,
                    get(&format!("/app/example.com?view=goals{q}"), Some(&cookie)),
                )
                .await,
            )
            .await
        }
    };
    let body = page(String::new()).await;
    assert!(body.contains(">Suggested</a>") && body.contains(">Trial path</a>"));
    let body = page(format!("&funnel={id}")).await;
    assert!(body.contains(r#"aria-current="true">Trial path</a>"#));
    assert!(body.contains("<b>Signup</b>") && body.contains(r#"value="Trial path""#));
    let body = page(format!("&funnel={id}&s1=goal%3Asignup")).await;
    assert!(!body.contains("<b>Viewed pricing</b>"), "URL steps win");

    let other = sign_in(&state, "other%40example.com").await;
    let rename = format!("view=goals&funnel={id}&s1=page%3A%2Fpricing&fname=Pricing+only");
    call(
        &state,
        form("/app/example.com/funnels", rename.clone(), Some(&other)),
    )
    .await;
    call(
        &state,
        form("/app/example.com/funnels", rename, Some(&cookie)),
    )
    .await;
    let (name, steps): (String, String) = sqlx::query_as("SELECT name, steps FROM funnels")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(
        (name.as_str(), steps.as_str()),
        ("Pricing only", "page:/pricing")
    );

    let res = call(
        &state,
        form(
            "/app/example.com/funnels/delete",
            format!("view=goals&funnel={id}"),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(
        res.headers()["location"],
        "/app/example.com?view=goals#goals"
    );
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM funnels")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn segments_save_apply_and_scope_the_report() {
    let (_dir, state, store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    seed(&store, &site);
    let res = call(
        &state,
        form(
            "/app/example.com/segments",
            "range=30d&country=US&channel=AI&bogus=1&name=AI+in+the+US".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(
        res.headers()["location"],
        "/app/example.com?range=30d&channel=AI&country=US"
    );
    let (id, filters): (String, String) = sqlx::query_as("SELECT id, filters FROM segments")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(filters, "channel=AI\ncountry=US");
    let page = |q: &'static str| {
        let (state, cookie) = (state.clone(), cookie.clone());
        async move { body_text(call(&state, get(q, Some(&cookie))).await).await }
    };
    let body = page("/app/example.com?view=payments").await;
    assert!(body.contains(">AI in the US</a>") && !body.contains("aria-current=\"true\">AI in"));
    let body = page("/app/example.com?country=US&channel=AI").await;
    assert!(body.contains(r#"aria-current="true">AI in the US</a>"#));
    assert!(body.contains("Delete view") && !body.contains("Save as view"));

    let other = sign_in(&state, "other%40example.com").await;
    let pick = format!("segment={id}");
    call(
        &state,
        form(
            "/app/example.com/report/segment",
            pick.clone(),
            Some(&other),
        ),
    )
    .await;
    let body = page("/app/example.com/report").await;
    assert!(
        !body.contains("Segment: AI in the US"),
        "only the owner picks"
    );
    call(
        &state,
        form("/app/example.com/report/segment", pick, Some(&cookie)),
    )
    .await;
    let body = page("/app/example.com/report").await;
    assert!(body.contains("Segment: AI in the US"));
    assert!(body.contains(r#"aria-current="true">AI in the US</button>"#));

    call(
        &state,
        form(
            "/app/example.com/segments/delete",
            format!("segment={id}"),
            Some(&cookie),
        ),
    )
    .await;
    let body = page("/app/example.com/report").await;
    assert!(
        !body.contains("AI in the US"),
        "a deleted segment leaves the report"
    );

    let body = page("/app/example.com").await;
    assert!(body.contains(r#"data-open="nv">New view</button>"#) && body.contains("+ Add rule"));
    call(
        &state,
        form(
            "/app/example.com/segments",
            "team=1&channel=AI&name=Mine".into(),
            Some(&cookie),
        ),
    )
    .await;
    let shared: bool = sqlx::query_scalar("SELECT shared FROM segments WHERE name = 'Mine'")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert!(!shared, "unticked Share with my team keeps it private");
    assert!(page("/app/example.com").await.contains(">Mine</a>"));
    let others = crate::dashboard::segments::list(&state.db, &site, "someone-else")
        .await
        .unwrap();
    assert!(
        others.iter().all(|s| s.name != "Mine"),
        "hidden from the team"
    );
    let res = call(
        &state,
        get(
            "/app/example.com/segments/preview?range=30d&channel=AI",
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let json: serde_json::Value = serde_json::from_str(&body_text(res).await).unwrap();
    assert_eq!(json["when"], "in the last 30 days");
    assert!(
        json["customers"].as_str().unwrap().ends_with("customer")
            || json["customers"].as_str().unwrap().ends_with("customers")
    );
}

#[tokio::test]
async fn visitors_and_timeline_render() {
    let (_dir, state, store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    seed(&store, &site);
    let exit = Event {
        kind: "exit".into(),
        name: Some("github.com/virling/virling".into()),
        path: "/last".into(),
        referrer_host: None,
        utm_source: None,
        utm_medium: None,
        utm_campaign: None,
        utm_content: None,
        utm_term: None,
        channel: "Direct".into(),
        country: None,
        device: "Desktop".into(),
        browser: "Firefox".into(),
        os: "macOS".into(),
        region: None,
        city: None,
        host: None,
        language: None,
        direct: None,
        site_id: site.clone(),
        ts: time::OffsetDateTime::now_utc() - time::Duration::days(3) + time::Duration::minutes(2),
        visitor_id: "v1".into(),
        session_id: "last".into(),
    };
    store.insert_events(&[exit]).unwrap();
    crate::sync::rebuild_attribution(&state, Some(&site)).await;
    let label = crate::alias::Names::load(&state.db, &site, vec!["v:v1".into()])
        .await
        .unwrap()
        .get("v:v1")
        .name;

    let body = body_text(call(&state, get("/app/example.com/visitors", Some(&cookie))).await).await;
    assert!(body.contains(&label) && body.contains(r#"href="/app/example.com/visitors/v1""#));
    assert!(body.contains("github.com/virling/virling") && body.contains("/last"));
    assert!(
        body.contains(r#"aria-label="Hacker News""#),
        "first source logo"
    );
    assert!(body.contains("$49"));
    for query in [
        "?exit=page",
        "?paid=no",
        "?channel=Direct",
        "?source=nope.dev&range=7d",
    ] {
        let res = call(
            &state,
            get(&format!("/app/example.com/visitors{query}"), Some(&cookie)),
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK, "{query}");
        assert!(
            body_text(res).await.contains("No visitors match"),
            "{query}"
        );
    }
    let hn = body_text(
        call(
            &state,
            get(
                "/app/example.com/visitors?source=news.ycombinator.com&exit=link&paid=yes",
                Some(&cookie),
            ),
        )
        .await,
    )
    .await;
    assert!(hn.contains(&label) && hn.contains("Clear filters"));

    let res = call(&state, get("/app/example.com/visitors/v1", Some(&cookie))).await;
    assert_eq!(res.status(), StatusCode::OK);
    let t = body_text(res).await;
    assert!(t.contains("Visit 1") && t.contains("Visit 2"));
    assert!(t.contains("Clicked out to") && t.contains("github.com/virling/virling"));
    assert!(t.contains("Left from") && t.contains("/first"));
    assert!(t.contains("Paid $49.00") && t.contains("/payments/stripe/pi_1"));
    assert!(
        !t.contains(r#"<b class="zero">$0</b>"#),
        "a paying visitor keeps the revenue color"
    );
    assert!(t.contains("2m 00s"), "time on page from the exit click");
    assert_eq!(
        call(
            &state,
            get("/app/example.com/visitors/nobody", Some(&cookie))
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );

    let pays = body_text(call(&state, get("/app/example.com/payments", Some(&cookie))).await).await;
    assert!(pays.contains(&format!(
        r#"<a class="vis-link" href="/app/example.com/visitors/v1" title="Visitor timeline"><b>{label}</b></a>"#
    )));
    let dash = body_text(
        call(
            &state,
            get(
                "/app/example.com?view=visitors&vtab=customers",
                Some(&cookie),
            ),
        )
        .await,
    )
    .await;
    assert!(dash.contains(r#"href="/app/example.com/visitors/v1""#));
    let mut req = get("/app/example.com/payments/stripe/pi_1", Some(&cookie));
    req.headers_mut().insert("x-drawer", "1".parse().unwrap());
    let drawer = body_text(call(&state, req).await).await;
    assert!(drawer.contains(r#"class="j-visitor" href="/app/example.com/visitors/v1""#));
}
