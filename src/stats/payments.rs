//! Payment lists, paths to purchase, journeys and activity strips.

use super::*;

pub(crate) const PAYMENT_COLUMNS: &str =
    "p.provider, p.provider_payment_id, epoch_us(p.ts), p.amount, p.currency,
    p.amount_usd, p.refunded, p.status, p.visitor_id, p.customer_id, p.is_renewal,
    a.session_id, epoch_us(a.touch_ts), a.channel, a.referrer_host, a.campaign, a.landing_page,
    a.country, a.device, epoch_us(f.ts), f.channel, f.referrer_host,
    coalesce(p.visitor_id, sv.visitor_id, cv.visitor_id)";

pub(crate) const ATTRIBUTION_JOIN: &str = "LEFT JOIN attribution a ON a.site_id = p.site_id
    AND a.provider = p.provider AND a.provider_payment_id = p.provider_payment_id";

/// The first pageview of the payer, or of the credited visitor when the payment has no visitor ID,
/// plus the credited session's visitor (sv) and the customer's earliest visitor (cv) for PAYMENT_COLUMNS.
pub(crate) const FIRST_TOUCH_JOIN: &str =
    "LEFT JOIN touches sv ON sv.site_id = p.site_id AND sv.session_id = a.session_id
    LEFT JOIN (
        SELECT site_id, provider, customer_id, arg_min(visitor_id, ts) AS visitor_id FROM payments
        WHERE visitor_id IS NOT NULL AND customer_id IS NOT NULL GROUP BY ALL
    ) cv ON cv.site_id = p.site_id AND cv.provider = p.provider AND cv.customer_id = p.customer_id
    LEFT JOIN first_touches f ON f.site_id = p.site_id
        AND f.visitor_id = coalesce(p.visitor_id, sv.visitor_id) AND f.ts <= p.ts";

pub(crate) fn payment_row(r: &duckdb::Row) -> duckdb::Result<PaymentRow> {
    let amount: i64 = r.get(3)?;
    let amount_usd: Option<f64> = r.get(5)?;
    let refunded: i64 = r.get(6)?;
    let session_id: Option<String> = r.get(11)?;
    let touch = match session_id {
        Some(session_id) => {
            let channel: String = r.get(13)?;
            let referrer_host: Option<String> = r.get(14)?;
            Some(Touch {
                session_id,
                ts: from_micros(r.get(12)?),
                source: source(referrer_host.as_deref(), &channel),
                channel,
                referrer_host,
                campaign: r.get(15)?,
                landing_page: r.get(16)?,
                country: r.get(17)?,
                device: r.get(18)?,
            })
        }
        None => None,
    };
    let first_touch = match r.get::<_, Option<i64>>(19)? {
        Some(us) => {
            let channel: String = r.get(20)?;
            let referrer_host: Option<String> = r.get(21)?;
            Some(FirstTouch {
                ts: from_micros(us),
                source: source(referrer_host.as_deref(), &channel),
                channel,
                referrer_host,
            })
        }
        None => None,
    };
    Ok(PaymentRow {
        provider: r.get(0)?,
        provider_payment_id: r.get(1)?,
        ts: from_micros(r.get(2)?),
        amount,
        currency: r.get(4)?,
        amount_usd,
        refunded,
        net_usd: amount_usd
            .filter(|_| amount != 0)
            .map(|usd| cents(usd * (amount - refunded) as f64 / amount as f64)),
        status: r.get(7)?,
        visitor_id: r.get(8)?,
        customer_id: r.get(9)?,
        is_renewal: r.get(10)?,
        visitor: r.get(22)?,
        touch,
        first_touch,
    })
}

