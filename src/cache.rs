use std::any::Any;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use time::{OffsetDateTime, UtcOffset};
use tokio::sync::broadcast;

use crate::almost::AlmostPaid;
use crate::events::{Event, EventStore, JsError, LatestPageview, Payment, Read};
use crate::providers::Subscription;
use crate::reading::ReadRow;
use crate::retention::{Mrr, Retention};
use crate::stats::{
    self, Activity, BreakdownRow, Dimension, Filter, GoalCount, GoalRow, GoalStat, Journey,
    Overview, PathPay, PaymentFilter, PaymentPage, PaymentSummary, Period, ProviderSplit, Report,
    Step, StepCount, Who,
};
use crate::visitors::{Facets, Timeline, VisitorFilter, VisitorPage};

/// Entries kept before the cache starts over.
const CAPACITY: usize = 2000;
/// Live events wait at most this long before a site's cached reads are dropped.
const LIVE: Duration = Duration::from_secs(5);

type Entry = (u64, Arc<dyn Any + Send + Sync>);

#[derive(Default)]
struct State {
    /// Bumped whenever a site's data changes.
    generations: HashMap<String, u64>,
    /// When each site's generation last moved, and whether live events wait for the next move.
    moved: HashMap<String, (Instant, bool)>,
    entries: HashMap<(String, String), Entry>,
}

impl State {
    fn bump(&mut self, changes: &broadcast::Sender<String>, site: &str) {
        *self.generations.entry(site.to_string()).or_default() += 1;
        self.moved.insert(site.to_string(), (Instant::now(), false));
        self.entries.retain(|(s, _), _| s != site);
        changes.send(site.to_string()).ok();
    }
}

/// Read results per site and arguments, dropped when that site's data changes; live events at most once per `window`.
pub struct Cached<S> {
    inner: S,
    state: Arc<Mutex<State>>,
    window: Duration,
    /// Announces each site whose data changed.
    changes: broadcast::Sender<String>,
    hits: AtomicU64,
    misses: AtomicU64,
    /// Milliseconds of each store read by kind, kept only when profiling.
    timings: Option<Mutex<HashMap<String, Vec<f64>>>>,
}

impl<S: EventStore> Cached<S> {
    pub fn new(inner: S) -> Self {
        Self {
            inner,
            state: Arc::default(),
            window: LIVE,
            changes: broadcast::channel(256).0,
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
            timings: None,
        }
    }

    /// Like `new`, also keeping the time of every store read for `timings`.
    pub fn profiled(inner: S) -> Self {
        Self {
            timings: Some(Mutex::default()),
            ..Self::new(inner)
        }
    }

    /// Reads served from the cache and reads that went to the store.
    pub fn counts(&self) -> (u64, u64) {
        (
            self.hits.load(Ordering::Relaxed),
            self.misses.load(Ordering::Relaxed),
        )
    }

    /// Takes the store read times kept since the last call, by kind.
    pub fn timings(&self) -> Vec<(String, Vec<f64>)> {
        let Some(t) = &self.timings else {
            return Vec::new();
        };
        let mut all: Vec<_> = std::mem::take(&mut *t.lock().unwrap())
            .into_iter()
            .collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    }

    fn timed<T>(&self, site_id: &str, kind: &str, read: impl FnOnce() -> T) -> T {
        let started = Instant::now();
        let value = read();
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        tracing::debug!(site_id, kind, ms, "store read");
        if let Some(t) = &self.timings {
            t.lock()
                .unwrap()
                .entry(kind.to_string())
                .or_default()
                .push(ms);
        }
        value
    }

