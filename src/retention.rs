use duckdb::{Connection, named_params};
use serde::Serialize;
use time::{Duration, OffsetDateTime};

use crate::channel::{source_domain, source_name};
use crate::stats::{BOUNDS, CUSTOMER, NET_USD, Period};

/// Extra time after a billing interval before a customer without subscription status stops counting as paying.
pub const GRACE: Duration = Duration::days(7);
/// Billing interval assumed for a customer with a single payment and no subscription status.
pub const DEFAULT_INTERVAL: Duration = Duration::days(30);
/// Payments spanning fewer days than this lead with refunds and churn, since LTV needs time.
pub const LTV_DAYS: i64 = 60;
/// Fewer acquired customers than this, or fewer still paying than `THIN_PAYING`, and there is no headline.
const THIN_CUSTOMERS: u64 = 20;
const THIN_PAYING: u64 = 5;
/// A row needs this many customers to be named in the headline.
const HEADLINE_MIN_ROW: u64 = 5;
/// Smallest gap between share of customers and share of still-paying customers worth a headline.
const HEADLINE_GAP: f64 = 0.15;

/// Sources listed in the lifetime value table before the rest fold into one row.
const MAX_SOURCES: usize = 10;

/// One customer's lifetime, keyed by the attribution of their first payment.
#[derive(Debug, Clone, PartialEq)]
pub struct Customer {
    pub first: OffsetDateTime,
    pub first_payment_usd: f64,
    pub net_usd: f64,
    pub refunded_usd: f64,
    pub any_refund: bool,
    /// Latest payment that was not fully refunded.
    pub last_kept: Option<OffsetDateTime>,
    /// Time between the last two payments that were not fully refunded.
    pub gap: Option<Duration>,
    /// Some when the provider reported a subscription for this customer: whether any is live now.
    pub subscribed: Option<bool>,
    pub unattributed: bool,
    pub channel: Option<String>,
    pub referrer_host: Option<String>,
    pub campaign: Option<String>,
    pub in_range: bool,
    /// Payments that were not failed, the first included.
    pub payments: u64,
    /// Source of the payer's first visit; None when no visit is known.
    pub first_source: Option<String>,
}

impl Customer {
    /// The provider's live subscription status, else a kept payment within the last billing interval plus `GRACE`.
    pub fn still_paying(&self, now: OffsetDateTime) -> bool {
        if let Some(live) = self.subscribed {
            return live;
        }
        let interval = self.gap.map_or(DEFAULT_INTERVAL, |g| {
            g.clamp(Duration::days(7), Duration::days(366))
        });
        self.last_kept.is_some_and(|t| t >= now - interval - GRACE)
    }

    /// First paid more than 30 and at most 60 days before `now`.
    pub fn in_churn_cohort(&self, now: OffsetDateTime) -> bool {
        self.first > now - Duration::days(60) && self.first <= now - Duration::days(30)
    }

