//! Funnels, goal tables, channel sources, plans, setup facts and the full report.

use super::*;

/// A step of a funnel; the first step is always any visit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Visit,
    Page(String),
    Goal(String),
    Paid,
}

/// Visitors who reached a step after every step before it, and the median seconds since the step before.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StepCount {
    pub visitors: u64,
    pub median_secs: Option<f64>,
}

pub(crate) fn funnel(
    conn: &Connection,
    site_id: &str,
    period: &Period,
    steps: &[Step],
    f: &Filter,
) -> anyhow::Result<Vec<StepCount>> {
    let (scope, within) = (f.cte(), f.within("session_id"));
    let mut ctes = vec![format!(
        "s0 AS (SELECT visitor_id, min(ts) AS t FROM events, bounds
            WHERE site_id = $site AND kind = 'pageview' AND ts >= lo AND ts < hi{within} GROUP BY 1)"
    )];
    let mut cols = vec!["(SELECT count(*) FROM s0), NULL::DOUBLE".to_string()];
    for (i, step) in steps.iter().enumerate().skip(1) {
        let b = i - 1;
        ctes.push(match step {
            Step::Paid => format!(
                "s{i} AS (SELECT p.visitor_id, min(p.ts) AS t FROM s{b} b
                JOIN payments p ON p.site_id = $site AND p.visitor_id = b.visitor_id AND p.ts >= b.t, bounds
                WHERE p.ts < hi AND p.status <> 'failed' GROUP BY 1)"
            ),
            _ => {
                let pred = match step {
                    Step::Page(path) => format!("e.kind = 'pageview' AND {}", page_is(path)),
                    Step::Goal(name) => format!("e.kind = 'goal' AND e.name = {}", lit(name)),
                    _ => "e.kind = 'pageview'".into(),
                };
                format!(
                    "s{i} AS (SELECT e.visitor_id, min(e.ts) AS t FROM s{b} b
                    JOIN events e ON e.site_id = $site AND e.visitor_id = b.visitor_id AND e.ts >= b.t, bounds
                    WHERE e.ts < hi AND {pred} GROUP BY 1)"
                )
            }
        });
        cols.push(format!(
            "(SELECT count(*) FROM s{i}),
            (SELECT median(epoch_us(x.t) - epoch_us(y.t))::DOUBLE / 1e6 FROM s{i} x JOIN s{b} y USING (visitor_id))"
        ));
    }
    let sql = format!(
        "WITH {BOUNDS}{scope}, {} SELECT {}",
        ctes.join(",\n"),
        cols.join(", ")
    );
    conn.query_row(
        &sql,
        named_params! {
            "site": site_id,
            "tz": period.tz,
            "from": period.from.to_string(),
            "to": period.to.to_string(),
        },
        |r| {
            (0..steps.len().max(1))
                .map(|i| {
                    Ok(StepCount {
                        visitors: r.get::<_, i64>(i * 2)? as u64,
                        median_secs: r.get(i * 2 + 1)?,
                    })
                })
                .collect()
        },
    )
    .map_err(Into::into)
}

/// Completions of a custom goal ("goal:name") or a page ("page:/path") in a range, split by the session's channel.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct GoalStat {
    pub key: String,
    pub completions: u64,
    pub visitors: u64,
    /// Channel and visitors, most first.
    pub channels: Vec<(String, u64)>,
}

pub(crate) fn goal_table(
    conn: &Connection,
    site_id: &str,
    period: &Period,
    pages: &[String],
    f: &Filter,
) -> anyhow::Result<Vec<GoalStat>> {
    let (scope, within) = (f.cte(), f.within("e.session_id"));
    let keys: String = pages
        .iter()
        .map(|p| format!(" WHEN {} THEN {}", page_is(p), lit(&format!("page:{p}"))))
        .collect();
    let pages = if pages.is_empty() {
        "false".to_string()
    } else {
        let any: Vec<String> = pages.iter().map(|p| page_is(p)).collect();
        format!("({})", any.join(" OR "))
    };
    let mut stmt = conn.prepare(&format!(
        "WITH {BOUNDS}{scope},
        done AS (
            SELECT CASE WHEN e.kind = 'goal' THEN 'goal:' || e.name{keys} END AS key,
                e.visitor_id, coalesce(f.channel, e.channel) AS channel
            FROM events e
            JOIN bounds ON e.ts >= lo AND e.ts < hi
            LEFT JOIN touches f ON f.site_id = $site AND f.session_id = e.session_id
            WHERE e.site_id = $site AND ((e.kind = 'goal' AND e.name IS NOT NULL)
                OR (e.kind = 'pageview' AND {pages})){within}
        )
        SELECT key, channel, count(*), count(DISTINCT visitor_id), grouping(channel)
        FROM done GROUP BY GROUPING SETS ((key), (key, channel))
        ORDER BY grouping(channel) DESC, count(DISTINCT visitor_id) DESC, key, channel"
    ))?;
    let rows = stmt.query_map(
        named_params! {
            "site": site_id,
            "tz": period.tz,
            "from": period.from.to_string(),
            "to": period.to.to_string(),
        },
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, i64>(2)? as u64,
                r.get::<_, i64>(3)? as u64,
                r.get::<_, i64>(4)? == 1,
            ))
        },
    )?;
    let mut out: Vec<GoalStat> = Vec::new();
    for row in rows {
        let (key, channel, completions, visitors, total) = row?;
        if total {
            out.push(GoalStat {
                key,
                completions,
                visitors,
                channels: Vec::new(),
            });
        } else if let Some(g) = out.iter_mut().find(|g| g.key == key) {
            g.channels.push((channel.unwrap_or_default(), visitors));
        }
    }
    Ok(out)
}

