use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use duckdb::types::{TimeUnit, Value};
use duckdb::{Connection, named_params, params};
use time::{Duration, OffsetDateTime, UtcOffset};

use crate::almost::AlmostPaid;
use crate::channel::Channel;
use crate::index::{self, Indexes, SiteIndex, Zones, goals, read, rows};
use crate::providers::Subscription;
use crate::reading::ReadRow;
use crate::retention::{self, Mrr, Retention};
use crate::stats::{
    self, Activity, GoalCount, GoalRow, Journey, Overview, PathPay, PaymentFilter, PaymentPage,
    PaymentSummary, Period, Report, Who,
};
use crate::stats::{BreakdownRow, Dimension, Filter, GoalStat, ProviderSplit, Step, StepCount};
use crate::visitors::{self, Facets, Timeline, VisitorFilter, VisitorPage};

mod duck;
mod payments;
mod store;
mod touches;

use touches::{
    FLUSH_AFTER, MAX_PENDING, Pending, TOUCH_COLUMNS, TOUCH_TABLE, TOUCH_TABLES, earliest,
    flush_touches, keep_earlier, reclassify_channels, ts_value,
};

/// How long a page was read and how far it was scrolled, sent when the visitor leaves it.
#[derive(Debug, Clone)]
pub struct Read {
    pub site_id: String,
    pub ts: OffsetDateTime,
    pub visitor_id: String,
    pub path: String,
    pub secs: u16,
    pub scroll: u8,
    /// Web vitals of the page load, sent with its first read: LCP ms, slowest interaction ms, layout shift x1000.
    pub vitals: Option<[u32; 3]>,
}

/// An uncaught browser error, kept for ERROR_DAYS.
#[derive(Debug, Clone)]
pub struct JsError {
    pub site_id: String,
    pub ts: OffsetDateTime,
    pub visitor_id: String,
    pub path: String,
    pub message: String,
    pub source: String,
    pub line: u32,
}

/// Days browser errors are kept.
pub const ERROR_DAYS: i64 = 30;

#[derive(Debug, Clone)]
pub struct Event {
    pub site_id: String,
    pub ts: OffsetDateTime,
    pub visitor_id: String,
    pub session_id: String,
    pub kind: String,
    pub name: Option<String>,
    pub path: String,
    pub referrer_host: Option<String>,
    pub utm_source: Option<String>,
    pub utm_medium: Option<String>,
    pub utm_campaign: Option<String>,
    pub utm_content: Option<String>,
    pub utm_term: Option<String>,
    pub channel: String,
    pub country: Option<String>,
    pub device: String,
    pub browser: String,
    pub os: String,
    pub region: Option<String>,
    pub city: Option<String>,
    /// Page hostname, lowercase.
    pub host: Option<String>,
    /// Browser language as "en" or "en-US".
    pub language: Option<String>,
    /// How a Direct visit arrived; None on other channels.
    pub direct: Option<String>,
}

/// Provider of sample payments, and with a dash the prefix of sample visitor and session IDs.
pub const SAMPLE: &str = "sample";

/// Status of a free trial start; stored apart from payments, only to credit the trial's later charges.
pub const TRIAL: &str = "trial";

/// A payment as stored, one row per provider payment ID so re-syncs never double count.
#[derive(Debug, Clone, PartialEq)]
pub struct Payment {
    pub site_id: String,
    pub provider: String,
    pub provider_payment_id: String,
    pub ts: OffsetDateTime,
    /// Amount in the currency's minor unit (cents).
    pub amount: i64,
    pub currency: String,
    pub amount_usd: Option<f64>,
    /// Refunded and charged-back amount in minor units; net revenue is amount minus this.
    pub refunded: i64,
    /// paid, refunded, partially_refunded, failed, or trial for a free trial start
    pub status: String,
    pub visitor_id: Option<String>,
    /// Provider's opaque customer ID, used so renewals inherit the first payment's source.
    pub customer_id: Option<String>,
    pub is_renewal: bool,
    /// Product or plan name, when the provider reports one.
    pub plan: Option<String>,
}

