use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::{Value, json};

use crate::api::{
    self, ApiError, BreakdownQuery, DIMENSIONS, MAX_PAYMENTS, MAX_ROWS, PaymentsQuery, RangeQuery,
};
use crate::app::AppState;

/// Newest first; the first is the stateless revision, the rest use `initialize`.
const VERSIONS: [&str; 4] = ["2026-07-28", "2025-11-25", "2025-06-18", "2025-03-26"];
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";

const INSTRUCTIONS: &str = "Virling links website visits to payments, so every report shows revenue, not only traffic. \
Start with list_sites. Use get_overview for totals and change, get_breakdown for revenue by channel, referrer, campaign, page, country or device, \
get_retention for which channels bring customers who keep paying, get_ai_answers for how often AI assistants use and name the site, list_payments for payments with the visit credited for each, and get_visitor_timeline with a payment's visitor to see what that person did before paying. \
Money is USD net of refunds. Ranges are local dates in the site's timezone: a preset range or from and to.";

/// Answers MCP JSON-RPC over Streamable HTTP with plain JSON responses; no sessions or server-sent streams.
pub async fn post(
    State(state): State<AppState>,
    key: crate::oauth::McpAccount,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let msg: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => return Json(error(Value::Null, -32700, "parse error")).into_response(),
    };
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let id = msg.get("id").cloned().unwrap_or(Value::Null);
    let meta = msg["params"]["_meta"][META_VERSION].as_str();
    if let Some(v) = meta.or(header("mcp-protocol-version"))
        && !VERSIONS.contains(&v)
        && v != "2024-11-05"
    {
        let e = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32022, "message": "Unsupported protocol version",
            "data": { "supported": VERSIONS, "requested": v } } });
        return (StatusCode::BAD_REQUEST, Json(e)).into_response();
    }
    let modern = meta.is_some() || header("mcp-protocol-version") == Some(VERSIONS[0]);
    if modern {
        let method = msg["method"].as_str();
        let checks = [
            (
                "MCP-Protocol-Version",
                header("mcp-protocol-version"),
                Some(meta.unwrap_or_default()),
            ),
            ("Mcp-Method", header("mcp-method"), method),
            (
                "Mcp-Name",
                header("mcp-name"),
                (method == Some("tools/call"))
                    .then(|| msg["params"]["name"].as_str().unwrap_or_default()),
            ),
        ];
        if let Some((name, got, want)) = checks
            .iter()
            .find(|(_, got, want)| want.is_some() && got != want)
        {
            let (got, want) = (got.unwrap_or("missing"), want.unwrap_or_default());
            let message = format!("Header mismatch: {name} is '{got}', the body has '{want}'");
            return (StatusCode::BAD_REQUEST, Json(error(id, -32020, &message))).into_response();
        }
    }
    let replies: Vec<Value> = match msg {
        Value::Array(batch) => {
            let mut out = Vec::new();
            for m in batch {
                out.extend(handle(&state, &key.id, m, false).await);
            }
            if out.is_empty() {
                return StatusCode::ACCEPTED.into_response();
            }
            return Json(Value::Array(out)).into_response();
        }
        m => handle(&state, &key.id, m, modern)
            .await
            .into_iter()
            .collect(),
    };
    match replies.into_iter().next() {
        Some(r) if modern && r["error"]["code"] == -32601 => {
            (StatusCode::NOT_FOUND, Json(r)).into_response()
        }
        Some(r) => Json(r).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn server_info() -> Value {
    json!({ "name": "virling", "title": "Virling", "version": env!("CARGO_PKG_VERSION") })
}

/// Saved prompts as (name, title, description, text); `{site}` becomes the site argument.
const PROMPTS: [(&str, &str, &str, &str); 3] = [
    (
        "weekly_brief",
        "Weekly brief",
        "What happened on the site in the last 7 days and what to do next.",
        "Write a weekly brief for {site} from Virling. Call get_overview with range 7d, get_channel_verdicts with range 7d and list_payments with range 7d. In under 150 words: revenue and visitors against the week before, the channel that earned most, one that brought visitors but no revenue, and one thing to do this week. Quote only numbers the tools return.",
    ),
    (
        "channel_review",
        "Channel review",
        "Which channels to keep, fix or cut, by revenue, value per visitor and retention.",
        "Review the channels of {site} with Virling. Call get_breakdown with dimension channel and range 30d, then get_retention with range 90d. For each channel give keep, fix or cut with one reason: revenue, revenue per visitor against the site average, and whether its customers keep paying. Say when a channel has too few visitors to judge.",
    ),
    (
        "trust_check",
        "Can I trust these numbers",
        "How much revenue is matched to a visit, and what to fix when it is not.",
        "Check whether the Virling numbers for {site} can be trusted. Call get_overview with range 30d and list_payments with range 30d and filter unattributed. Report the share of revenue matched to a visit, how many payments had no credited visit, and the likely cause: checkout not passing the visitor ID, cookieless mode, or payments from links opened elsewhere. End with the one fix that would match the most revenue.",
    ),
];

/// One message's reply; None for notifications and responses.
async fn handle(state: &AppState, account: &str, msg: Value, modern: bool) -> Option<Value> {
    let Some(method) = msg["method"].as_str() else {
        let response =
            msg.get("id").is_some() && (msg.get("result").is_some() || msg.get("error").is_some());
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        return (!response).then(|| error(id, -32600, "invalid request"));
    };
    let id = msg.get("id")?.clone();
    let params = &msg["params"];
    let mut result = match method {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or_default();
            let legacy = &VERSIONS[1..];
            let version = legacy.iter().find(|v| **v == asked).unwrap_or(&legacy[0]);
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": {}, "prompts": {} },
                "serverInfo": server_info(),
                "instructions": INSTRUCTIONS,
            })
        }
        "server/discover" => json!({
            "supportedVersions": VERSIONS,
            "capabilities": { "tools": {}, "prompts": {} },
            "instructions": INSTRUCTIONS,
            "ttlMs": 3_600_000,
            "cacheScope": "private",
        }),
        "ping" => json!({}),
        "tools/list" if modern => {
            json!({ "tools": tools(), "ttlMs": 3_600_000, "cacheScope": "private" })
        }
        "tools/list" => json!({ "tools": tools() }),
        "prompts/list" => json!({ "prompts": PROMPTS.iter().map(|p| json!({
            "name": p.0,
            "title": p.1,
            "description": p.2,
            "arguments": [{ "name": "site", "description": "Site domain, such as example.com. Optional when the account has one site.", "required": false }],
        })).collect::<Vec<_>>() }),
        "prompts/get" => {
            let name = params["name"].as_str().unwrap_or_default();
            let Some(p) = PROMPTS.iter().find(|p| p.0 == name) else {
                return Some(error(id, -32602, &format!("unknown prompt {name:?}")));
            };
            let site = match params["arguments"]["site"].as_str().map(str::trim) {
                Some(s) if !s.is_empty() => s.to_string(),
                _ => "my site".to_string(),
            };
            json!({
                "description": p.2,
                "messages": [{ "role": "user", "content": { "type": "text", "text": p.3.replace("{site}", &site) } }],
            })
        }
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            let args = match &params["arguments"] {
                Value::Null => json!({}),
                a => a.clone(),
            };
            match call(state, account, name, &args).await {
                Some(Ok(v)) => json!({
                    "content": [{ "type": "text", "text": v.to_string() }],
                    "structuredContent": v,
                    "isError": false,
                }),
                Some(Err(ApiError(_, msg))) => json!({
                    "content": [{ "type": "text", "text": msg }],
                    "isError": true,
                }),
                None => return Some(error(id, -32602, &format!("unknown tool {name:?}"))),
            }
        }
        _ => return Some(error(id, -32601, &format!("method not found: {method}"))),
    };
    if modern || method == "server/discover" {
        result["resultType"] = json!("complete");
        result["_meta"] = json!({ "io.modelcontextprotocol/serverInfo": server_info() });
    }
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn to_value<T: Serialize>(v: T) -> Result<Value, ApiError> {
    serde_json::to_value(v)
        .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "try again".into()))
}

