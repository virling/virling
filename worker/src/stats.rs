//! Event collection and the private stats page.

use super::*;

pub(super) async fn collect(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let headers = req.headers();
    let user_agent = headers.get("User-Agent")?.unwrap_or_default();
    let country = analytics::country(headers.get("CF-IPCountry")?.as_deref());
    let ip = headers.get("CF-Connecting-IP")?.unwrap_or_default();
    if ua::is_bot(&user_agent) {
        return cors(Response::empty()?.with_status(202));
    }
    if !ctx.rate_limiter("EVENT_LIMIT")?.limit(ip).await?.success {
        return cors(Response::empty()?.with_status(429));
    }
    let Some(batch) = analytics::parse_batch(&req.text().await?) else {
        return cors(Response::error("invalid event", 400)?);
    };
    let now = Date::now().as_millis() as i64;
    let db = ctx.d1("DB")?;
    let insert = db.prepare(analytics::INSERT_EVENT);
    let text = |s: &Option<String>| s.as_deref().map_or(JsValue::NULL, JsValue::from_str);
    let mut statements = Vec::new();
    for e in batch {
        let Some(row) = analytics::to_row(e, &user_agent, country.as_deref(), now) else {
            continue;
        };
        statements.push(insert.clone().bind(&[
            JsValue::from_f64(row.ts as f64),
            JsValue::from_str(&row.visitor_id),
            JsValue::from_str(row.kind),
            text(&row.name),
            JsValue::from_str(&row.path),
            text(&row.referrer_host),
            text(&row.utm_source),
            text(&row.utm_medium),
            text(&row.utm_campaign),
            text(&row.utm_content),
            text(&row.utm_term),
            JsValue::from_str(row.channel),
            text(&row.country),
            JsValue::from_str(row.device),
            JsValue::from_str(row.browser),
        ])?);
    }
    if !statements.is_empty() {
        db.batch(statements).await?;
    }
    cors(Response::empty()?.with_status(202))
}

pub(super) fn event_preflight(_: Request, _: RouteContext<()>) -> Result<Response> {
    let mut res = Response::empty()?.with_status(204);
    let headers = res.headers_mut();
    headers.set("Access-Control-Allow-Origin", "*")?;
    headers.set("Access-Control-Allow-Methods", "POST")?;
    headers.set("Access-Control-Allow-Headers", "content-type")?;
    headers.set("Access-Control-Max-Age", "86400")?;
    Ok(res)
}

async fn load_stats(req: &Request, ctx: &RouteContext<()>) -> Result<Option<Stats>> {
    let token = req
        .url()?
        .query_pairs()
        .find(|(k, _)| k == "token")
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default();
    let expected = ctx
        .secret("STATS_TOKEN")
        .map(|s| s.to_string())
        .unwrap_or_default();
    if !analytics::token_matches(&token, &expected) {
        return Ok(None);
    }
    let days = 30;
    let now = Date::now().as_millis() as i64;
    let since = JsValue::from_f64((now - days * analytics::DAY_MS) as f64);
    let lookback =
        JsValue::from_f64((now - days * analytics::DAY_MS - analytics::ATTRIBUTION_MS) as f64);
    let db = ctx.d1("DB")?;
    let query = |sql: &str| db.prepare(sql).bind(std::slice::from_ref(&since));
    let mut results = db
        .batch(vec![
            query(analytics::STATS_TOTALS)?,
            query(analytics::STATS_SESSIONS)?,
            query(analytics::STATS_CONVERSIONS)?,
            query(analytics::STATS_CHANNELS)?,
            query(analytics::STATS_CONVERSIONS_BY_CHANNEL)?,
            query(analytics::STATS_LANDING)?,
            db.prepare(analytics::STATS_CONVERSIONS_BY_LANDING)
                .bind(&[since.clone(), lookback])?,
            query(analytics::STATS_EXIT_PAGES)?,
            query(analytics::STATS_EXIT_LINKS)?,
        ])
        .await?
        .into_iter();
    let mut next = || {
        results
            .next()
            .ok_or_else(|| Error::RustError("missing result".into()))
    };
    #[derive(Deserialize)]
    struct Totals {
        visitors: i64,
        pageviews: i64,
    }
    #[derive(Deserialize)]
    struct Sessions {
        sessions: i64,
    }
    let totals = next()?.results::<Totals>()?.into_iter().next();
    let sessions = next()?.results::<Sessions>()?.into_iter().next();
    let conversions = next()?.results()?;
    let channels = analytics::pivot(next()?.results()?, next()?.results()?);
    let landing_pages = analytics::pivot(next()?.results()?, next()?.results()?);
    let exit_pages = next()?.results()?;
    let exit_links = next()?.results()?;
    Ok(Some(Stats {
        days,
        visitors: totals.as_ref().map_or(0, |t| t.visitors),
        pageviews: totals.as_ref().map_or(0, |t| t.pageviews),
        sessions: sessions.map_or(0, |s| s.sessions),
        conversions,
        channels,
        landing_pages,
        exit_pages,
        exit_links,
    }))
}

pub(super) fn private(mut res: Response) -> Result<Response> {
    res.headers_mut().set("Cache-Control", "no-store")?;
    res.headers_mut().set("X-Robots-Tag", "noindex")?;
    Ok(res)
}

pub(super) async fn stats_json(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    match load_stats(&req, &ctx).await? {
        Some(stats) => private(Response::from_json(&stats)?),
        None => json_status(json!({ "error": "unauthorized" }), 401),
    }
}

pub(super) async fn stats_page(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    match load_stats(&req, &ctx).await? {
        Some(stats) => private(Response::from_html(
            stats
                .render()
                .map_err(|e| Error::RustError(e.to_string()))?,
        )?),
        None => Response::error("Not found", 404),
    }
}