/// Storage for events and payments. DuckDB today; ClickHouse can implement this later.
pub trait EventStore: Send + Sync {
    fn insert_events(&self, events: &[Event]) -> anyhow::Result<()>;
    /// Inserts or replaces payments keyed by (site_id, provider, provider_payment_id).
    fn upsert_payments(&self, payments: &[Payment]) -> anyhow::Result<()>;
    /// Drops one provider's payments, trials and credits of a site from `since` on, before importing them again.
    fn forget_payments(
        &self,
        site_id: &str,
        provider: &str,
        since: OffsetDateTime,
    ) -> anyhow::Result<()>;
    /// Replaces the stored subscription states of one provider of a site.
    fn replace_subscriptions(
        &self,
        site_id: &str,
        provider: &str,
        subscriptions: &[Subscription],
    ) -> anyhow::Result<()>;
    /// Monthly recurring revenue of paying subscriptions now, and the part from customers who first paid in the period; None until a subscription has a price.
    fn mrr(
        &self,
        site_id: &str,
        period: &Period,
        now: OffsetDateTime,
    ) -> anyhow::Result<Option<Mrr>>;
    /// Customers acquired in the period and how many still pay, by first channel, referrer and campaign.
    fn retention(
        &self,
        site_id: &str,
        period: &Period,
        now: OffsetDateTime,
    ) -> anyhow::Result<Retention>;
    /// Net revenue per visitor in the weeks after the first visit, by month of that visit and channel.
    fn payback(
        &self,
        site_id: &str,
        period: &Period,
        now: OffsetDateTime,
    ) -> anyhow::Result<Vec<crate::payback::PaybackRow>>;
    #[cfg(test)]
    fn count_events(&self, site_id: &str) -> anyhow::Result<u64>;
    /// Events and pageviews the site stored since `since`, for plan usage.
    fn usage_since(&self, site_id: &str, since: OffsetDateTime) -> anyhow::Result<(u64, u64)>;
    /// Removes every sample row of the site: events and visitors tagged by ID, payments of the sample provider.
    fn remove_sample(&self, site_id: &str) -> anyhow::Result<()>;
    /// The first pageview of the newest visitor, as the dashboard shows that visitor.
    fn latest_pageview(&self, site_id: &str) -> anyhow::Result<Option<LatestPageview>>;
    /// Events per site in the last 24 hours.
    fn events_today(&self) -> anyhow::Result<Vec<(String, u64)>>;
    /// Removes everything stored for the site.
    fn purge_site(&self, site_id: &str) -> anyhow::Result<()>;
    /// When the site's first event arrived.
    fn first_event(&self, site_id: &str) -> anyhow::Result<Option<OffsetDateTime>>;
    /// Bumped on every write to the site; 0 for stores that do not count writes.
    fn generation(&self, _site_id: &str) -> u64 {
        0
    }
    /// Site ids as their data changes; None for stores that do not announce writes.
    /// Result cache hits and misses, when reads go through one.
    fn cache_counts(&self) -> Option<(u64, u64)> {
        None
    }

    fn subscribe(&self) -> Option<tokio::sync::broadcast::Receiver<String>> {
        None
    }
    /// Stores events flagged as bots, with why, apart from visits and every metric.
    fn insert_bots(&self, bots: &[(Event, &str)]) -> anyhow::Result<()>;
    /// Stores reading time and scroll depth, kept apart from events and the session index.
    fn insert_reads(&self, reads: &[Read]) -> anyhow::Result<()>;
    /// Stores browser errors and drops those older than ERROR_DAYS.
    fn insert_errors(&self, errors: &[JsError]) -> anyhow::Result<()>;
    /// Reading per page in the range, most read first, with those who paid shown apart.
    fn reading(&self, site_id: &str, period: &Period) -> anyhow::Result<Vec<ReadRow>>;
    /// Web vitals per page with the conversion and revenue of the visitors who loaded it.
    fn speed(&self, site_id: &str, period: &Period) -> anyhow::Result<crate::speed::Speed>;
    /// Bot visitors filtered in the last `days` days.
    fn bots_filtered(&self, site_id: &str, days: i64) -> anyhow::Result<u64>;
    /// Providers with at least one stored payment for the site.
    fn payment_providers(&self, site_id: &str) -> anyhow::Result<Vec<String>>;
    /// Goal completions after unix microsecond `after`, oldest first: microseconds, goal, page and visitor.
    fn goals_since(
        &self,
        site_id: &str,
        after: i64,
        limit: u32,
    ) -> anyhow::Result<Vec<(i64, String, String, String)>>;
    /// Current UTC offset of IANA zone `tz`.
    fn utc_offset(&self, tz: &str) -> anyhow::Result<UtcOffset>;

