use axum::body::Body;
use axum::http::Request;
use tower::ServiceExt;

use super::*;
use crate::api::tests::fixture;
use crate::app::router;

async fn rpc(state: &AppState, key: Option<&str>, body: Value) -> (StatusCode, Value) {
    rpc_with(state, key, &[], body).await
}

#[tokio::test]
async fn serves_saved_prompts() {
    let f = fixture().await;
    let (_, r) = rpc(
        &f.state,
        Some(&f.key),
        json!({ "jsonrpc": "2.0", "id": 1, "method": "prompts/list" }),
    )
    .await;
    let names: Vec<&str> = r["result"]["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["weekly_brief", "channel_review", "trust_check"]);
    let (_, r) = rpc(
        &f.state,
        Some(&f.key),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "prompts/get",
        "params": { "name": "weekly_brief", "arguments": { "site": "example.com" } } }),
    )
    .await;
    let text = r["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap();
    assert!(
        text.starts_with("Write a weekly brief for example.com")
            && text.contains("get_channel_verdicts")
    );
    let (_, r) = rpc(
        &f.state,
        Some(&f.key),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "prompts/get", "params": { "name": "nope" } }),
    )
    .await;
    assert_eq!(r["error"]["code"], -32602);
}

async fn rpc_with(
    state: &AppState,
    key: Option<&str>,
    headers: &[(&str, &str)],
    body: Value,
) -> (StatusCode, Value) {
    let mut req = Request::post("/mcp")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream");
    if let Some(k) = key {
        req = req.header("authorization", format!("Bearer {k}"));
    }
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let res = router(state.clone())
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn call(id: u64, name: &str, arguments: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name, "arguments": arguments } })
}

#[tokio::test]
async fn initializes_and_lists_tools() {
    let f = fixture().await;
    let (code, _) = rpc(&f.state, None, json!({})).await;
    assert_eq!(code, StatusCode::UNAUTHORIZED);
    let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } } });
    let (code, r) = rpc(&f.state, Some(&f.key), init).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(r["id"], 1);
    assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(r["result"]["serverInfo"]["name"], "virling");
    assert!(r["result"]["capabilities"]["tools"].is_object());
    let (_, r) = rpc(&f.state, Some(&f.key), json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } })).await;
    assert_eq!(r["result"]["protocolVersion"], "2025-11-25");

    let (code, _) = rpc(
        &f.state,
        Some(&f.key),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    )
    .await;
    assert_eq!(code, StatusCode::ACCEPTED);

    let (_, r) = rpc(
        &f.state,
        Some(&f.key),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }),
    )
    .await;
    let tools = r["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "list_sites",
            "get_overview",
            "get_breakdown",
            "get_channel_verdicts",
            "get_retention",
            "get_ai_answers",
            "list_payments",
            "get_visitor_timeline"
        ]
    );
    for t in tools {
        assert_eq!(t["inputSchema"]["type"], "object");
        assert_eq!(t["annotations"]["readOnlyHint"], true);
        assert!(!t["annotations"]["title"].as_str().unwrap().is_empty());
        assert!(t["description"].as_str().unwrap().len() > 40);
    }
    assert_eq!(tools[2]["inputSchema"]["required"], json!(["dimension"]));
    assert_eq!(
        tools[2]["inputSchema"]["properties"]["dimension"]["enum"][0],
        "channel"
    );

    let (_, r) = rpc(
        &f.state,
        Some(&f.key),
        json!({ "jsonrpc": "2.0", "id": 4, "method": "resources/list" }),
    )
    .await;
    assert_eq!(r["error"]["code"], -32601);
    let (_, r) = rpc(
        &f.state,
        Some(&f.key),
        json!({ "jsonrpc": "2.0", "id": 5, "method": "ping" }),
    )
    .await;
    assert_eq!(r["result"], json!({}));
}

/// A 2026-07-28 request: version and client in `_meta`, mirrored in headers.
async fn modern(
    f: &crate::api::tests::Fixture,
    method: &str,
    mut params: Value,
) -> (StatusCode, Value) {
    params["_meta"] = json!({ "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientInfo": { "name": "t", "version": "1" }, "io.modelcontextprotocol/clientCapabilities": {} });
    let name = params["name"].as_str().unwrap_or_default().to_string();
    let mut headers = vec![
        ("mcp-protocol-version", "2026-07-28"),
        ("mcp-method", method),
    ];
    if !name.is_empty() {
        headers.push(("mcp-name", &name));
    }
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    rpc_with(&f.state, Some(&f.key), &headers, body).await
}

