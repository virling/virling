use super::*;

const DOMAIN: &str = "tallybird.app";

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/src/answers/fixtures/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn check(a: Assistant, file: &str) -> Found {
    let reply = a.reply(&fixture(file));
    assert!(reply.text.len() > 100, "{file} has text");
    analyze(&reply, &names("", DOMAIN), DOMAIN)
}

#[test]
fn openai_answers_are_read() {
    let f = check(Assistant::ChatGpt, "openai");
    assert!(f.mentioned);
    assert_eq!(f.position, Some(3));
    assert_eq!(f.named, 5);
    assert_eq!(f.cited, ["/pricing"]);
}

#[test]
fn anthropic_answers_are_read() {
    let f = check(Assistant::Claude, "anthropic");
    assert!(f.mentioned);
    assert_eq!(f.position, Some(1));
    assert_eq!(f.named, 4);
    assert_eq!(f.cited, ["/blog/net-30-explained", "/"]);
}

#[test]
fn perplexity_answers_are_read() {
    let f = check(Assistant::Perplexity, "perplexity");
    assert!(!f.mentioned);
    assert_eq!(f.position, None);
    assert_eq!(f.named, 4);
    assert_eq!(
        f.cited,
        ["/compare"],
        "a source can be cited without a mention"
    );
}

#[test]
fn gemini_answers_are_read() {
    let f = check(Assistant::Gemini, "gemini");
    assert!(f.mentioned);
    assert_eq!(f.position, Some(2));
    assert_eq!(f.named, 4);
    assert_eq!(f.cited, ["tallybird.app"], "Gemini only names the site");
}

#[test]
fn router_replies_carry_the_billed_cost() {
    assert_eq!(
        Reply::router(&fixture("openrouter-sonar")).cost,
        Some(0.005116)
    );
    assert_eq!(Reply::router(&json!({ "choices": [] })).cost, None);
}

#[test]
fn openrouter_answers_are_read() {
    let read = |file: &str| {
        let reply = Reply::router(&fixture(file));
        assert!(reply.text.len() > 100, "{file} has text");
        analyze(&reply, &names("", DOMAIN), DOMAIN)
    };
    let f = read("openrouter-chatgpt");
    assert_eq!((f.mentioned, f.position), (true, Some(1)));
    assert_eq!(f.cited, ["/features/payment-reminders"]);
    let f = read("openrouter-sonar");
    assert!(!f.mentioned);
    assert_eq!(f.cited, ["/compare"]);
    let f = read("openrouter-gemini");
    assert_eq!((f.mentioned, f.position), (true, Some(2)));
    assert_eq!(f.cited, ["tallybird.app"], "Gemini redirects give the site");
}

#[test]
fn mentions_are_whole_words() {
    let r = |t: &str| Reply {
        text: t.into(),
        ..Reply::default()
    };
    let n = names("Tallybird, Tally Bird", DOMAIN);
    assert!(!analyze(&r("Try tallybirds or Tallybirdy."), &n, DOMAIN).mentioned);
    assert!(analyze(&r("Tally Bird is fine."), &n, DOMAIN).mentioned);
    assert!(analyze(&r("See tallybird.app/pricing."), &n, DOMAIN).mentioned);
    let pieces = highlight("**Tallybird** beats tallybird.app?", &n);
    assert_eq!(
        pieces,
        [
            ("Tallybird".to_string(), true),
            (" beats ".to_string(), false),
            ("tallybird.app".to_string(), true),
            ("?".to_string(), false)
        ]
    );
}

#[test]
fn questions_and_costs() {
    assert_eq!(brand("www.tallybird.app"), "Tallybird");
    let q = suggest(
        DOMAIN,
        Some("Tallybird | Invoicing for freelancers"),
        &[
            "/".into(),
            "/features/payment-reminders".into(),
            "/blog/a/b".into(),
        ],
        &["invoice reminder app".into(), "tallybird".into()],
    );
    assert_eq!(q.len(), DEFAULT_QUESTIONS);
    assert_eq!(q[0], "What is the best tool for invoicing for freelancers?");
    assert_eq!(q[2], "What do you recommend for invoice reminder app?");
    assert_eq!(
        q[3],
        "Which tools for invoicing for freelancers handle payment reminders well?"
    );
    assert!(q.iter().all(|q| !q.to_lowercase().contains("tallybird")));
    assert_eq!(
        suggest(DOMAIN, None, &[], &[])[0],
        "What are the best alternatives to Tallybird?"
    );
    assert_eq!(
        auto_names(DOMAIN, Some("Tally Bird | Invoicing")),
        "Tallybird, Tally Bird, tallybird.app"
    );
    assert_eq!(auto_names(DOMAIN, None), "Tallybird, tallybird.app");
    let q = clean_questions(" a \n\nb\na\n");
    assert_eq!(q, ["a", "b"]);
    let many: String = (0..30).map(|i| format!("q{i}\n")).collect();
    assert_eq!(clean_questions(&many).len(), MAX_QUESTIONS);
    let cost = run_cost(8, &Assistant::ALL.map(Assistant::cost));
    assert!((cost - 0.1936).abs() < 1e-9, "{cost}");
    let keys = ServerKeys(
        [Some("sk-secret".into()), None, Some(String::new()), None],
        Some("sk-or-secret".into()),
    );
    assert_eq!(format!("{keys:?}"), "ServerKeys([openai, openrouter])");
    assert_eq!(keys.get(Assistant::Perplexity), None);
}

