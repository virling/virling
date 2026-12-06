use super::*;

#[test]
fn client_metadata_documents_are_checked() {
    const DOC: &str = "https://app.example.com/oauth/client.json";
    assert!(metadata_url(DOC));
    for bad in [
        "http://app.example.com/client.json",
        "https://app.example.com",
        "https://app.example.com/",
        "https://203.0.113.9/client.json",
        "https://[2001:db8::1]/client.json",
        "https://user@app.example.com/client.json",
        "https://app.example.com/client.json#x",
        "https://app.example.com/a/../client.json",
        "https://APP.example.com/client.json",
        "9d6c0b1e-0000-4000-8000-000000000000",
    ] {
        assert!(!metadata_url(bad), "{bad}");
    }

    let doc = json!({ "client_id": DOC, "client_name": " Example ", "redirect_uris": [CALLBACK, "http://127.0.0.1:3000/cb"], "token_endpoint_auth_method": "none" });
    assert_eq!(
        from_document(DOC, &doc),
        Some((
            "Example".into(),
            vec![CALLBACK.into(), "http://127.0.0.1:3000/cb".into()]
        ))
    );
    let with = |k: &str, v: Value| {
        let mut d = doc.clone();
        d[k] = v;
        from_document(DOC, &d)
    };
    assert_eq!(
        with("client_id", json!("https://app.example.com/other.json")),
        None
    );
    assert_eq!(with("client_name", json!("")), None);
    assert_eq!(with("client_name", Value::Null), None);
    assert_eq!(with("redirect_uris", json!([])), None);
    assert_eq!(
        with("redirect_uris", json!(["http://evil.example/cb"])),
        None
    );
    assert_eq!(with("redirect_uris", json!([CALLBACK, 7])), None);
    assert_eq!(
        with("token_endpoint_auth_method", json!("private_key_jwt")),
        None
    );
    assert_eq!(from_document(DOC, &json!("not an object")), None);

    assert_eq!(max_age(""), 3600);
    assert_eq!(max_age("public, max-age=600"), 600);
    assert_eq!(max_age("Max-Age=999999999"), 86_400);
    assert_eq!(max_age("max-age=600, no-store"), 0);
    assert_eq!(max_age("no-cache"), 0);
    assert_eq!(max_age("max-age=x"), 0);
}

#[tokio::test]
async fn metadata_document_clients_sign_in() {
    const DOC: &str = "https://app.example.com/oauth/client.json";
    let f = https().await;
    let cookie = session(&f.state, &f.account).await;
    let page = |client: &str| {
        let (state, cookie) = (f.state.clone(), cookie.clone());
        let q = query(&enc(client), "");
        async move { send(&state, get(&format!("/oauth/authorize?{q}"), Some(&cookie))).await }
    };

    for (client, message) in [
        (
            "https://localhost/oauth/client.json",
            "could not read this app",
        ),
        ("https://127.0.0.1/oauth/client.json", "not registered"),
    ] {
        let res = page(client).await;
        assert_eq!(res.status(), StatusCode::BAD_REQUEST, "{client}");
        assert!(body(res).await.contains(message), "{client}");
    }

    sqlx::query("INSERT INTO oauth_clients (id, name, redirect_uris, created_at, refresh_at) VALUES (?, 'Example', ?, ?, ?)")
        .bind(DOC)
        .bind(CALLBACK)
        .bind(now())
        .bind(now() + 3600)
        .execute(&f.state.db)
        .await
        .unwrap();
    let res = page(DOC).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert!(body(res).await.contains("wants read&#8209;only access"));
    let code = allow(&f.state, &cookie, &enc(DOC)).await;
    let (status, t) = token_req(&f.state, exchange_body(&enc(DOC), &code, VERIFIER)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        t["access_token"]
            .as_str()
            .unwrap()
            .starts_with(ACCESS_PREFIX)
    );
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM oauth_clients")
        .fetch_one(&f.state.db)
        .await
        .unwrap();
    assert_eq!(n, 1, "one row per client, not per connection");
}