    fn get<T: Clone + Send + Sync + 'static>(
        &self,
        site_id: &str,
        key: String,
        read: impl FnOnce() -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let entry = (site_id.to_string(), key);
        let generation = {
            let state = self.state.lock().unwrap();
            let generation = state.generations.get(site_id).copied().unwrap_or(0);
            if let Some((g, value)) = state.entries.get(&entry)
                && *g == generation
                && let Some(v) = value.downcast_ref::<T>()
            {
                self.hits.fetch_add(1, Ordering::Relaxed);
                return Ok(v.clone());
            }
            generation
        };
        self.misses.fetch_add(1, Ordering::Relaxed);
        let kind = entry.1.split(' ').next().unwrap_or_default();
        let value = self.timed(site_id, kind, read)?;
        let mut state = self.state.lock().unwrap();
        if state.generations.get(site_id).copied().unwrap_or(0) == generation {
            if state.entries.len() >= CAPACITY {
                state.entries.clear();
            }
            state
                .entries
                .insert(entry, (generation, Arc::new(value.clone())));
        }
        Ok(value)
    }

    /// Forgets everything read for `sites`; call after their data is written.
    fn changed<'a>(&self, sites: impl IntoIterator<Item = &'a str>) {
        let mut state = self.state.lock().unwrap();
        for site in sites {
            state.bump(&self.changes, site);
        }
    }

    /// Like `changed` for live events: a site moves at once if it has not moved within the window, else when the window ends.
    fn arrived<'a>(&self, sites: impl IntoIterator<Item = &'a str>) {
        let mut sites: Vec<&str> = sites.into_iter().collect();
        sites.sort_unstable();
        sites.dedup();
        let mut state = self.state.lock().unwrap();
        for site in sites {
            let Some((at, waiting)) = state.moved.get_mut(site) else {
                state.bump(&self.changes, site);
                continue;
            };
            let left = self.window.saturating_sub(at.elapsed());
            if left.is_zero() {
                state.bump(&self.changes, site);
                continue;
            }
            if std::mem::replace(waiting, true) {
                continue;
            }
            // Weak, so a dropped cache ends the wait without a change.
            let (weak, changes, site) = (
                Arc::downgrade(&self.state),
                self.changes.clone(),
                site.to_string(),
            );
            std::thread::spawn(move || {
                std::thread::sleep(left);
                let Some(state) = weak.upgrade() else {
                    return;
                };
                let mut state = state.lock().unwrap();
                if state.moved.get(&site).is_some_and(|m| m.1) {
                    state.bump(&changes, &site);
                }
            });
        }
    }
}

impl<S: EventStore> EventStore for Cached<S> {
    fn insert_events(&self, events: &[Event]) -> anyhow::Result<()> {
        let result = self.inner.insert_events(events);
        self.arrived(events.iter().map(|e| e.site_id.as_str()));
        result
    }

    fn upsert_payments(&self, payments: &[Payment]) -> anyhow::Result<()> {
        let result = self.inner.upsert_payments(payments);
        self.changed(payments.iter().map(|p| p.site_id.as_str()));
        result
    }

    fn remove_sample(&self, site_id: &str) -> anyhow::Result<()> {
        let result = self.inner.remove_sample(site_id);
        self.changed([site_id]);
        result
    }

    fn forget_payments(
        &self,
        site_id: &str,
        provider: &str,
        since: OffsetDateTime,
    ) -> anyhow::Result<()> {
        let result = self.inner.forget_payments(site_id, provider, since);
        self.changed([site_id]);
        result
    }

    fn replace_subscriptions(
        &self,
        site_id: &str,
        provider: &str,
        subscriptions: &[Subscription],
    ) -> anyhow::Result<()> {
        let result = self
            .inner
            .replace_subscriptions(site_id, provider, subscriptions);
        self.changed([site_id]);
        result
    }

    fn rebuild_attribution(
        &self,
        site_id: &str,
        model: &str,
        window_days: i64,
    ) -> anyhow::Result<()> {
        let result = self.inner.rebuild_attribution(site_id, model, window_days);
        self.changed([site_id]);
        result
    }

    fn refresh_attribution(
        &self,
        site_id: &str,
        model: &str,
        window_days: i64,
    ) -> anyhow::Result<bool> {
        let result = self.inner.refresh_attribution(site_id, model, window_days);
        if !matches!(result, Ok(false)) {
            self.changed([site_id]);
        }
        result
    }