pub(crate) fn payment_list(
    conn: &Connection,
    site_id: &str,
    period: &Period,
    filter: PaymentFilter,
    limit: u32,
    offset: u32,
    f: &Filter,
) -> anyhow::Result<PaymentPage> {
    let scope = f.cte();
    let from = format!(
        "FROM payments p
        JOIN bounds ON p.ts >= lo AND p.ts < hi
        {ATTRIBUTION_JOIN}
        WHERE p.site_id = $site AND p.status <> 'failed' AND {}{}",
        filter.sql(),
        f.paid()
    );
    let from_first = from.replacen(
        ATTRIBUTION_JOIN,
        &format!("{ATTRIBUTION_JOIN} {FIRST_TOUCH_JOIN}"),
        1,
    );
    let total: i64 = conn.query_row(
        &format!("WITH {BOUNDS}{scope} SELECT count(*) {from}"),
        named_params! {
            "site": site_id,
            "tz": period.tz,
            "from": period.from.to_string(),
            "to": period.to.to_string(),
        },
        |r| r.get(0),
    )?;
    let sql = format!(
        "WITH {BOUNDS}{scope} SELECT {PAYMENT_COLUMNS} {from_first}
        ORDER BY p.ts DESC, p.provider, p.provider_payment_id
        LIMIT $limit OFFSET $offset"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(
        named_params! {
            "site": site_id,
            "tz": period.tz,
            "from": period.from.to_string(),
            "to": period.to.to_string(),
            "limit": limit as i64,
            "offset": offset as i64,
        },
        payment_row,
    )?;
    Ok(PaymentPage {
        total: total as u64,
        rows: rows.collect::<Result<_, _>>()?,
    })
}

/// Visits and pageviews up to each first payment in the range, from the payer's first visit.
pub(crate) fn path_to_purchase(
    conn: &Connection,
    site_id: &str,
    period: &Period,
) -> anyhow::Result<Vec<PathPay>> {
    let mut stmt = conn.prepare(&format!(
        "WITH {BOUNDS},
        pays AS (
            SELECT p.ts, coalesce(p.visitor_id, t.visitor_id) AS visitor, a.channel
            FROM payments p
            JOIN bounds ON p.ts >= lo AND p.ts < hi
            LEFT JOIN attribution a ON a.site_id = p.site_id AND a.provider = p.provider
                AND a.provider_payment_id = p.provider_payment_id
            LEFT JOIN touches t ON t.site_id = p.site_id AND t.session_id = a.session_id
            WHERE p.site_id = $site AND p.status <> 'failed' AND NOT p.is_renewal
        )
        SELECT epoch_us(p.ts) - epoch_us(f.ts), f.channel, p.channel,
            (SELECT count(*) FROM touches s WHERE s.site_id = $site AND s.visitor_id = p.visitor AND s.ts <= p.ts),
            (SELECT count(*) FROM events e WHERE e.site_id = $site AND e.visitor_id = p.visitor
                AND e.kind = 'pageview' AND e.ts <= p.ts)
        FROM pays p
        JOIN first_touches f ON f.site_id = $site AND f.visitor_id = p.visitor AND f.ts <= p.ts"
    ))?;
    let rows = stmt.query_map(
        named_params! {
            "site": site_id,
            "tz": period.tz,
            "from": period.from.to_string(),
            "to": period.to.to_string(),
        },
        |r| {
            Ok(PathPay {
                days: r.get::<_, i64>(0)? as f64 / 86_400_000_000.0,
                first_channel: r.get(1)?,
                credited_channel: r.get(2)?,
                visits: r.get::<_, i64>(3)? as u64,
                pages: r.get::<_, i64>(4)? as u64,
            })
        },
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(crate) fn journey(
    conn: &Connection,
    site_id: &str,
    provider: &str,
    provider_payment_id: &str,
    window_days: i64,
) -> anyhow::Result<Option<Journey>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {PAYMENT_COLUMNS} FROM payments p {ATTRIBUTION_JOIN} {FIRST_TOUCH_JOIN}
        WHERE p.site_id = $site AND p.provider = $provider AND p.provider_payment_id = $id"
    ))?;
    let params = named_params! { "site": site_id, "provider": provider, "id": provider_payment_id };
    let Some(payment) = stmt.query_map(params, payment_row)?.next().transpose()? else {
        return Ok(None);
    };
    let credited = payment.touch.as_ref().map(|t| t.session_id.clone());
    let mut stmt = conn.prepare(
        "WITH firsts AS (
            SELECT session_id, ts, channel, referrer_host, utm_campaign
            FROM touches
            WHERE site_id = $site AND (visitor_id = $visitor OR session_id = $credited)
        ),
        picked AS (
            SELECT * FROM firsts
            WHERE (ts <= $ts AND epoch_us(ts) >= epoch_us($ts) - $window_days * 86400000000)
               OR session_id = $credited
        )
        SELECT k.session_id, epoch_us(k.ts), k.channel, k.referrer_host, k.utm_campaign,
            to_json(list(e.path ORDER BY e.ts, e.path) FILTER (WHERE e.kind = 'pageview'))::VARCHAR,
            to_json(list(e.name ORDER BY e.ts, e.name) FILTER (WHERE e.kind = 'goal'))::VARCHAR
        FROM picked k
        JOIN events e ON e.site_id = $site AND e.session_id = k.session_id
        GROUP BY ALL
        ORDER BY epoch_us(k.ts), k.session_id",
    )?;
    let ts = micros(payment.ts);
    let rows = stmt.query_map(
        named_params! {
            "site": site_id,
            "visitor": payment.visitor_id,
            "credited": credited,
            "ts": ts,
            "window_days": window_days,
        },
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        },
    )?;
    let mut sessions = Vec::new();
    for row in rows {
        let (session_id, us, channel, referrer_host, campaign, paths, goals) = row?;
        let list = |json: Option<String>| -> anyhow::Result<Vec<String>> {
            Ok(match json {
                Some(j) => serde_json::from_str(&j)?,
                None => Vec::new(),
            })
        };
        sessions.push(JourneySession {
            credited: credited.as_deref() == Some(session_id.as_str()),
            session_id,
            ts: from_micros(us),
            source: source(referrer_host.as_deref(), &channel),
            channel,
            referrer_host,
            campaign,
            paths: list(paths)?,
            goals: list(goals)?,
        });
    }
    let seen = last_seen(
        conn,
        site_id,
        &Who {
            visitor_id: payment.visitor_id.clone(),
            session_id: credited,
            ts: payment.ts,
        },
    )?;
    Ok(Some(Journey {
        payment,
        sessions,
        country: seen.country,
        browser: seen.browser,
        device: seen.device,
        last_page: seen.last_page,
    }))
}