#[tokio::test]
async fn serves_the_stateless_revision() {
    let f = fixture().await;
    let (code, r) = modern(&f, "server/discover", json!({})).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(r["result"]["supportedVersions"], json!(VERSIONS));
    assert_eq!(r["result"]["resultType"], "complete");
    assert!(r["result"]["capabilities"]["tools"].is_object());
    assert_eq!(
        r["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "virling"
    );

    let (_, r) = modern(&f, "tools/list", json!({})).await;
    assert_eq!(r["result"]["tools"].as_array().unwrap().len(), 8);
    assert_eq!(r["result"]["resultType"], "complete");
    assert_eq!(r["result"]["cacheScope"], "private");
    assert!(r["result"]["ttlMs"].as_u64().unwrap() > 0);

    let (code, r) = modern(
        &f,
        "tools/call",
        json!({ "name": "list_sites", "arguments": {} }),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(r["result"]["isError"], false);
    assert_eq!(r["result"]["resultType"], "complete");

    let (code, r) = modern(&f, "resources/list", json!({})).await;
    assert_eq!(
        (code, r["error"]["code"].clone()),
        (StatusCode::NOT_FOUND, json!(-32601))
    );
}

#[tokio::test]
async fn rejects_bad_versions_and_headers() {
    let f = fixture().await;
    let meta = |v: &str| json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": v } });
    let list = |params: Value| json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/list", "params": params });
    let key = Some(f.key.as_str());

    let (code, r) = rpc_with(
        &f.state,
        key,
        &[
            ("mcp-protocol-version", "2099-01-01"),
            ("mcp-method", "tools/list"),
        ],
        list(meta("2099-01-01")),
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert_eq!(r["id"], 7);
    assert_eq!(r["error"]["code"], -32022);
    assert_eq!(r["error"]["data"]["supported"][0], "2026-07-28");
    assert_eq!(r["error"]["data"]["requested"], "2099-01-01");
    let (code, r) = rpc_with(
        &f.state,
        key,
        &[("mcp-protocol-version", "2099-01-01")],
        list(json!({})),
    )
    .await;
    assert_eq!(
        (code, r["error"]["code"].clone()),
        (StatusCode::BAD_REQUEST, json!(-32022))
    );

    for (headers, params) in [
        (vec![("mcp-method", "tools/list")], meta("2026-07-28")),
        (
            vec![
                ("mcp-protocol-version", "2026-07-28"),
                ("mcp-method", "tools/list"),
            ],
            json!({}),
        ),
        (
            vec![
                ("mcp-protocol-version", "2025-11-25"),
                ("mcp-method", "tools/list"),
            ],
            meta("2026-07-28"),
        ),
        (
            vec![
                ("mcp-protocol-version", "2026-07-28"),
                ("mcp-method", "tools/call"),
            ],
            meta("2026-07-28"),
        ),
        (
            vec![("mcp-protocol-version", "2026-07-28")],
            meta("2026-07-28"),
        ),
    ] {
        let (code, r) = rpc_with(&f.state, key, &headers, list(params)).await;
        assert_eq!(
            (code, r["error"]["code"].clone()),
            (StatusCode::BAD_REQUEST, json!(-32020)),
            "{headers:?}"
        );
    }
    let mut call = call(8, "list_sites", json!({}));
    call["params"]["_meta"] = meta("2026-07-28")["_meta"].clone();
    let headers = [
        ("mcp-protocol-version", "2026-07-28"),
        ("mcp-method", "tools/call"),
        ("mcp-name", "get_overview"),
    ];
    let (code, r) = rpc_with(&f.state, key, &headers, call).await;
    assert_eq!(
        (code, r["error"]["code"].clone()),
        (StatusCode::BAD_REQUEST, json!(-32020))
    );
}

#[tokio::test]
async fn older_clients_still_initialize() {
    let f = fixture().await;
    let key = Some(f.key.as_str());
    let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2026-07-28" } });
    let (_, r) = rpc_with(
        &f.state,
        key,
        &[("mcp-protocol-version", "2025-11-25")],
        init,
    )
    .await;
    assert_eq!(r["result"]["protocolVersion"], "2025-11-25");
    let list = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" });
    let (code, r) = rpc_with(
        &f.state,
        key,
        &[("mcp-protocol-version", "2025-11-25")],
        list,
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    assert!(r["result"].get("resultType").is_none() && r["result"].get("ttlMs").is_none());
    let probe = json!({ "jsonrpc": "2.0", "id": 3, "method": "server/discover" });
    let (code, r) = rpc(&f.state, key, probe).await;
    assert_eq!(
        (code, r["result"]["supportedVersions"][0].clone()),
        (StatusCode::OK, json!("2026-07-28"))
    );
}

#[tokio::test]
async fn calls_tools() {
    let f = fixture().await;
    let (_, r) = rpc(&f.state, Some(&f.key), call(1, "list_sites", json!({}))).await;
    assert_eq!(
        r["result"]["structuredContent"]["sites"][0]["domain"],
        "example.com"
    );

    let (_, r) = rpc(
        &f.state,
        Some(&f.key),
        call(2, "get_overview", json!({ "range": "7d" })),
    )
    .await;
    let res = &r["result"];
    assert_eq!(res["isError"], false);
    assert_eq!(res["structuredContent"]["current"]["revenue_usd"], 49.0);
    let text: Value = serde_json::from_str(res["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text, res["structuredContent"]);

    let (_, r) = rpc(
        &f.state,
        Some(&f.key),
        call(
            3,
            "get_breakdown",
            json!({ "site": "example.com", "dimension": "referrer", "limit": 5 }),
        ),
    )
    .await;
    assert_eq!(
        r["result"]["structuredContent"]["rows"][0]["key"],
        "chatgpt.com"
    );

    let (_, r) = rpc(
        &f.state,
        Some(&f.key),
        call(6, "get_retention", json!({ "range": "30d" })),
    )
    .await;
    let res = &r["result"]["structuredContent"];
    assert_eq!(res["total"]["customers"], 1);
    assert_eq!(res["channels"][0]["key"], "AI");
    assert_eq!(res["referrers"][0]["label"], "ChatGPT");

    let (_, r) = rpc(
        &f.state,
        Some(&f.key),
        call(
            4,
            "list_payments",
            json!({ "filter": "attributed", "limit": 1 }),
        ),
    )
    .await;
    let p = &r["result"]["structuredContent"]["rows"][0];
    assert_eq!(p["touch"]["source"], "ChatGPT");

    let (_, r) = rpc(
        &f.state,
        Some(&f.key),
        call(
            5,
            "get_visitor_timeline",
            json!({ "visitor_id": p["visitor"] }),
        ),
    )
    .await;
    assert_eq!(
        r["result"]["structuredContent"]["entries"][0]["type"],
        "visit"
    );
}

#[tokio::test]
async fn tool_errors_are_results() {
    let f = fixture().await;
    let (_, r) = rpc(
        &f.state,
        Some(&f.key),
        call(1, "get_overview", json!({ "site": "other.com" })),
    )
    .await;
    assert_eq!(r["result"]["isError"], true);
    assert_eq!(r["result"]["content"][0]["text"], "site not found");
    let (_, r) = rpc(
        &f.state,
        Some(&f.key),
        call(2, "get_breakdown", json!({ "dimension": "planet" })),
    )
    .await;
    assert_eq!(r["result"]["isError"], true);
    let (_, r) = rpc(
        &f.state,
        Some(&f.key),
        call(3, "list_payments", json!({ "limit": "many" })),
    )
    .await;
    assert!(
        r["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("invalid arguments")
    );
    let (_, r) = rpc(&f.state, Some(&f.key), call(4, "drop_tables", json!({}))).await;
    assert_eq!(r["error"]["code"], -32602);
    let (code, r) = rpc(&f.state, Some(&f.key), json!("not json-rpc")).await;
    assert_eq!(
        (code, r["error"]["code"].as_i64()),
        (StatusCode::OK, Some(-32600))
    );
    let res = router(f.state.clone())
        .oneshot(
            Request::get("/mcp")
                .header("authorization", format!("Bearer {}", f.key))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::METHOD_NOT_ALLOWED);
}
