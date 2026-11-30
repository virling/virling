pub mod creem;
mod dodo;
pub mod lemonsqueezy;
mod paddle;
mod polar;
pub mod revenuecat;
mod shopify;
mod stripe;
mod woocommerce;

pub(crate) use dodo::BACKFILL as DODO_BACKFILL;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

/// One payment as a provider reports it, before currency conversion.
#[derive(Debug, Clone, PartialEq)]
pub struct Fetched {
    pub provider_payment_id: String,
    pub ts: OffsetDateTime,
    pub amount: i64,
    pub currency: String,
    pub refunded: i64,
    pub status: String,
    pub visitor_id: Option<String>,
    pub customer_id: Option<String>,
    pub is_renewal: bool,
    /// Product or plan name the customer bought; None when the provider does not say.
    pub plan: Option<String>,
    /// Payer's email, only to find a visitor who identified with it; never stored.
    pub email: Option<String>,
}

/// A subscription's current state as the provider reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct Subscription {
    pub subscription_id: String,
    pub customer_id: String,
    pub status: String,
    /// The provider still bills it: active, trialing or retrying a failed renewal.
    pub live: bool,
    /// When a cancelled but still live subscription stops; None when it renews.
    pub ends_at: Option<OffsetDateTime>,
    /// Price per billing period in minor units of `currency`, before discounts and tax; None when unknown.
    pub amount: Option<i64>,
    pub currency: Option<String>,
    /// Billing period unit (day, week, month or year) and how many of them.
    pub interval: Option<String>,
    pub interval_count: i64,
    /// `amount` per month in USD, set by sync.
    pub mrr_usd: Option<f64>,
}

impl Subscription {
    /// `amount` per month in minor units; None without a price or a known interval.
    pub fn monthly(&self) -> Option<f64> {
        Some(self.amount? as f64 / months(self.interval.as_deref()?, self.interval_count)?)
    }
}

/// Months in `count` billing periods of `unit`: day, week, month or year.
pub fn months(unit: &str, count: i64) -> Option<f64> {
    let one = match unit {
        "day" => 12.0 / 365.0,
        "week" => 12.0 / 52.0,
        "month" => 1.0,
        "year" => 12.0,
        _ => return None,
    };
    Some(one * count.max(1) as f64)
}

fn need(store: Option<&str>) -> anyhow::Result<&str> {
    store.ok_or_else(|| anyhow::anyhow!("Enter your store's https address."))
}

/// A store address as `https://host/path` without a trailing slash; None unless it is an https URL.
pub fn store_url(input: &str) -> Option<String> {
    let url = url::Url::parse(input.trim()).ok()?;
    if url.scheme() != "https" || url.host_str().is_none() || url.query().is_some() {
        return None;
    }
    Some(format!(
        "{}{}",
        url.origin().ascii_serialization(),
        url.path().trim_end_matches('/')
    ))
}

/// Product IDs from a comma or space separated list, without duplicates; empty means every product.
pub fn product_list(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in text.split([',', ' ', '\n', '\r', '\t']).map(str::trim) {
        if !id.is_empty() && id.len() <= 100 && !out.iter().any(|o| o == id) && out.len() < 50 {
            out.push(id.to_string());
        }
    }
    out
}

/// Most subscriptions read per round, newest first; older ones fall back to payment recency.
pub const MAX_SUBSCRIPTION_PAGES: u32 = 50;

/// Payment metadata keys that hold the visitor ID, in order; the second is a compatibility alias.
pub const VID_KEYS: [&str; 2] = ["virling_vid", "datafast_visitor_id"];

const SCAN_BACKFILL: Duration = Duration::days(90);
/// How far back a refund rescan reaches, since refunds do not change when an order was created.
const SCAN_REFUND_WINDOW: Duration = Duration::days(60);
const SCAN_REFUND_EVERY: Duration = Duration::hours(6);
const SCAN_OVERLAP: Duration = Duration::minutes(10);