/// A visitor, or the session credited to them, at the moment they paid or completed a goal.
#[derive(Debug, Clone, PartialEq)]
pub struct Who {
    pub visitor_id: Option<String>,
    pub session_id: Option<String>,
    pub ts: OffsetDateTime,
}

impl Who {
    pub fn of(p: &PaymentRow) -> Self {
        Who {
            visitor_id: p.visitor_id.clone(),
            session_id: p.touch.as_ref().map(|t| t.session_id.clone()),
            ts: p.ts,
        }
    }
}

/// Days in an activity strip, ending on the day of the payment or goal.
pub const ACTIVITY_DAYS: usize = 14;

/// Where someone was and how often they came back before a payment or goal.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Activity {
    pub country: Option<String>,
    pub device: Option<String>,
    pub os: Option<String>,
    pub browser: Option<String>,
    /// Path of the last pageview at or before the moment.
    pub last_page: Option<String>,
    /// Sessions per local day, oldest first; the last entry is the day of the payment or goal.
    pub days: Vec<u32>,
}

fn micros(ts: OffsetDateTime) -> duckdb::types::Value {
    duckdb::types::Value::Timestamp(
        duckdb::types::TimeUnit::Microsecond,
        (ts.unix_timestamp_nanos() / 1000) as i64,
    )
}