#[tokio::test]
async fn authorize_rejects_bad_requests() {
    let f = https().await;
    let client = client(&f.state).await;
    let cookie = session(&f.state, &f.account).await;
    let page = |q: String| {
        let state = f.state.clone();
        let cookie = cookie.clone();
        async move { send(&state, get(&format!("/oauth/authorize?{q}"), Some(&cookie))).await }
    };

    let res = page(query("unknown", "")).await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST, "unknown client");
    assert!(body(res).await.contains("not registered"));
    let wrong = query(&client, "").replace(&enc(CALLBACK), &enc("https://evil.example/cb"));
    let res = page(wrong).await;
    assert_eq!(
        res.status(),
        StatusCode::BAD_REQUEST,
        "wrong redirect is never followed"
    );
    assert!(res.headers().get(header::LOCATION).is_none());
    assert!(body(res).await.contains("return address"));

    for (q, error) in [
        (
            query(&client, "").replace("response_type=code", "response_type=token"),
            "unsupported_response_type",
        ),
        (
            query(&client, "").replace("S256", "plain"),
            "invalid_request",
        ),
        (query(&client, "").replace(CHALLENGE, ""), "invalid_request"),
        (
            query(&client, "").replace(&enc(RESOURCE), &enc("https://other.example/mcp")),
            "invalid_target",
        ),
    ] {
        let res = page(q).await;
        assert_eq!(res.status(), StatusCode::SEE_OTHER);
        let to = location(&res);
        assert!(to.starts_with(CALLBACK));
        assert_eq!(param(&to, "error").as_deref(), Some(error));
        assert_eq!(param(&to, "state").as_deref(), Some("xyz"));
    }

    let res = page(query(&client, "")).await;
    assert_eq!(res.status(), StatusCode::OK);
    let html = body(res).await;
    assert!(
        html.contains("Claude at claude.ai wants read&#8209;only access to your Virling sites")
            && !html.contains("Unverified app")
    );
    assert!(
        html.contains("<b>claude.ai</b>"),
        "the redirect host is shown"
    );
    assert!(html.contains("me@example.com"));
    assert!(html.contains(r#"value="allow">Allow</button>"#));
    assert!(html.contains(r#"value="cancel">Cancel</button>"#));

    let res = send(
        &f.state,
        form(
            "/oauth/authorize",
            query(&client, "&decision=cancel"),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(
        param(&location(&res), "error").as_deref(),
        Some("access_denied")
    );
    assert!(param(&location(&res), "code").is_none());
}

#[tokio::test]
async fn team_members_cannot_allow() {
    let f = https().await;
    let client = client(&f.state).await;
    let member = crate::sites::find_or_create_account(&f.state.db, "member@example.com")
        .await
        .unwrap();
    sqlx::query("INSERT INTO members (account_id, org_id, created_at) VALUES (?, ?, 0)")
        .bind(&member)
        .bind(&f.account)
        .execute(&f.state.db)
        .await
        .unwrap();
    let cookie = session(&f.state, &member).await;
    let uri = format!("/oauth/authorize?{}", query(&client, ""));
    let html = body(send(&f.state, get(&uri, Some(&cookie))).await).await;
    assert!(html.contains("Ask the account owner") && !html.contains(">Allow<"));
    let res = send(
        &f.state,
        form(
            "/oauth/authorize",
            query(&client, "&decision=allow"),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(
        param(&location(&res), "error").as_deref(),
        Some("access_denied")
    );
}

#[tokio::test]
async fn code_exchange_needs_the_verifier_client_and_redirect() {
    let f = https().await;
    let client = client(&f.state).await;
    let other = self::client(&f.state).await;
    let cookie = session(&f.state, &f.account).await;
    let wrong_verifier = "x".repeat(43);
    for body in [
        exchange_body(&client, "CODE", &wrong_verifier),
        exchange_body(&other, "CODE", VERIFIER),
        exchange_body(&client, "CODE", VERIFIER)
            .replace(&enc(CALLBACK), &enc("https://claude.ai/other")),
    ] {
        let code = allow(&f.state, &cookie, &client).await;
        let (status, e) = token_req(&f.state, body.replace("CODE", &code)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(e["error"], "invalid_grant");
        let (status, _) = token_req(&f.state, exchange_body(&client, &code, VERIFIER)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "a failed code is used up");
    }

    let code = allow(&f.state, &cookie, &client).await;
    sqlx::query("UPDATE oauth_codes SET expires_at = 0")
        .execute(&f.state.db)
        .await
        .unwrap();
    let (_, e) = token_req(&f.state, exchange_body(&client, &code, VERIFIER)).await;
    assert_eq!(e["error"], "invalid_grant", "expired code");

    let code = allow(&f.state, &cookie, &client).await;
    let body = exchange_body(&client, &code, VERIFIER);
    let (_, e) = token_req(
        &f.state,
        body.replace(&enc(RESOURCE), &enc("https://other.example/mcp")),
    )
    .await;
    assert_eq!(e["error"], "invalid_target");
    let (_, e) = token_req(&f.state, body.replace("authorization_code", "password")).await;
    assert_eq!(e["error"], "unsupported_grant_type");
    let (status, t) = token_req(&f.state, body.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(t["token_type"], "Bearer");
    assert_eq!(t["expires_in"], 3600);
    assert_eq!(t["scope"], "read");
    assert!(t["access_token"].as_str().unwrap().starts_with("vo_"));
    assert!(t["refresh_token"].as_str().unwrap().starts_with("vr_"));
    let (_, e) = token_req(&f.state, body).await;
    assert_eq!(e["error"], "invalid_grant", "a code works once");

    let stored: Vec<(String, String)> =
        sqlx::query_as("SELECT access_hash, refresh_hash FROM oauth_grants")
            .fetch_all(&f.state.db)
            .await
            .unwrap();
    assert_eq!(
        stored,
        [(
            hash_token(t["access_token"].as_str().unwrap()),
            hash_token(t["refresh_token"].as_str().unwrap())
        )],
        "only hashes are stored"
    );
}

#[tokio::test]
async fn refresh_tokens_rotate_and_reuse_revokes() {
    let f = https().await;
    let (client, access, refresh) = tokens(&f).await;
    let (status, t) = token_req(&f.state, refresh_body(&client, &refresh)).await;
    assert_eq!(status, StatusCode::OK);
    let (access2, refresh2) = (
        t["access_token"].as_str().unwrap().to_string(),
        t["refresh_token"].as_str().unwrap().to_string(),
    );
    assert_ne!(refresh2, refresh);
    assert_eq!(mcp(&f.state, Some(&access2)).await.status(), StatusCode::OK);
    assert_eq!(
        mcp(&f.state, Some(&access)).await.status(),
        StatusCode::UNAUTHORIZED,
        "the old access token is replaced"
    );
    let (_, e) = token_req(&f.state, refresh_body("someone-else", &refresh2)).await;
    assert_eq!(
        e["error"], "invalid_grant",
        "another client's refresh token"
    );

    let (status, e) = token_req(&f.state, refresh_body(&client, &refresh)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        e["error"], "invalid_grant",
        "a rotated refresh token is dead"
    );
    assert_eq!(
        mcp(&f.state, Some(&access2)).await.status(),
        StatusCode::UNAUTHORIZED,
        "reusing it revokes the grant"
    );
    let (_, e) = token_req(&f.state, refresh_body(&client, &refresh2)).await;
    assert_eq!(e["error"], "invalid_grant");

    let (client, _, refresh) = tokens(&f).await;
    sqlx::query("UPDATE oauth_grants SET refresh_expires_at = 0 WHERE revoked_at IS NULL")
        .execute(&f.state.db)
        .await
        .unwrap();
    let (_, e) = token_req(&f.state, refresh_body(&client, &refresh)).await;
    assert_eq!(e["error"], "invalid_grant", "expired refresh token");
}

const MCP_HOST: &str = "mcp.example.com";
const MCP_RESOURCE: &str = "https://mcp.example.com/mcp";

async fn with_mcp_host() -> Fixture {
    let mut f = https().await;
    f.state.config = Arc::new(Config {
        mcp_url: Some("https://mcp.example.com".into()),
        ..(*f.state.config).clone()
    });
    f
}

fn on_host(host: &str, req: Request<Body>) -> Request<Body> {
    let (mut parts, body) = req.into_parts();
    parts.headers.insert(header::HOST, host.parse().unwrap());
    Request::from_parts(parts, body)
}

async fn mcp_on(state: &AppState, host: &str, token: Option<&str>) -> Response {
    let mut req = Request::post("/mcp").header("content-type", "application/json");
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "list_sites", "arguments": {} } });
    let req = req.body(Body::from(call.to_string())).unwrap();
    send(state, on_host(host, req)).await
}

#[tokio::test]
async fn mcp_host_serves_only_the_endpoint_and_its_metadata() {
    let f = with_mcp_host().await;
    for path in [
        "/",
        "/app",
        "/auth/login",
        "/oauth/authorize",
        "/oauth/token",
        "/.well-known/oauth-authorization-server",
        "/api/v1/sites",
    ] {
        let res = send(&f.state, on_host(MCP_HOST, get(path, None))).await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND, "{path}");
        assert!(res.headers().get(header::SET_COOKIE).is_none(), "{path}");
    }
    for path in [
        "/.well-known/oauth-protected-resource",
        "/.well-known/oauth-protected-resource/mcp",
    ] {
        let (code, m) = json_of(send(&f.state, on_host(MCP_HOST, get(path, None))).await).await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(m["resource"], MCP_RESOURCE);
        assert_eq!(
            m["authorization_servers"],
            json!(["https://stats.example.com"])
        );
    }
    let (_, m) = json_of(
        send(
            &f.state,
            get("/.well-known/oauth-protected-resource/mcp", None),
        )
        .await,
    )
    .await;
    assert_eq!(m["resource"], RESOURCE, "the base host is unchanged");

    let res = mcp_on(&f.state, MCP_HOST, None).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        www_authenticate(&res),
        r#"Bearer resource_metadata="https://mcp.example.com/.well-known/oauth-protected-resource/mcp", scope="read""#
    );
    let res = mcp_on(&f.state, "stats.example.com", None).await;
    assert_eq!(
        www_authenticate(&res),
        format!(r#"Bearer resource_metadata="{METADATA}", scope="read""#)
    );
}

#[tokio::test]
async fn tokens_are_bound_to_the_requested_audience() {
    let f = with_mcp_host().await;
    let client = client(&f.state).await;
    let cookie = session(&f.state, &f.account).await;
    let swap = |s: String| s.replace(&enc(RESOURCE), &enc(MCP_RESOURCE));
    let res = send(
        &f.state,
        form(
            "/oauth/authorize",
            swap(query(&client, "&decision=allow")),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let code = param(&location(&res), "code").unwrap();
    let (status, t) = token_req(&f.state, swap(exchange_body(&client, &code, VERIFIER))).await;
    assert_eq!(status, StatusCode::OK, "{t}");
    let access = t["access_token"].as_str().unwrap();
    assert_eq!(
        mcp_on(&f.state, MCP_HOST, Some(access)).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        mcp_on(&f.state, "stats.example.com", Some(access))
            .await
            .status(),
        StatusCode::UNAUTHORIZED,
        "an mcp audience token is not valid on the base host"
    );

    let (_, base_access, _) = tokens(&f).await;
    assert_eq!(
        mcp_on(&f.state, "stats.example.com", Some(&base_access))
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        mcp_on(&f.state, MCP_HOST, Some(&base_access))
            .await
            .status(),
        StatusCode::OK
    );

    let other = exchange_body(&client, "x", VERIFIER)
        .replace(&enc(RESOURCE), &enc("https://other.example/mcp"));
    let (_, e) = token_req(&f.state, other).await;
    assert_eq!(e["error"], "invalid_target");
}

#[tokio::test]
async fn mcp_answers_401_with_the_metadata_pointer() {
    let f = https().await;
    let res = mcp(&f.state, None).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        www_authenticate(&res),
        format!(r#"Bearer resource_metadata="{METADATA}", scope="read""#)
    );
    for bad in ["vo_nope", "vk_nope", "garbage"] {
        let res = mcp(&f.state, Some(bad)).await;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            www_authenticate(&res),
            format!(
                r#"Bearer resource_metadata="{METADATA}", scope="read", error="invalid_token""#
            )
        );
    }
    assert_eq!(
        mcp(&f.state, Some(&f.key)).await.status(),
        StatusCode::OK,
        "API keys still work"
    );

    let (_, access, _) = tokens(&f).await;
    assert_eq!(mcp(&f.state, Some(&access)).await.status(), StatusCode::OK);
    let req = Request::get("/api/v1/sites")
        .header("authorization", format!("Bearer {access}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        send(&f.state, req).await.status(),
        StatusCode::UNAUTHORIZED,
        "OAuth tokens are only for the MCP endpoint"
    );

    sqlx::query("UPDATE oauth_grants SET resource = 'https://other.example/mcp'")
        .execute(&f.state.db)
        .await
        .unwrap();
    assert_eq!(
        mcp(&f.state, Some(&access)).await.status(),
        StatusCode::UNAUTHORIZED,
        "wrong audience"
    );
    sqlx::query("UPDATE oauth_grants SET resource = ?, access_expires_at = 0")
        .bind(RESOURCE)
        .execute(&f.state.db)
        .await
        .unwrap();
    assert_eq!(
        mcp(&f.state, Some(&access)).await.status(),
        StatusCode::UNAUTHORIZED,
        "expired access token"
    );
}

#[tokio::test]
async fn full_flow_from_sign_in_to_revoke() {
    let f = https().await;
    let client = client(&f.state).await;
    let authorize = format!("/oauth/authorize?{}", query(&client, ""));

    let res = send(&f.state, get(&authorize, None)).await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert_eq!(location(&res), "/login");
    let next = res.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(next.contains("HttpOnly") && next.contains("Secure"));
    let next = next.split(';').next().unwrap().to_string();

    send(
        &f.state,
        form("/login", "email=me%40example.com".into(), None),
    )
    .await;
    let mail = match &*f.state.mailer {
        crate::mail::Mailer::Capture(m) => m.lock().unwrap().last().unwrap().2.clone(),
        _ => unreachable!(),
    };
    let token = mail
        .split("https://stats.example.com/auth/verify?token=")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_string();
    let res = send(
        &f.state,
        form("/auth/verify", format!("token={token}"), Some(&next)),
    )
    .await;
    assert_eq!(location(&res), authorize, "back to the consent page");
    let cookies: Vec<&str> = res
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap())
        .collect();
    assert!(cookies.iter().any(|c| c.starts_with("virling_next=;")));
    let cookie = cookies
        .iter()
        .find(|c| c.starts_with(auth::SESSION_COOKIE))
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    let res = send(&f.state, get(&authorize, Some(&cookie))).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert!(
        body(res)
            .await
            .contains("Claude at claude.ai wants read&#8209;only access")
    );
    let code = allow(&f.state, &cookie, &client).await;
    let (_, t) = token_req(&f.state, exchange_body(&client, &code, VERIFIER)).await;
    let access = t["access_token"].as_str().unwrap();

    let res = mcp(&f.state, Some(access)).await;
    assert_eq!(res.status(), StatusCode::OK);
    let (_, r) = json_of(res).await;
    assert_eq!(
        r["result"]["structuredContent"]["sites"][0]["domain"],
        "example.com"
    );

    let page = body(send(&f.state, get("/app/example.com/account", Some(&cookie))).await).await;
    assert!(page.contains("Connected apps") && page.contains("1 connected"));
    assert!(page.contains("<b>Claude</b> <span class=\"mono small\">claude.ai</span>"));
    assert!(page.contains("Connected just now. Used just now."));
    let id: String = sqlx::query_scalar("SELECT id FROM oauth_grants")
        .fetch_one(&f.state.db)
        .await
        .unwrap();
    let res = send(
        &f.state,
        form(
            "/app/example.com/account/apps/revoke",
            format!("id={id}"),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(location(&res), "/app/example.com/account#apps");
    let res = mcp(&f.state, Some(access)).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "revoked");
    assert!(www_authenticate(&res).contains(r#"error="invalid_token""#));
    let page = body(send(&f.state, get("/app/example.com/account", Some(&cookie))).await).await;
    assert!(page.contains("No apps yet"));
}
