//! Totals, time series, hourly figures and breakdowns for a range.

use super::*;

fn totals(conn: &Connection, site_id: &str, period: &Period, f: &Filter) -> anyhow::Result<Totals> {
    let (scope, within, paid) = (f.cte(), f.within("session_id"), f.paid());
    let sql = format!(
        "WITH {BOUNDS}{scope},
        tracked AS (
            SELECT DISTINCT visitor_id FROM events, bounds
            WHERE site_id = $site AND ts >= lo AND ts < hi{within}
        )
        SELECT
            (SELECT count(*) FROM tracked),
            (SELECT count(DISTINCT session_id) FROM events, bounds
             WHERE site_id = $site AND ts >= lo AND ts < hi{within}),
            count(*),
            count(DISTINCT {CUSTOMER}),
            count(DISTINCT {CUSTOMER}) FILTER (WHERE NOT p.is_renewal),
            coalesce(sum({NET_USD}), 0),
            count(DISTINCT {CUSTOMER}) FILTER (WHERE p.visitor_id IN (SELECT visitor_id FROM tracked)),
            count(*) FILTER (WHERE p.visitor_id IN (SELECT visitor_id FROM tracked)),
            coalesce(sum({NET_USD}) FILTER (WHERE p.visitor_id IN (SELECT visitor_id FROM tracked)), 0)
        FROM payments p, bounds
        WHERE p.site_id = $site AND p.ts >= lo AND p.ts < hi AND p.status <> 'failed'{paid}"
    );
    #[allow(clippy::type_complexity)]
    let (
        visitors,
        sessions,
        payments,
        customers,
        new_customers,
        revenue_usd,
        converted,
        matched,
        matched_usd,
    ): (i64, i64, i64, i64, i64, f64, i64, i64, f64) = conn.query_row(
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
                r.get(7)?,
                r.get(8)?,
            ))
        },
    )?;
    let visitors = visitors as u64;
    let some = matched > 0;
    let visits = visit_times(conn, site_id, period, f)?;
    Ok(Totals {
        visitors,
        sessions: sessions as u64,
        payments: payments as u64,
        customers: customers as u64,
        new_customers: new_customers as u64,
        revenue_usd,
        converted: converted as u64,
        matched_payments: matched as u64,
        matched_revenue_usd: matched_usd,
        revenue_per_visitor: ratio(matched_usd, visitors).filter(|_| some),
        conversion: ratio(converted as f64, visitors).filter(|_| some),
        avg_visit_secs: mean(visits.iter().map(|v| (v.1, v.2))),
    })
}