    /// Whether reads of the site no longer wait on a background load.
    fn settled(&self, _site_id: &str) -> bool {
        true
    }
    /// Recomputes the credited touch of every payment of a site; unattributed payments get a row with a NULL session.
    fn rebuild_attribution(
        &self,
        site_id: &str,
        model: &str,
        window_days: i64,
    ) -> anyhow::Result<()>;
    /// Recomputes credit only for payments changed since the last run and their customers' other payments; false when none changed.
    fn refresh_attribution(
        &self,
        site_id: &str,
        model: &str,
        window_days: i64,
    ) -> anyhow::Result<bool>;
    fn overview(&self, site_id: &str, period: &Period) -> anyhow::Result<Overview> {
        self.overview_in(site_id, period, &Filter::default())
    }
    fn overview_in(&self, site_id: &str, period: &Period, f: &Filter) -> anyhow::Result<Overview>;
    fn timeseries_in(
        &self,
        site_id: &str,
        period: &Period,
        f: &Filter,
    ) -> anyhow::Result<Vec<stats::DayPoint>>;
    #[cfg(test)]
    fn timeseries(&self, site_id: &str, period: &Period) -> anyhow::Result<Vec<stats::DayPoint>>;
    fn breakdown(
        &self,
        site_id: &str,
        period: &Period,
        dimension: Dimension,
    ) -> anyhow::Result<Vec<BreakdownRow>> {
        self.breakdown_in(site_id, period, dimension, &Filter::default())
    }
    fn breakdown_in(
        &self,
        site_id: &str,
        period: &Period,
        dimension: Dimension,
        f: &Filter,
    ) -> anyhow::Result<Vec<BreakdownRow>>;
    /// Pages viewed last before paying, by the revenue of those payments.
    fn last_pages_in(
        &self,
        site_id: &str,
        period: &Period,
        f: &Filter,
    ) -> anyhow::Result<Vec<BreakdownRow>>;
    /// Pages viewed at any point before paying, by the revenue of those payments, then pages with no revenue.
    fn money_pages_in(
        &self,
        site_id: &str,
        period: &Period,
        f: &Filter,
    ) -> anyhow::Result<Vec<BreakdownRow>>;
    fn payment_list(
        &self,
        site_id: &str,
        period: &Period,
        filter: PaymentFilter,
        limit: u32,
        offset: u32,
    ) -> anyhow::Result<PaymentPage> {
        self.payment_list_in(site_id, period, filter, limit, offset, &Filter::default())
    }
    fn payment_list_in(
        &self,
        site_id: &str,
        period: &Period,
        filter: PaymentFilter,
        limit: u32,
        offset: u32,
        f: &Filter,
    ) -> anyhow::Result<PaymentPage>;
    /// The payer's sessions in the window before the payment plus the credited one, oldest first.
    fn journey(
        &self,
        site_id: &str,
        provider: &str,
        provider_payment_id: &str,
        window_days: i64,
    ) -> anyhow::Result<Option<Journey>>;
    /// Totals, current and previous daily series, the four breakdowns and setup facts.
    #[cfg(test)]
    fn report(&self, site_id: &str, period: &Period) -> anyhow::Result<Report> {
        self.report_in(site_id, period, &Filter::default())
    }
    fn report_in(&self, site_id: &str, period: &Period, f: &Filter) -> anyhow::Result<Report>;
    /// Per local hour of the period's first day.
    fn hourly(
        &self,
        site_id: &str,
        period: &Period,
        f: &Filter,
    ) -> anyhow::Result<Vec<stats::DayPoint>>;
    fn payment_summary(&self, site_id: &str, period: &Period) -> anyhow::Result<PaymentSummary>;
    /// Days, visits and pageviews from each first payment's payer's first visit to the payment.
    fn path_to_purchase(&self, site_id: &str, period: &Period) -> anyhow::Result<Vec<PathPay>>;
    /// Visitors who reached pricing or checkout, by channel, and where non-buyers left from.
    fn almost_paid(&self, site_id: &str, period: &Period) -> anyhow::Result<AlmostPaid>;
    /// Payments per provider, new against renewals and why unmatched ones did not match.
    fn payment_split(&self, site_id: &str, period: &Period) -> anyhow::Result<Vec<ProviderSplit>>;
    /// Visitors who reached each step in order.
    fn funnel(
        &self,
        site_id: &str,
        period: &Period,
        steps: &[Step],
        f: &Filter,
    ) -> anyhow::Result<Vec<StepCount>>;
    /// Custom goals and views of `pages`, with completions and visitors by channel.
    fn goal_table(
        &self,
        site_id: &str,
        period: &Period,
        pages: &[String],
        f: &Filter,
    ) -> anyhow::Result<Vec<GoalStat>>;
    /// Last seen device and sessions per day before each moment, in zone `tz`.
    fn activity(&self, site_id: &str, tz: &str, who: &[Who]) -> anyhow::Result<Vec<Activity>>;
    fn goal_counts(&self, site_id: &str, period: &Period) -> anyhow::Result<Vec<GoalCount>>;
    /// Completions of goal `goal`, newest first, and their total.
    fn goal_list(
        &self,
        site_id: &str,
        period: &Period,
        goal: &str,
        limit: u32,
        offset: u32,
    ) -> anyhow::Result<(u64, Vec<GoalRow>)>;
    /// Visitors seen in the range, last seen first.
    fn visitor_list(
        &self,
        site_id: &str,
        period: &Period,
        filter: &VisitorFilter,
        limit: u32,
        offset: u32,
    ) -> anyhow::Result<VisitorPage>;
    fn visitor_facets(&self, site_id: &str, period: &Period) -> anyhow::Result<Facets>;
    /// Plans paying visitors bought, with the net USD of those payments, most first.
    fn plans(&self, site_id: &str) -> anyhow::Result<Vec<(String, f64)>>;
    /// Every visit, pageview, goal, exit and payment of one visitor, oldest first.
    fn timeline(&self, site_id: &str, visitor_id: &str) -> anyhow::Result<Option<Timeline>>;
}