/// Bounds of a newest-first scan, shared by providers that list by creation time only.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct Scan {
    /// Unix seconds; items created before this end the scan.
    pub floor: i64,
    /// When the current (or, while idle, the last) scan started.
    pub started: i64,
    /// When the last refund rescan started.
    pub refund_scan: i64,
}

impl Scan {
    pub fn backfill(now: i64) -> Self {
        Scan {
            floor: now - SCAN_BACKFILL.whole_seconds(),
            started: now,
            refund_scan: now,
        }
    }

    /// The next round: back to just before the last one started, or the whole refund window every few hours.
    pub fn next(self, now: i64) -> Self {
        let mut floor = self.started - SCAN_OVERLAP.whole_seconds();
        let mut refund_scan = self.refund_scan;
        if now - refund_scan >= SCAN_REFUND_EVERY.whole_seconds() {
            floor = floor.min(now - SCAN_REFUND_WINDOW.whole_seconds());
            refund_scan = now;
        }
        Scan {
            floor,
            started: now,
            refund_scan,
        }
    }
}

/// A batch of payments plus the opaque cursor to resume from next time.
#[derive(Debug, Default)]
pub struct Page {
    pub payments: Vec<Fetched>,
    pub cursor: Option<String>,
    /// More pages are available right now.
    pub more: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Stripe,
    Dodo,
    Polar,
    LemonSqueezy,
    Creem,
    RevenueCat,
    Paddle,
    WooCommerce,
    Shopify,
}

impl Provider {
    pub const ALL: [Provider; 9] = [
        Provider::Stripe,
        Provider::Dodo,
        Provider::Polar,
        Provider::LemonSqueezy,
        Provider::Creem,
        Provider::RevenueCat,
        Provider::Paddle,
        Provider::WooCommerce,
        Provider::Shopify,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Provider::Stripe => "stripe",
            Provider::Dodo => "dodo",
            Provider::Polar => "polar",
            Provider::LemonSqueezy => "lemonsqueezy",
            Provider::Creem => "creem",
            Provider::RevenueCat => "revenuecat",
            Provider::Paddle => "paddle",
            Provider::WooCommerce => "woocommerce",
            Provider::Shopify => "shopify",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == s)
    }

    /// Whether the connection also needs the store's own URL.
    pub fn needs_store(self) -> bool {
        matches!(self, Provider::WooCommerce | Provider::Shopify)
    }

    /// Checks the key works and is read-only. Err carries a message fit to show the user.
    pub async fn check_key(
        self,
        client: &reqwest::Client,
        key: &str,
        store: Option<&str>,
    ) -> anyhow::Result<()> {
        match self {
            Provider::Stripe => stripe::check_key(client, key).await,
            Provider::Dodo => dodo::check_key(client, key).await,
            Provider::Polar => polar::check_key(client, key).await,
            Provider::LemonSqueezy => lemonsqueezy::check_key(client, key).await,
            Provider::Creem => creem::check_key(client, key).await,
            Provider::RevenueCat => revenuecat::check_key(client, key).await,
            Provider::Paddle => paddle::check_key(client, key).await,
            Provider::WooCommerce => woocommerce::check_key(client, key, need(store)?).await,
            Provider::Shopify => shopify::check_key(client, key, need(store)?).await,
        }
    }

    /// Fetches the next page after `cursor`. With no cursor, starts 90 days back.
    /// With `products`, only payments for those product IDs; providers other than Dodo ignore it for now.
    pub async fn fetch(
        self,
        client: &reqwest::Client,
        key: &str,
        cursor: Option<&str>,
        products: &[String],
        store: Option<&str>,
    ) -> anyhow::Result<Page> {
        match self {
            Provider::Stripe => stripe::fetch(client, key, cursor).await,
            Provider::Dodo => dodo::fetch(client, key, cursor, products).await,
            Provider::Polar => polar::fetch(client, key, cursor).await,
            Provider::LemonSqueezy => lemonsqueezy::fetch(client, key, cursor).await,
            Provider::Creem => creem::fetch(client, key, cursor).await,
            Provider::RevenueCat => revenuecat::fetch(client, key, cursor).await,
            Provider::Paddle => paddle::fetch(client, key, cursor).await,
            Provider::WooCommerce => woocommerce::fetch(client, key, need(store)?, cursor).await,
            Provider::Shopify => shopify::fetch(client, key, need(store)?, cursor).await,
        }
    }

    /// Every subscription's current state; None when the key may not read subscriptions.
    pub async fn subscriptions(
        self,
        client: &reqwest::Client,
        key: &str,
        products: &[String],
        store: Option<&str>,
    ) -> anyhow::Result<Option<Vec<Subscription>>> {
        match self {
            Provider::Stripe => stripe::subscriptions(client, key).await,
            Provider::Dodo => dodo::subscriptions(client, key, products).await,
            Provider::Polar => polar::subscriptions(client, key).await,
            Provider::LemonSqueezy => lemonsqueezy::subscriptions(client, key).await,
            Provider::Creem => creem::subscriptions(client, key).await,
            Provider::RevenueCat => revenuecat::subscriptions(client, key).await,
            Provider::Paddle => paddle::subscriptions(client, key).await,
            Provider::WooCommerce => woocommerce::subscriptions(client, key, need(store)?).await,
            Provider::Shopify => shopify::subscriptions(client, key, need(store)?).await,
        }
    }
}

