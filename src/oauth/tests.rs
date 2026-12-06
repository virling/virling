use std::sync::Arc;

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::Request;
use tower::ServiceExt;

use super::*;
use crate::api::tests::{Fixture, fixture};
use crate::app::router;

mod flows;

#[test]
fn known_hosts_match_whole_labels() {
    assert!(known_host("claude.ai"));
    assert!(known_host("api.chatgpt.com"));
    assert!(!known_host("evilclaude.ai"));
    assert!(!known_host("claude.ai.example.com"));
    assert!(!known_host("attacker.example.com"));
}

const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const CALLBACK: &str = "https://claude.ai/api/mcp/auth_callback";
const RESOURCE: &str = "https://stats.example.com/mcp";
const METADATA: &str = "https://stats.example.com/.well-known/oauth-protected-resource/mcp";

async fn https() -> Fixture {
    let mut f = fixture().await;
    f.state.config = Arc::new(Config {
        base_url: "https://stats.example.com".into(),
        ..(*f.state.config).clone()
    });
    f
}

async fn send(state: &AppState, req: Request<Body>) -> Response {
    send_from(state, req, 7).await
}

async fn send_from(state: &AppState, req: Request<Body>, ip: u8) -> Response {
    router(state.clone())
        .layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, ip], 5555))))
        .oneshot(req)
        .await
        .unwrap()
}

async fn body(res: Response) -> String {
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

async fn json_of(res: Response) -> (StatusCode, Value) {
    let status = res.status();
    (status, serde_json::from_str(&body(res).await).unwrap())
}

fn form(uri: &str, body: String, cookie: Option<&str>) -> Request<Body> {
    let mut b = Request::post(uri).header("content-type", "application/x-www-form-urlencoded");
    if let Some(c) = cookie {
        b = b.header("cookie", c);
    }
    b.body(Body::from(body)).unwrap()
}

fn get(uri: &str, cookie: Option<&str>) -> Request<Body> {
    let mut b = Request::get(uri);
    if let Some(c) = cookie {
        b = b.header("cookie", c);
    }
    b.body(Body::empty()).unwrap()
}

fn enc(v: &str) -> String {
    url::form_urlencoded::byte_serialize(v.as_bytes()).collect()
}

fn location(res: &Response) -> String {
    res.headers()[header::LOCATION]
        .to_str()
        .unwrap()
        .to_string()
}

fn param(location: &str, name: &str) -> Option<String> {
    Url::parse(location)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
}

async fn register_client(state: &AppState, redirects: Value) -> (StatusCode, Value) {
    register_from(state, redirects, 7).await
}

async fn register_from(state: &AppState, redirects: Value, ip: u8) -> (StatusCode, Value) {
    let req = Request::post("/oauth/register")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({ "client_name": "Claude", "redirect_uris": redirects, "token_endpoint_auth_method": "none" })
                .to_string(),
        ))
        .unwrap();
    json_of(send_from(state, req, ip).await).await
}

async fn client(state: &AppState) -> String {
    let (code, c) = register_client(state, json!([CALLBACK])).await;
    assert_eq!(code, StatusCode::CREATED);
    c["client_id"].as_str().unwrap().to_string()
}

async fn session(state: &AppState, account: &str) -> String {
    let res = auth::start_session(state, account).await.unwrap();
    let c = res.headers()[header::SET_COOKIE].to_str().unwrap();
    c.split(';').next().unwrap().to_string()
}

fn query(client: &str, extra: &str) -> String {
    format!(
        "response_type=code&client_id={client}&redirect_uri={}&code_challenge={CHALLENGE}&code_challenge_method=S256&state=xyz&scope=read&resource={}{extra}",
        enc(CALLBACK),
        enc(RESOURCE)
    )
}