pub(crate) fn channel_sources(
    conn: &Connection,
    site_id: &str,
    period: &Period,
    f: &Filter,
) -> anyhow::Result<Vec<(String, Vec<String>)>> {
    let (scope, within) = (f.cte(), f.within("session_id"));
    let sql = format!(
        "WITH {BOUNDS}{scope},
        touches AS (
            SELECT visitor_id, channel, referrer_host
            FROM events, bounds
            WHERE site_id = $site AND kind = 'pageview' AND ts >= lo AND ts < hi{within}
            QUALIFY row_number() OVER (PARTITION BY session_id ORDER BY ts, path) = 1
        )
        SELECT channel, referrer_host, count(DISTINCT visitor_id) AS n
        FROM touches WHERE referrer_host IS NOT NULL
        GROUP BY ALL
        ORDER BY channel, n DESC, referrer_host"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(
        named_params! {
            "site": site_id,
            "tz": period.tz,
            "from": period.from.to_string(),
            "to": period.to.to_string(),
        },
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    )?;
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for row in rows {
        let (channel, host) = row?;
        if out.last().is_none_or(|(c, _)| *c != channel) {
            out.push((channel, Vec::new()));
        }
        let names = &mut out.last_mut().unwrap().1;
        let name = source_name(&host);
        if names.len() < 3 && !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(out)
}

/// Plans paying visitors bought, with the net USD of those payments, most first.
pub(crate) fn plans(conn: &Connection, site_id: &str) -> anyhow::Result<Vec<(String, f64)>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT p.plan, coalesce(sum({NET_USD}), 0) FROM payments p
        WHERE p.site_id = ? AND p.status <> 'failed' AND p.plan IS NOT NULL AND p.visitor_id IS NOT NULL
        GROUP BY 1 ORDER BY 2 DESC, 1"
    ))?;
    let rows = stmt.query_map([site_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Earliest payment credited to a visit.
pub(crate) fn first_match(conn: &Connection, site_id: &str) -> anyhow::Result<Option<PaymentRow>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {PAYMENT_COLUMNS} FROM payments p {ATTRIBUTION_JOIN} {FIRST_TOUCH_JOIN}
        WHERE p.site_id = $site AND p.status <> 'failed' AND a.session_id IS NOT NULL
        ORDER BY p.ts, p.provider, p.provider_payment_id
        LIMIT 1"
    ))?;
    Ok(stmt
        .query_map(named_params! { "site": site_id }, payment_row)?
        .next()
        .transpose()?)
}

pub(crate) fn setup(conn: &Connection, site_id: &str) -> anyhow::Result<Setup> {
    let (first, has_goals, payments): (Option<i64>, bool, i64) = conn.query_row(
        "SELECT
            (SELECT epoch_us(min(ts)) FROM events WHERE site_id = $site),
            EXISTS (SELECT 1 FROM events WHERE site_id = $site AND kind = 'goal'),
            (SELECT count(*) FROM payments WHERE site_id = $site AND status <> 'failed')",
        named_params! { "site": site_id },
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let first_match = first_match(conn, site_id)?;
    Ok(Setup {
        first_event: first.map(from_micros),
        has_goals,
        payments: payments as u64,
        first_match,
    })
}

/// Runs each part on its own connection from `conn`, all at once.
pub(crate) fn report<C: std::ops::Deref<Target = Connection>>(
    conn: &(dyn Fn() -> anyhow::Result<C> + Sync),
    site_id: &str,
    period: &Period,
    f: &Filter,
) -> anyhow::Result<Report> {
    let previous = period.previous();
    std::thread::scope(|s| {
        let dims = |d| s.spawn(move || breakdown(&*conn()?, site_id, period, d, f));
        let overview = s.spawn(|| overview(&*conn()?, site_id, period, f));
        let days = s.spawn(|| timeseries(&*conn()?, site_id, period, f));
        let previous_days = s.spawn(|| timeseries(&*conn()?, site_id, &previous, f));
        let channels = dims(Dimension::Channel);
        let referrers = dims(Dimension::Referrer);
        let landing_pages = dims(Dimension::LandingPage);
        let countries = dims(Dimension::Country);
        let channel_sources = s.spawn(|| channel_sources(&*conn()?, site_id, period, f));
        let setup = s.spawn(|| setup(&*conn()?, site_id));
        Ok(Report {
            overview: overview.join().unwrap()?,
            days: days.join().unwrap()?,
            previous_days: previous_days.join().unwrap()?,
            channels: channels.join().unwrap()?,
            referrers: referrers.join().unwrap()?,
            landing_pages: landing_pages.join().unwrap()?,
            countries: countries.join().unwrap()?,
            channel_sources: channel_sources.join().unwrap()?,
            setup: setup.join().unwrap()?,
        })
    })
}
