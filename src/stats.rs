use duckdb::{Connection, named_params};
use serde::Serialize;
use time::macros::format_description;
use time::{Date, Duration, OffsetDateTime};

use crate::channel::{source_domain, source_name};

mod pages;
mod payments;
mod report;
mod site;
pub use pages::*;
pub use payments::*;
pub use report::*;
pub use site::*;

/// Net USD of a payment `p`; NULL when it has no USD conversion, so it counts as a payment but not revenue.
pub(crate) const NET_USD: &str =
    "round(p.amount_usd * (p.amount - p.refunded) / nullif(p.amount, 0), 2)";

/// Who paid: provider and customer_id, else visitor_id, else the payment itself.
pub(crate) const CUSTOMER: &str = "coalesce('c:' || p.provider || ':' || p.customer_id, 'v:' || p.visitor_id, 'p:' || p.provider || ':' || p.provider_payment_id)";

/// Local dates `$from..=$to` in IANA zone `$tz` as a half-open UTC range [lo, hi).
pub(crate) const BOUNDS: &str = "bounds AS (
    SELECT timezone($tz, CAST($from AS DATE)::TIMESTAMP) AS lo,
           timezone($tz, (CAST($to AS DATE) + 1)::TIMESTAMP) AS hi
)";

/// Inclusive range of local dates in the site's timezone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Period {
    pub from: Date,
    pub to: Date,
    pub tz: String,
}

impl Period {
    /// The equal-length period that ends the day before this one starts.
    pub fn previous(&self) -> Period {
        let days = (self.to - self.from).whole_days() + 1;
        Period {
            from: self.from - Duration::days(days),
            to: self.from - Duration::days(1),
            tz: self.tz.clone(),
        }
    }
}