/// (channel, seconds, visits) over visits that began in the period and have two or more events.
fn visit_times(
    conn: &Connection,
    site_id: &str,
    period: &Period,
    f: &Filter,
) -> anyhow::Result<Vec<(Option<String>, f64, u64)>> {
    let (scope, within) = (f.cte(), f.within("t.session_id"));
    let sql = format!(
        "WITH {BOUNDS}{scope}
        SELECT channel, sum(secs), count(*) FROM (
            SELECT t.channel, epoch(max(e.ts)) - epoch(min(e.ts)) AS secs
            FROM touches t
            JOIN events e ON e.site_id = t.site_id AND e.session_id = t.session_id, bounds
            WHERE t.site_id = $site AND t.ts >= lo AND t.ts < hi{within}
            GROUP BY t.session_id, t.channel
            HAVING max(e.ts) > min(e.ts)
        ) GROUP BY channel"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(
        named_params! {
            "site": site_id,
            "tz": period.tz,
            "from": period.from.to_string(),
            "to": period.to.to_string(),
        },
        |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? as u64)),
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Mean of (seconds, visits) sums.
pub(crate) fn mean(sums: impl Iterator<Item = (f64, u64)>) -> Option<f64> {
    let (secs, n) = sums.fold((0.0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    ratio(secs, n)
}

pub(crate) fn overview(
    conn: &Connection,
    site_id: &str,
    period: &Period,
    f: &Filter,
) -> anyhow::Result<Overview> {
    Ok(Overview {
        current: totals(conn, site_id, period, f)?,
        previous: totals(conn, site_id, &period.previous(), f)?,
    })
}

pub(crate) fn timeseries(
    conn: &Connection,
    site_id: &str,
    period: &Period,
    f: &Filter,
) -> anyhow::Result<Vec<DayPoint>> {
    let (scope, within, paid) = (f.cte(), f.within("session_id"), f.paid());
    let sql = format!(
        "WITH {BOUNDS}{scope},
        days AS (
            SELECT CAST(generate_series AS DATE) AS day
            FROM generate_series(CAST($from AS DATE)::TIMESTAMP, CAST($to AS DATE)::TIMESTAMP, INTERVAL 1 DAY)
        ),
        v AS (
            SELECT CAST(timezone($tz, ts) AS DATE) AS day, count(DISTINCT visitor_id) AS n
            FROM events, bounds WHERE site_id = $site AND ts >= lo AND ts < hi{within} GROUP BY 1
        ),
        r AS (
            SELECT CAST(timezone($tz, p.ts) AS DATE) AS day, count(*) AS n,
                count(DISTINCT {CUSTOMER}) AS customers, coalesce(sum({NET_USD}), 0) AS rev,
                count(DISTINCT {CUSTOMER}) FILTER (WHERE matched) AS converted,
                coalesce(sum({NET_USD}) FILTER (WHERE matched), 0) AS matched_rev
            FROM (
                SELECT p.*, m.visitor_id IS NOT NULL AS matched
                FROM payments p
                LEFT JOIN (
                    SELECT DISTINCT visitor_id, CAST(timezone($tz, ts) AS DATE) AS day FROM events, bounds
                    WHERE site_id = $site AND ts >= lo AND ts < hi
                ) m ON m.visitor_id = p.visitor_id AND m.day = CAST(timezone($tz, p.ts) AS DATE)
                WHERE p.site_id = $site
            ) p, bounds
            WHERE p.site_id = $site AND p.ts >= lo AND p.ts < hi AND p.status <> 'failed'{paid} GROUP BY 1
        )
        SELECT strftime(d.day, '%Y-%m-%d'), coalesce(v.n, 0), coalesce(r.n, 0),
            coalesce(r.customers, 0), coalesce(r.rev, 0), coalesce(r.converted, 0),
            coalesce(r.matched_rev, 0)
        FROM days d LEFT JOIN v USING (day) LEFT JOIN r USING (day)
        ORDER BY d.day"
    );
    let params = named_params! {
        "site": site_id,
        "tz": period.tz,
        "from": period.from.to_string(),
        "to": period.to.to_string(),
    };
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params, |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, f64>(4)?,
            r.get::<_, i64>(5)?,
            r.get::<_, f64>(6)?,
        ))
    })?;
    let ymd = format_description!("[year]-[month]-[day]");
    let mut out = Vec::new();
    for row in rows {
        let (day, visitors, payments, customers, revenue_usd, converted, matched_usd) = row?;
        let visitors = visitors as u64;
        out.push(DayPoint {
            date: Date::parse(&day, ymd)?,
            visitors,
            payments: payments as u64,
            customers: customers as u64,
            revenue_usd,
            converted: converted as u64,
            matched_revenue_usd: matched_usd,
            conversion: ratio(converted as f64, visitors),
            revenue_per_visitor: ratio(matched_usd, visitors),
            hour: None,
            by_channel: Vec::new(),
        });
    }
    let mut stmt = conn.prepare(&format!(
        "WITH {BOUNDS}{scope}
        SELECT strftime(CAST(timezone($tz, p.ts) AS DATE), '%Y-%m-%d'),
            CASE WHEN a.session_id IS NOT NULL THEN a.channel END, coalesce(sum({NET_USD}), 0)
        FROM payments p
        JOIN bounds ON p.ts >= lo AND p.ts < hi
        {ATTRIBUTION_JOIN}
        WHERE p.site_id = $site AND p.status <> 'failed'{paid}
        GROUP BY ALL"
    ))?;
    let rows = stmt.query_map(params, |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, f64>(2)?,
        ))
    })?;
    for row in rows {
        let (day, channel, revenue) = row?;
        let date = Date::parse(&day, ymd)?;
        if let Some(p) = out.iter_mut().find(|p| p.date == date) {
            p.by_channel.push((channel, revenue));
        }
    }
    for p in &mut out {
        p.by_channel
            .sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    }
    Ok(out)
}

