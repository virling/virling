use super::*;

#[tokio::test]
async fn client_report_renders() {
    let (_dir, state, store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    make_agency(&state).await;
    let site = site_id(&state).await;
    let monday = seed_last_week(&store, &site);
    crate::sync::rebuild_attribution(&state, Some(&site)).await;
    let res = call(&state, get("/app/example.com/report", Some(&cookie))).await;
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_text(res).await;
    let week = crate::dashboard::report::week_label(monday);
    assert!(body.contains(&week) && body.contains("Weekly revenue report"));
    assert!(body.contains("The week in one line") && body.contains("Revenue was $98 this week."));
    assert!(body.contains("New customers") && body.contains("Revenue per visitor"));
    assert!(body.contains("Revenue by day") && body.contains(r#"class="r2-chart""#));
    assert!(body.contains("Where the money came from") && body.contains("chatgpt.com"));
    assert!(body.contains("Pages that sold") && body.contains("/pricing"));
    assert!(body.contains("$49 from 1 payment had no matched visit"));
    assert!(
        body.contains("[Your note to the client."),
        "placeholder in the app"
    );
    assert!(
        body.contains("Edit note")
            && body.contains("Download PDF")
            && body.contains("Send to client")
    );
    assert!(body.contains("The weekly email is off") && body.contains("Set up branding"));
    assert!(body.contains("Powered by <b>virling</b>"), "on by default");
    let older = monday - time::Duration::days(7);
    assert!(body.contains(&format!(r#"href="/app/example.com/report?week={older}""#)));
    let empty = body_text(
        call(
            &state,
            get(
                &format!("/app/example.com/report?week={older}"),
                Some(&cookie),
            ),
        )
        .await,
    )
    .await;
    assert!(empty.contains("No visits or payments this week."));

    let uri = "/app/example.com/settings/report";
    let bad = call(
        &state,
        form(
            uri,
            "agency_name=Kettle&logo_url=&accent=red&footer=".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(
        bad.headers()["location"],
        "/app/example.com/settings?error=accent#report"
    );
    let res = call(
        &state,
        form(
            uri,
            "agency_name=Kettle+and+Co.&logo_url=https%3A%2F%2Fkettle.co%2Flogo.png&accent=%23123ABC&footer=hello%40kettle.co&powered_by=on".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let page = body_text(
        call(
            &state,
            get("/app/example.com/settings?saved=report", Some(&cookie)),
        )
        .await,
    )
    .await;
    assert!(page.contains(r#"value="Kettle and Co.""#) && page.contains("Saved. The report"));
    assert!(page.contains("Show Powered by Virling on reports"));
    let note = call(
        &state,
        form(
            "/app/example.com/report/note",
            "note=Shipped+the+pricing+page.&week=".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(
        note.headers()["location"],
        "/app/example.com/report?saved=note"
    );
    let body = body_text(call(&state, get("/app/example.com/report", Some(&cookie))).await).await;
    assert!(body.contains(r#"style="--accent:#123ABC""#));
    assert!(body.contains(r#"src="https://kettle.co/logo.png""#));
    assert!(body.contains("hello@kettle.co") && !body.contains("Set up branding"));
    assert!(
        body.contains("A note from Kettle and Co.") && body.contains("Shipped the pricing page.")
    );
    let saved = body_text(
        call(
            &state,
            get("/app/example.com/report?saved=note", Some(&cookie)),
        )
        .await,
    )
    .await;
    assert!(saved.contains("Saved your note."));

    let other = sign_in(&state, "other%40example.com").await;
    let link = || async {
        let page =
            body_text(call(&state, get("/app/example.com/settings", Some(&cookie))).await).await;
        page.find("http://localhost:8080/r/")
            .map(|i| page[i + 21..i + 21 + 67].to_string())
    };
    assert_eq!(link().await, None);
    let share = "/app/example.com/settings/share";
    call(&state, form(share, String::new(), Some(&cookie))).await;
    let first = link().await.unwrap();
    let res = call(&state, get(&first, None)).await;
    assert_eq!(res.status(), StatusCode::OK);
    let public = body_text(res).await;
    assert!(public.contains("Kettle and Co.") && public.contains("$98"));
    assert!(public.contains("Shipped the pricing page.") && !public.contains("Edit note"));
    assert_eq!(
        public.to_lowercase().matches("virling").count(),
        1,
        "only the Powered by line"
    );
    assert!(public.contains("Powered by <b>virling</b>"));
    assert!(public.contains(&format!(r#"href="{first}?week={older}""#)));
    call(
        &state,
        form(
            uri,
            "agency_name=Kettle+and+Co.&logo_url=&accent=&footer=".into(),
            Some(&cookie),
        ),
    )
    .await;
    let public = body_text(call(&state, get(&first, None)).await).await;
    assert!(
        !public.to_lowercase().contains("virling"),
        "no Virling branding with the line off"
    );
    assert_eq!(
        call(&state, form(share, String::new(), Some(&other)))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    call(&state, form(share, String::new(), Some(&cookie))).await;
    let second = link().await.unwrap();
    assert_ne!(first, second);
    assert_eq!(
        call(&state, get(&first, None)).await.status(),
        StatusCode::NOT_FOUND
    );
    call(
        &state,
        form(
            "/app/example.com/settings/unshare",
            String::new(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(link().await, None);
    assert_eq!(
        call(&state, get(&second, None)).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&state, get("/app/example.com/report", Some(&other)))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn manual_report_sends_are_limited_per_hour() {
    let (_dir, state, _store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    make_agency(&state).await;
    let send = "/app/example.com/report/send";
    for _ in 0..5 {
        let res = call(&state, form(send, "week=".into(), Some(&cookie))).await;
        assert_eq!(
            res.headers()["location"],
            "/app/example.com/report?error=none"
        );
    }
    let res = call(&state, form(send, "week=".into(), Some(&cookie))).await;
    assert_eq!(
        res.headers()["location"],
        "/app/example.com/report?error=limit"
    );
}

#[tokio::test]
async fn weekly_report_goes_out_once_per_week() {
    use crate::dashboard::schedule;
    let (_dir, state, store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    make_agency(&state).await;
    let site = site_id(&state).await;
    let monday = seed_last_week(&store, &site);
    crate::sync::rebuild_attribution(&state, Some(&site)).await;
    let before = sent(&state).len();
    let send = "/app/example.com/report/send";
    let res = call(&state, form(send, "week=".into(), Some(&cookie))).await;
    assert_eq!(
        res.headers()["location"],
        "/app/example.com/report?error=none"
    );
    let path = "/app/example.com/report/schedule";
    let bad = call(
        &state,
        form(
            path,
            "on=on&weekday=0&minute=540&recipients=nope&week=".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(
        bad.headers()["location"],
        "/app/example.com/report?error=recipients"
    );
    let ok = call(
        &state,
        form(
            path,
            "on=on&weekday=0&minute=540&recipients=client%40kettle.co%0Aops%40kettle.co&week="
                .into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(
        ok.headers()["location"],
        "/app/example.com/report?saved=schedule"
    );
    let page = body_text(call(&state, get("/app/example.com/report", Some(&cookie))).await).await;
    assert!(page.contains("Sent every Monday at 9:00 to <b>client@kettle.co</b> and 1 more."));

    // Saved just now, so this week's send time is still ahead or already skipped.
    let (s, _) = schedule::load(&state.db, &site).await.unwrap();
    assert_eq!(s.recipients, ["client@kettle.co", "ops@kettle.co"]);
    sqlx::query("UPDATE report_brands SET send_from = 0 WHERE site_id = ?")
        .bind(&site)
        .execute(&state.db)
        .await
        .unwrap();
    let at =
        time::PrimitiveDateTime::new(monday + time::Duration::days(7), time::macros::time!(9:01))
            .assume_utc();
    assert_eq!(schedule::tick(&state, at).await.unwrap(), 1);
    assert_eq!(
        schedule::tick(&state, at).await.unwrap(),
        0,
        "never twice for a week"
    );
    assert_eq!(
        schedule::tick(&state, at + time::Duration::hours(30))
            .await
            .unwrap(),
        0
    );
    let mails = sent(&state);
    assert_eq!(mails.len(), before + 2);
    let (to, subject, text) = &mails[before];
    assert_eq!(to, "client@kettle.co");
    assert!(subject.starts_with("Weekly revenue report for example.com"));
    assert!(
        text.contains("Revenue was $98 this week.") && text.contains("http://localhost:8080/r/")
    );
    let sent_at: Option<i64> =
        sqlx::query_scalar("SELECT sent_at FROM report_sends WHERE site_id = ? AND week = ?")
            .bind(&site)
            .bind(monday.to_string())
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert!(sent_at.is_some());

    let res = call(&state, form(send, "week=".into(), Some(&cookie))).await;
    assert_eq!(res.headers()["location"], "/app/example.com/report?sent=2");
    assert_eq!(
        sent(&state).len(),
        before + 4,
        "sending by hand always goes out"
    );
    let page =
        body_text(call(&state, get("/app/example.com/report?sent=2", Some(&cookie))).await).await;
    assert!(page.contains("Sent the report to 2 people."));
}

#[tokio::test]
async fn weekly_report_posts_to_slack() {
    use crate::dashboard::schedule;
    let (_dir, state, store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    make_agency(&state).await;
    let site = site_id(&state).await;
    let monday = seed_last_week(&store, &site);
    crate::sync::rebuild_attribution(&state, Some(&site)).await;
    let path = "/app/example.com/report/schedule";
    let bad = call(
        &state,
        form(
            path,
            "on=on&weekday=0&minute=540&recipients=&slack=https%3A%2F%2Fexample.com%2Fhook&week="
                .into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(
        bad.headers()["location"],
        "/app/example.com/report?error=slack"
    );
    let ok = call(
        &state,
        form(
            path,
            "on=on&weekday=0&minute=540&recipients=&slack=https%3A%2F%2Fhooks.slack.com%2Fservices%2FT1%2FB1%2Fx&week="
                .into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(
        ok.headers()["location"],
        "/app/example.com/report?saved=schedule",
        "Slack alone is enough"
    );
    let page = body_text(call(&state, get("/app/example.com/report", Some(&cookie))).await).await;
    assert!(page.contains("Sent every Monday at 9:00 to <b>Slack</b>."));

    let posts: Arc<std::sync::Mutex<Vec<serde_json::Value>>> = Arc::default();
    let seen = posts.clone();
    let app = axum::Router::new().fallback(move |body: axum::body::Bytes| {
        let seen = seen.clone();
        async move {
            seen.lock()
                .unwrap()
                .push(serde_json::from_slice(&body).unwrap());
            "ok"
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/hook", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    schedule::set_slack(&state, &site, Some(&url))
        .await
        .unwrap();
    sqlx::query("UPDATE report_brands SET send_from = 0 WHERE site_id = ?")
        .bind(&site)
        .execute(&state.db)
        .await
        .unwrap();
    let before = sent(&state).len();
    let at =
        time::PrimitiveDateTime::new(monday + time::Duration::days(7), time::macros::time!(9:01))
            .assume_utc();
    assert_eq!(schedule::tick(&state, at).await.unwrap(), 1);
    assert_eq!(sent(&state).len(), before, "no email without recipients");
    let posts = posts.lock().unwrap();
    let text = posts[0]["text"].as_str().unwrap();
    assert!(
        text.starts_with("*Weekly report for example.com*"),
        "{text}"
    );
    assert!(text.contains("|Open the full report>"));
}

#[tokio::test]
async fn personal_plan_gets_a_weekly_email_to_itself() {
    use crate::dashboard::schedule;
    let (_dir, state, store) = setup().await;
    let cookie = sign_in(&state, "me%40example.com").await;
    let site = site_id(&state).await;
    let monday = seed_last_week(&store, &site);
    crate::sync::rebuild_attribution(&state, Some(&site)).await;
    // An agency that switched to Personal keeps its old client recipients and branding.
    sqlx::query("INSERT INTO report_brands (site_id, agency_name, note, recipients) VALUES (?, 'Kettle', 'Hi there', 'client@kettle.co')")
        .bind(&site)
        .execute(&state.db)
        .await
        .unwrap();
    let page = body_text(call(&state, get("/app/example.com/report", Some(&cookie))).await).await;
    assert!(
        page.contains("<b>Weekly email</b>")
            && page.contains(r#"<div class="r2-name">virling</div>"#)
    );
    for gone in [
        "Send to client",
        "Edit note",
        "Kettle",
        "Hi there",
        "client@kettle.co",
        "Powered by",
    ] {
        assert!(!page.contains(gone), "{gone}");
    }
    let settings =
        body_text(call(&state, get("/app/example.com/settings", Some(&cookie))).await).await;
    assert!(!settings.contains("Agency name") && !settings.contains("Client link"));
    let ok = call(
        &state,
        form(
            "/app/example.com/report/schedule",
            "on=on&weekday=0&minute=540&recipients=&week=".into(),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(
        ok.headers()["location"],
        "/app/example.com/report?saved=schedule"
    );
    let (s, _) = schedule::load(&state.db, &site).await.unwrap();
    assert_eq!(s.recipients, ["me@example.com"]);
    sqlx::query(
        "UPDATE report_brands SET send_from = 0, recipients = 'client@kettle.co' WHERE site_id = ?",
    )
    .bind(&site)
    .execute(&state.db)
    .await
    .unwrap();
    let before = sent(&state).len();
    let at =
        time::PrimitiveDateTime::new(monday + time::Duration::days(7), time::macros::time!(9:00))
            .assume_utc()
            .max(time::OffsetDateTime::now_utc());
    assert_eq!(
        schedule::tick(&state, at + time::Duration::minutes(1))
            .await
            .unwrap(),
        1
    );
    let mails = sent(&state);
    assert_eq!(mails.len(), before + 1);
    let (to, _, text) = &mails[before];
    assert_eq!(to, "me@example.com", "never the old client");
    assert!(!text.contains("Kettle") && !text.contains("Hi there"));
}

#[tokio::test]
async fn report_email_renders_with_our_icons() {
    let (_dir, state, store) = setup().await;
    let site = site_id(&state).await;
    make_agency(&state).await;
    let monday = seed_last_week(&store, &site);
    crate::sync::rebuild_attribution(&state, Some(&site)).await;
    let s: crate::sites::Site = sqlx::query_as(
        "SELECT id, domain, timezone, cookieless, same_visit, return_minutes, sample_data, ignore_ips, track_revenue FROM sites WHERE id = ?",
    )
    .bind(&site)
    .fetch_one(&state.db)
    .await
    .unwrap();
    let r = crate::dashboard::report::view(&state, &s, monday, false)
        .await
        .unwrap();
    let (subject, text, html) =
        crate::dashboard::schedule::email(&r, "https://app.example", "https://app.example/r/t")
            .unwrap();
    assert!(subject.contains("example.com"));
    assert!(html.contains(r#"src="https://app.example/assets/icons/chatgpt.svg""#));
    assert!(
        html.contains("Open the full report") && html.contains(r#"href="https://app.example/r/t""#)
    );
    assert!(html.contains("Revenue was $98 this week.") && html.contains("Powered by"));
    assert!(
        !html.contains("<svg") && !html.contains("<script"),
        "no inline SVG or scripts in email"
    );
    assert!(text.contains("Where the money came from"));
    let icon = call(&state, get("/assets/icons/chatgpt.svg", None)).await;
    assert_eq!(icon.status(), StatusCode::OK);
    let glyph = call(&state, get("/assets/icons/glyph-direct.svg", None)).await;
    assert_eq!(glyph.status(), StatusCode::OK);
}