    fn retention(
        &self,
        site_id: &str,
        period: &Period,
        now: OffsetDateTime,
    ) -> anyhow::Result<Retention> {
        self.timed(site_id, "retention", || {
            self.inner.retention(site_id, period, now)
        })
    }

    fn payback(
        &self,
        site_id: &str,
        period: &Period,
        now: OffsetDateTime,
    ) -> anyhow::Result<Vec<crate::payback::PaybackRow>> {
        self.timed(site_id, "payback", || {
            self.inner.payback(site_id, period, now)
        })
    }

    fn mrr(
        &self,
        site_id: &str,
        period: &Period,
        now: OffsetDateTime,
    ) -> anyhow::Result<Option<Mrr>> {
        self.timed(site_id, "mrr", || self.inner.mrr(site_id, period, now))
    }

    #[cfg(test)]
    fn count_events(&self, site_id: &str) -> anyhow::Result<u64> {
        self.inner.count_events(site_id)
    }

    fn usage_since(&self, site_id: &str, since: OffsetDateTime) -> anyhow::Result<(u64, u64)> {
        self.inner.usage_since(site_id, since)
    }

    fn latest_pageview(&self, site_id: &str) -> anyhow::Result<Option<LatestPageview>> {
        self.get(site_id, "latest_pageview".into(), || {
            self.inner.latest_pageview(site_id)
        })
    }

    fn first_event(&self, site_id: &str) -> anyhow::Result<Option<OffsetDateTime>> {
        self.get(site_id, "first_event".into(), || {
            self.inner.first_event(site_id)
        })
    }

    fn settled(&self, site_id: &str) -> bool {
        self.inner.settled(site_id)
    }

    fn events_today(&self) -> anyhow::Result<Vec<(String, u64)>> {
        self.inner.events_today()
    }

    fn purge_site(&self, site_id: &str) -> anyhow::Result<()> {
        let result = self.inner.purge_site(site_id);
        self.changed([site_id]);
        result
    }

    fn generation(&self, site_id: &str) -> u64 {
        let state = self.state.lock().unwrap();
        state.generations.get(site_id).copied().unwrap_or(0)
    }

    fn cache_counts(&self) -> Option<(u64, u64)> {
        Some(self.counts())
    }

    fn subscribe(&self) -> Option<broadcast::Receiver<String>> {
        Some(self.changes.subscribe())
    }

    fn insert_reads(&self, reads: &[Read]) -> anyhow::Result<()> {
        let result = self.inner.insert_reads(reads);
        self.arrived(reads.iter().map(|r| r.site_id.as_str()));
        result
    }

    fn insert_errors(&self, errors: &[JsError]) -> anyhow::Result<()> {
        self.inner.insert_errors(errors)
    }

    fn reading(&self, site_id: &str, period: &Period) -> anyhow::Result<Vec<ReadRow>> {
        self.get(site_id, format!("reading {period:?}"), || {
            self.inner.reading(site_id, period)
        })
    }

    fn speed(&self, site_id: &str, period: &Period) -> anyhow::Result<crate::speed::Speed> {
        self.get(site_id, format!("speed {period:?}"), || {
            self.inner.speed(site_id, period)
        })
    }

    fn insert_bots(&self, bots: &[(Event, &str)]) -> anyhow::Result<()> {
        self.inner.insert_bots(bots)
    }

    fn bots_filtered(&self, site_id: &str, days: i64) -> anyhow::Result<u64> {
        self.inner.bots_filtered(site_id, days)
    }

    fn payment_providers(&self, site_id: &str) -> anyhow::Result<Vec<String>> {
        self.inner.payment_providers(site_id)
    }

    fn goals_since(
        &self,
        site_id: &str,
        after: i64,
        limit: u32,
    ) -> anyhow::Result<Vec<(i64, String, String, String)>> {
        self.inner.goals_since(site_id, after, limit)
    }

    fn utc_offset(&self, tz: &str) -> anyhow::Result<UtcOffset> {
        self.inner.utc_offset(tz)
    }

    fn overview_in(&self, site_id: &str, period: &Period, f: &Filter) -> anyhow::Result<Overview> {
        self.get(site_id, format!("overview {period:?} {f:?}"), || {
            self.inner.overview_in(site_id, period, f)
        })
    }