/// Allows the app on the consent form and returns the code.
async fn allow(state: &AppState, cookie: &str, client: &str) -> String {
    let res = send(
        state,
        form(
            "/oauth/authorize",
            query(client, "&decision=allow"),
            Some(cookie),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    let to = location(&res);
    assert!(to.starts_with(CALLBACK), "{to}");
    assert_eq!(param(&to, "state").as_deref(), Some("xyz"));
    assert_eq!(
        param(&to, "iss").as_deref(),
        Some("https://stats.example.com")
    );
    param(&to, "code").unwrap()
}

async fn token_req(state: &AppState, body: String) -> (StatusCode, Value) {
    json_of(send(state, form("/oauth/token", body, None)).await).await
}

fn exchange_body(client: &str, code: &str, verifier: &str) -> String {
    format!(
        "grant_type=authorization_code&client_id={client}&code={code}&code_verifier={verifier}&redirect_uri={}&resource={}",
        enc(CALLBACK),
        enc(RESOURCE)
    )
}

fn refresh_body(client: &str, refresh: &str) -> String {
    format!(
        "grant_type=refresh_token&client_id={client}&refresh_token={refresh}&resource={}",
        enc(RESOURCE)
    )
}

/// Tokens for a new grant: (client, access, refresh).
async fn tokens(f: &Fixture) -> (String, String, String) {
    let client = client(&f.state).await;
    let cookie = session(&f.state, &f.account).await;
    let code = allow(&f.state, &cookie, &client).await;
    let (status, t) = token_req(&f.state, exchange_body(&client, &code, VERIFIER)).await;
    assert_eq!(status, StatusCode::OK, "{t}");
    let s = |k: &str| t[k].as_str().unwrap().to_string();
    (client, s("access_token"), s("refresh_token"))
}

async fn mcp(state: &AppState, token: Option<&str>) -> Response {
    let mut req = Request::post("/mcp").header("content-type", "application/json");
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "list_sites", "arguments": {} } });
    send(state, req.body(Body::from(call.to_string())).unwrap()).await
}

fn www_authenticate(res: &Response) -> &str {
    res.headers()[header::WWW_AUTHENTICATE].to_str().unwrap()
}

#[test]
fn pkce_uses_s256_and_base64url() {
    assert_eq!(base64url(b""), "");
    assert_eq!(base64url(b"f"), "Zg");
    assert_eq!(base64url(b"fo"), "Zm8");
    assert_eq!(base64url(b"foo"), "Zm9v");
    assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
    assert!(pkce_ok(VERIFIER, CHALLENGE), "RFC 7636 appendix B");
    assert!(!pkce_ok(VERIFIER, VERIFIER), "plain is not accepted");
    assert!(!pkce_ok("short", &base64url(&Sha256::digest(b"short"))));
    assert!(valid_challenge(CHALLENGE) && !valid_challenge("abc"));
}

#[test]
fn redirect_uris_match_exactly_except_loopback_ports() {
    assert!(redirect_matches(CALLBACK, CALLBACK));
    for other in [
        "https://claude.ai/api/mcp/auth_callback/",
        "https://claude.ai/api/mcp/auth_callback?x=1",
        "https://claude.ai:8443/api/mcp/auth_callback",
        "https://evil.example/api/mcp/auth_callback",
        "HTTPS://claude.ai/api/mcp/auth_callback",
    ] {
        assert!(!redirect_matches(CALLBACK, other), "{other}");
    }
    assert!(redirect_matches(
        "http://localhost:3118/callback",
        "http://localhost:50123/callback"
    ));
    assert!(redirect_matches(
        "http://127.0.0.1/callback",
        "http://127.0.0.1:50123/callback"
    ));
    assert!(!redirect_matches(
        "http://localhost:3118/callback",
        "http://localhost:3118/other"
    ));
    assert!(valid_redirect(CALLBACK) && valid_redirect("http://localhost:1/cb"));
    for bad in [
        "http://claude.ai/cb",
        "https://claude.ai/cb#frag",
        "myapp://cb",
        "javascript:alert(1)",
        "not a url",
    ] {
        assert!(!valid_redirect(bad), "{bad}");
    }
}

