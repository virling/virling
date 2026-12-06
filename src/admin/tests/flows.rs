use super::*;

#[tokio::test]
async fn support_sessions_are_read_only_and_timed() {
    let f = setup().await;
    let uri = format!("/admin/accounts/{}/sign-in", f.user);
    let res = call(&f.state, change(&uri, &f.admin, "")).await;
    assert_eq!(location(&res), "/app");
    let cookies: Vec<String> = res
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|v| v.to_str().unwrap().to_string())
        .collect();
    assert_eq!(cookies.len(), 2);
    assert!(cookies[0].contains("Max-Age=1800") && cookies[0].contains("HttpOnly"));
    assert!(cookies[1].starts_with(&format!("virling_return={}", f.admin)));
    let support = cookies[0]
        .split(';')
        .next()
        .unwrap()
        .trim_start_matches("virling_session=")
        .to_string();
    let (by, expires): (String, i64) =
        sqlx::query_as("SELECT impersonator, expires_at FROM sessions WHERE token_hash = ?")
            .bind(hash_token(&support))
            .fetch_one(&f.state.db)
            .await
            .unwrap();
    assert_eq!(by, ADMIN);
    assert!(expires <= now() + SUPPORT_TTL_SECS);
    let page = text(call(&f.state, get("/app/example.com", Some(&support))).await).await;
    assert!(
        page.contains("support-bar") && page.contains("me@example.com") && page.contains(ADMIN)
    );
    let own = text(call(&f.state, get("/app/example.com", Some(&f.admin))).await).await;
    assert!(!own.contains("support-bar"));
    let write = post(
        "/app/example.com/account/theme",
        &cookie_of(&support),
        Some("http://localhost:8080"),
        "theme=dark".into(),
    );
    assert_eq!(call(&f.state, write).await.status(), StatusCode::FORBIDDEN);
    for path in ["/admin", "/admin/audit"] {
        assert_eq!(
            call(&f.state, get(path, Some(&support))).await.status(),
            StatusCode::NOT_FOUND
        );
    }
    let stop = post(
        "/admin/stop",
        &format!("{}; virling_return={}", cookie_of(&support), f.admin),
        None,
        String::new(),
    );
    let res = call(&f.state, stop).await;
    assert_eq!(location(&res), "/admin");
    let restored = res.headers().get_all("set-cookie").iter().any(|v| {
        v.to_str()
            .unwrap()
            .starts_with(&format!("virling_session={};", f.admin))
    });
    assert!(restored);
    let gone = call(&f.state, get("/app/example.com", Some(&support))).await;
    assert_eq!(location(&gone), "/login");
    let actions: Vec<String> = audit_actions(&f.state)
        .await
        .into_iter()
        .map(|a| a.1)
        .collect();
    assert_eq!(actions, ["sign_in_as", "sign_in_as_end"]);
}

#[tokio::test]
async fn deleting_needs_the_typed_name_and_removes_events() {
    let f = setup().await;
    let hit = Request::post("/api/event")
        .header(
            "user-agent",
            "Mozilla/5.0 (Macintosh) AppleWebKit/605 Version/17.0 Safari/605.1",
        )
        .body(Body::from(
            r#"{"n":"pageview","u":"https://example.com/","s":"example.com","w":1280}"#,
        ))
        .unwrap();
    assert_eq!(call(&f.state, hit).await.status(), StatusCode::ACCEPTED);
    assert_eq!(f.state.events.count_events(&f.site).unwrap(), 1);
    let uri = format!("/admin/sites/{}/delete", f.site);
    let wrong = call(&f.state, change(&uri, &f.admin, "confirm=other.com")).await;
    assert!(location(&wrong).ends_with("?n=nomatch"));
    assert_eq!(f.state.events.count_events(&f.site).unwrap(), 1);
    let right = call(&f.state, change(&uri, &f.admin, "confirm=Example.com")).await;
    assert!(location(&right).ends_with("?n=deleted"));
    assert_eq!(f.state.events.count_events(&f.site).unwrap(), 0);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM sites")
        .fetch_one(&f.state.db)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    let again = Request::post("/api/event")
        .header(
            "user-agent",
            "Mozilla/5.0 (Macintosh) AppleWebKit/605 Version/17.0 Safari/605.1",
        )
        .body(Body::from(
            r#"{"n":"pageview","u":"https://example.com/","s":"example.com","w":1280}"#,
        ))
        .unwrap();
    call(&f.state, again).await;
    assert_eq!(
        f.state.events.count_events(&f.site).unwrap(),
        0,
        "the deleted site stops collecting"
    );

    crate::sites::create_site(&f.state.db, &f.user, "second.dev", "UTC")
        .await
        .unwrap();
    let uri = format!("/admin/accounts/{}/delete", f.user);
    let wrong = call(
        &f.state,
        change(&uri, &f.admin, "confirm=nobody%40example.com"),
    )
    .await;
    assert!(location(&wrong).ends_with("?n=nomatch"));
    let right = call(&f.state, change(&uri, &f.admin, "confirm=me%40example.com")).await;
    assert_eq!(location(&right), "/admin/accounts?n=deleted");
    for sql in [
        "SELECT count(*) FROM accounts WHERE email = 'me@example.com'",
        "SELECT count(*) FROM sites",
        "SELECT count(*) FROM sessions WHERE impersonator IS NULL AND account_id NOT IN (SELECT id FROM accounts)",
    ] {
        let n: i64 = sqlx::query_scalar(sql)
            .fetch_one(&f.state.db)
            .await
            .unwrap();
        assert_eq!(n, 0, "{sql}");
    }
    let actions: Vec<String> = audit_actions(&f.state)
        .await
        .into_iter()
        .map(|a| a.1)
        .collect();
    assert_eq!(actions, ["delete_site", "delete_account"]);
}