/// Limits numbers to sessions whose first pageview matches every condition, and payments to those credited to them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filter {
    /// Column of the session's first pageview and the values it may hold; None matches NULL.
    pub first: Vec<(&'static str, Vec<Option<String>>)>,
    /// Like `first`, but keeps sessions whose column holds none of the values.
    pub except: Vec<(&'static str, Vec<Option<String>>)>,
    /// A path viewed anywhere in the session.
    pub viewed: Option<String>,
    /// Some(true) keeps sessions whose visitor came before, Some(false) first visits.
    pub returning: Option<bool>,
    /// Keeps sessions of paying visitors whose total net USD is above the first bound and below the second.
    pub spent: Option<(f64, Option<f64>)>,
    /// Keeps sessions of visitors whose own payments include this plan.
    pub plan: Option<String>,
}

/// `s` as a SQL string literal.
pub(crate) fn lit(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Whether `e.path` is page `p`; a trailing `*` matches every path starting with the rest.
fn page_is(p: &str) -> String {
    match p.strip_suffix('*') {
        Some(prefix) => format!("starts_with(e.path, {})", lit(prefix)),
        None => format!("e.path = {}", lit(p)),
    }
}

impl Filter {
    pub fn is_empty(&self) -> bool {
        self.first.is_empty()
            && self.except.is_empty()
            && self.viewed.is_none()
            && self.returning.is_none()
            && self.spent.is_none()
            && self.plan.is_none()
    }

    /// A `scope` CTE of matching session IDs, led by a comma; empty without conditions.
    pub(crate) fn cte(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut conds: Vec<String> = self
            .first
            .iter()
            .map(|(col, vals)| {
                let mut any: Vec<String> = Vec::new();
                let set: Vec<String> = vals.iter().flatten().map(|v| lit(v)).collect();
                if !set.is_empty() {
                    any.push(format!("{col} IN ({})", set.join(", ")));
                }
                if vals.iter().any(Option::is_none) {
                    any.push(format!("{col} IS NULL"));
                }
                if any.is_empty() {
                    "false".into()
                } else {
                    format!("({})", any.join(" OR "))
                }
            })
            .collect();
        if let Some(path) = &self.viewed {
            conds.push(format!(
                "session_id IN (SELECT session_id FROM events WHERE site_id = $site AND kind = 'pageview' AND path = {})",
                lit(path)
            ));
        }
        for (col, vals) in &self.except {
            let set: Vec<String> = vals.iter().flatten().map(|v| lit(v)).collect();
            if !set.is_empty() {
                conds.push(format!(
                    "({col} IS NULL OR {col} NOT IN ({}))",
                    set.join(", ")
                ));
            }
            if vals.iter().any(Option::is_none) {
                conds.push(format!("{col} IS NOT NULL"));
            }
        }
        if let Some(back) = self.returning {
            conds.push(format!(
                "{}EXISTS (SELECT 1 FROM events e WHERE e.site_id = $site AND e.visitor_id = touches.visitor_id
                AND e.session_id <> touches.session_id AND e.ts < touches.ts)",
                if back { "" } else { "NOT " }
            ));
        }
        if let Some((over, under)) = self.spent {
            conds.push(format!(
                "visitor_id IN (SELECT p.visitor_id FROM payments p WHERE p.site_id = $site AND p.status <> 'failed'
                AND p.visitor_id IS NOT NULL GROUP BY 1 HAVING coalesce(sum({NET_USD}), 0) > {over}{})",
                under.map(|u| format!(" AND coalesce(sum({NET_USD}), 0) < {u}")).unwrap_or_default()
            ));
        }
        if let Some(plan) = &self.plan {
            conds.push(format!(
                "visitor_id IN (SELECT p.visitor_id FROM payments p WHERE p.site_id = $site AND p.status <> 'failed'
                AND p.visitor_id IS NOT NULL AND p.plan = {})",
                lit(plan)
            ));
        }
        format!(
            ",
        scope AS (
            SELECT session_id FROM touches WHERE site_id = $site AND {}
        )",
            conds.join(" AND ")
        )
    }

    /// Keeps rows whose session column `col` is in scope.
    pub(crate) fn within(&self, col: &str) -> String {
        if self.is_empty() {
            String::new()
        } else {
            format!(" AND {col} IN (SELECT session_id FROM scope)")
        }
    }

    /// Keeps payments `p` credited to a session in scope.
    pub(crate) fn paid(&self) -> String {
        if self.is_empty() {
            String::new()
        } else {
            " AND EXISTS (SELECT 1 FROM attribution x WHERE x.site_id = p.site_id AND x.provider = p.provider
                AND x.provider_payment_id = p.provider_payment_id AND x.session_id IN (SELECT session_id FROM scope))".into()
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Totals {
    pub visitors: u64,
    pub sessions: u64,
    /// Non-failed payments, including those without a USD amount.
    pub payments: u64,
    /// Distinct customer_id, else visitor_id, else payment, among non-failed payments.
    pub customers: u64,
    /// Distinct customers among first, not renewal, payments.
    pub new_customers: u64,
    pub revenue_usd: f64,
    /// Customers whose payment matches a visitor tracked in the period.
    pub converted: u64,
    /// Payments, and their net USD, whose visitor was tracked in the period.
    pub matched_payments: u64,
    pub matched_revenue_usd: f64,
    /// Matched revenue per visitor; None until a payment is matched.
    pub revenue_per_visitor: Option<f64>,
    /// Converted customers per visitor; None until a payment is matched.
    pub conversion: Option<f64>,
    /// Mean seconds from first to last event of visits that began in the period and have two or more events.
    pub avg_visit_secs: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Overview {
    pub current: Totals,
    pub previous: Totals,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DayPoint {
    pub date: Date,
    pub visitors: u64,
    pub payments: u64,
    pub customers: u64,
    pub revenue_usd: f64,
    pub converted: u64,
    pub matched_revenue_usd: f64,
    pub conversion: Option<f64>,
    pub revenue_per_visitor: Option<f64>,
    /// Local hour of the day for hourly series.
    pub hour: Option<u8>,
    /// Revenue by credited channel, largest first; None is Unattributed.
    pub by_channel: Vec<(Option<String>, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dimension {
    Channel,
    Referrer,
    LandingPage,
    Country,
    Campaign,
    Keyword,
    /// "channel|referrer_host", to list each channel's sources.
    ChannelSource,
    /// Every page viewed, not only the first of a session.
    Page,
    Browser,
    Os,
    Device,
    /// "path|channel|referrer_host", the sources of each landing page.
    PageSource,
    /// "country|city".
    CountryCity,
    /// "device|os".
    DeviceOs,
    /// How a Direct visit arrived.
    DirectKind,
    Language,
    /// Local ISO weekday of the visit, 1 Monday to 7 Sunday.
    Weekday,
    /// "weekday|hour", the local hour "00" to "23" on that weekday.
    WeekdayHour,
}

impl Dimension {
    /// (event kind, key expression, whether only the session's first such event counts)
    fn source(self) -> (&'static str, &'static str, bool) {
        let first = |key| ("pageview", key, true);
        match self {
            Dimension::Channel => first("channel"),
            Dimension::Referrer => first("referrer_host"),
            Dimension::LandingPage => first("path"),
            Dimension::Country => first("country"),
            Dimension::Campaign => first("utm_campaign"),
            Dimension::Keyword => first("utm_term"),
            Dimension::ChannelSource => first("channel || '|' || coalesce(referrer_host, '')"),
            Dimension::Browser => first("browser"),
            Dimension::Os => first("os"),
            Dimension::Device => first("device"),
            Dimension::PageSource => {
                first("path || '|' || channel || '|' || coalesce(referrer_host, '')")
            }
            Dimension::CountryCity => first("country || '|' || city"),
            Dimension::DeviceOs => first("device || '|' || os"),
            Dimension::DirectKind => first("direct"),
            Dimension::Language => first("language"),
            Dimension::Weekday => first("isodow(timezone($tz, ts))::VARCHAR"),
            Dimension::WeekdayHour => first(
                "isodow(timezone($tz, ts))::VARCHAR || '|' || lpad(hour(timezone($tz, ts))::VARCHAR, 2, '0')",
            ),
            Dimension::Page => ("pageview", "path", false),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BreakdownRow {
    /// Raw value (source name for referrers); None for "(none)" and for the Unattributed row.
    pub key: Option<String>,
    pub label: String,
    pub unattributed: bool,
    pub visitors: u64,
    pub payments: u64,
    /// Distinct paying customers credited to this row.
    pub customers: u64,
    /// Payments credited to this row that were refunded in whole or part.
    pub refunded: u64,
    pub revenue_usd: f64,
    pub revenue_per_visitor: Option<f64>,
    /// Channel rows only: as `Totals::avg_visit_secs`, over the channel's visits.
    pub avg_visit_secs: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaymentFilter {
    All,
    Attributed,
    Unattributed,
    Refunded,
}

impl PaymentFilter {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "all" => PaymentFilter::All,
            "attributed" => PaymentFilter::Attributed,
            "unattributed" => PaymentFilter::Unattributed,
            "refunded" => PaymentFilter::Refunded,
            _ => return None,
        })
    }

    fn sql(self) -> &'static str {
        match self {
            PaymentFilter::All => "true",
            PaymentFilter::Attributed => "a.session_id IS NOT NULL",
            PaymentFilter::Unattributed => "a.session_id IS NULL",
            PaymentFilter::Refunded => "p.refunded > 0",
        }
    }
}

/// The payer's earliest visit at or before the payment.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FirstTouch {
    #[serde(with = "time::serde::rfc3339")]
    pub ts: OffsetDateTime,
    pub channel: String,
    pub referrer_host: Option<String>,
    pub source: String,
}

/// The session credited for a payment.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Touch {
    pub session_id: String,
    #[serde(with = "time::serde::rfc3339")]
    pub ts: OffsetDateTime,
    pub channel: String,
    pub referrer_host: Option<String>,
    /// Display name of the referrer, or the channel when there is none.
    pub source: String,
    pub campaign: Option<String>,
    pub landing_page: Option<String>,
    pub country: Option<String>,
    pub device: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PaymentRow {
    pub provider: String,
    pub provider_payment_id: String,
    #[serde(with = "time::serde::rfc3339")]
    pub ts: OffsetDateTime,
    pub amount: i64,
    pub currency: String,
    pub amount_usd: Option<f64>,
    pub refunded: i64,
    pub net_usd: Option<f64>,
    pub status: String,
    pub visitor_id: Option<String>,
    pub customer_id: Option<String>,
    pub is_renewal: bool,
    /// Whose timeline shows this payment: its visitor, else the credited visit's, else the customer's.
    pub visitor: Option<String>,
    /// None means Unattributed.
    pub touch: Option<Touch>,
    pub first_touch: Option<FirstTouch>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PaymentPage {
    pub total: u64,
    pub rows: Vec<PaymentRow>,
}

/// What one first payment's payer did before paying.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PathPay {
    pub days: f64,
    pub visits: u64,
    pub pages: u64,
    pub first_channel: String,
    pub credited_channel: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JourneySession {
    pub session_id: String,
    pub ts: OffsetDateTime,
    pub channel: String,
    pub referrer_host: Option<String>,
    pub source: String,
    pub campaign: Option<String>,
    pub paths: Vec<String>,
    pub goals: Vec<String>,
    pub credited: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Journey {
    pub payment: PaymentRow,
    /// Oldest first.
    pub sessions: Vec<JourneySession>,
    /// From the payer's last pageview at or before the payment.
    pub country: Option<String>,
    pub browser: Option<String>,
    pub device: Option<String>,
    /// Path of that last pageview.
    pub last_page: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PaymentSummary {
    pub payments: u64,
    pub attributed: u64,
    pub unattributed: u64,
    pub refunded: u64,
    pub customers: u64,
    pub net_usd: f64,
    pub refunded_usd: f64,
}

/// Site-wide facts for the empty and new-site states, regardless of range.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Setup {
    pub first_event: Option<OffsetDateTime>,
    pub has_goals: bool,
    pub payments: u64,
    /// Earliest payment credited to a visit.
    pub first_match: Option<PaymentRow>,
}

/// Everything the dashboard shows for a range, read in one go.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    pub overview: Overview,
    pub days: Vec<DayPoint>,
    pub previous_days: Vec<DayPoint>,
    pub channels: Vec<BreakdownRow>,
    pub referrers: Vec<BreakdownRow>,
    pub landing_pages: Vec<BreakdownRow>,
    pub countries: Vec<BreakdownRow>,
    /// Up to three referrer source names per channel, most visitors first.
    pub channel_sources: Vec<(String, Vec<String>)>,
    pub setup: Setup,
}

pub(crate) fn from_micros(us: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp_nanos(us as i128 * 1000)
        .unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

/// `usd` rounded to whole cents, as NET_USD rounds.
pub(crate) fn cents(usd: f64) -> f64 {
    (usd * 100.0).round() / 100.0
}

pub(crate) fn micros_of(ts: OffsetDateTime) -> i64 {
    (ts.unix_timestamp_nanos() / 1000) as i64
}

pub(crate) fn source(referrer_host: Option<&str>, channel: &str) -> String {
    referrer_host.map_or_else(|| channel.to_string(), source_name)
}

pub(crate) fn ratio(n: f64, d: u64) -> Option<f64> {
    (d > 0).then_some(n / d as f64)
}

#[cfg(test)]
mod tests;