#[tokio::test]
async fn serves_metadata_only_on_https() {
    let f = https().await;
    for path in [
        "/.well-known/oauth-protected-resource",
        "/.well-known/oauth-protected-resource/mcp",
    ] {
        let (code, m) = json_of(send(&f.state, get(path, None)).await).await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(m["resource"], RESOURCE);
        assert_eq!(
            m["authorization_servers"],
            json!(["https://stats.example.com"])
        );
        assert_eq!(m["scopes_supported"], json!(["read"]));
    }
    let (_, m) = json_of(
        send(
            &f.state,
            get("/.well-known/oauth-authorization-server", None),
        )
        .await,
    )
    .await;
    assert_eq!(m["issuer"], "https://stats.example.com");
    assert_eq!(
        m["authorization_endpoint"],
        "https://stats.example.com/oauth/authorize"
    );
    assert_eq!(m["token_endpoint"], "https://stats.example.com/oauth/token");
    assert_eq!(m["jwks_uri"], "https://stats.example.com/oauth/jwks");
    assert_eq!(
        m["registration_endpoint"],
        "https://stats.example.com/oauth/register"
    );
    assert_eq!(m["code_challenge_methods_supported"], json!(["S256"]));
    assert_eq!(m["token_endpoint_auth_methods_supported"], json!(["none"]));
    assert_eq!(m["authorization_response_iss_parameter_supported"], true);
    assert_eq!(m["client_id_metadata_document_supported"], true);

    let plain = fixture().await;
    for path in [
        "/.well-known/oauth-protected-resource/mcp",
        "/.well-known/oauth-authorization-server",
        "/oauth/authorize",
    ] {
        let res = send(&plain.state, get(path, None)).await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND, "{path}");
    }
    let res = mcp(&plain.state, None).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(www_authenticate(&res), "Bearer");

    let mut path = fixture().await;
    path.state.config = Arc::new(Config {
        base_url: "https://example.com/virling".into(),
        ..(*path.state.config).clone()
    });
    let res = send(
        &path.state,
        get("/.well-known/oauth-authorization-server", None),
    )
    .await;
    assert_eq!(
        res.status(),
        StatusCode::NOT_FOUND,
        "no sign-in under a path"
    );
    assert_eq!(www_authenticate(&mcp(&path.state, None).await), "Bearer");
}

#[tokio::test]
async fn registration_checks_redirect_uris() {
    let f = https().await;
    let (code, c) = register_client(
        &f.state,
        json!([CALLBACK, "http://localhost:4000/callback"]),
    )
    .await;
    assert_eq!(code, StatusCode::CREATED);
    assert_eq!(c["client_name"], "Claude");
    assert_eq!(c["token_endpoint_auth_method"], "none");
    assert!(
        c.get("client_secret").is_none(),
        "public clients get no secret"
    );
    for (ip, bad) in [
        json!([]),
        json!(["http://claude.ai/cb"]),
        json!(["myapp://cb"]),
        json!([CALLBACK, "https://claude.ai/cb#x"]),
        json!("https://claude.ai/cb"),
    ]
    .into_iter()
    .enumerate()
    {
        let (code, e) = register_from(&f.state, bad.clone(), 100 + ip as u8).await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(e["error"], "invalid_redirect_uri");
    }
    let req = Request::post("/oauth/register")
        .body(Body::from("not json"))
        .unwrap();
    let (code, e) = json_of(send_from(&f.state, req, 99).await).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert_eq!(e["error"], "invalid_client_metadata");
}

#[tokio::test]
async fn registration_and_tokens_are_rate_limited_per_ip() {
    let f = https().await;
    let mut codes = Vec::new();
    for _ in 0..20 {
        codes.push(register_from(&f.state, json!([CALLBACK]), 50).await.0);
    }
    assert_eq!(codes[0], StatusCode::CREATED);
    assert!(codes.contains(&StatusCode::TOO_MANY_REQUESTS), "{codes:?}");
    let (code, _) = register_from(&f.state, json!([CALLBACK]), 51).await;
    assert_eq!(code, StatusCode::CREATED, "another IP is not limited");

    let mut codes = Vec::new();
    for _ in 0..60 {
        let req = form(
            "/oauth/token",
            "grant_type=refresh_token&refresh_token=x".into(),
            None,
        );
        codes.push(send_from(&f.state, req, 52).await.status());
    }
    assert_eq!(codes[0], StatusCode::BAD_REQUEST);
    let limited = codes
        .iter()
        .filter(|c| **c == StatusCode::TOO_MANY_REQUESTS)
        .count();
    assert!(limited > 0, "{codes:?}");
}
