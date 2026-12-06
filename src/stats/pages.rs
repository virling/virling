//! Pages before paying, goal counts and lists, and payment summaries.

use super::*;

/// Pages by the revenue of payments whose payer viewed them last before paying; visitors count every view in range.
pub(crate) fn last_pages(
    conn: &Connection,
    site_id: &str,
    period: &Period,
    f: &Filter,
) -> anyhow::Result<Vec<BreakdownRow>> {
    pages_before(conn, site_id, period, f, false)
}

/// Pages by the revenue of payments whose payer viewed them at any point before paying, then pages viewed in range with none.
pub(crate) fn money_pages(
    conn: &Connection,
    site_id: &str,
    period: &Period,
    f: &Filter,
) -> anyhow::Result<Vec<BreakdownRow>> {
    pages_before(conn, site_id, period, f, true)
}

fn pages_before(
    conn: &Connection,
    site_id: &str,
    period: &Period,
    f: &Filter,
    every: bool,
) -> anyhow::Result<Vec<BreakdownRow>> {
    let (scope, within, paid) = (f.cte(), f.within("session_id"), f.paid());
    let (last, join) = if every {
        (
            "SELECT DISTINCT y.provider, y.provider_payment_id, y.usd, y.customer, v.path
            FROM pays y JOIN viewed v USING (provider, provider_payment_id)",
            "FULL",
        )
    } else {
        (
            "SELECT y.usd, y.customer, l.path FROM pays y
            LEFT JOIN (
                SELECT provider, provider_payment_id, path FROM viewed
                QUALIFY row_number() OVER (PARTITION BY provider, provider_payment_id ORDER BY ts DESC, path DESC) = 1
            ) l USING (provider, provider_payment_id)",
            "LEFT",
        )
    };
    let sql = format!(
        "WITH {BOUNDS}{scope},
        pays AS (
            SELECT p.provider, p.provider_payment_id, p.ts, p.visitor_id, a.session_id,
                {NET_USD} AS usd, {CUSTOMER} AS customer
            FROM payments p
            JOIN bounds ON p.ts >= lo AND p.ts < hi
            {ATTRIBUTION_JOIN}
            WHERE p.site_id = $site AND p.status <> 'failed'{paid}
        ),
        viewed AS (
            SELECT y.provider, y.provider_payment_id, e.ts, e.path FROM pays y
            JOIN events e ON e.site_id = $site AND e.kind = 'pageview' AND e.visitor_id = y.visitor_id AND e.ts <= y.ts
            UNION
            SELECT y.provider, y.provider_payment_id, e.ts, e.path FROM pays y
            JOIN events e ON e.site_id = $site AND e.kind = 'pageview' AND e.session_id = y.session_id AND e.ts <= y.ts
        ),
        last AS ({last}),
        seen AS (
            SELECT path, count(DISTINCT visitor_id) AS visitors FROM events, bounds
            WHERE site_id = $site AND kind = 'pageview' AND ts >= lo AND ts < hi{within}
            GROUP BY path
        )
        SELECT coalesce(l.path, s.path), coalesce(any_value(s.visitors), 0)::BIGINT, count(l.path),
            coalesce(sum(l.usd), 0), count(DISTINCT l.customer)
        FROM last l {join} JOIN seen s ON s.path = l.path
        WHERE coalesce(l.path, s.path) IS NOT NULL
        GROUP BY 1"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(
        named_params! {
            "site": site_id,
            "tz": period.tz,
            "from": period.from.to_string(),
            "to": period.to.to_string(),
        },
        |r| {
            let path: String = r.get(0)?;
            let visitors = r.get::<_, i64>(1)? as u64;
            let revenue_usd: f64 = r.get(3)?;
            Ok(BreakdownRow {
                key: Some(path.clone()),
                label: path,
                unattributed: false,
                visitors,
                payments: r.get::<_, i64>(2)? as u64,
                customers: r.get::<_, i64>(4)? as u64,
                refunded: 0,
                revenue_usd,
                revenue_per_visitor: ratio(revenue_usd, visitors),
                avg_visit_secs: None,
            })
        },
    )?;
    let mut out: Vec<BreakdownRow> = rows.collect::<Result<_, _>>()?;
    sort_rows(&mut out);
    Ok(out)
}

