use super::*;

#[tokio::test]
async fn waitlist_dedupes_and_validates() {
    let (_dir, state, _store) = setup().await;
    let send = |body: &'static str| {
        let app = router(state.clone());
        async move {
            let req = Request::post("/api/waitlist")
                .header("content-type", "application/json")
                .body(Body::from(body))
                .unwrap();
            app.oneshot(req).await.unwrap().status()
        }
    };
    assert_eq!(
        send(r#"{"email":"A@b.co","wedge":"agency","clients":"6 to 15 clients"}"#).await,
        StatusCode::OK
    );
    assert_eq!(
        send(r#"{"email":"a@b.co","wedge":"agency"}"#).await,
        StatusCode::OK
    );
    assert_eq!(
        send(r#"{"email":"bad","wedge":"agency"}"#).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send(r#"{"email":"a@b.co","wedge":"other"}"#).await,
        StatusCode::BAD_REQUEST
    );
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM waitlist")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn pages_cannot_be_framed_except_share_pages() {
    let (_dir, state, _store) = setup().await;
    let res = call(&state, get("/login", None)).await;
    assert!(
        res.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("frame-ancestors 'none'")
    );
    assert_eq!(res.headers()["x-content-type-options"], "nosniff");
    let res = call(&state, get("/share/example.com/globe", None)).await;
    assert!(!res.headers().contains_key("content-security-policy"));
}

#[tokio::test]
async fn sign_in_forms_posted_from_another_site_are_refused() {
    let (_dir, state, _store) = setup().await;
    for (name, value) in [
        ("origin", "https://evil.example"),
        ("sec-fetch-site", "cross-site"),
    ] {
        for path in ["/auth/verify", "/invite"] {
            let req = Request::post(path)
                .header("content-type", "application/x-www-form-urlencoded")
                .header(name, value)
                .body(Body::from("token=abc"))
                .unwrap();
            assert_eq!(
                call(&state, req).await.status(),
                StatusCode::FORBIDDEN,
                "{path} {name}"
            );
        }
    }
}

#[tokio::test]
async fn unknown_pages_get_an_error_page_only_in_a_browser() {
    let (_dir, state, _store) = setup().await;
    let mut page = get("/no-such-page", None);
    page.headers_mut()
        .insert("accept", "text/html,*/*".parse().unwrap());
    let res = call(&state, page).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    assert!(body_text(res).await.contains("Page not found"));
    let res = call(&state, get("/no-such-page", None)).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    assert_eq!(body_text(res).await, "");
}

#[tokio::test]
async fn magic_link_sign_in_and_onboarding() {
    let (_dir, state, _store) = setup().await;

    assert_eq!(
        call(&state, get("/app", None)).await.headers()["location"],
        "/login"
    );
    let res = call(
        &state,
        form("/login", "email=New%40Founder.dev".into(), None),
    )
    .await;
    assert!(body_text(res).await.contains("Check your email"));
    let mails = sent(&state);
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].0, "new@founder.dev");
    let link = link_in(&mails[0].2, "http://localhost:8080/auth/verify?token=");
    let token = link.split("token=").nth(1).unwrap().to_string();

    let confirm = call(&state, get(&format!("/auth/verify?token={token}"), None)).await;
    assert!(
        body_text(confirm)
            .await
            .contains("Continue as new@founder.dev"),
        "GET only shows a confirm button"
    );

    let res = call(&state, form("/auth/verify", format!("token={token}"), None)).await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let set_cookie = res.headers()["set-cookie"].to_str().unwrap().to_string();
    assert!(set_cookie.contains("HttpOnly") && set_cookie.contains("SameSite=Lax"));
    let cookie = set_cookie.split(';').next().unwrap().to_string();

    let reused = call(&state, form("/auth/verify", format!("token={token}"), None)).await;
    assert!(
        body_text(reused)
            .await
            .contains("expired or was already used"),
        "links work once"
    );

    assert_eq!(
        call(&state, get("/app", Some(&cookie))).await.headers()["location"],
        "/app/setup"
    );
    let bad = call(
        &state,
        form(
            "/app/setup",
            "domain=not+a+domain&timezone=UTC".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert!(body_text(bad).await.contains("Enter a domain"));
    let res = call(
        &state,
        form(
            "/app/setup",
            "domain=https%3A%2F%2Fwww.founder.dev%2F&timezone=Asia%2FKolkata".into(),
            Some(&cookie),
        ),
    )
    .await;
    let script_url = res.headers()["location"].to_str().unwrap().to_string();
    assert!(script_url.ends_with("/setup/script"));
    let page = body_text(call(&state, get(&script_url, Some(&cookie))).await).await;
    assert!(page.contains("data-site=\"founder.dev\""));

    let latest = script_url.replace("/setup/script", "/latest-event");
    assert_eq!(
        body_text(call(&state, get(&latest, Some(&cookie))).await).await,
        "null"
    );
    let ev = r#"{"n":"pageview","u":"https://founder.dev/pricing","r":"https://news.ycombinator.com/","s":"founder.dev","v":"0b7c2d1e-aaaa-bbbb-cccc-1234567890ab","w":1440}"#;
    assert_eq!(post(&state, ev, UA).await, StatusCode::ACCEPTED);
    let got = body_text(call(&state, get(&latest, Some(&cookie))).await).await;
    assert!(
        got.contains("/pricing") && got.contains("news.ycombinator.com"),
        "{got}"
    );

    assert_eq!(
        call(&state, get(&latest, None)).await.headers()["location"],
        "/login"
    );
    let res = call(&state, form("/logout", String::new(), Some(&cookie))).await;
    assert!(
        res.headers()["set-cookie"]
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );
    assert_eq!(
        call(&state, get("/app", Some(&cookie))).await.headers()["location"],
        "/login"
    );
}

#[tokio::test]
async fn flags_and_art_are_served() {
    let (_dir, state, _store) = setup().await;
    for (uri, status, kind) in [
        ("/assets/flags/de.svg", StatusCode::OK, "image/svg+xml"),
        ("/assets/flags/zz.svg", StatusCode::NOT_FOUND, ""),
        ("/assets/flags/de", StatusCode::NOT_FOUND, ""),
        (
            "/assets/art/03-empty-payments.jpg",
            StatusCode::OK,
            "image/jpeg",
        ),
        ("/assets/art/nope.jpg", StatusCode::NOT_FOUND, ""),
    ] {
        let res = call(&state, get(uri, None)).await;
        assert_eq!(res.status(), status, "{uri}");
        if !kind.is_empty() {
            assert_eq!(res.headers()["content-type"], kind);
        }
    }
}

#[tokio::test]
async fn app_routes_are_off_unless_enabled() {
    let (_dir, mut state, _store) = setup().await;
    let mut config = (*state.config).clone();
    config.app = false;
    state.config = Arc::new(config);
    assert_eq!(
        call(&state, get("/login", None)).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&state, get("/app", None)).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&state, get("/r/abc", None)).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(call(&state, get("/", None)).await.status(), StatusCode::OK);
}

#[tokio::test]
async fn sign_in_links_are_rate_limited() {
    let (_dir, state, _store) = setup().await;
    for _ in 0..7 {
        call(&state, form("/login", "email=a%40b.co".into(), None)).await;
    }
    assert_eq!(sent(&state).len(), 5);
}

#[tokio::test]
async fn sign_in_links_are_rate_limited_per_ip() {
    let (_dir, state, _store) = setup().await;
    for i in 0..7 {
        call(&state, form("/login", format!("email=u{i}%40b.co"), None)).await;
    }
    assert_eq!(sent(&state).len(), 5);
}

#[tokio::test]
async fn turnstile_is_off_by_default() {
    let (_dir, state, _store) = setup().await;
    let page = body_text(call(&state, get("/login", None)).await).await;
    assert!(!page.contains("cf-turnstile"));
    call(&state, form("/login", "email=a%40b.co".into(), None)).await;
    assert_eq!(sent(&state).len(), 1);
}

#[tokio::test]
async fn turnstile_accepts_a_valid_token() {
    let (_dir, state, _store) = setup().await;
    let state = with_turnstile(&state, fake_siteverify().await).await;
    let page = body_text(call(&state, get("/login", None)).await).await;
    assert!(page.contains(r#"data-sitekey="site-key""#));
    assert!(!page.contains("secret"));
    let body = "email=a%40b.co&cf-turnstile-response=good".to_string();
    let res = body_text(call(&state, form("/login", body, None)).await).await;
    assert!(res.contains("Check your email"));
    assert_eq!(sent(&state).len(), 1);
}

#[tokio::test]
async fn turnstile_rejects_bad_missing_and_unreachable() {
    let (_dir, state, _store) = setup().await;
    let live = with_turnstile(&state, fake_siteverify().await).await;
    let down = with_turnstile(&state, "http://127.0.0.1:1/".into()).await;
    for (state, body) in [
        (&live, "email=a%40b.co&cf-turnstile-response=bad"),
        (&live, "email=a%40b.co"),
        (&live, "email=a%40b.co&cf-turnstile-response=wrong-action"),
        (&live, "email=a%40b.co&cf-turnstile-response=wrong-host"),
        (&live, "email=a%40b.co&cf-turnstile-response=no-fields"),
        (&down, "email=a%40b.co&cf-turnstile-response=good"),
    ] {
        let res = body_text(call(state, form("/login", body.into(), None)).await).await;
        assert!(res.contains("Confirm you are human"));
    }
    assert!(sent(&state).is_empty());
}

#[tokio::test]
async fn waitlist_sends_one_confirmation_with_working_leave_link() {
    let (_dir, state, _store) = setup().await;
    let join = |body: &'static str| {
        Request::post("/api/waitlist")
            .header("content-type", "application/json")
            .body(Body::from(body))
            .unwrap()
    };
    call(
        &state,
        join(r#"{"email":"Agency@Shop.io","wedge":"agency"}"#),
    )
    .await;
    call(
        &state,
        join(r#"{"email":"agency@shop.io","wedge":"agency"}"#),
    )
    .await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let mails = sent(&state);
    assert_eq!(mails.len(), 1, "duplicates get no second email");
    assert_eq!(mails[0].0, "agency@shop.io");
    assert!(mails[0].1.contains("agencies") && mails[0].2.contains("$39 a month"));
    let leave = link_in(&mails[0].2, "http://localhost:8080/waitlist/leave?token=")
        .replace("http://localhost:8080", "");
    assert!(
        body_text(call(&state, get(&leave, None)).await)
            .await
            .contains("left the waitlist")
    );
    assert!(
        body_text(call(&state, get(&leave, None)).await)
            .await
            .contains("Nothing to remove")
    );
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM waitlist")
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn sign_out_everywhere_else_keeps_this_browser() {
    let (_dir, state, _store) = setup().await;
    let here = sign_in(&state, "a%40b.co").await;
    let there = sign_in(&state, "a%40b.co").await;
    let res = call(
        &state,
        form(
            "/app/example.com/account/sessions",
            String::new(),
            Some(&here),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let left: Vec<String> = sqlx::query_scalar("SELECT token_hash FROM sessions")
        .fetch_all(&state.db)
        .await
        .unwrap();
    let token = |c: &str| crate::auth::hash_token(c.split_once('=').unwrap().1);
    assert_eq!(left, vec![token(&here)]);
    assert_ne!(token(&here), token(&there));
}

#[tokio::test]
async fn signup_keeps_the_visitor_it_came_from() {
    let (_dir, state, _store) = setup().await;
    let page = body_text(call(&state, get("/login?vid=vsite1234567", None)).await).await;
    assert!(page.contains(r#"name="vid" value="vsite1234567""#));
    let bad = body_text(call(&state, get("/login?vid=bad%21id%21", None)).await).await;
    assert!(!bad.contains(r#"name="vid""#), "an invalid ID is dropped");
    let sign_up = |email: &'static str, vid: &'static str, cookie: Option<&'static str>| {
        let state = state.clone();
        async move {
            call(
                &state,
                form("/login", format!("email={email}&vid={vid}"), None),
            )
            .await;
            let link = link_in(
                &sent(&state).last().unwrap().2,
                "http://localhost:8080/auth/verify?token=",
            );
            let token = link.split("token=").nth(1).unwrap().to_string();
            call(
                &state,
                form("/auth/verify", format!("token={token}"), cookie),
            )
            .await;
        }
    };
    let vid = |email: &'static str| {
        let db = state.db.clone();
        async move {
            sqlx::query_scalar::<_, Option<String>>("SELECT vid FROM accounts WHERE email = ?")
                .bind(email)
                .fetch_one(&db)
                .await
                .unwrap()
        }
    };
    sign_up(
        "new%40example.com",
        "vsite1234567",
        Some("virling_vid=vcookie12345"),
    )
    .await;
    assert_eq!(
        vid("new@example.com").await.as_deref(),
        Some("vsite1234567")
    );
    sign_up("new%40example.com", "vother123456", None).await;
    assert_eq!(
        vid("new@example.com").await.as_deref(),
        Some("vsite1234567"),
        "never overwritten"
    );
    sign_up("me%40example.com", "vsite1234567", None).await;
    assert_eq!(
        vid("me@example.com").await,
        None,
        "an existing account is not tagged"
    );
    sign_up(
        "cookie%40example.com",
        "bad%21",
        Some("virling_vid=vcookie12345"),
    )
    .await;
    assert_eq!(
        vid("cookie@example.com").await.as_deref(),
        Some("vcookie12345")
    );
    sign_up("plain%40example.com", "", Some("virling_vid=bad!")).await;
    assert_eq!(vid("plain@example.com").await, None);
}

#[tokio::test]
async fn agency_sites_group_by_client() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let account: String =
        sqlx::query_scalar("SELECT id FROM accounts WHERE email = 'me@example.com'")
            .fetch_one(&state.db)
            .await
            .unwrap();
    sqlx::query("UPDATE accounts SET account_type = 'agency' WHERE id = ?")
        .bind(&account)
        .execute(&state.db)
        .await
        .unwrap();
    crate::sites::create_site(&state.db, &account, "acme-shop.com", "UTC")
        .await
        .unwrap();
    crate::sites::create_site(&state.db, &account, "acme-blog.com", "UTC")
        .await
        .unwrap();
    for site in ["acme-shop.com", "acme-blog.com"] {
        let res = call(
            &state,
            form(
                &format!("/app/{site}/settings/client"),
                "client=+Acme+Inc+".into(),
                Some(&cookie),
            ),
        )
        .await;
        assert_eq!(res.status(), StatusCode::SEE_OTHER);
    }
    let saved: Option<String> =
        sqlx::query_scalar("SELECT client FROM sites WHERE domain = 'acme-shop.com'")
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert_eq!(saved.as_deref(), Some("Acme Inc"));
    let page = body_text(call(&state, get("/app/example.com/clients", Some(&cookie))).await).await;
    let acme = page
        .find("<span>Acme Inc</span>")
        .expect("a group per client");
    let none = page
        .find("<span>No client</span>")
        .expect("sites without a client");
    assert!(acme < none, "named clients come first");
    assert!(
        page[acme..none].contains("acme-shop.com") && page[acme..none].contains("acme-blog.com")
    );
    assert!(page[none..].contains("example.com"));
    assert_eq!(
        page.matches(r#"<span class="menu-group">Acme Inc</span>"#)
            .count(),
        1
    );
    assert!(page.contains(r#"href="/app/example.com/clients">All clients</a>"#));
}