#[tokio::test]
async fn beta_invites_go_out_through_the_mailer() {
    let mut f = setup().await;
    let feed = r#"[{"email":"Ann@Example.com","wedge":"agency","created_at":1790000000000,"site":"ann.dev","payments":"stripe","revenue":"1k_10k","audience":"clients"},{"email":"bob@example.com","wedge":"selfhost","created_at":1790000100000,"site":null,"payments":null,"revenue":null,"audience":null}]"#;
    let (feed_url, feed_seen) = mock("200 OK", feed).await;
    f.state.admin = Arc::new(Settings::new(
        Some(feed_url.clone()),
        Some("feed_secret".into()),
    ));
    let sent_mail = |f: &Fixture| match &*f.state.mailer {
        crate::mail::Mailer::Capture(m) => m.lock().unwrap().clone(),
        _ => Vec::new(),
    };
    let unknown = call(
        &f.state,
        change(
            "/admin/applications/invite",
            &f.admin,
            "email=ann%40example.com",
        ),
    )
    .await;
    assert!(
        location(&unknown).ends_with("?n=nomatch"),
        "applications must be loaded first"
    );
    fetch_applications(&f.state).await;
    assert!(
        feed_seen.lock().unwrap()[0]
            .to_ascii_lowercase()
            .contains("authorization: bearer feed_secret")
    );
    let page = text(call(&f.state, get("/admin/applications", Some(&f.admin))).await).await;
    assert!(
        page.contains("Ann@Example.com")
            && page.contains("ann.dev")
            && page.contains("Approve and invite")
    );
    assert!(!page.contains("feed_secret"));
    let stranger = call(
        &f.state,
        change(
            "/admin/applications/invite",
            &f.admin,
            "email=eve%40example.com",
        ),
    )
    .await;
    assert!(location(&stranger).ends_with("?n=nomatch"));
    assert!(sent_mail(&f).is_empty());
    let sent = call(
        &f.state,
        change(
            "/admin/applications/invite",
            &f.admin,
            "email=ann%40example.com",
        ),
    )
    .await;
    assert!(location(&sent).ends_with("?n=invited"));
    let mail = sent_mail(&f);
    assert_eq!(mail.len(), 1);
    assert_eq!(mail[0].0, "ann@example.com");
    assert!(mail[0].2.contains("localhost:8080/login"));
    let twice = call(
        &f.state,
        change(
            "/admin/applications/invite",
            &f.admin,
            "email=ann%40example.com",
        ),
    )
    .await;
    assert!(location(&twice).ends_with("?n=already"));
    assert_eq!(sent_mail(&f).len(), 1);
    let page = text(call(&f.state, get("/admin/applications", Some(&f.admin))).await).await;
    assert!(page.contains("Invited"));
    fetch_applications(&f.state).await;
    f.state.mailer = Arc::new(
        crate::mail::Mailer::new(Some("smtp://127.0.0.1:1"), "Virling <login@example.com>")
            .unwrap(),
    );
    let failed = call(
        &f.state,
        change(
            "/admin/applications/invite",
            &f.admin,
            "email=bob%40example.com",
        ),
    )
    .await;
    assert!(location(&failed).ends_with("?n=failed"));
    let kept: i64 =
        sqlx::query_scalar("SELECT count(*) FROM beta_invites WHERE email = 'bob@example.com'")
            .fetch_one(&f.state.db)
            .await
            .unwrap();
    assert_eq!(kept, 0, "a failed send can be retried");
    f.state.mailer = Arc::new(crate::mail::Mailer::Log);
    let unset = call(
        &f.state,
        change(
            "/admin/applications/invite",
            &f.admin,
            "email=bob%40example.com",
        ),
    )
    .await;
    assert!(location(&unset).ends_with("?n=nomail"));
    let actions: Vec<String> = audit_actions(&f.state)
        .await
        .into_iter()
        .map(|a| a.1)
        .collect();
    assert_eq!(
        actions,
        ["beta_invite", "beta_invite", "beta_invite_failed"]
    );
}