    fn timeseries_in(
        &self,
        site_id: &str,
        period: &Period,
        f: &Filter,
    ) -> anyhow::Result<Vec<stats::DayPoint>> {
        self.get(site_id, format!("timeseries {period:?} {f:?}"), || {
            self.inner.timeseries_in(site_id, period, f)
        })
    }

    #[cfg(test)]
    fn timeseries(&self, site_id: &str, period: &Period) -> anyhow::Result<Vec<stats::DayPoint>> {
        self.inner.timeseries(site_id, period)
    }

    fn breakdown_in(
        &self,
        site_id: &str,
        period: &Period,
        dimension: Dimension,
        f: &Filter,
    ) -> anyhow::Result<Vec<BreakdownRow>> {
        self.get(
            site_id,
            format!("breakdown {period:?} {dimension:?} {f:?}"),
            || self.inner.breakdown_in(site_id, period, dimension, f),
        )
    }

    fn money_pages_in(
        &self,
        site_id: &str,
        period: &Period,
        f: &Filter,
    ) -> anyhow::Result<Vec<BreakdownRow>> {
        self.get(site_id, format!("money_pages {period:?} {f:?}"), || {
            self.inner.money_pages_in(site_id, period, f)
        })
    }

    fn last_pages_in(
        &self,
        site_id: &str,
        period: &Period,
        f: &Filter,
    ) -> anyhow::Result<Vec<BreakdownRow>> {
        self.get(site_id, format!("last_pages {period:?} {f:?}"), || {
            self.inner.last_pages_in(site_id, period, f)
        })
    }

    fn payment_list_in(
        &self,
        site_id: &str,
        period: &Period,
        filter: PaymentFilter,
        limit: u32,
        offset: u32,
        f: &Filter,
    ) -> anyhow::Result<PaymentPage> {
        self.get(
            site_id,
            format!("payment_list {period:?} {filter:?} {limit} {offset} {f:?}"),
            || {
                self.inner
                    .payment_list_in(site_id, period, filter, limit, offset, f)
            },
        )
    }

    fn journey(
        &self,
        site_id: &str,
        provider: &str,
        provider_payment_id: &str,
        window_days: i64,
    ) -> anyhow::Result<Option<Journey>> {
        self.get(
            site_id,
            format!("journey {provider:?} {provider_payment_id:?} {window_days}"),
            || {
                self.inner
                    .journey(site_id, provider, provider_payment_id, window_days)
            },
        )
    }

    fn report_in(&self, site_id: &str, period: &Period, f: &Filter) -> anyhow::Result<Report> {
        self.get(site_id, format!("report {period:?} {f:?}"), || {
            self.inner.report_in(site_id, period, f)
        })
    }

    fn hourly(
        &self,
        site_id: &str,
        period: &Period,
        f: &Filter,
    ) -> anyhow::Result<Vec<stats::DayPoint>> {
        self.get(site_id, format!("hourly {period:?} {f:?}"), || {
            self.inner.hourly(site_id, period, f)
        })
    }

    fn payment_summary(&self, site_id: &str, period: &Period) -> anyhow::Result<PaymentSummary> {
        self.get(site_id, format!("payment_summary {period:?}"), || {
            self.inner.payment_summary(site_id, period)
        })
    }

    fn path_to_purchase(&self, site_id: &str, period: &Period) -> anyhow::Result<Vec<PathPay>> {
        self.get(site_id, format!("path_to_purchase {period:?}"), || {
            self.inner.path_to_purchase(site_id, period)
        })
    }

    fn almost_paid(&self, site_id: &str, period: &Period) -> anyhow::Result<AlmostPaid> {
        self.get(site_id, format!("almost_paid {period:?}"), || {
            self.inner.almost_paid(site_id, period)
        })
    }

    fn payment_split(&self, site_id: &str, period: &Period) -> anyhow::Result<Vec<ProviderSplit>> {
        self.get(site_id, format!("payment_split {period:?}"), || {
            self.inner.payment_split(site_id, period)
        })
    }

