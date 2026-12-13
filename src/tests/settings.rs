use super::*;

#[tokio::test]
async fn team_seats_follow_the_plan() {
    let (_dir, state, _store) = setup().await;
    let owner = sign_in(&state, "me%40example.com").await;
    let invite = |email: &str, confirm: bool| {
        let (state, owner) = (state.clone(), owner.clone());
        let body = format!("email={email}{}", if confirm { "&confirm=1" } else { "" });
        async move {
            let res = call(
                &state,
                form("/app/example.com/account/team", body, Some(&owner)),
            )
            .await;
            res.headers()["location"].to_str().unwrap().to_string()
        }
    };
    let page = |cookie: String| {
        let state = state.clone();
        async move {
            body_text(call(&state, get("/app/example.com/account", Some(&cookie))).await).await
        }
    };
    assert!(
        page(owner.clone())
            .await
            .contains("Teams are part of the Agency plan.")
    );
    assert!(
        invite("a%40team.io", false)
            .await
            .ends_with("team=limit#team"),
        "personal is owner only"
    );

    make_agency(&state).await;
    assert!(
        invite("a%40team.io", false)
            .await
            .ends_with("saved=invite#team")
    );
    assert!(
        invite("a%40team.io", false)
            .await
            .ends_with("team=taken#team")
    );
    assert!(
        invite("b%40team.io", false)
            .await
            .ends_with("saved=invite#team")
    );
    let full = page(owner.clone()).await;
    assert!(full.contains("3 of 3 included"));
    assert!(full.contains("Teams larger than 3 use the hosted Agency plan."));
    assert!(
        invite("c%40team.io", false)
            .await
            .ends_with("team=limit#team"),
        "self-hosted caps at 3"
    );

    let hosted = AppState {
        config: Arc::new(Config {
            hosted: true,
            ..(*state.config).clone()
        }),
        ..state.clone()
    };
    let res = call(
        &hosted,
        form(
            "/app/example.com/account/team",
            "email=c%40team.io".into(),
            Some(&owner),
        ),
    )
    .await;
    let ask = res.headers()["location"].to_str().unwrap().to_string();
    assert!(ask.ends_with("add=c%40team.io#team"), "{ask}");
    let confirm = body_text(call(&hosted, get(&ask, Some(&owner))).await).await;
    assert!(confirm.contains("Each extra seat is $9/month."));
    let res = call(
        &hosted,
        form(
            "/app/example.com/account/team",
            "email=c%40team.io&confirm=1".into(),
            Some(&owner),
        ),
    )
    .await;
    assert!(
        res.headers()["location"]
            .to_str()
            .unwrap()
            .ends_with("saved=invite#team")
    );
    let seats = || async {
        sqlx::query_scalar::<_, i64>("SELECT seats FROM accounts WHERE email = 'me@example.com'")
            .fetch_one(&state.db)
            .await
            .unwrap()
    };
    assert_eq!(seats().await, 4);
    assert!(
        page(owner.clone())
            .await
            .contains("4 users: 3 included, 1 extra at $9/month each")
    );

    let mails = sent(&state);
    let (_, subject, text) = mails.iter().find(|(to, _, _)| to == "a@team.io").unwrap();
    assert_eq!(subject, "You're invited to a Virling team");
    let token = link_in(text, "http://localhost:8080/invite?token=")
        .split("token=")
        .nth(1)
        .unwrap()
        .to_string();
    let join = body_text(call(&state, get(&format!("/invite?token={token}"), None)).await).await;
    assert!(join.contains("Join the team as a@team.io"));
    let res = call(&state, form("/invite", format!("token={token}"), None)).await;
    let member = res.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let dash = call(&state, get("/app/example.com", Some(&member))).await;
    assert_eq!(
        dash.status(),
        StatusCode::OK,
        "members see the team's sites"
    );
    let (url, url_nonce) = state.vault.encrypt("https://hooks.example/v").unwrap();
    let (secret, secret_nonce) = state.vault.encrypt("whsec_member").unwrap();
    sqlx::query("INSERT INTO webhooks (site_id, url_ciphertext, url_nonce, secret_ciphertext, secret_nonce, host, sent_until, goals_until) SELECT id, ?, ?, ?, ?, 'hooks.example', 0, 0 FROM sites WHERE domain = 'example.com'")
        .bind(url)
        .bind(url_nonce)
        .bind(secret)
        .bind(secret_nonce)
        .execute(&state.db)
        .await
        .unwrap();
    let settings = |cookie: String| {
        let state = state.clone();
        async move {
            body_text(call(&state, get("/app/example.com/settings", Some(&cookie))).await).await
        }
    };
    assert!(settings(owner.clone()).await.contains("whsec_member"));
    let shown = settings(member.clone()).await;
    assert!(shown.contains("hooks.example") && !shown.contains("whsec_member"));
    let mine = page(member.clone()).await;
    assert!(
        mine.contains("a@team.io") && !mine.contains("id=\"plan\"") && !mine.contains("id=\"api\"")
    );
    let plan = call(
        &state,
        form(
            "/app/example.com/account/plan",
            "account_type=personal".into(),
            Some(&member),
        ),
    )
    .await;
    assert_eq!(plan.status(), StatusCode::FORBIDDEN);
    let again = call(&state, form("/invite", format!("token={token}"), None)).await;
    assert!(
        body_text(again).await.contains("expired or was revoked"),
        "an invite works once"
    );
    assert_eq!(seats().await, 4, "a joined invite is still one seat");

    let id: String = sqlx::query_scalar("SELECT account_id FROM members")
        .fetch_one(&state.db)
        .await
        .unwrap();
    call(
        &state,
        form(
            "/app/example.com/account/team/remove",
            format!("id={id}"),
            Some(&owner),
        ),
    )
    .await;
    let out = call(&state, get("/app/example.com", Some(&member))).await;
    assert_eq!(
        out.headers()["location"],
        "/login",
        "removal ends their sessions"
    );
    assert_eq!(seats().await, 3);
    let invite_id: String = sqlx::query_scalar("SELECT id FROM invites WHERE email = 'b@team.io'")
        .fetch_one(&state.db)
        .await
        .unwrap();
    call(
        &state,
        form(
            "/app/example.com/account/team/revoke",
            format!("id={invite_id}"),
            Some(&owner),
        ),
    )
    .await;
    assert_eq!(seats().await, 2);
}