#[tokio::test]
async fn pages_list_the_data_and_are_rate_limited() {
    let f = setup().await;
    sqlx::query("INSERT INTO waitlist (email, wedge, created_at, leave_token) VALUES ('w@example.com', 'agency', '1790000000', 'tok')")
        .execute(&f.state.db)
        .await
        .unwrap();
    for (path, needle) in [
        ("/admin", "Events, 24 hours"),
        ("/admin/accounts?q=me%40", "me@example.com"),
        ("/admin/sites?q=exam", "example.com"),
        ("/admin/signups", "w@example.com"),
        ("/admin/audit", "Nothing yet"),
    ] {
        let page = text(call(&f.state, get(path, Some(&f.admin))).await).await;
        assert!(page.contains(needle), "{path}");
    }
    let miss = text(call(&f.state, get("/admin/accounts?q=zzz", Some(&f.admin))).await).await;
    assert!(!miss.contains("me@example.com"));
    let detail = text(
        call(
            &f.state,
            get(&format!("/admin/accounts/{}", f.user), Some(&f.admin)),
        )
        .await,
    )
    .await;
    assert!(detail.contains("example.com") && detail.contains("Sign in as"));
    let missing = call(&f.state, get("/admin/accounts/nope", Some(&f.admin))).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let mut limited = 0;
    for _ in 0..30 {
        if send(&f.state, change("/admin/accounts/x/suspend", &f.admin, ""))
            .await
            .status()
            == StatusCode::TOO_MANY_REQUESTS
        {
            limited += 1;
        }
    }
    assert!(limited > 0, "a flood of admin requests is turned away");
}

fn sources(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs")
            && !path.ends_with("tests.rs")
            && !path.components().any(|c| c.as_os_str() == "tests")
        {
            let text = std::fs::read_to_string(&path).unwrap();
            let code = text.split("#[cfg(test)]").next().unwrap_or_default();
            out.push((path.display().to_string(), code.to_ascii_lowercase()));
        }
    }
}

#[test]
fn no_code_writes_the_admins_table() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    sources(&root.join("src"), &mut files);
    sources(&root.join("worker/src"), &mut files);
    assert!(files.len() > 20);
    for (path, code) in files {
        let words: Vec<&str> = code
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .filter(|w| !w.is_empty())
            .collect();
        for (i, w) in words.iter().enumerate() {
            if *w != "admins" || i == 0 {
                continue;
            }
            let prev = words[i - 1];
            let before = if i > 1 { words[i - 2] } else { "" };
            let writes = matches!(prev, "into" | "update" | "table")
                || (prev == "from" && before == "delete");
            assert!(!writes, "{path} writes the admins table");
        }
    }
}

#[tokio::test]
async fn admin_sessions_cannot_change_admins() {
    let f = setup().await;
    let (other, _) = session(&f.state, "second@example.com").await;
    let before: Vec<String> = admin_emails(&f.state.db).await.unwrap();
    assert_eq!(before, ["boss@example.com", "second@example.com"]);
    let mut uris = vec![
        "/admin/admins".to_string(),
        "/admin/admins/new".to_string(),
        "/admin/admins/delete".to_string(),
        format!("/admin/accounts/{}/admin", f.user),
        format!("/admin/accounts/{}/make-admin", f.user),
    ];
    for action in ["plan", "suspend", "sign-in", "delete"] {
        uris.push(format!("/admin/accounts/{other}/{action}"));
        uris.push(format!("/admin/accounts/{}/{action}", f.user));
    }
    for uri in &uris {
        let fields = "value=comped&confirm=me%40example.com&email=me%40example.com";
        let res = call(&f.state, change(uri, &f.admin, fields)).await;
        let unknown = uri.contains("/admins") || uri.ends_with("admin");
        if unknown {
            assert!(
                matches!(
                    res.status(),
                    StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED
                ),
                "{uri}"
            );
        }
    }
    for method in ["PUT", "PATCH", "DELETE"] {
        let req = Request::builder()
            .method(method)
            .uri("/admin/admins")
            .header("cookie", cookie_of(&f.admin))
            .body(Body::empty())
            .unwrap();
        let res = call(&f.state, req).await;
        assert!(
            matches!(
                res.status(),
                StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED
            ),
            "{method}"
        );
    }
    assert_eq!(admin_emails(&f.state.db).await.unwrap(), before);
    let page = text(call(&f.state, get("/admin", Some(&f.admin))).await).await;
    assert!(page.contains("second@example.com") && page.contains("Read only"));
}