    fn funnel(
        &self,
        site_id: &str,
        period: &Period,
        steps: &[Step],
        f: &Filter,
    ) -> anyhow::Result<Vec<StepCount>> {
        self.get(
            site_id,
            format!("funnel {period:?} {steps:?} {f:?}"),
            || self.inner.funnel(site_id, period, steps, f),
        )
    }

    fn goal_table(
        &self,
        site_id: &str,
        period: &Period,
        pages: &[String],
        f: &Filter,
    ) -> anyhow::Result<Vec<GoalStat>> {
        self.get(
            site_id,
            format!("goal_table {period:?} {pages:?} {f:?}"),
            || self.inner.goal_table(site_id, period, pages, f),
        )
    }

    fn activity(&self, site_id: &str, tz: &str, who: &[Who]) -> anyhow::Result<Vec<Activity>> {
        self.get(site_id, format!("activity {tz:?} {who:?}"), || {
            self.inner.activity(site_id, tz, who)
        })
    }

    fn goal_counts(&self, site_id: &str, period: &Period) -> anyhow::Result<Vec<GoalCount>> {
        self.get(site_id, format!("goal_counts {period:?}"), || {
            self.inner.goal_counts(site_id, period)
        })
    }

    fn goal_list(
        &self,
        site_id: &str,
        period: &Period,
        goal: &str,
        limit: u32,
        offset: u32,
    ) -> anyhow::Result<(u64, Vec<GoalRow>)> {
        self.get(
            site_id,
            format!("goal_list {period:?} {goal:?} {limit} {offset}"),
            || self.inner.goal_list(site_id, period, goal, limit, offset),
        )
    }

    fn visitor_list(
        &self,
        site_id: &str,
        period: &Period,
        filter: &VisitorFilter,
        limit: u32,
        offset: u32,
    ) -> anyhow::Result<VisitorPage> {
        self.get(
            site_id,
            format!("visitor_list {period:?} {filter:?} {limit} {offset}"),
            || {
                self.inner
                    .visitor_list(site_id, period, filter, limit, offset)
            },
        )
    }

    fn visitor_facets(&self, site_id: &str, period: &Period) -> anyhow::Result<Facets> {
        self.get(site_id, format!("visitor_facets {period:?}"), || {
            self.inner.visitor_facets(site_id, period)
        })
    }

    fn plans(&self, site_id: &str) -> anyhow::Result<Vec<(String, f64)>> {
        self.get(site_id, "plans".into(), || self.inner.plans(site_id))
    }

    fn timeline(&self, site_id: &str, visitor_id: &str) -> anyhow::Result<Option<Timeline>> {
        self.get(site_id, format!("timeline {visitor_id:?}"), || {
            self.inner.timeline(site_id, visitor_id)
        })
    }
}

#[cfg(test)]
mod tests {
    use time::macros::{date, datetime};

    use super::*;
    use crate::events::DuckStore;

    fn view(visitor: &str, minute: i64) -> Event {
        Event {
            site_id: "s".into(),
            ts: datetime!(2026-10-01 12:00 UTC) + time::Duration::minutes(minute),
            visitor_id: visitor.into(),
            session_id: format!("{visitor}-s"),
            kind: "pageview".into(),
            name: None,
            path: "/".into(),
            referrer_host: Some("news.ycombinator.com".into()),
            utm_source: None,
            utm_medium: None,
            utm_campaign: None,
            utm_content: None,
            utm_term: None,
            channel: "Social".into(),
            country: Some("DE".into()),
            device: "Desktop".into(),
            browser: "Firefox".into(),
            os: "macOS".into(),
            region: None,
            city: None,
            host: None,
            language: None,
            direct: None,
        }
    }

    fn pay(id: &str, visitor: &str) -> Payment {
        Payment {
            site_id: "s".into(),
            provider: "stripe".into(),
            provider_payment_id: id.into(),
            ts: datetime!(2026-10-01 13:00 UTC),
            amount: 1000,
            currency: "usd".into(),
            amount_usd: Some(10.0),
            refunded: 0,
            status: "paid".into(),
            visitor_id: Some(visitor.into()),
            customer_id: Some(format!("cus_{visitor}")),
            is_renewal: false,
            plan: None,
        }
    }