/// Revenue and visitors per local hour of a one-day period.
pub(crate) fn hourly(
    conn: &Connection,
    site_id: &str,
    period: &Period,
    f: &Filter,
) -> anyhow::Result<Vec<DayPoint>> {
    let (scope, within, paid) = (f.cte(), f.within("session_id"), f.paid());
    let params = named_params! {
        "site": site_id,
        "tz": period.tz,
        "from": period.from.to_string(),
        "to": period.from.to_string(),
    };
    let mut stmt = conn.prepare(&format!(
        "WITH {BOUNDS}{scope},
        hours AS (SELECT unnest(range(24)) AS h),
        v AS (
            SELECT hour(timezone($tz, ts)) AS h, count(DISTINCT visitor_id) AS n
            FROM events, bounds WHERE site_id = $site AND ts >= lo AND ts < hi{within} GROUP BY 1
        ),
        r AS (
            SELECT hour(timezone($tz, p.ts)) AS h, count(*) AS n, count(DISTINCT {CUSTOMER}) AS c,
                coalesce(sum({NET_USD}), 0) AS rev
            FROM payments p, bounds
            WHERE p.site_id = $site AND p.ts >= lo AND p.ts < hi AND p.status <> 'failed'{paid} GROUP BY 1
        )
        SELECT hours.h, coalesce(v.n, 0), coalesce(r.n, 0), coalesce(r.c, 0), coalesce(r.rev, 0)
        FROM hours LEFT JOIN v USING (h) LEFT JOIN r USING (h) ORDER BY 1"
    ))?;
    let rows = stmt.query_map(params, |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, f64>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (h, visitors, payments, customers, revenue_usd) = row?;
        out.push(DayPoint {
            date: period.from,
            visitors: visitors as u64,
            payments: payments as u64,
            customers: customers as u64,
            revenue_usd,
            converted: 0,
            matched_revenue_usd: 0.0,
            conversion: None,
            revenue_per_visitor: None,
            hour: Some(h as u8),
            by_channel: Vec::new(),
        });
    }
    let mut stmt = conn.prepare(&format!(
        "WITH {BOUNDS}{scope}
        SELECT hour(timezone($tz, p.ts)), CASE WHEN a.session_id IS NOT NULL THEN a.channel END,
            coalesce(sum({NET_USD}), 0)
        FROM payments p
        JOIN bounds ON p.ts >= lo AND p.ts < hi
        {ATTRIBUTION_JOIN}
        WHERE p.site_id = $site AND p.status <> 'failed'{paid}
        GROUP BY ALL"
    ))?;
    let rows = stmt.query_map(params, |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, f64>(2)?,
        ))
    })?;
    for row in rows {
        let (h, channel, revenue) = row?;
        if let Some(p) = out.get_mut(h as usize) {
            p.by_channel.push((channel, revenue));
        }
    }
    for p in &mut out {
        p.by_channel
            .sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    }
    Ok(out)
}