#[cfg(test)]
mod scan_tests {
    use super::*;

    #[test]
    fn scans_resume_just_before_the_last_and_reread_refunds_every_six_hours() {
        let now = 1_800_000_000;
        assert_eq!(Scan::backfill(now).floor, now - 90 * 86_400);
        let last = Scan {
            floor: 0,
            started: now - 60,
            refund_scan: now - 60,
        };
        let light = last.next(now);
        assert_eq!(light.floor, now - 60 - 600);
        assert_eq!((light.started, light.refund_scan), (now, now - 60));
        let deep = Scan {
            refund_scan: now - 6 * 3600,
            ..last
        }
        .next(now);
        assert_eq!((deep.floor, deep.refund_scan), (now - 60 * 86_400, now));
    }

    #[test]
    fn scan_fields_stay_at_the_top_of_saved_cursors() {
        #[derive(Serialize, Deserialize)]
        struct Cursor {
            page: u32,
            #[serde(flatten)]
            scan: Scan,
        }
        let saved = r#"{"page":2,"floor":1,"started":2,"refund_scan":3}"#;
        let c: Cursor = serde_json::from_str(saved).unwrap();
        assert_eq!(serde_json::to_string(&c).unwrap(), saved);
    }
}

#[cfg(test)]
mod store_tests {
    #[test]
    fn store_url_is_an_https_address() {
        assert_eq!(
            super::store_url(" https://Shop.example.com/store/ ").as_deref(),
            Some("https://shop.example.com/store")
        );
        assert_eq!(
            super::store_url("https://shop.example.com").as_deref(),
            Some("https://shop.example.com")
        );
        for bad in [
            "http://shop.example.com",
            "shop.example.com",
            "https://x.com/?a=1",
            "",
        ] {
            assert_eq!(super::store_url(bad), None, "{bad}");
        }
    }
}

#[cfg(test)]
pub(crate) mod e2e {
    use time::Duration;

    use super::{Fetched, Provider};
    use crate::events::{DuckStore, Event, EventStore, Payment};
    use crate::stats::{PaymentFilter, Period, Touch};

    pub struct Site {
        _dir: tempfile::TempDir,
        pub store: DuckStore,
        pub period: Period,
    }