fn args<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T, ApiError> {
    serde_json::from_value(v.clone())
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, format!("invalid arguments: {e}")))
}

/// The `site` argument, or the account's only site.
async fn site(state: &AppState, account: &str, a: &Value) -> Result<String, ApiError> {
    if let Some(s) = a["site"].as_str() {
        return Ok(s.to_string());
    }
    let sites = api::sites_for(state, account).await?;
    match &sites[..] {
        [one] => Ok(one.domain.clone()),
        [] => Err(ApiError(
            StatusCode::NOT_FOUND,
            "this account has no sites".into(),
        )),
        _ => {
            let names: Vec<&str> = sites.iter().map(|s| s.domain.as_str()).collect();
            Err(ApiError(
                StatusCode::BAD_REQUEST,
                format!("pass site, one of: {}", names.join(", ")),
            ))
        }
    }
}

async fn call(
    state: &AppState,
    account: &str,
    name: &str,
    a: &Value,
) -> Option<Result<Value, ApiError>> {
    if !tools().iter().any(|t| t["name"] == name) {
        return None;
    }
    Some(run(state, account, name, a).await)
}

async fn run(state: &AppState, account: &str, name: &str, a: &Value) -> Result<Value, ApiError> {
    if name == "list_sites" {
        return to_value(json!({ "sites": api::sites_for(state, account).await? }));
    }
    let site = site(state, account, a).await?;
    match name {
        "get_overview" => {
            let q: RangeQuery = args(a)?;
            to_value(api::overview_for(state, account, &site, &q).await?)
        }
        "get_breakdown" => {
            let dimension = a["dimension"].as_str().unwrap_or_default();
            let q: BreakdownQuery = args(a)?;
            to_value(api::breakdown_for(state, account, &site, dimension, &q).await?)
        }
        "get_channel_verdicts" => {
            let q: RangeQuery = args(a)?;
            to_value(api::verdicts_for(state, account, &site, &q).await?)
        }
        "get_retention" => {
            let q: RangeQuery = args(a)?;
            to_value(api::retention_for(state, account, &site, &q).await?)
        }
        "get_ai_answers" => {
            let q: RangeQuery = args(a)?;
            to_value(api::ai_answers_for(state, account, &site, &q).await?)
        }
        "list_payments" => {
            let q: PaymentsQuery = args(a)?;
            to_value(api::payments_for(state, account, &site, &q).await?)
        }
        _ => {
            let visitor = a["visitor_id"].as_str().ok_or_else(|| {
                ApiError(StatusCode::BAD_REQUEST, "visitor_id is required".into())
            })?;
            to_value(api::visitor_for(state, account, &site, visitor).await?)
        }
    }
}