pub(crate) fn breakdown(
    conn: &Connection,
    site_id: &str,
    period: &Period,
    dimension: Dimension,
    f: &Filter,
) -> anyhow::Result<Vec<BreakdownRow>> {
    let (kind, key, first) = dimension.source();
    let (scope, within, paid) = (f.cte(), f.within("session_id"), f.paid());
    let (table, kind, distinct) = if first {
        ("touches", "true".to_string(), "")
    } else {
        ("events", format!("kind = '{kind}'"), "DISTINCT")
    };
    // Visitors count sessions in range; payments follow their credited session, wherever it falls.
    let sql = format!(
        "WITH {BOUNDS}{scope}
        SELECT unattributed, key, sum(visitors)::BIGINT, sum(payments)::BIGINT, sum(revenue),
            sum(customers)::BIGINT, sum(refunded)::BIGINT
        FROM (
            SELECT false AS unattributed, {key} AS key, count(DISTINCT visitor_id) AS visitors,
                   0 AS payments, 0.0 AS revenue, 0 AS customers, 0 AS refunded
            FROM {table}, bounds
            WHERE site_id = $site AND {kind} AND ts >= lo AND ts < hi{within}
            GROUP BY 2
            UNION ALL
            SELECT a.session_id IS NULL, k.key, 0, count(*), coalesce(sum({NET_USD}), 0),
                   count(DISTINCT {CUSTOMER}), count(*) FILTER (WHERE p.refunded > 0)
            FROM payments p
            JOIN bounds ON p.ts >= lo AND p.ts < hi
            LEFT JOIN attribution a ON a.site_id = p.site_id AND a.provider = p.provider
                AND a.provider_payment_id = p.provider_payment_id
            LEFT JOIN (
                SELECT {distinct} session_id, {key} AS key FROM {table}
                WHERE site_id = $site AND {kind}{within}
                    AND session_id IN (SELECT session_id FROM attribution WHERE site_id = $site)
            ) k ON k.session_id = a.session_id
            WHERE p.site_id = $site AND p.status <> 'failed'{paid}
            GROUP BY ALL
        )
        GROUP BY ALL"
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
            Ok((
                r.get::<_, bool>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, f64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
            ))
        },
    )?;
    let mut out = breakdown_rows(dimension, rows.collect::<Result<Vec<_>, _>>()?);
    if dimension == Dimension::Channel {
        for (key, secs, n) in visit_times(conn, site_id, period, f)? {
            if let Some(r) = out.iter_mut().find(|r| !r.unattributed && r.key == key) {
                r.avg_visit_secs = ratio(secs, n);
            }
        }
    }
    Ok(out)
}

/// Merges (unattributed, key, visitors, payments, revenue, customers, refunded) rows into a sorted breakdown.
#[allow(clippy::type_complexity)]
pub(crate) fn breakdown_rows(
    dimension: Dimension,
    rows: Vec<(bool, Option<String>, i64, i64, f64, i64, i64)>,
) -> Vec<BreakdownRow> {
    let mut out: Vec<BreakdownRow> = Vec::new();
    for row in rows {
        let (unattributed, mut key, visitors, payments, revenue_usd, customers, refunded) = row;
        match dimension {
            Dimension::Referrer => key = key.as_deref().map(source_domain),
            Dimension::ChannelSource | Dimension::PageSource => {
                key = key.map(|k| match k.rsplit_once('|') {
                    Some((c, h)) if !h.is_empty() => format!("{c}|{}", source_domain(h)),
                    _ => k,
                })
            }
            _ => {}
        }
        let label = match (&key, unattributed) {
            (_, true) => "Unattributed".to_string(),
            (Some(k), false) => k.clone(),
            (None, false) => "(none)".to_string(),
        };
        if let Some(existing) = out
            .iter_mut()
            .find(|r| r.unattributed == unattributed && r.key == key)
        {
            existing.visitors += visitors as u64;
            existing.payments += payments as u64;
            existing.customers += customers as u64;
            existing.refunded += refunded as u64;
            existing.revenue_usd += revenue_usd;
        } else {
            out.push(BreakdownRow {
                key,
                label,
                unattributed,
                visitors: visitors as u64,
                payments: payments as u64,
                customers: customers as u64,
                refunded: refunded as u64,
                revenue_usd,
                revenue_per_visitor: None,
                avg_visit_secs: None,
            });
        }
    }
    for r in &mut out {
        r.revenue_per_visitor = ratio(r.revenue_usd, r.visitors);
    }
    sort_rows(&mut out);
    out
}

/// Most revenue first, then most visitors, then by label.
pub fn sort_rows(rows: &mut [BreakdownRow]) {
    rows.sort_by(|a, b| {
        b.revenue_usd
            .total_cmp(&a.revenue_usd)
            .then(b.visitors.cmp(&a.visitors))
            .then_with(|| a.label.cmp(&b.label))
    });
}