    fn period() -> Period {
        Period {
            from: date!(2026 - 09 - 01),
            to: date!(2026 - 10 - 31),
            tz: "UTC".into(),
        }
    }

    #[test]
    fn cached_reads_match_the_store_and_follow_new_data() {
        let dir = tempfile::tempdir().unwrap();
        let cached = Cached {
            window: Duration::ZERO,
            ..Cached::new(DuckStore::open(&dir.path().join("e.duckdb")).unwrap())
        };
        cached.insert_events(&[view("v1", 0)]).unwrap();
        let p = period();
        let first = cached.report("s", &p).unwrap();
        assert_eq!(first, cached.inner.report("s", &p).unwrap());
        assert_eq!(
            cached.report("s", &p).unwrap(),
            first,
            "a repeat read is served"
        );
        assert_eq!(cached.counts(), (1, 1));

        cached.insert_events(&[view("v2", 5)]).unwrap();
        assert_eq!(cached.overview("s", &p).unwrap().current.visitors, 2);
        assert_eq!(cached.report("s", &p).unwrap().overview.current.visitors, 2);

        assert_eq!(
            cached
                .payment_list("s", &p, PaymentFilter::All, 10, 0)
                .unwrap()
                .total,
            0
        );
        cached.upsert_payments(&[pay("pi_1", "v1")]).unwrap();
        cached
            .rebuild_attribution("s", "last_non_direct", 90)
            .unwrap();
        let list = cached
            .payment_list("s", &p, PaymentFilter::All, 10, 0)
            .unwrap();
        assert_eq!(list.total, 1);
        assert_eq!(
            list,
            cached
                .inner
                .payment_list("s", &p, PaymentFilter::All, 10, 0)
                .unwrap()
        );
        assert!(
            list.rows[0].touch.is_some(),
            "attribution reaches the cached row"
        );
        assert_eq!(
            cached.timeline("s", "v1").unwrap(),
            cached.inner.timeline("s", "v1").unwrap()
        );
    }

    #[test]
    fn a_write_to_one_site_keeps_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let cached = Cached::new(DuckStore::open(&dir.path().join("e.duckdb")).unwrap());
        let p = period();
        cached.overview("other", &p).unwrap();
        cached.insert_events(&[view("v1", 0)]).unwrap();
        let state = cached.state.lock().unwrap();
        assert!(state.entries.keys().any(|(site, _)| site == "other"));
        assert_eq!(state.generations.get("s"), Some(&1));
    }

    #[tokio::test]
    async fn live_events_move_a_site_once_per_window() {
        let dir = tempfile::tempdir().unwrap();
        let cached = Cached {
            window: Duration::from_millis(300),
            ..Cached::new(DuckStore::open(&dir.path().join("e.duckdb")).unwrap())
        };
        let mut changes = cached.subscribe().unwrap();
        let p = period();
        cached.insert_events(&[view("v1", 0)]).unwrap();
        assert_eq!(cached.generation("s"), 1, "the first event shows at once");
        assert_eq!(cached.overview("s", &p).unwrap().current.visitors, 1);
        cached.insert_events(&[view("v2", 5)]).unwrap();
        cached.insert_events(&[view("v3", 6)]).unwrap();
        assert_eq!(cached.generation("s"), 1);
        assert_eq!(cached.overview("s", &p).unwrap().current.visitors, 1);
        assert_eq!(changes.try_recv().unwrap(), "s");
        assert!(
            changes.try_recv().is_err(),
            "later events wait for the window"
        );
        let moved = tokio::time::timeout(Duration::from_secs(2), changes.recv())
            .await
            .expect("the window ends with one change")
            .unwrap();
        assert_eq!(moved, "s");
        assert_eq!(cached.generation("s"), 2);
        assert_eq!(cached.overview("s", &p).unwrap().current.visitors, 3);
    }
}