fn tools() -> Vec<Value> {
    let site = json!({
        "type": "string",
        "description": "Site domain from list_sites, such as example.com. Optional when the account has one site."
    });
    let range = json!({
        "site": site,
        "range": {
            "type": "string",
            "enum": ["today", "7d", "30d", "90d", "12m", "all"],
            "description": "Preset range ending today in the site's timezone. Default 30d, or all for a site tracked 30 days or less. Ignored when from and to are given."
        },
        "from": { "type": "string", "format": "date", "description": "First local date, YYYY-MM-DD. Give with to. Use from and to for calendar months such as last month." },
        "to": { "type": "string", "format": "date", "description": "Last local date, YYYY-MM-DD, inclusive. Give with from." }
    });
    let with = |extra: Value, required: &[&str]| {
        let mut props = range.clone();
        props
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json!({ "type": "object", "properties": props, "required": required })
    };
    let dims: Vec<&str> = DIMENSIONS.iter().map(|d| d.0).collect();
    let dim_help: Vec<String> = DIMENSIONS
        .iter()
        .map(|d| format!("{}: {}", d.0, d.2))
        .collect();
    let read_only = |title: &str| json!({ "title": title, "readOnlyHint": true, "destructiveHint": false, "openWorldHint": false });
    vec![
        json!({
            "name": "list_sites",
            "title": "List sites",
            "description": "List the sites you can read, with their domains and timezones.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": read_only("List sites"),
        }),
        json!({
            "name": "get_overview",
            "title": "Get overview",
            "description": "Totals for a date range and for the period of the same length before it: visitors, sessions, payments, customers, revenue_usd (net of refunds), conversion (matched paying customers / visitors) and revenue_per_visitor, plus change as a fraction (0.25 = +25%, null when there is nothing to compare).",
            "inputSchema": with(json!({}), &[]),
            "annotations": read_only("Get overview"),
        }),
        json!({
            "name": "get_breakdown",
            "title": "Get revenue breakdown",
            "description": format!("Visitors, payments, customers, revenue_usd and revenue_per_visitor per value of one dimension, most revenue first. Each payment is credited to one visit by the site's attribution model; payments with no credited visit are in the row with unattributed: true. Dimensions: {}.", dim_help.join("; ")),
            "inputSchema": with(json!({
                "dimension": { "type": "string", "enum": dims, "description": "What to group by." },
                "limit": { "type": "integer", "minimum": 1, "maximum": MAX_ROWS, "description": "Rows to return, default 100." }
            }), &["dimension"]),
            "annotations": read_only("Break down revenue"),
        }),
        json!({
            "name": "get_channel_verdicts",
            "title": "Get channel verdicts",
            "description": "One plain, rule-based line per channel against the period of the same length before: which earned the most, which pays best per visitor and is worth doubling, which brought visitors but no revenue, and which moved a lot. Each has channel, tone (good, bad or plain) and line. Use 7d for the weekly verdict.",
            "inputSchema": with(json!({}), &[]),
            "annotations": read_only("Channel verdicts"),
        }),
        json!({
            "name": "get_retention",
            "title": "Get retention by channel",
            "description": "Which channels bring customers who stay. Customers are grouped by the channel, referrer and campaign credited for their first payment; renewals keep that first channel. The range picks customers whose first payment falls in it. Per row: customers, still_paying (a live subscription per the provider, else a payment not fully refunded within the last billing interval plus 7 days), first_payment_usd, refunded_usd, net_ltv_usd (all their payments so far, net of refunds), avg_ltv_usd, refund_rate (share of customers with any refund), churn_30d (of customers who first paid 30 to 60 days ago, whatever the range, the share with no payment and no live subscription in the last 30 days), share_customers and share_still_paying. day_one is true under 60 days of payments, when LTV is not meaningful yet. headline is the most striking statement, null when data is thin.",
            "inputSchema": with(json!({}), &[]),
            "annotations": read_only("Retention by channel"),
        }),
        json!({
            "name": "get_ai_answers",
            "title": "Get AI answers",
            "description": "How AI assistants answer about the site, per assistant (ChatGPT, Claude, Perplexity, Gemini): used_in_answers (times its live fetcher, such as ChatGPT-User, opened a site page while answering someone; needs the server snippet), answers and mentioned (of the site's buyer questions asked with web search on the site's schedule, weekly by default, how many answers named the site; only for assistants set up on the server, see keyed), mention_rate, previous (the same counts for the period before), cited_pages (site pages cited, with answer counts), opened_pages, visitors and revenue_usd (referral visits credited to that assistant), and per question the latest answer with position (1 = the first product named), named (products named) and the answer text.",
            "inputSchema": with(json!({}), &[]),
            "annotations": read_only("AI assistant answers"),
        }),
        json!({
            "name": "list_payments",
            "title": "List payments",
            "description": "Payments in a date range, newest first. Each row has amount (minor units) and currency, net_usd, status, touch (the credited visit: source such as ChatGPT, channel, referrer_host, campaign, landing_page, country, device; null when unattributed), first_touch (the payer's first visit) and visitor (pass it to get_visitor_timeline). total is the count across pages.",
            "inputSchema": with(json!({
                "filter": { "type": "string", "enum": ["all", "attributed", "unattributed", "refunded"], "description": "Which payments, default all." },
                "limit": { "type": "integer", "minimum": 1, "maximum": MAX_PAYMENTS, "description": "Payments per page, default 20." },
                "offset": { "type": "integer", "minimum": 0, "description": "Payments to skip, for the next page." }
            }), &[]),
            "annotations": read_only("List payments"),
        }),
        json!({
            "name": "get_visitor_timeline",
            "title": "Get visitor timeline",
            "description": "Everything one visitor did, oldest first. entries are visits (source, channel, campaign, pageviews and steps: page with secs on page, goal, exit with the link clicked out, payment) or standalone payments such as renewals. Takes the visitor ID from a payment's visitor field.",
            "inputSchema": {
                "type": "object",
                "properties": { "site": site, "visitor_id": { "type": "string", "description": "Visitor ID from a payment's visitor field." } },
                "required": ["visitor_id"]
            },
            "annotations": read_only("Visitor timeline"),
        }),
    ]
}

#[cfg(test)]
mod tests;