/// A goal and how often it was completed in a range.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GoalCount {
    pub name: String,
    pub completions: u64,
}

pub(crate) fn goal_counts(
    conn: &Connection,
    site_id: &str,
    period: &Period,
) -> anyhow::Result<Vec<GoalCount>> {
    let mut stmt = conn.prepare(&format!(
        "WITH {BOUNDS}
        SELECT name, count(*) FROM events, bounds
        WHERE site_id = $site AND kind = 'goal' AND ts >= lo AND ts < hi
        GROUP BY name ORDER BY count(*) DESC, name"
    ))?;
    let rows = stmt.query_map(
        named_params! {
            "site": site_id,
            "tz": period.tz,
            "from": period.from.to_string(),
            "to": period.to.to_string(),
        },
        |r| {
            Ok(GoalCount {
                name: r.get(0)?,
                completions: r.get::<_, i64>(1)? as u64,
            })
        },
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// One completion of a goal, with the session it happened in and what the visitor has spent.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GoalRow {
    pub visitor_id: String,
    pub session_id: String,
    pub ts: OffsetDateTime,
    pub channel: String,
    pub referrer_host: Option<String>,
    pub source: String,
    /// The visitor's first pageview.
    pub first_ts: Option<OffsetDateTime>,
    /// Net USD the visitor has paid so far.
    pub spent_usd: f64,
    /// "provider:customer_id" of the visitor's first payment, if any.
    pub customer: Option<String>,
}

pub(crate) fn goal_list(
    conn: &Connection,
    site_id: &str,
    period: &Period,
    goal: &str,
    limit: u32,
    offset: u32,
) -> anyhow::Result<(u64, Vec<GoalRow>)> {
    let total: i64 = conn.query_row(
        &format!(
            "WITH {BOUNDS} SELECT count(*) FROM events, bounds
            WHERE site_id = $site AND kind = 'goal' AND name = $goal AND ts >= lo AND ts < hi"
        ),
        named_params! {
            "site": site_id,
            "tz": period.tz,
            "from": period.from.to_string(),
            "to": period.to.to_string(),
            "goal": goal,
        },
        |r| r.get(0),
    )?;
    let params = named_params! {
        "site": site_id,
        "tz": period.tz,
        "from": period.from.to_string(),
        "to": period.to.to_string(),
        "goal": goal,
        "limit": limit as i64,
        "offset": offset as i64,
    };
    let mut stmt = conn.prepare(&format!(
        "WITH {BOUNDS},
        done AS (
            SELECT visitor_id, session_id, ts, channel, referrer_host FROM events, bounds
            WHERE site_id = $site AND kind = 'goal' AND name = $goal AND ts >= lo AND ts < hi
            ORDER BY ts DESC, session_id LIMIT $limit OFFSET $offset
        )
        SELECT d.visitor_id, d.session_id, epoch_us(d.ts),
            coalesce(l.channel, d.channel), CASE WHEN l.session_id IS NULL THEN d.referrer_host ELSE l.referrer_host END,
            epoch_us(ft.ts), coalesce(spent.usd, 0), firstpay.customer
        FROM done d
        LEFT JOIN first_touches ft ON ft.site_id = $site AND ft.visitor_id = d.visitor_id
        LEFT JOIN (
            SELECT p.visitor_id, coalesce(sum({NET_USD}), 0) AS usd FROM payments p
            WHERE p.site_id = $site AND p.status <> 'failed'
            GROUP BY 1
        ) spent ON spent.visitor_id = d.visitor_id
        LEFT JOIN (
            SELECT p.visitor_id, arg_min(p.provider || ':' || p.customer_id, p.ts) AS customer FROM payments p
            WHERE p.site_id = $site AND p.customer_id IS NOT NULL
            GROUP BY 1
        ) firstpay ON firstpay.visitor_id = d.visitor_id
        LEFT JOIN touches l ON l.site_id = $site AND l.session_id = d.session_id
        ORDER BY d.ts DESC, d.session_id"
    ))?;
    let rows = stmt.query_map(params, |r| {
        let channel: String = r.get(3)?;
        let referrer_host: Option<String> = r.get(4)?;
        Ok(GoalRow {
            visitor_id: r.get(0)?,
            session_id: r.get(1)?,
            ts: from_micros(r.get(2)?),
            source: source(referrer_host.as_deref(), &channel),
            channel,
            referrer_host,
            first_ts: r.get::<_, Option<i64>>(5)?.map(from_micros),
            spent_usd: r.get(6)?,
            customer: r.get(7)?,
        })
    })?;
    Ok((total as u64, rows.collect::<Result<_, _>>()?))
}

pub(crate) fn payment_summary(
    conn: &Connection,
    site_id: &str,
    period: &Period,
) -> anyhow::Result<PaymentSummary> {
    let sql = format!(
        "WITH {BOUNDS}
        SELECT count(*), count(a.session_id), count(*) FILTER (WHERE a.session_id IS NULL),
            count(*) FILTER (WHERE p.refunded > 0), count(DISTINCT {CUSTOMER}),
            coalesce(sum({NET_USD}), 0),
            coalesce(sum(p.amount_usd - {NET_USD}), 0)
        FROM payments p
        JOIN bounds ON p.ts >= lo AND p.ts < hi
        {ATTRIBUTION_JOIN}
        WHERE p.site_id = $site AND p.status <> 'failed'"
    );
    let row: (i64, i64, i64, i64, i64, f64, f64) = conn.query_row(
        &sql,
        named_params! {
            "site": site_id,
            "tz": period.tz,
            "from": period.from.to_string(),
            "to": period.to.to_string(),
        },
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        },
    )?;
    Ok(PaymentSummary {
        payments: row.0 as u64,
        attributed: row.1 as u64,
        unattributed: row.2 as u64,
        refunded: row.3 as u64,
        customers: row.4 as u64,
        net_usd: row.5,
        refunded_usd: row.6,
    })
}