/// Serves the recorded replies; the Perplexity key is refused.
async fn mock() -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::post;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = std::sync::Arc::new(AtomicUsize::new(0));
    let reply = |file: &'static str, header: &'static str, want: &'static str| {
        let calls = calls.clone();
        post(move |h: HeaderMap| async move {
            calls.fetch_add(1, Ordering::Relaxed);
            if h.get(header).and_then(|v| v.to_str().ok()) == Some(want) {
                (StatusCode::OK, axum::Json(fixture(file)))
            } else {
                (
                    StatusCode::UNAUTHORIZED,
                    axum::Json(json!({ "error": { "message": "Invalid API key" } })),
                )
            }
        })
    };
    let app = axum::Router::new()
        .route(
            "/v1/responses",
            reply("openai", "authorization", "Bearer sk-test-openai"),
        )
        .route(
            "/v1/messages",
            reply("anthropic", "x-api-key", "sk-ant-test"),
        )
        .route(
            "/v1/agent",
            reply("perplexity", "authorization", "Bearer pplx-right"),
        )
        .route(
            "/v1beta/models/{model}",
            reply("gemini", "x-goog-api-key", "AIza-test"),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), calls)
}

#[tokio::test]
async fn an_openrouter_key_asks_for_assistants_without_their_own() {
    use axum::http::{HeaderMap, StatusCode};
    let f = crate::api::tests::fixture().await;
    let (state, db) = (&f.state, &f.state.db);
    let site: String = sqlx::query_scalar("SELECT id FROM sites WHERE domain = 'example.com'")
        .fetch_one(db)
        .await
        .unwrap();
    let questions: Vec<String> = (1..=5).map(|i| format!("Router {i}?")).collect();
    save_settings(db, &site, &questions, "Tallybird")
        .await
        .unwrap();
    save_key(state, &site, ROUTER, "sk-or-test").await.unwrap();
    assert_eq!(usable(state, &site).await.unwrap(), Assistant::ALL);
    let with_claude = AppState {
        config: std::sync::Arc::new(crate::app::Config {
            ai_keys: ServerKeys([None, Some("sk-ant-test".into()), None, None], None),
            ..(*state.config).clone()
        }),
        ..state.clone()
    };
    let routes: Vec<(Assistant, String, bool)> = keys_for(&with_claude, &site).await.unwrap();
    assert_eq!(
        routes.iter().map(|k| (k.0, k.2)).collect::<Vec<_>>(),
        [
            (Assistant::ChatGpt, true),
            (Assistant::Claude, false),
            (Assistant::Perplexity, true),
            (Assistant::Gemini, true)
        ],
        "a provider's own key comes first"
    );
    assert_eq!(routes[1].1, "sk-ant-test");
    assert_eq!(routes[0].1, "sk-or-test");

    let bodies = std::sync::Arc::new(Mutex::new(Vec::<Value>::new()));
    let seen = bodies.clone();
    let app = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(move |h: HeaderMap, axum::Json(body): axum::Json<Value>| {
            let seen = seen.clone();
            async move {
                let auth = h["authorization"].to_str().unwrap_or_default().to_string();
                let model = body["model"].as_str().unwrap_or_default().to_string();
                seen.lock().unwrap().push(body);
                if auth != "Bearer sk-or-test" {
                    let msg = format!("No auth credentials found for {auth}");
                    return (
                        StatusCode::UNAUTHORIZED,
                        axum::Json(json!({ "error": { "code": 401, "message": msg } })),
                    );
                }
                let file = match model.split('/').next() {
                    Some("perplexity") => "openrouter-sonar",
                    Some("google") => "openrouter-gemini",
                    _ => "openrouter-chatgpt",
                };
                (StatusCode::OK, axum::Json(fixture(file)))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    run_site(state, &site, &|a| {
        assert_eq!(a, None, "every assistant goes through OpenRouter");
        base.clone()
    })
    .await;
    let sent: Vec<Value> = std::mem::take(&mut *bodies.lock().unwrap());
    assert_eq!(sent.len(), 20);
    for a in Assistant::ALL {
        let b = sent
            .iter()
            .find(|b| b["model"] == a.router_model())
            .unwrap();
        assert_eq!(b["provider"]["only"].as_array().unwrap().len(), 1);
        assert_eq!(b["max_tokens"], MAX_TOKENS);
        if a == Assistant::Perplexity {
            assert!(b["tools"].is_null(), "Perplexity searches by itself");
            assert_eq!(b["web_search_options"]["search_context_size"], "low");
        } else {
            assert_eq!(b["tools"][0]["type"], "openrouter:web_search");
            assert_eq!(b["tools"][0]["parameters"]["engine"], "native");
        }
    }
    let today = today();
    let t = tallies(db, &site, today, today).await.unwrap();
    assert_eq!(t.len(), 4);
    assert!(t.iter().all(|r| r.1.answers == 5));
    let spent_once = spent(db).await.unwrap();
    let billed = 2.0 * 0.0104735 + 0.005116 + 0.0141478;
    assert!(
        (spent_once - 5.0 * billed).abs() < 1e-9,
        "the budget counts what the router billed: {spent_once}"
    );

    save_key(state, &site, ROUTER, "sk-or-wrong").await.unwrap();
    let fresh: Vec<String> = (1..=5).map(|i| format!("Wrong {i}?")).collect();
    save_settings(db, &site, &fresh, "").await.unwrap();
    assert!(claim(db, &site, true).await.unwrap());
    run_site(state, &site, &|_| base.clone()).await;
    assert_eq!(
        bodies.lock().unwrap().len(),
        4,
        "each assistant stops at once"
    );
    let (errors, all): (String, bool) =
        sqlx::query_as("SELECT run_errors, run_failed FROM ai_settings WHERE site_id = ?")
            .bind(&site)
            .fetch_one(db)
            .await
            .unwrap();
    assert!(all);
    assert_eq!(
        failures(&errors),
        "ChatGPT, Claude, Perplexity, Gemini (invalid key)"
    );
    assert!(
        claim(db, &site, true).await.unwrap(),
        "a run where every assistant failed gives run now back"
    );
    let error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM ai_keys WHERE provider = ?")
            .bind(ROUTER)
            .fetch_one(db)
            .await
            .unwrap();
    assert_eq!(
        error.as_deref(),
        Some("No auth credentials found for Bearer [key]")
    );
    assert_eq!(spent(db).await.unwrap(), spent_once);
}

#[tokio::test]
async fn out_of_credits_emails_the_operators_once() {
    assert_eq!(reason("Your credit balance is too low"), CREDITS);
    assert_eq!(reason("You exceeded your current quota"), CREDITS);
    assert_eq!(reason("Invalid API key"), "invalid key");
    assert_eq!(reason("Rate limit reached"), "rate limited");
    assert_eq!(reason("Gemini answered HTTP 500"), "provider error");
    assert_eq!(
        failures(
            "openai\tprovider out of credits\nanthropic\tinvalid key\ngemini\tprovider out of credits"
        ),
        "ChatGPT, Gemini (provider out of credits), Claude (invalid key)"
    );
    let f = crate::api::tests::fixture().await;
    sqlx::query("INSERT INTO admins (email, created_at) VALUES ('ops@example.com', 0)")
        .execute(&f.state.db)
        .await
        .unwrap();
    let sent = || match &*f.state.mailer {
        crate::mail::Mailer::Capture(m) => m.lock().unwrap().len(),
        _ => unreachable!(),
    };
    let before = sent();
    let out = [format!("openai\t{CREDITS}")];
    credits_alert(&f.state, &out, false).await.unwrap();
    credits_alert(&f.state, &out, false).await.unwrap();
    assert_eq!(sent(), before + 1, "once, not every run");
    credits_alert(&f.state, &[], true).await.unwrap();
    credits_alert(&f.state, &out, false).await.unwrap();
    assert_eq!(sent(), before + 2, "again after a run got answers");
}

#[tokio::test]
async fn the_daily_run_stores_answers_from_every_keyed_assistant() {
    let f = crate::api::tests::fixture().await;
    let (state, db) = (&f.state, &f.state.db);
    let site: String = sqlx::query_scalar("SELECT id FROM sites WHERE domain = 'example.com'")
        .fetch_one(db)
        .await
        .unwrap();
    let questions: Vec<String> = (1..=5).map(|i| format!("Question {i}?")).collect();
    save_settings(db, &site, &questions, "Tallybird")
        .await
        .unwrap();
    for (a, key) in [
        (Assistant::ChatGpt, "sk-test-openai"),
        (Assistant::Claude, "sk-ant-test"),
        (Assistant::Perplexity, "pplx-wrong"),
        (Assistant::Gemini, "AIza-test"),
    ] {
        save_key(state, &site, a.as_str(), key).await.unwrap();
    }
    let stored: Vec<u8> =
        sqlx::query_scalar("SELECT key_ciphertext FROM ai_keys WHERE provider = 'openai'")
            .fetch_one(db)
            .await
            .unwrap();
    assert!(
        !String::from_utf8_lossy(&stored).contains("sk-test"),
        "keys are encrypted"
    );

    let (base, calls) = mock().await;
    assert!(claim(db, &site, false).await.unwrap());
    assert!(!claim(db, &site, false).await.unwrap(), "once a week");
    save_every(db, &site, 1).await.unwrap();
    sqlx::query("UPDATE ai_settings SET run_day = run_day - 1 WHERE site_id = ?")
        .bind(&site)
        .execute(db)
        .await
        .unwrap();
    assert!(
        claim(db, &site, false).await.unwrap(),
        "daily runs the next day"
    );
    save_every(db, &site, 7).await.unwrap();
    run_site(state, &site, &|_| base.clone()).await;
    assert_eq!(
        calls.load(std::sync::atomic::Ordering::Relaxed),
        16,
        "a refused key stops at once"
    );

    let today = today();
    let t = tallies(db, &site, today, today).await.unwrap();
    let get = |p: &str| t.iter().find(|r| r.0 == p).map(|r| r.1.clone());
    let all = Some(Tally {
        answers: 5,
        mentioned: 5,
    });
    assert_eq!(get("openai"), all);
    assert_eq!(get("anthropic"), all);
    assert_eq!(get("gemini"), all);
    assert_eq!(get("perplexity"), None);
    let errors: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT provider, last_error FROM ai_keys ORDER BY provider")
            .fetch_all(db)
            .await
            .unwrap();
    assert_eq!(
        errors[3],
        ("perplexity".into(), Some("Invalid API key".into()))
    );
    assert!(
        errors
            .iter()
            .filter(|e| e.0 != "perplexity")
            .all(|e| e.1.is_none())
    );

    let rows = latest(db, &site, Assistant::ChatGpt, today - 29, today)
        .await
        .unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(
        (rows[0].answers, rows[0].mentioned, rows[0].position),
        (1, 1, Some(3))
    );
    assert!(
        rows[0]
            .answer
            .starts_with("Here are strong invoicing tools")
    );

    let spent_once = spent(db).await.unwrap();
    assert!((spent_once - 0.111).abs() < 1e-9, "{spent_once}");
    run_site(state, &site, &|_| base.clone()).await;
    let t = tallies(db, &site, today, today).await.unwrap();
    assert_eq!(
        t.iter().map(|r| r.1.answers).sum::<i64>(),
        15,
        "a rerun replaces the day's answers"
    );
    assert_eq!(
        calls.load(std::sync::atomic::Ordering::Relaxed),
        17,
        "the same question is asked once a day"
    );
    assert_eq!(spent(db).await.unwrap(), spent_once);

    // On the hosted service only server keys count, and the budget pauses runs.
    let hosted = AppState {
        config: std::sync::Arc::new(crate::app::Config {
            hosted: true,
            ai_keys: ServerKeys([Some("sk-test-openai".into()), None, None, None], None),
            ai_budget_usd: Some(spent_once + 0.025),
            billing: None,
            self_track_site: None,
            appsumo: None,
            ..(*state.config).clone()
        }),
        ..state.clone()
    };
    assert!(
        paid(state, &site).await.unwrap(),
        "self-hosted runs every site"
    );
    assert!(!paid(&hosted, &site).await.unwrap());
    assert!(
        usable(&hosted, &site).await.unwrap().is_empty(),
        "free sites skip"
    );
    for plan in ["founding", "paid"] {
        sqlx::query("UPDATE accounts SET plan = ?")
            .bind(plan)
            .execute(db)
            .await
            .unwrap();
        assert!(paid(&hosted, &site).await.unwrap(), "{plan}");
    }
    assert_eq!(usable(&hosted, &site).await.unwrap(), [Assistant::ChatGpt]);
    let fresh: Vec<String> = (1..=5).map(|i| format!("Another {i}?")).collect();
    save_settings(db, &site, &fresh, "").await.unwrap();
    run_site(&hosted, &site, &|_| base.clone()).await;
    assert_eq!(
        calls.load(std::sync::atomic::Ordering::Relaxed),
        19,
        "two questions fit the budget"
    );
    for _ in 0..MANUAL_PER_DAY {
        assert!(claim(db, &site, true).await.unwrap());
    }
    assert!(
        !claim(db, &site, true).await.unwrap(),
        "manual runs are limited"
    );
}