    /// Stores `payments` after a Reddit visit by `visitor` a day before the earliest, then rebuilds attribution.
    pub fn site(provider: Provider, payments: Vec<Fetched>, visitor: &str) -> Site {
        let dir = tempfile::tempdir().unwrap();
        let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
        let first = payments.iter().map(|p| p.ts).min().unwrap();
        let last = payments.iter().map(|p| p.ts).max().unwrap();
        store
            .insert_events(&[Event {
                site_id: "s".into(),
                ts: first - Duration::days(1),
                visitor_id: visitor.into(),
                session_id: "reddit".into(),
                kind: "pageview".into(),
                name: None,
                path: "/pricing".into(),
                referrer_host: Some("reddit.com".into()),
                utm_source: Some("reddit".into()),
                utm_medium: None,
                utm_campaign: Some("launch".into()),
                utm_content: None,
                utm_term: None,
                channel: "Social".into(),
                country: Some("CA".into()),
                device: "Mobile".into(),
                browser: "Safari".into(),
                os: "iOS".into(),
                region: None,
                city: None,
                host: None,
                language: None,
                direct: None,
            }])
            .unwrap();
        let rows: Vec<Payment> = payments
            .into_iter()
            .map(|f| Payment {
                site_id: "s".into(),
                provider: provider.as_str().into(),
                provider_payment_id: f.provider_payment_id,
                ts: f.ts,
                amount: f.amount,
                currency: f.currency.to_ascii_lowercase(),
                amount_usd: Some(f.amount as f64 / 100.0),
                refunded: f.refunded,
                status: f.status,
                visitor_id: f.visitor_id,
                customer_id: f.customer_id,
                is_renewal: f.is_renewal,
                plan: f.plan,
            })
            .collect();
        store.upsert_payments(&rows).unwrap();
        store
            .rebuild_attribution("s", "last_non_direct", 30)
            .unwrap();
        let period = Period {
            from: (first - Duration::days(1)).date(),
            to: last.date(),
            tz: "UTC".into(),
        };
        Site {
            _dir: dir,
            store,
            period,
        }
    }

    impl Site {
        pub fn payments(&self) -> usize {
            self.store
                .payment_list("s", &self.period, PaymentFilter::All, 100, 0)
                .unwrap()
                .rows
                .len()
        }

        pub fn touch(&self, id: &str) -> Option<Touch> {
            self.store
                .payment_list("s", &self.period, PaymentFilter::All, 100, 0)
                .unwrap()
                .rows
                .into_iter()
                .find(|p| p.provider_payment_id == id)
                .unwrap()
                .touch
        }

        /// Asserts every payment is credited to the Reddit visit and the report counts all of them under it.
        pub fn assert_all_reddit(&self) {
            let rows = self
                .store
                .payment_list("s", &self.period, PaymentFilter::All, 100, 0)
                .unwrap()
                .rows;
            for p in &rows {
                let t = p.touch.as_ref().unwrap_or_else(|| panic!("{p:?}"));
                assert_eq!(
                    (
                        t.session_id.as_str(),
                        t.channel.as_str(),
                        t.referrer_host.as_deref(),
                        t.campaign.as_deref(),
                        t.landing_page.as_deref(),
                        t.country.as_deref(),
                        t.device.as_deref(),
                    ),
                    (
                        "reddit",
                        "Social",
                        Some("reddit.com"),
                        Some("launch"),
                        Some("/pricing"),
                        Some("CA"),
                        Some("Mobile"),
                    ),
                    "{}",
                    p.provider_payment_id
                );
            }
            let net: f64 = rows.iter().filter_map(|p| p.net_usd).sum();
            let r = self.store.report("s", &self.period).unwrap();
            for (breakdown, label) in [
                (&r.channels, "Social"),
                (&r.referrers, "reddit.com"),
                (&r.landing_pages, "/pricing"),
                (&r.countries, "CA"),
            ] {
                assert_eq!(breakdown.len(), 1, "{breakdown:?}");
                assert_eq!(breakdown[0].label, label);
                assert_eq!(breakdown[0].payments, rows.len() as u64, "{label}");
                assert!((breakdown[0].revenue_usd - net).abs() < 1e-9, "{label}");
            }
            for p in &rows {
                let day = r.days.iter().find(|d| d.date == p.ts.date()).unwrap();
                assert_eq!(day.by_channel.len(), 1);
                assert_eq!(day.by_channel[0].0.as_deref(), Some("Social"));
            }
        }
    }
}