/// One provider's payments in a range: new against renewals, and why unmatched ones did not match.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ProviderSplit {
    pub provider: String,
    pub first_payments: u64,
    pub first_usd: f64,
    pub renewals: u64,
    pub renewal_usd: f64,
    /// Unmatched payments that carried no visitor ID.
    pub no_visitor: u64,
    /// Unmatched payments whose visitor ID has no visit in the window.
    pub unseen: u64,
    /// Net USD credited to visits that started before the range.
    pub earlier_usd: f64,
}

pub(crate) fn payment_split(
    conn: &Connection,
    site_id: &str,
    period: &Period,
) -> anyhow::Result<Vec<ProviderSplit>> {
    let mut stmt = conn.prepare(&format!(
        "WITH {BOUNDS}
        SELECT p.provider,
            count(*) FILTER (WHERE NOT p.is_renewal), coalesce(sum({NET_USD}) FILTER (WHERE NOT p.is_renewal), 0),
            count(*) FILTER (WHERE p.is_renewal), coalesce(sum({NET_USD}) FILTER (WHERE p.is_renewal), 0),
            count(*) FILTER (WHERE a.session_id IS NULL AND p.visitor_id IS NULL),
            count(*) FILTER (WHERE a.session_id IS NULL AND p.visitor_id IS NOT NULL),
            coalesce(sum({NET_USD}) FILTER (WHERE a.touch_ts < lo), 0)
        FROM payments p
        JOIN bounds ON p.ts >= lo AND p.ts < hi
        {ATTRIBUTION_JOIN}
        WHERE p.site_id = $site AND p.status <> 'failed'
        GROUP BY 1 ORDER BY 1"
    ))?;
    let rows = stmt.query_map(
        named_params! {
            "site": site_id,
            "tz": period.tz,
            "from": period.from.to_string(),
            "to": period.to.to_string(),
        },
        |r| {
            Ok(ProviderSplit {
                provider: r.get(0)?,
                first_payments: r.get::<_, i64>(1)? as u64,
                first_usd: r.get(2)?,
                renewals: r.get::<_, i64>(3)? as u64,
                renewal_usd: r.get(4)?,
                no_visitor: r.get::<_, i64>(5)? as u64,
                unseen: r.get::<_, i64>(6)? as u64,
                earlier_usd: r.get(7)?,
            })
        },
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}