/// First and last imported day of every site, or of one.
fn imported_spans(
    conn: &Connection,
    site_id: Option<&str>,
) -> anyhow::Result<HashMap<String, (time::Date, time::Date)>> {
    let mut stmt = conn.prepare(
        "SELECT site_id, min(day)::VARCHAR, max(day)::VARCHAR FROM imported
        WHERE site_id = coalesce(?, site_id) GROUP BY site_id",
    )?;
    let rows = stmt.query_map(params![site_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut out = HashMap::new();
    for row in rows {
        let (site, first, last) = row?;
        if let (Some(first), Some(last)) =
            (crate::imported::date(&first), crate::imported::date(&last))
        {
            out.insert(site, (first, last));
        }
    }
    Ok(out)
}

/// Payments whose credit is recomputed: all of a site's, or with `$only_dirty` the changed ones and every payment of their customers.
macro_rules! attribution_targets {
    () => {
        "(SELECT p.provider, p.provider_payment_id FROM payments p
    WHERE p.site_id = $site AND (NOT $only_dirty OR EXISTS (
        SELECT 1 FROM attribution_dirty d
        JOIN payments q ON q.site_id = d.site_id AND q.provider = d.provider AND q.provider_payment_id = d.provider_payment_id
        WHERE d.site_id = $site AND d.provider = p.provider
            AND (q.provider_payment_id = p.provider_payment_id OR q.customer_id = p.customer_id))))"
    };
}

const CLEAR_ATTRIBUTION: &str = concat!(
    "DELETE FROM attribution a USING ",
    attribution_targets!(),
    " t WHERE a.site_id = $site AND a.provider = t.provider AND a.provider_payment_id = t.provider_payment_id"
);

/// Sessions as touches (first pageview's fields), then the credited session per payment, then renewal inheritance.
/// A payment without a visitor ID is credited from the customer's latest free trial start before it.
const REBUILD_ATTRIBUTION: &str = concat!(
    "
INSERT INTO attribution
WITH starts AS (
    SELECT visitor_id, session_id, ts, channel, referrer_host, utm_campaign, path, country, device
    FROM touches
    WHERE site_id = $site
),
pays AS (
    SELECT p.provider, p.provider_payment_id, p.ts, coalesce(p.visitor_id, tr.visitor_id) AS visitor_id,
        coalesce(tr.ts, p.ts) AS touch_by, p.customer_id, p.is_renewal, p.status
    FROM payments p
    JOIN ",
    attribution_targets!(),
    " targets USING (provider, provider_payment_id)
    LEFT JOIN trials tr ON p.visitor_id IS NULL AND tr.site_id = p.site_id AND tr.provider = p.provider
        AND tr.customer_id = p.customer_id AND tr.ts <= p.ts
    WHERE p.site_id = $site
    QUALIFY row_number() OVER (PARTITION BY p.provider, p.provider_payment_id ORDER BY tr.ts DESC NULLS LAST) = 1
),
own AS (
    SELECT p.provider, p.provider_payment_id, t.*
    FROM pays p
    JOIN starts t ON t.visitor_id = p.visitor_id
        AND t.ts <= p.touch_by
        AND epoch_us(t.ts) >= epoch_us(p.touch_by) - $window_days * 86400000000
    QUALIFY row_number() OVER (
        PARTITION BY p.provider, p.provider_payment_id
        ORDER BY
            CASE WHEN $model = 'first_touch' THEN epoch_us(t.ts)
                 WHEN $model = 'last_touch' THEN 0
                 ELSE (t.channel = 'Direct')::BIGINT END,
            CASE WHEN $model = 'first_touch' THEN 0 ELSE -epoch_us(t.ts) END,
            t.session_id
    ) = 1
),
firsts AS (
    SELECT provider, customer_id, provider_payment_id
    FROM pays
    WHERE customer_id IS NOT NULL AND status <> 'failed'
    QUALIFY row_number() OVER (PARTITION BY provider, customer_id ORDER BY ts, provider_payment_id) = 1
)
SELECT $site, p.provider, p.provider_payment_id, $model,
    coalesce(inh.session_id, o.session_id),
    coalesce(inh.channel, o.channel),
    CASE WHEN inh.session_id IS NOT NULL THEN inh.referrer_host ELSE o.referrer_host END,
    CASE WHEN inh.session_id IS NOT NULL THEN inh.utm_campaign ELSE o.utm_campaign END,
    coalesce(inh.path, o.path),
    CASE WHEN inh.session_id IS NOT NULL THEN inh.country ELSE o.country END,
    coalesce(inh.device, o.device),
    coalesce(inh.ts, o.ts)
FROM pays p
LEFT JOIN own o USING (provider, provider_payment_id)
LEFT JOIN firsts f ON p.is_renewal AND f.provider = p.provider AND f.customer_id = p.customer_id
LEFT JOIN own inh ON inh.provider = f.provider AND inh.provider_payment_id = f.provider_payment_id
"
);

/// Marks every payment after a customer's first kept payment, across all time, as a renewal.
const MARK_RENEWALS: &str = "
UPDATE payments SET is_renewal = true
FROM (
    SELECT site_id, provider, provider_payment_id
    FROM payments
    WHERE customer_id IS NOT NULL AND status <> 'failed' AND site_id = coalesce(?, site_id)
    QUALIFY row_number() OVER (PARTITION BY site_id, provider, customer_id ORDER BY ts, provider_payment_id) > 1
) later
WHERE NOT payments.is_renewal AND payments.site_id = later.site_id
    AND payments.provider = later.provider AND payments.provider_payment_id = later.provider_payment_id
";

#[derive(Debug, Clone)]
pub struct LatestPageview {
    pub path: String,
    pub country: Option<String>,
    pub device: String,
    pub referrer_host: Option<String>,
}

// Lock and wait unwraps below panic only if a holder panicked mid-write, when the store state is unknown.
pub struct DuckStore {
    conn: Mutex<Connection>,
    /// Writes `touches` and `first_touches` apart from events; writes that include touch rows hold it too.
    touch_conn: Arc<Mutex<Connection>>,
    pending: Arc<Mutex<Pending>>,
    /// Set while a flush of `pending` is scheduled.
    flush_queued: Arc<AtomicBool>,
    index: Arc<Indexes>,
    zones: Zones,
    /// Idle read connections, so reads never wait on each other or on writes.
    readers: Mutex<Vec<Connection>>,
    /// Events waiting to be written, so concurrent inserts share one transaction.
    queue: Mutex<Queue>,
    written: Condvar,
    /// First and last imported day per site, so ranges outside them skip looking.
    imported_sites: Mutex<HashMap<String, (time::Date, time::Date)>>,
}

impl Drop for DuckStore {
    fn drop(&mut self) {
        self.index.join_loads();
    }
}

#[derive(Default)]
struct Queue {
    events: Vec<Event>,
    /// Batch the queued events go out in, the last batch written, and whether one is being written.
    next: u64,
    done: u64,
    writing: bool,
    /// Errors of failed batches.
    failed: HashMap<u64, String>,
}

/// A pooled read connection, returned to the pool on drop.
pub struct Reader<'a> {
    store: &'a DuckStore,
    conn: Option<Connection>,
}