    /// No live subscription and no kept payment in the 30 days before `now`.
    pub fn churned(&self, now: OffsetDateTime) -> bool {
        self.subscribed != Some(true)
            && self.last_kept.is_none_or(|t| t <= now - Duration::days(30))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RetentionRow {
    /// Channel, referrer domain or campaign; None for "(none)" and for the Unattributed row.
    pub key: Option<String>,
    /// Display name: the channel, the referrer's source name such as Hacker News, or the campaign.
    pub label: String,
    pub unattributed: bool,
    /// Customers whose first payment was in the range.
    pub customers: u64,
    pub still_paying: u64,
    /// Gross USD of those customers' first payments.
    pub first_payment_usd: f64,
    /// USD refunded or charged back on any of their payments.
    pub refunded_usd: f64,
    /// Every payment they made so far, net of refunds.
    pub net_ltv_usd: f64,
    pub avg_ltv_usd: Option<f64>,
    /// Share of customers with any refund.
    pub refund_rate: Option<f64>,
    /// Customers who first paid 30 to 60 days ago, whatever the range.
    pub churn_customers: u64,
    pub churned: u64,
    /// Share of `churn_customers` with no payment and no live subscription in the last 30 days.
    pub churn_30d: Option<f64>,
    pub share_customers: Option<f64>,
    pub share_still_paying: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SourceLtv {
    pub source: String,
    pub customers: u64,
    /// Every payment of these customers so far, net of refunds.
    pub lifetime_usd: f64,
    pub avg_usd: f64,
    /// Payments after each customer's first.
    pub renewals: u64,
    /// Share of customers who paid more than once.
    pub repeat_share: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StatusSource {
    pub provider: String,
    /// True when still-paying comes from the provider's subscription status, false when from payment recency only.
    pub subscription_status: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Retention {
    /// Days from the site's first payment to now.
    pub days_of_data: i64,
    /// Under `LTV_DAYS` of payments: lifetime value is not meaningful yet.
    pub day_one: bool,
    pub total: RetentionRow,
    pub channels: Vec<RetentionRow>,
    pub referrers: Vec<RetentionRow>,
    pub campaigns: Vec<RetentionRow>,
    /// Customers acquired in the range by the source of their first visit, most lifetime revenue first.
    pub sources: Vec<SourceLtv>,
    pub headline: Option<String>,
    pub status_sources: Vec<StatusSource>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    Channel,
    Referrer,
    Campaign,
}

/// First payments that are not renewals, with lifetime totals, the latest kept payment and live subscription status.
const CUSTOMERS: &str = "
pays AS (
    SELECT {CUSTOMER} AS cust, p.provider, p.customer_id, p.provider_payment_id, p.ts,
        epoch_us(p.ts) AS us, p.is_renewal, p.visitor_id, p.amount, p.refunded, p.amount_usd,
        {NET_USD} AS net, p.amount_usd - {NET_USD} AS refunded_usd
    FROM payments p
    WHERE p.site_id = $site AND p.status <> 'failed' AND epoch_us(p.ts) <= $now
),
firsts AS (
    SELECT * FROM pays
    QUALIFY row_number() OVER (PARTITION BY cust ORDER BY ts, provider_payment_id) = 1
),
kept AS (
    SELECT cust, us - lag(us) OVER (PARTITION BY cust ORDER BY us, provider_payment_id) AS gap
    FROM pays WHERE refunded < amount
    QUALIFY row_number() OVER (PARTITION BY cust ORDER BY us DESC, provider_payment_id DESC) = 1
),
totals AS (
    SELECT cust, coalesce(sum(net), 0) AS net, coalesce(sum(refunded_usd), 0) AS refunded_usd,
        bool_or(refunded > 0) AS any_refund, count(*) AS n, max(us) FILTER (WHERE refunded < amount) AS last_kept
    FROM pays GROUP BY cust
),
subs AS (
    SELECT provider, customer_id,
        bool_or(live AND (ends_at IS NULL OR epoch_us(ends_at) > $now)) AS live
    FROM subscriptions WHERE site_id = $site GROUP BY ALL
)
SELECT f.us, coalesce(f.amount_usd, 0), t.net, t.refunded_usd, t.any_refund, t.last_kept, k.gap,
    s.live, a.session_id IS NULL, a.channel, a.referrer_host, a.campaign,
    f.ts >= b.lo AND f.ts < b.hi, t.n, v.channel, v.referrer_host
FROM firsts f
CROSS JOIN bounds b
JOIN totals t USING (cust)
LEFT JOIN kept k USING (cust)
LEFT JOIN subs s ON s.provider = f.provider AND s.customer_id = f.customer_id
LEFT JOIN attribution a ON a.site_id = $site AND a.provider = f.provider
    AND a.provider_payment_id = f.provider_payment_id
LEFT JOIN touches st ON st.site_id = $site AND st.session_id = a.session_id
LEFT JOIN first_touches v ON v.site_id = $site AND v.visitor_id = coalesce(f.visitor_id, st.visitor_id)
    AND v.ts <= f.ts
WHERE NOT f.is_renewal AND ((f.ts >= b.lo AND f.ts < b.hi) OR f.us > $now - 60 * 86400000000)
";

/// A site's subscriptions, with `mrr_usd` from the latest charge of a customer's only live one, else the list price.
pub(crate) const SUBSCRIPTIONS: &str = "
charged AS (
    SELECT s.provider, s.customer_id, s.status, s.live, s.ends_at,
        CASE WHEN s.mrr_usd IS NOT NULL AND s.live AND count(*) FILTER (WHERE s.live)
                OVER (PARTITION BY s.provider, s.customer_id) = 1
            THEN coalesce(c.amount_usd / (greatest(s.interval_count, 1) * CASE s.billing_interval
                WHEN 'day' THEN 12 / 365 WHEN 'week' THEN 12 / 52 WHEN 'month' THEN 1 WHEN 'year' THEN 12 END),
                s.mrr_usd)
            ELSE s.mrr_usd END AS mrr_usd
    FROM subscriptions s
    LEFT JOIN (
        SELECT provider, customer_id, amount_usd FROM payments
        WHERE site_id = $site AND status <> 'failed' AND refunded < amount AND amount_usd IS NOT NULL
        QUALIFY row_number() OVER (PARTITION BY provider, customer_id ORDER BY ts DESC, provider_payment_id DESC) = 1
    ) c USING (provider, customer_id)
    WHERE s.site_id = $site
)";

/// Monthly recurring revenue in USD from subscriptions that pay now: live, past any trial and not ended.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Mrr {
    pub usd: f64,
    pub customers: u64,
    /// The part from customers whose first payment was in the period.
    pub cohort_usd: f64,
    pub cohort_customers: u64,
}

pub(crate) fn mrr(
    conn: &Connection,
    site_id: &str,
    period: &Period,
    now: OffsetDateTime,
) -> anyhow::Result<Option<Mrr>> {
    let sql = format!(
        "WITH {BOUNDS},
        {SUBSCRIPTIONS},
        subs AS (
            SELECT provider, customer_id, sum(mrr_usd) AS usd FROM charged
            WHERE live AND status NOT IN ('trialing', 'on_trial')
                AND (ends_at IS NULL OR epoch_us(ends_at) > $now) AND mrr_usd IS NOT NULL
            GROUP BY ALL
        ),
        cohort AS (
            SELECT DISTINCT p.provider, p.customer_id FROM payments p, bounds
            WHERE p.site_id = $site AND NOT p.is_renewal AND p.status <> 'failed'
                AND p.ts >= lo AND p.ts < hi
        )
        SELECT (SELECT count(*) FROM subscriptions WHERE site_id = $site AND mrr_usd IS NOT NULL),
            coalesce(sum(s.usd), 0), count(*),
            coalesce(sum(s.usd) FILTER (WHERE c.provider IS NOT NULL), 0), count(c.provider)
        FROM subs s LEFT JOIN cohort c USING (provider, customer_id)"
    );
    let (priced, usd, customers, cohort_usd, cohort_customers): (i64, f64, i64, f64, i64) = conn
        .query_row(
            &sql,
            named_params! {
                "site": site_id,
                "tz": period.tz,
                "from": period.from.to_string(),
                "to": period.to.to_string(),
                "now": micros(now),
            },
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
    Ok((priced > 0).then_some(Mrr {
        usd,
        customers: customers as u64,
        cohort_usd,
        cohort_customers: cohort_customers as u64,
    }))
}

fn micros(t: OffsetDateTime) -> i64 {
    (t.unix_timestamp_nanos() / 1000) as i64
}

pub(crate) fn customers(
    conn: &Connection,
    site_id: &str,
    period: &Period,
    now: OffsetDateTime,
) -> anyhow::Result<Vec<Customer>> {
    let sql = format!(
        "WITH {BOUNDS},{}",
        CUSTOMERS
            .replace("{CUSTOMER}", CUSTOMER)
            .replace("{NET_USD}", NET_USD)
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(
        named_params! {
            "site": site_id,
            "tz": period.tz,
            "from": period.from.to_string(),
            "to": period.to.to_string(),
            "now": micros(now),
        },
        |r| {
            Ok(Customer {
                first: crate::stats::from_micros(r.get(0)?),
                first_payment_usd: r.get(1)?,
                net_usd: r.get(2)?,
                refunded_usd: r.get(3)?,
                any_refund: r.get(4)?,
                last_kept: r.get::<_, Option<i64>>(5)?.map(crate::stats::from_micros),
                gap: r.get::<_, Option<i64>>(6)?.map(Duration::microseconds),
                subscribed: r.get(7)?,
                unattributed: r.get(8)?,
                channel: r.get(9)?,
                referrer_host: r.get(10)?,
                campaign: r.get(11)?,
                in_range: r.get(12)?,
                payments: r.get::<_, i64>(13)? as u64,
                first_source: match r.get::<_, Option<String>>(14)? {
                    Some(channel) => Some(crate::stats::source(
                        r.get::<_, Option<String>>(15)?.as_deref(),
                        &channel,
                    )),
                    None => None,
                },
            })
        },
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(crate) fn retention(
    conn: &Connection,
    site_id: &str,
    period: &Period,
    now: OffsetDateTime,
) -> anyhow::Result<Retention> {
    let list = customers(conn, site_id, period, now)?;
    let first: Option<i64> = conn.query_row(
        "SELECT epoch_us(min(ts)) FROM payments WHERE site_id = ? AND status <> 'failed'",
        [site_id],
        |r| r.get(0),
    )?;
    let days_of_data = first.map_or(0, |us| (now - crate::stats::from_micros(us)).whole_days());
    let mut stmt = conn.prepare(
        "SELECT p.provider, bool_or(s.provider IS NOT NULL)
         FROM (SELECT DISTINCT provider FROM payments WHERE site_id = $site) p
         LEFT JOIN (SELECT DISTINCT provider FROM subscriptions WHERE site_id = $site) s USING (provider)
         GROUP BY ALL ORDER BY 1",
    )?;
    let status_sources = stmt
        .query_map(named_params! { "site": site_id }, |r| {
            Ok(StatusSource {
                provider: r.get(0)?,
                subscription_status: r.get(1)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(summarize(&list, now, days_of_data, status_sources))
}

/// Aggregates customers into the total and the three breakdowns, then picks the headline.
pub fn summarize(
    list: &[Customer],
    now: OffsetDateTime,
    days_of_data: i64,
    status_sources: Vec<StatusSource>,
) -> Retention {
    let total = aggregate(list, now, None)
        .into_iter()
        .next()
        .unwrap_or_default();
    let mut r = Retention {
        days_of_data,
        day_one: days_of_data < LTV_DAYS,
        channels: shares(aggregate(list, now, Some(By::Channel)), &total),
        referrers: shares(aggregate(list, now, Some(By::Referrer)), &total),
        campaigns: shares(aggregate(list, now, Some(By::Campaign)), &total),
        sources: by_first_source(list),
        total,
        headline: None,
        status_sources,
    };
    r.headline = headline(&r);
    r
}

/// Customers acquired in the range, grouped by the source of their first visit.
fn by_first_source(list: &[Customer]) -> Vec<SourceLtv> {
    let mut rows: Vec<(SourceLtv, u64)> = Vec::new();
    for c in list.iter().filter(|c| c.in_range) {
        let source = c.first_source.as_deref().unwrap_or("Unknown");
        let i = rows
            .iter()
            .position(|r| r.0.source == source)
            .unwrap_or_else(|| {
                rows.push((
                    SourceLtv {
                        source: source.into(),
                        customers: 0,
                        lifetime_usd: 0.0,
                        avg_usd: 0.0,
                        renewals: 0,
                        repeat_share: 0.0,
                    },
                    0,
                ));
                rows.len() - 1
            });
        let (r, repeat) = &mut rows[i];
        r.customers += 1;
        r.lifetime_usd += c.net_usd;
        r.renewals += c.payments.saturating_sub(1);
        *repeat += (c.payments > 1) as u64;
    }
    let mut out: Vec<SourceLtv> = rows
        .into_iter()
        .map(|(mut r, repeat)| {
            r.avg_usd = r.lifetime_usd / r.customers as f64;
            r.repeat_share = repeat as f64 / r.customers as f64;
            r
        })
        .collect();
    out.sort_by(|a, b| {
        (a.source == "Unknown")
            .cmp(&(b.source == "Unknown"))
            .then(b.lifetime_usd.total_cmp(&a.lifetime_usd))
            .then(a.source.cmp(&b.source))
    });
    if out.len() > MAX_SOURCES {
        let rest = out.split_off(MAX_SOURCES - 1);
        let customers: u64 = rest.iter().map(|r| r.customers).sum();
        let lifetime_usd: f64 = rest.iter().map(|r| r.lifetime_usd).sum();
        let repeat: f64 = rest
            .iter()
            .map(|r| r.repeat_share * r.customers as f64)
            .sum();
        out.push(SourceLtv {
            source: "Other sources".into(),
            customers,
            lifetime_usd,
            avg_usd: lifetime_usd / customers as f64,
            renewals: rest.iter().map(|r| r.renewals).sum(),
            repeat_share: repeat / customers as f64,
        });
    }
    out
}

fn key_of(c: &Customer, by: By) -> (bool, Option<String>) {
    if c.unattributed {
        return (true, None);
    }
    (
        false,
        match by {
            By::Channel => c.channel.clone(),
            By::Referrer => c.referrer_host.as_deref().map(source_domain),
            By::Campaign => c.campaign.clone(),
        },
    )
}

fn ratio(n: f64, d: u64) -> Option<f64> {
    (d > 0).then_some(n / d as f64)
}

/// One row per key with customers acquired in the range; `by` None gives the single total row.
fn aggregate(list: &[Customer], now: OffsetDateTime, by: Option<By>) -> Vec<RetentionRow> {
    let mut rows: Vec<RetentionRow> = Vec::new();
    for c in list {
        let (unattributed, key) = by.map_or((false, None), |b| key_of(c, b));
        let i = match rows
            .iter()
            .position(|r| r.unattributed == unattributed && r.key == key)
        {
            Some(i) => i,
            None => {
                rows.push(RetentionRow {
                    label: match (&key, unattributed, by) {
                        (_, true, _) => "Unattributed".into(),
                        (_, _, None) => "All customers".into(),
                        (Some(k), _, Some(By::Referrer)) => source_name(k),
                        (Some(k), _, _) => k.clone(),
                        (None, _, _) => "(none)".into(),
                    },
                    key,
                    unattributed,
                    ..Default::default()
                });
                rows.len() - 1
            }
        };
        let r = &mut rows[i];
        if c.in_range {
            r.customers += 1;
            r.still_paying += c.still_paying(now) as u64;
            r.first_payment_usd += c.first_payment_usd;
            r.refunded_usd += c.refunded_usd;
            r.net_ltv_usd += c.net_usd;
            r.refund_rate = Some(r.refund_rate.unwrap_or(0.0) + c.any_refund as u8 as f64);
        }
        if c.in_churn_cohort(now) {
            r.churn_customers += 1;
            r.churned += c.churned(now) as u64;
        }
    }
    rows.retain(|r| r.customers > 0 || by.is_none());
    for r in &mut rows {
        r.avg_ltv_usd = ratio(r.net_ltv_usd, r.customers);
        r.refund_rate = ratio(r.refund_rate.unwrap_or(0.0), r.customers);
        r.churn_30d = ratio(r.churned as f64, r.churn_customers);
    }
    rows.sort_by(|a, b| {
        a.unattributed
            .cmp(&b.unattributed)
            .then(b.customers.cmp(&a.customers))
            .then(b.net_ltv_usd.total_cmp(&a.net_ltv_usd))
            .then(a.label.cmp(&b.label))
    });
    rows
}

fn shares(mut rows: Vec<RetentionRow>, total: &RetentionRow) -> Vec<RetentionRow> {
    for r in &mut rows {
        r.share_customers = ratio(r.customers as f64, total.customers);
        r.share_still_paying = ratio(r.still_paying as f64, total.still_paying);
    }
    rows
}

fn pct(v: f64) -> String {
    format!("{:.0}%", v * 100.0)
}

/// The most striking true statement about who stays, or None when the data is too thin to say one.
pub fn headline(r: &Retention) -> Option<String> {
    let t = &r.total;
    if t.customers < THIN_CUSTOMERS || t.still_paying < THIN_PAYING {
        return None;
    }
    let named = |rows: &[RetentionRow]| -> Vec<RetentionRow> {
        rows.iter()
            .filter(|x| !x.unattributed && x.key.is_some() && x.customers >= HEADLINE_MIN_ROW)
            .cloned()
            .collect()
    };
    let candidates: Vec<RetentionRow> = [named(&r.referrers), named(&r.channels)].concat();
    let mut best: Option<(f64, String)> = None;
    for x in &candidates {
        let (Some(sc), Some(sp)) = (x.share_customers, x.share_still_paying) else {
            continue;
        };
        let gap = sc - sp;
        if gap.abs() < HEADLINE_GAP || best.as_ref().is_some_and(|b| b.0 >= gap.abs()) {
            continue;
        }
        let text = if gap > 0.0 {
            format!(
                "{} sent {} of your customers but only {} of the ones still paying.",
                x.label,
                pct(sc),
                pct(sp)
            )
        } else {
            format!(
                "{} sent {} of your customers but {} of the ones still paying.",
                x.label,
                pct(sc),
                pct(sp)
            )
        };
        best = Some((gap.abs(), text));
    }
    if let Some((_, text)) = best {
        return Some(text);
    }
    if r.day_one {
        return None;
    }
    let biggest = candidates.iter().max_by_key(|x| x.customers)?;
    let richest = candidates
        .iter()
        .filter(|x| x.label != biggest.label)
        .max_by(|a, b| {
            a.avg_ltv_usd
                .unwrap_or(0.0)
                .total_cmp(&b.avg_ltv_usd.unwrap_or(0.0))
        })?;
    let (rich, big) = (richest.avg_ltv_usd?, biggest.avg_ltv_usd?);
    (big > 0.0 && rich / big >= 2.0).then(|| {
        format!(
            "A customer from {} is worth {:.1}x one from {} so far.",
            richest.label,
            rich / big,
            biggest.label
        )
    })
}

#[cfg(test)]
mod tests;