/// Country, device, OS and browser of the last pageview at or before `who.ts`.
fn last_seen(conn: &Connection, site_id: &str, who: &Who) -> anyhow::Result<Activity> {
    let mut stmt = conn.prepare(
        "SELECT country, device, os, browser, path FROM events
        WHERE site_id = $site AND kind = 'pageview' AND ts <= $ts
            AND (visitor_id = $visitor OR session_id = $session)
        ORDER BY ts DESC, path DESC LIMIT 1",
    )?;
    let row = stmt
        .query_map(
            named_params! {
                "site": site_id,
                "visitor": who.visitor_id,
                "session": who.session_id,
                "ts": micros(who.ts),
            },
            |r| {
                Ok(Activity {
                    country: r.get(0)?,
                    device: r.get(1)?,
                    os: r.get(2)?,
                    browser: r.get(3)?,
                    last_page: r.get(4)?,
                    days: Vec::new(),
                })
            },
        )?
        .next()
        .transpose()?;
    Ok(row.unwrap_or_default())
}

pub(crate) fn activity(
    conn: &Connection,
    site_id: &str,
    tz: &str,
    who: &[Who],
) -> anyhow::Result<Vec<Activity>> {
    if who.is_empty() {
        return Ok(Vec::new());
    }
    let list: Vec<serde_json::Value> = who
        .iter()
        .enumerate()
        .map(|(i, w)| {
            serde_json::json!({
                "i": i,
                "v": w.visitor_id,
                "s": w.session_id,
                "t": (w.ts.unix_timestamp_nanos() / 1000) as i64,
            })
        })
        .collect();
    // Pageviews of each visitor or credited session at or before its moment, all moments in one pass.
    let seen = r#"WITH w AS (
            SELECT i, v, s, make_timestamp(t)::TIMESTAMPTZ AS moment FROM (
                SELECT unnest(from_json($who, '[{"i":"BIGINT","v":"VARCHAR","s":"VARCHAR","t":"BIGINT"}]'), recursive := true)
            )
        ),
        seen AS (
            SELECT w.i, w.moment, e.ts, e.path, e.session_id, e.country, e.device, e.os, e.browser
            FROM w JOIN events e ON e.site_id = $site AND e.kind = 'pageview' AND e.visitor_id = w.v AND e.ts <= w.moment
            UNION
            SELECT w.i, w.moment, e.ts, e.path, e.session_id, e.country, e.device, e.os, e.browser
            FROM w JOIN events e ON e.site_id = $site AND e.kind = 'pageview' AND e.session_id = w.s AND e.ts <= w.moment
        )"#;
    let who_json = serde_json::to_string(&list)?;
    let mut out = vec![
        Activity {
            days: vec![0; ACTIVITY_DAYS],
            ..Default::default()
        };
        who.len()
    ];
    let mut stmt = conn.prepare(&format!(
        "{seen}
        SELECT i, country, device, os, browser, path FROM seen
        QUALIFY row_number() OVER (PARTITION BY i ORDER BY ts DESC, path DESC) = 1"
    ))?;
    let rows = stmt.query_map(named_params! { "site": site_id, "who": who_json }, |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
        ))
    })?;
    for row in rows {
        let (i, country, device, os, browser, last_page) = row?;
        let a = &mut out[i as usize];
        (a.country, a.device, a.os, a.browser, a.last_page) =
            (country, device, os, browser, last_page);
    }
    let mut stmt = conn.prepare(&format!(
        "{seen}
        SELECT i, CAST(timezone($tz, moment) AS DATE) - CAST(timezone($tz, ts) AS DATE) AS ago,
            count(DISTINCT session_id)
        FROM seen
        WHERE epoch_us(ts) > epoch_us(moment) - 15 * 86400000000
        GROUP BY i, ago"
    ))?;
    let rows = stmt.query_map(
        named_params! { "site": site_id, "tz": tz, "who": who_json },
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        },
    )?;
    for row in rows {
        let (i, ago, n) = row?;
        if (0..ACTIVITY_DAYS as i64).contains(&ago) {
            out[i as usize].days[ACTIVITY_DAYS - 1 - ago as usize] = n as u32;
        }
    }
    Ok(out)
}