impl std::ops::Deref for Reader<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        // Only Drop takes the connection out.
        self.conn.as_ref().unwrap()
    }
}

impl Drop for Reader<'_> {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            self.store.readers.lock().unwrap().push(conn);
        }
    }
}

/// Memory budget of session indexes in bytes, from VIRLING_INDEX_MB (0 turns them off), else a quarter of memory and at least 512 MB.
pub fn index_cap() -> usize {
    match std::env::var("VIRLING_INDEX_MB")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
    {
        Some(mb) => mb * 1_000_000,
        None => (memory_bytes().unwrap_or(0) / 4).max(512_000_000),
    }
}

/// Memory this process may use: the machine's (Linux, else macOS sysctl), or its container's limit when lower.
fn memory_bytes() -> Option<usize> {
    let total = match std::fs::read_to_string("/proc/meminfo") {
        Ok(info) => {
            info.lines()
                .find_map(|l| l.strip_prefix("MemTotal:"))?
                .trim()
                .trim_end_matches("kB")
                .trim()
                .parse::<usize>()
                .ok()?
                * 1024
        }
        Err(_) => {
            let out = std::process::Command::new("sysctl")
                .args(["-n", "hw.memsize"])
                .output()
                .ok()?;
            String::from_utf8(out.stdout).ok()?.trim().parse().ok()?
        }
    };
    let limit = std::fs::read_to_string("/sys/fs/cgroup/memory.max")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok());
    Some(limit.map_or(total, |l| l.min(total)))
}

#[cfg(test)]
type EventRow = (
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    String,
    String,
);

#[cfg(test)]
impl DuckStore {
    /// (path, channel, referrer_host, kind, name, country, device, visitor_id) for every event, oldest first.
    pub fn dump(&self) -> Vec<EventRow> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT path, channel, referrer_host, kind, name, country, device, visitor_id FROM events ORDER BY ts, path")
            .unwrap();
        stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    }
}

#[cfg(test)]
mod payment_tests;

#[cfg(test)]
mod channel_tests;