#[tokio::test]
async fn theme_choice_is_set_on_the_page() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let pick = |theme: &'static str| {
        let (state, cookie) = (state.clone(), cookie.clone());
        async move {
            let body = format!("theme={theme}");
            call(
                &state,
                form("/app/example.com/account/theme", body, Some(&cookie)),
            )
            .await
            .status()
        }
    };
    let page = || {
        let (state, cookie) = (state.clone(), cookie.clone());
        async move { body_text(call(&state, get("/app/example.com", Some(&cookie))).await).await }
    };
    assert!(
        page()
            .await
            .contains(r#"<html lang="en" data-theme="dark" class="vx">"#),
        "new accounts start dark"
    );
    assert_eq!(pick("light").await, StatusCode::SEE_OTHER);
    assert!(
        page()
            .await
            .contains(r#"<html lang="en" data-theme="light" class="vx">"#)
    );
    let account =
        body_text(call(&state, get("/app/example.com/account", Some(&cookie))).await).await;
    assert!(account.contains(r#"value="light" checked"#));
    assert_eq!(pick("neon").await, StatusCode::BAD_REQUEST);
    pick("auto").await;
    assert!(page().await.contains(r#"<html lang="en" class="vx">"#));
}

#[tokio::test]
async fn product_filter_clears_payments_it_will_reimport() {
    let (_dir, state, store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    connect_fake(&state, &site, "dodo", "fake_test_value_1234").await;
    let now = time::OffsetDateTime::now_utc();
    let pay = |id: &str, days: i64| Payment {
        site_id: site.clone(),
        provider: "dodo".into(),
        provider_payment_id: id.into(),
        ts: now - time::Duration::days(days),
        amount: 2900,
        currency: "usd".into(),
        amount_usd: Some(29.0),
        refunded: 0,
        status: "paid".into(),
        visitor_id: None,
        customer_id: None,
        is_renewal: false,
        plan: None,
    };
    store
        .upsert_payments(&[pay("pay_recent", 3), pay("pay_old", 200)])
        .unwrap();
    call(
        &state,
        form(
            "/app/example.com/settings/products",
            "provider=dodo&products=pdt_a".into(),
            Some(&cookie),
        ),
    )
    .await;
    let period = Period {
        from: (now - time::Duration::days(365)).date(),
        to: now.date(),
        tz: "UTC".into(),
    };
    let ids: Vec<String> = store
        .payment_list(&site, &period, PaymentFilter::All, 10, 0)
        .unwrap()
        .rows
        .into_iter()
        .map(|p| p.provider_payment_id)
        .collect();
    assert_eq!(ids, ["pay_old"], "only the re-imported window is cleared");
}

#[tokio::test]
async fn dodo_connection_keeps_a_product_list() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    connect_fake(&state, &site, "dodo", "fake_test_value_1234").await;
    connect_fake(&state, &site, "stripe", "fake_test_value_1234").await;
    let settings = "/app/example.com/settings";
    let res = call(
        &state,
        form(
            "/app/example.com/settings/products",
            "provider=dodo&products=pdt_a%2C+pdt_b%2C+pdt_a".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let saved: Option<String> = sqlx::query_scalar(
        "SELECT products FROM integrations WHERE site_id = ? AND provider = 'dodo'",
    )
    .bind(&site)
    .fetch_one(&state.db)
    .await
    .unwrap();
    assert_eq!(saved.as_deref(), Some("pdt_a,pdt_b"));
    let body = body_text(call(&state, get(settings, Some(&cookie))).await).await;
    assert!(body.contains(r#"name="products" value="pdt_a, pdt_b""#));
    assert_eq!(
        body.matches(r#"name="products""#).count(),
        1,
        "only Dodo has the field"
    );
    call(
        &state,
        form(
            "/app/example.com/settings/products",
            "provider=dodo&products=".into(),
            Some(&cookie),
        ),
    )
    .await;
    let cleared: Option<String> = sqlx::query_scalar(
        "SELECT products FROM integrations WHERE site_id = ? AND provider = 'dodo'",
    )
    .bind(&site)
    .fetch_one(&state.db)
    .await
    .unwrap();
    assert_eq!(cleared, None, "empty imports every product");
}

#[tokio::test]
async fn healthy_key_with_no_payments_is_flagged() {
    let (_dir, state, store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    connect_fake(&state, &site, "dodo", "fake_test_value_1234").await;
    sqlx::query("UPDATE integrations SET last_error = NULL WHERE site_id = ?")
        .bind(&site)
        .execute(&state.db)
        .await
        .unwrap();
    let settings = "/app/example.com/settings";
    let warning = "No payments found with this key yet";
    let body = body_text(call(&state, get(settings, Some(&cookie))).await).await;
    assert!(body.contains(warning));
    store
        .upsert_payments(&[Payment {
            site_id: site.clone(),
            provider: "dodo".into(),
            provider_payment_id: "pay_1".into(),
            ts: time::OffsetDateTime::now_utc(),
            amount: 2900,
            currency: "usd".into(),
            amount_usd: Some(29.0),
            refunded: 0,
            status: "paid".into(),
            visitor_id: None,
            customer_id: None,
            is_renewal: false,
            plan: None,
        }])
        .unwrap();
    let body = body_text(call(&state, get(settings, Some(&cookie))).await).await;
    assert!(!body.contains(warning));
}

#[tokio::test]
async fn connected_provider_shows_a_row_not_a_key_field() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    connect_fake(&state, &site, "dodo", "dodo_test_HIDDENhidden9xQ2").await;
    let uri = "/app/example.com/setup/payments".to_string();
    let body = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
    assert!(body.contains(r#"data-connected="dodo""#));
    assert!(body.contains(r#"Key ending <span class="mono">9xQ2</span>"#));
    assert!(
        !body.contains("HIDDEN"),
        "only the last four characters are shown"
    );
    assert!(
        body.contains("Dodo Payments returned HTTP 400"),
        "last error is shown"
    );
    assert!(
        body.contains(r#"<span class="badge bad">Error</span>"#),
        "a failing key is not shown as connected"
    );
    assert!(body.contains(">Manage</a>"));
    assert!(
        !body.contains(">Add<"),
        "a connected provider never shows Add"
    );
    assert!(
        !body.contains(r#"data-provider="dodo""#),
        "no key form for dodo"
    );
    assert!(
        body.contains(r#"data-provider="stripe""#),
        "others can still connect"
    );
}

#[tokio::test]
async fn replace_key_reveals_the_form() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    connect_fake(&state, &site, "dodo", "dodo_test_HIDDENhidden9xQ2").await;
    let uri = "/app/example.com/setup/payments".to_string();
    let res = call(
        &state,
        get(&format!("{uri}?provider=dodo&replace=1"), Some(&cookie)),
    )
    .await;
    let body = body_text(res).await;
    assert!(
        body.contains(r#"data-provider="dodo""#),
        "replace reveals the form"
    );
    assert!(body.contains(r#"value="dodo" checked"#));
    assert!(body.contains("Save new key"));
    assert!(!body.contains("HIDDEN"));

    for p in [
        "stripe",
        "polar",
        "lemonsqueezy",
        "creem",
        "revenuecat",
        "paddle",
        "woocommerce",
        "shopify",
    ] {
        connect_fake(&state, &site, p, "fake_test_value_1234").await;
    }
    let body = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
    assert!(
        !body.contains(r#"name="key""#),
        "no key inputs when all are connected"
    );

    let res = call(
        &state,
        form(
            "/app/example.com/settings/disconnect",
            "provider=dodo&back=setup".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.headers()["location"], uri.as_str());
    let body = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
    assert!(
        body.contains(r#"data-provider="dodo""#),
        "a disconnected provider gets its form back"
    );

    let settings = "/app/example.com/settings";
    let body = body_text(call(&state, get(settings, Some(&cookie))).await).await;
    assert!(
        body.contains(r#"href="/app/example.com/setup/payments?provider=stripe&amp;replace=1">Replace key</a>"#),
        "settings links each connection to replacing its key"
    );
    let res = call(
        &state,
        form(
            "/app/example.com/settings/disconnect",
            "provider=stripe".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(
        res.headers()["location"],
        "/app/example.com/settings#payments"
    );
}

#[tokio::test]
async fn settings_change_persists_and_rebuilds() {
    let (_dir, state, store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    seed(&store, &site);
    crate::sync::rebuild_attribution(&state, Some(&site)).await;
    assert_eq!(credited(&store, &site).as_deref(), Some("last"));

    let uri = "/app/example.com/settings".to_string();
    let res = call(
        &state,
        form(
            &uri,
            "model=first_touch&window_days=30&cookieless=on".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let row: (String, i64, bool) =
        sqlx::query_as("SELECT attribution_model, window_days, cookieless FROM sites WHERE id = ?")
            .bind(&site)
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert_eq!(row, ("first_touch".into(), 30, true));
    assert_eq!(credited(&store, &site).as_deref(), Some("first"));

    let page = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
    assert!(page.contains("data-cookieless") && page.contains("30 days"));
    call(
        &state,
        form(
            &uri,
            "model=first_touch&window_days=30&cookieless=consent".into(),
            Some(&cookie),
        ),
    )
    .await;
    let modes: (bool, bool) = sqlx::query_as("SELECT cookieless, consent FROM sites WHERE id = ?")
        .bind(&site)
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(modes, (true, true));
    let page = body_text(call(&state, get(&uri, Some(&cookie))).await).await;
    assert!(page.contains(r#"value="consent" checked"#));
    let bad = call(
        &state,
        form(&uri, "model=linear&window_days=30".into(), Some(&cookie)),
    )
    .await;
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
}
