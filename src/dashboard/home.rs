//! The dashboard page: range, filters, matching, and the five views.

use std::collections::HashMap;

use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use time::{Date, Duration, OffsetDateTime};

use super::daterange::{Picked, RangeMenu, span};
use super::{
    Ctx, Opt, Shell, answers, blocking, cards, customers, day, delta, encode, goal_card, goals,
    group, insight, link, load, money, plural, provider_name, source_of, usd, views, visit_time,
};
use crate::alias::Names;
use crate::app::AppState;
use crate::auth::Account;
use crate::channel::source_domain;
use crate::chart::{self, Kind, Metric};
use crate::onboarding::render;
use crate::sites::Site;
use crate::stats::{BreakdownRow, DayPoint, Dimension, Filter, Period, ProviderSplit, Totals};
use crate::{icons, sites};

#[derive(Deserialize, Default)]
pub struct DashboardQuery {
    range: Option<String>,
    from: Option<String>,
    to: Option<String>,
    compare: Option<String>,
    view: Option<String>,
    chart: Option<String>,
    /// Card tabs, filters and view options.
    #[serde(flatten)]
    rest: HashMap<String, String>,
}

/// Filter params, and the first-pageview column each one matches; "viewed" matches any page of the visit.
pub(super) const FILTERS: [(&str, &str); 17] = [
    ("channel", "channel"),
    ("source", "referrer_host"),
    ("campaign", "utm_campaign"),
    ("keyword", "utm_term"),
    ("page", "path"),
    ("viewed", ""),
    ("country", "country"),
    ("city", "city"),
    ("language", "language"),
    ("device", "device"),
    ("browser", "browser"),
    ("os", "os"),
    ("direct", "direct"),
    ("visit", ""),
    ("spent_over", ""),
    ("spent_under", ""),
    ("plan", ""),
];

/// Params kept by every link besides the range, filters and card tabs.
const KEEP: [&str; 13] = [
    "compare", "view", "chart", "gtab", "vtab", "ret", "s1", "s2", "s3", "funnel", "ai", "goals",
    "metric",
];

const VIEWS: [(&str, &str); 5] = [
    ("", "Overview"),
    ("goals", "Goals"),
    ("visitors", "Visitors"),
    ("payments", "Latest payments"),
    ("retention", "Customers who stay"),
];

pub struct Kpi {
    label: &'static str,
    value: String,
    delta: String,
    tone: &'static str,
    note: String,
    /// The chart metric a click on the card shows; empty when it has no daily series.
    key: &'static str,
    href: String,
    /// Sparkline path over the range, in a 100x24 box, and its filled area.
    spark: String,
    area: String,
    /// Hover targets along the sparkline, and its first and last dates.
    tips: Vec<Tip>,
    dates: (String, String),
    on: bool,
}

/// One day under a sparkline: its hover column and point, in percent of the box.
pub struct Tip {
    left: f64,
    width: f64,
    x: f64,
    bottom: f64,
    label: String,
}

/// A fix for unmatched payments; `code` empty for ones the site cannot fix.
pub struct Fix {
    title: String,
    text: String,
    code: String,
    href: String,
    link: String,
}

pub struct Matching {
    connected: bool,
    syncing: bool,
    bold: String,
    label: String,
    title: String,
    desc: String,
    fixes: Vec<Fix>,
}

pub struct FilterChip {
    field: &'static str,
    label: String,
    href: String,
}

pub struct SetupStep {
    done: bool,
    num: usize,
    label: String,
    sub: String,
    act: &'static str,
    href: String,
}

pub struct SetupCard {
    title: String,
    count: String,
    steps: Vec<SetupStep>,
    /// Shown while no payment has matched a visit.
    warning: String,
    /// Hides the card for good; empty while the site has no data or checkout is not linked.
    dismiss: String,
    /// The first step still to do.
    next_href: String,
}

pub struct Waiting {
    domain: String,
    snippet: String,
    install_href: String,
    sample_href: String,
}

/// One revenue chart type, all rendered so the tabs switch without a reload.
pub struct ChartPanel {
    title: &'static str,
    svg: String,
    note: String,
    on: bool,
}

/// A plain-language finding with a link to the visitors behind it.
pub struct WorthCard {
    key: String,
    tone: &'static str,
    /// A page path the title starts with, shown apart so it can be cut short.
    subject: String,
    title: String,
    text: String,
    link: String,
    href: String,
}

/// The trend chart for one KPI; the cards switch between them.
pub struct TrendPanel {
    key: &'static str,
    title: String,
    svg: String,
    note: String,
    on: bool,
}

#[derive(Template)]
#[template(path = "dashboard.html")]
struct DashboardPage {
    shell: Shell,
    title: &'static str,
    view: &'static str,
    live_href: String,
    matching: Matching,
    range: RangeMenu,
    report_href: String,
    /// Quick views, on when the filters match one.
    quick: Vec<Opt>,
    chips: Vec<FilterChip>,
    /// The page without filters; empty without any.
    clear_href: String,
    /// Fields of the "+ Filter" popup, on the Overview only.
    fields: Vec<cards::FilterField>,
    /// Saved segments, on when the filters match one.
    segments: Vec<Opt>,
    /// The saved segment the filters match; empty when none.
    segment_id: String,
    /// Hidden fields of the segment forms: the range and the filters.
    segment_fields: Vec<(&'static str, String)>,
    /// Rules the New view dialog starts with: param, field, value and its label.
    rules: Vec<(&'static str, &'static str, String, String)>,
    /// Range and view params of the New view form.
    range_fields: Vec<(&'static str, String)>,
    /// The Visitors list with the same filters, when it can apply them all.
    visitors_href: String,
    privacy: bool,
    waiting: Option<Waiting>,
    setup: Option<SetupCard>,
    insight: Option<(String, String)>,
    /// Worth knowing cards at the bottom of the Overview.
    worth: Vec<WorthCard>,
    kpis: Vec<Kpi>,
    /// Revenue in range that came from visits before it.
    earlier: String,
    /// Share of revenue matched to a visit and why the rest was not.
    unmatched: String,
    trend: Vec<TrendPanel>,
    trend_on: bool,
    charts: Vec<ChartPanel>,
    chart_tabs: Vec<Opt>,
    cards: Vec<cards::TabCard>,
    ai: Option<cards::AiCard>,
    profit: Option<crate::spend::ProfitCard>,
    topay: Option<crate::topay::PayCard>,
    reading: Option<crate::reading::ReadCard>,
    speed: Option<crate::speed::SpeedCard>,
    almost: Option<crate::almost::AlmostCard>,
    verdicts: Vec<crate::verdict::Verdict>,
    why: Option<String>,
    goals: Option<goals::GoalsView>,
    goal_card: Option<goal_card::Card>,
    customers: Option<customers::Card>,
    visitors: Option<views::VisitorsView>,
    payments: Option<views::PaymentsView>,
    retention: Option<views::RetentionView>,
}

/// The read-only dashboard anyone can open at /share/{domain}.
#[derive(Template)]
#[template(path = "public.html")]
struct PublicPage {
    domain: String,
    icon: String,
    url: String,
    og_title: String,
    og_desc: String,
    og_image: String,
    live: u64,
    range_label: String,
    ranges: Vec<Opt>,
    insight: Option<(String, String)>,
    /// Worth knowing cards at the bottom of the Overview.
    worth: Vec<WorthCard>,
    kpis: Vec<Kpi>,
    earlier: String,
    unmatched: String,
    trend: Vec<TrendPanel>,
    trend_on: bool,
    charts: Vec<ChartPanel>,
    chart_tabs: Vec<Opt>,
    cards: Vec<cards::TabCard>,
    ai: Option<cards::AiCard>,
    profit: Option<crate::spend::ProfitCard>,
    reading: Option<crate::reading::ReadCard>,
    speed: Option<crate::speed::SpeedCard>,
    almost: Option<crate::almost::AlmostCard>,
    verdicts: Vec<crate::verdict::Verdict>,
    topay: Option<crate::topay::PayCard>,
    why: Option<String>,
    retention: Option<views::RetentionView>,
    goal_card: Option<goal_card::Card>,
    customers: Option<customers::Card>,
}

/// One-line code that passes the visitor ID into a provider's checkout.
fn fix_line(provider: &str) -> &'static str {
    match provider {
        "stripe" => "client_reference_id: req.cookies.virling_vid",
        "lemonsqueezy" => "checkout_data: { custom: { virling_vid: req.cookies.virling_vid } }",
        _ => "metadata: { virling_vid: req.cookies.virling_vid }",
    }
}

/// `sync` is None when no provider is connected, else whether one is still on its first sync.
fn matching(split: &[ProviderSplit], sync: Option<bool>, domain: &str, window: i64) -> Matching {
    let total: u64 = split.iter().map(|s| s.first_payments + s.renewals).sum();
    let unmatched: u64 = split.iter().map(|s| s.no_visitor + s.unseen).sum();
    let matched = total - unmatched;
    let connected = sync.is_some() || total > 0;
    let syncing = sync == Some(true) && total == 0;
    let (bold, label) = if !connected {
        (String::new(), "Payments not connected".to_string())
    } else if syncing {
        (String::new(), SYNCING.to_string())
    } else if total == 0 {
        (String::new(), "No payments yet".to_string())
    } else if total < 20 {
        (
            format!("{} of {}", group(matched), group(total)),
            " payments matched".to_string(),
        )
    } else {
        (
            format!("{:.0}%", matched as f64 / total as f64 * 100.0),
            " matched".to_string(),
        )
    };
    let checkout = sites::app_path(domain, "setup/checkout");
    let mut fixes: Vec<Fix> = split
        .iter()
        .filter(|s| s.no_visitor > 0)
        .map(|s| {
            let name = provider_name(&s.provider);
            Fix {
                title: format!(
                    "{} from {name} had no visitor ID",
                    plural(s.no_visitor, "payment")
                ),
                text: format!(
                    "Your server creates these checkouts. Add one line where you call {name}:"
                ),
                code: fix_line(&s.provider).into(),
                href: checkout.clone(),
                link: String::new(),
            }
        })
        .collect();
    let unseen: u64 = split.iter().map(|s| s.unseen).sum();
    if unseen > 0 {
        fixes.push(Fix {
            title: format!("{} had a visitor ID but no visit", plural(unseen, "payment")),
            text: format!(
                "The visit was blocked by an ad blocker or came more than {window} days before paying, so it cannot be credited. These count in revenue, not in any channel."
            ),
            code: String::new(),
            href: format!(
                "{}?filter=unattributed",
                sites::app_path(domain, "payments")
            ),
            link: format!("See the {} unmatched payments", group(unmatched)),
        });
    }
    let (title, desc) = if !connected {
        (
            "Payments are not connected yet".to_string(),
            "Connect a payment provider with a read-only key so revenue can be matched to the visits that led to it.".to_string(),
        )
    } else if syncing {
        (
            SYNCING.to_string(),
            "Importing the last 90 days. Matches show up here as payments come in.".to_string(),
        )
    } else if total == 0 {
        (
            "No payments in this range".to_string(),
            "Matches show up here once a payment comes in.".to_string(),
        )
    } else if unmatched == 0 {
        (
            format!(
                "{} of {} matched to a visit",
                group(matched),
                plural(total, "payment")
            ),
            "Every payment so far has a visitor attached. Nothing to fix.".to_string(),
        )
    } else {
        (
            format!("{} of {} matched to a visit", group(matched), plural(total, "payment")),
            "Every number on this page is built on these matches. Here is what is missing and how to fix it.".to_string(),
        )
    };
    Matching {
        connected,
        syncing,
        bold,
        label,
        title,
        desc,
        fixes,
    }
}

/// Share of revenue matched to a visit and the reasons for the rest; empty when nothing is missing.
/// The share of revenue credited to a visit, with why the Unattributed rest was not; `unattributed` is that row's revenue.
fn unmatched_line(cur: &Totals, unattributed: f64, split: &[ProviderSplit], window: i64) -> String {
    if cur.revenue_usd <= 0.0 || unattributed < 0.005 {
        return String::new();
    }
    let sum = |f: fn(&ProviderSplit) -> u64| split.iter().map(f).sum::<u64>();
    let (no_visitor, unseen) = (sum(|s| s.no_visitor), sum(|s| s.unseen));
    let mut why = Vec::new();
    if no_visitor > 0 {
        why.push(format!(
            "{} had no visitor ID",
            plural(no_visitor, "payment")
        ));
    }
    if unseen > 0 {
        why.push(format!(
            "{} had no visit in the {window} days before paying",
            plural(unseen, "payment")
        ));
    }
    let pct = ((cur.revenue_usd - unattributed) / cur.revenue_usd * 100.0).floor();
    let head = format!("{pct:.0}% of revenue is matched to a visit.");
    if why.is_empty() {
        return head;
    }
    format!("{head} {}.", why.join(", "))
}

/// The Filter for dashboard filter params; a source name matches each of its referrer hosts.
pub(super) fn filter_of(
    store: &dyn crate::events::EventStore,
    id: &str,
    pq: &Period,
    wanted: &[(&'static str, String)],
) -> anyhow::Result<Filter> {
    let mut f = Filter::default();
    for (k, v) in wanted {
        let col = FILTERS
            .iter()
            .find(|x| x.0 == *k)
            .map(|x| x.1)
            .unwrap_or("");
        match *k {
            "viewed" => f.viewed = Some(v.clone()),
            "visit" => f.returning = Some(v == "returning"),
            "plan" => f.plan = Some(v.clone()),
            "spent_over" | "spent_under" => {
                let Some(usd) = v.parse::<f64>().ok().filter(|x| x.is_finite() && *x >= 0.0) else {
                    continue;
                };
                let (over, under) = f.spent.unwrap_or((0.0, None));
                f.spent = Some(if *k == "spent_over" {
                    (usd, under)
                } else {
                    (over, Some(usd))
                });
            }
            _ => {}
        }
        if col.is_empty() {
            continue;
        }
        let (not, v) = match v.strip_prefix('!') {
            Some(rest) => (true, &rest.to_string()),
            None => (false, v),
        };
        let vals: Vec<Option<String>> = if *k == "source" {
            let mut hosts: Vec<Option<String>> = store
                .visitor_facets(id, pq)?
                .sources
                .into_iter()
                .filter_map(|(_, h, _)| h)
                .filter(|h| source_domain(h) == *v)
                .map(Some)
                .collect();
            hosts.dedup();
            if hosts.is_empty() {
                hosts.push(Some(v.clone()));
            }
            hosts
        } else if v == "(none)" {
            vec![None]
        } else {
            vec![Some(v.clone())]
        };
        if not {
            f.except.push((col, vals));
        } else {
            f.first.push((col, vals));
        }
    }
    Ok(f)
}

/// What a filter param is called on its chip.
fn field_name(key: &str) -> &'static str {
    match key {
        "channel" => "Channel",
        "source" => "Source",
        "campaign" => "Campaign",
        "keyword" => "Search term",
        "page" => "Landing page",
        "viewed" => "Viewed",
        "country" => "Country",
        "city" => "City",
        "language" => "Language",
        "device" => "Device",
        "browser" => "Browser",
        "os" => "OS",
        "plan" => "Plan",
        "visit" => "Visit",
        "spent_over" | "spent_under" => "Spent",
        _ => "Direct",
    }
}

pub(super) fn chip_view(key: &str, value: &str) -> (String, String) {
    if let Some(rest) = value.strip_prefix('!') {
        let (icon, label) = chip_view(key, rest);
        return (icon, format!("not {label}"));
    }
    let none = value == "(none)";
    match key {
        "channel" | "source" => (icons::source(value, 16), value.to_string()),
        "campaign" if none => (
            icons::glyph("paid", 16, "var(--ink-2)"),
            "No campaign".into(),
        ),
        "campaign" => (icons::glyph("paid", 16, "var(--ink-2)"), value.to_string()),
        "keyword" if none => (
            icons::glyph("search", 16, "var(--ink-2)"),
            "No search term".into(),
        ),
        "keyword" => (
            icons::glyph("search", 16, "var(--ink-2)"),
            value.to_string(),
        ),
        "page" => (
            icons::glyph("page", 16, "var(--ink-2)"),
            format!("Landed on {value}"),
        ),
        "viewed" => (
            icons::glyph("page", 16, "var(--ink-2)"),
            format!("Viewed {value}"),
        ),
        "country" => (icons::flag(value), icons::country(value)),
        "city" => (icons::glyph("pin", 16, "var(--ink-2)"), value.to_string()),
        "language" => (cards::language_icon(value), cards::language_name(value)),
        "device" => (icons::device(value), value.to_string()),
        "direct" => (
            icons::glyph("direct", 16, "var(--ink-2)"),
            value.to_string(),
        ),
        "visit" => (
            icons::glyph("calendar", 16, "var(--ink-2)"),
            if value == "returning" {
                "Returning".into()
            } else {
                "First visit".into()
            },
        ),
        "spent_over" | "spent_under" => (
            icons::glyph("paid", 16, "var(--ink-2)"),
            format!(
                "{} {}",
                if key == "spent_over" { "over" } else { "under" },
                value
                    .parse()
                    .map(money)
                    .unwrap_or_else(|_| value.to_string())
            ),
        ),
        "plan" => (
            icons::glyph("paid", 16, "var(--ink-2)"),
            format!("Bought {value}"),
        ),
        _ => (icons::ua(value), value.to_string()),
    }
}

fn kpi(label: &'static str, value: String, delta: String, tone: &'static str, note: String) -> Kpi {
    Kpi {
        label,
        value,
        delta,
        tone,
        note,
        key: "",
        href: String::new(),
        spark: String::new(),
        area: String::new(),
        tips: Vec::new(),
        dates: (String::new(), String::new()),
        on: false,
    }
}

fn pv_text(t: &Totals) -> String {
    t.revenue_per_visitor.map_or_else(|| "–".into(), usd)
}

fn time_text(t: &Totals) -> String {
    t.avg_visit_secs.map_or_else(|| "–".into(), visit_time)
}

const SYNCING: &str = "Syncing payments…";

/// KPI tiles: against the previous period, the whole site when filtered, or early-data notes on a new site.
#[allow(clippy::too_many_arguments)]
fn kpis(
    cur: &Totals,
    prev: &Totals,
    all: Option<&Totals>,
    filter_label: &str,
    compare: bool,
    young: bool,
    since: Option<Date>,
    start: Date,
    sync: Option<bool>,
) -> Vec<Kpi> {
    let pct = |t: &Totals| {
        t.conversion
            .map_or_else(|| "–".into(), |c| format!("{:.1}%", c * 100.0))
    };
    if let Some(all) = all {
        let share = |a: f64, b: f64| {
            if b > 0.0 {
                format!("{:.0}%", a / b * 100.0)
            } else {
                String::new()
            }
        };
        let times = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (Some(a), Some(b)) if b > 0.0 => Some(a / b),
            _ => None,
        };
        let x = times(cur.revenue_per_visitor, all.revenue_per_visitor);
        let cx = times(cur.conversion, all.conversion);
        return vec![
            kpi(
                "Revenue",
                money(cur.revenue_usd),
                share(cur.revenue_usd, all.revenue_usd),
                "flat",
                "of revenue".into(),
            ),
            kpi(
                "Revenue per visitor",
                pv_text(cur),
                x.map(|x| format!("{x:.1}x")).unwrap_or_default(),
                x.map_or("", cards::tone),
                all.revenue_per_visitor
                    .map(|a| format!("your average of {}", usd(a)))
                    .unwrap_or_default(),
            ),
            kpi(
                "New customers",
                group(cur.new_customers),
                String::new(),
                "",
                format!("credited to {filter_label}"),
            ),
            kpi(
                "Visitors",
                group(cur.visitors),
                share(cur.visitors as f64, all.visitors as f64),
                "flat",
                "of all visitors".into(),
            ),
            kpi(
                "Conversion",
                pct(cur),
                cx.map(|x| format!("{x:.1}x")).unwrap_or_default(),
                cx.map_or("", cards::tone),
                all.conversion
                    .map(|a| format!("your average of {:.1}%", a * 100.0))
                    .unwrap_or_default(),
            ),
            kpi(
                "Avg visit time",
                time_text(cur),
                String::new(),
                "",
                all.avg_visit_secs
                    .map(|a| format!("your average of {}", visit_time(a)))
                    .unwrap_or_default(),
            ),
        ];
    }
    if young {
        let since_txt = since.map(day).unwrap_or_default();
        let mut tiles = vec![
            kpi(
                "Revenue",
                money(cur.revenue_usd),
                String::new(),
                "",
                match sync {
                    _ if cur.payments > 0 => format!("from {}", plural(cur.payments, "payment")),
                    None => "connect payments to see revenue".into(),
                    Some(true) => SYNCING.into(),
                    Some(false) => "no payments in this range".into(),
                },
            ),
            kpi(
                "Revenue per visitor",
                pv_text(cur),
                if cur.revenue_per_visitor.is_some() {
                    "Early".into()
                } else {
                    String::new()
                },
                "flat",
                if cur.revenue_per_visitor.is_some() {
                    "settles after about 100 visitors".into()
                } else {
                    "needs visits and payments".into()
                },
            ),
            kpi(
                "New customers",
                group(cur.new_customers),
                String::new(),
                "",
                if cur.new_customers > 0 {
                    format!("since {}", day(start))
                } else {
                    "none yet".into()
                },
            ),
            kpi(
                "Visitors",
                group(cur.visitors),
                String::new(),
                "",
                if since_txt.is_empty() {
                    "waiting for the first visit".into()
                } else {
                    format!("since the script went live {since_txt}")
                },
            ),
            kpi(
                "Conversion",
                pct(cur),
                String::new(),
                "",
                if cur.conversion.is_some() {
                    "of visitors paid".into()
                } else {
                    "needs visits and payments".into()
                },
            ),
            kpi(
                "Avg visit time",
                time_text(cur),
                String::new(),
                "",
                "visits with 2 or more events".into(),
            ),
        ];
        if sync.is_none() && cur.payments == 0 {
            let revenue = tiles.remove(0);
            tiles.retain(|k| matches!(k.label, "Visitors" | "Avg visit time"));
            tiles.push(revenue);
        }
        return tiles;
    }
    let d = |c: Option<f64>, p: Option<f64>| {
        if compare {
            delta(c, p)
        } else {
            ("", String::new())
        }
    };
    let from = |text: String| {
        if compare {
            format!("vs {text} last period")
        } else {
            String::new()
        }
    };
    let tile = |label, value, (tone, delta): (&'static str, String), note| {
        kpi(label, value, delta, tone, note)
    };
    vec![
        tile(
            "Revenue",
            money(cur.revenue_usd),
            d(Some(cur.revenue_usd), Some(prev.revenue_usd)),
            from(money(prev.revenue_usd)),
        ),
        tile(
            "Revenue per visitor",
            pv_text(cur),
            d(cur.revenue_per_visitor, prev.revenue_per_visitor),
            prev.revenue_per_visitor
                .map(|p| from(usd(p)))
                .unwrap_or_default(),
        ),
        tile(
            "New customers",
            group(cur.new_customers),
            d(
                Some(cur.new_customers as f64),
                Some(prev.new_customers as f64),
            ),
            from(group(prev.new_customers)),
        ),
        tile(
            "Visitors",
            group(cur.visitors),
            d(Some(cur.visitors as f64), Some(prev.visitors as f64)),
            from(group(prev.visitors)),
        ),
        tile(
            "Conversion",
            pct(cur),
            d(cur.conversion, prev.conversion),
            match (cur.conversion, prev.conversion) {
                (None, _) if cur.visitors == 0 => "no visits in this range".into(),
                (None, _) => "none matched to a payment yet".into(),
                (_, Some(_)) => from(pct(prev)),
                _ => "of visitors paid".into(),
            },
        ),
        tile(
            "Avg visit time",
            time_text(cur),
            d(cur.avg_visit_secs, prev.avg_visit_secs),
            prev.avg_visit_secs
                .map(|p| from(visit_time(p)))
                .unwrap_or_default(),
        ),
    ]
}

/// Days before `first` and before any day with data, as a share of the period, for the "not tracking yet" hatch.
fn pre(p: &Period, first: Option<Date>, days: &[DayPoint]) -> Option<(f64, String)> {
    let data = days
        .iter()
        .find(|d| d.visitors > 0 || d.payments > 0)
        .map(|d| d.date);
    let start = first.into_iter().chain(data).min();
    let days = ((p.to - p.from).whole_days() + 1) as f64;
    match start {
        None => Some((
            1.0,
            "Revenue per day shows up here after the first visit and payment.".into(),
        )),
        Some(f) if f > p.from && f <= p.to => Some((
            (f - p.from).whole_days() as f64 / days,
            if Some(f) == first {
                format!("Not tracking yet. Script went live {}.", day(f))
            } else {
                format!("Not tracking yet. First payment {}.", day(f))
            },
        )),
        _ => None,
    }
}

fn joined<T, E>(r: Result<Result<T, E>, tokio::task::JoinError>) -> Result<T, StatusCode> {
    r.ok()
        .and_then(Result::ok)
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)
}

pub async fn dashboard(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Query(q): Query<DashboardQuery>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "dashboard").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let settings: Result<(i64, bool), _> =
        sqlx::query_as("SELECT window_days, setup_dismissed FROM sites WHERE id = ?")
            .bind(&ctx.site.id)
            .fetch_one(&state.db)
            .await;
    let providers = super::providers(&state.db, &ctx.site.id).await;
    let (Ok((window_days, dismissed)), Ok(providers)) = (settings, providers) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    page(state, ctx, q, window_days, dismissed, providers, None)
        .await
        .unwrap_or_else(|code| code.into_response())
}

async fn page(
    state: AppState,
    ctx: Ctx,
    q: DashboardQuery,
    window_days: i64,
    dismissed: bool,
    (providers, syncing): (Vec<String>, bool),
    // Some(hide revenue) renders the public page.
    public: Option<bool>,
) -> Result<Response, StatusCode> {
    let today = ctx.today;
    let chosen = match (q.rest.get("cfrom"), q.rest.get("cto")) {
        (Some(a), Some(b)) => Some(format!("{a}..{b}")),
        _ => q.compare.clone(),
    };
    let picked = Picked::read(
        today,
        ctx.first_day,
        q.range.as_deref(),
        q.from.as_deref(),
        q.to.as_deref(),
        chosen.as_deref(),
    );
    let (rkey, from, to, compare) = (picked.key, picked.from, picked.to, picked.compare);
    let p = picked.period(&ctx.site.timezone);
    let view = VIEWS
        .iter()
        .map(|v| v.0)
        .find(|v| !v.is_empty() && public.is_none() && q.view.as_deref() == Some(*v))
        .unwrap_or("");

    // Raw params of the current page; links encode them.
    let mut raw: Vec<(&'static str, String)> = picked.params();
    if !view.is_empty() {
        raw.push(("view", view.into()));
    }
    if let Some(c) = q
        .chart
        .as_deref()
        .filter(|c| matches!(*c, "channel" | "total"))
    {
        raw.push(("chart", c.into()));
    }
    let picks = cards::picks(&q.rest);
    for (k, v) in cards::params(&picks) {
        raw.push((k, v.into()));
    }
    let mut filters: Vec<(&'static str, String)> = Vec::new();
    for (k, _) in FILTERS.iter().filter(|_| public.is_none()) {
        if let Some(v) = q.rest.get(*k).filter(|v| !v.is_empty() && v.len() <= 300) {
            filters.push((*k, v.clone()));
            raw.push((*k, v.clone()));
        }
    }
    for k in KEEP.iter().skip(3) {
        if let Some(v) = q.rest.get(*k).filter(|v| !v.is_empty() && v.len() <= 300) {
            raw.push((k, v.clone()));
        }
    }
    let base = match public {
        Some(_) => format!("/share/{}", ctx.site.domain),
        None => sites::app_path(&ctx.site.domain, ""),
    };
    let enc: Vec<(&str, String)> = raw.iter().map(|(k, v)| (*k, encode(v))).collect();
    let params: Vec<(&str, &str)> = enc.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let href = |set: &[(&str, &str)]| link(&base, &params, set);
    let filter_href = |set: &[(&'static str, String)]| {
        if public.is_some() {
            return String::new();
        }
        let set: Vec<(&str, String)> = set.iter().map(|(k, v)| (*k, encode(v))).collect();
        let set: Vec<(&str, &str)> = set.iter().map(|(k, v)| (*k, v.as_str())).collect();
        link(&base, &params, &set)
    };

    let saved_segments = match public {
        Some(_) => Vec::new(),
        None => super::segments::list(&state.db, &ctx.site.id, &ctx.user)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?,
    };
    let store = state.events.clone();
    let id = ctx.site.id.clone();
    let wanted = filters.clone();
    let pq = p.clone();
    let vs_dates = picked.vs;
    let vs = vs_dates.map(|_| picked.against(&ctx.site.timezone));
    let hour_vs = vs
        .clone()
        .filter(|v| v.from == v.to)
        .unwrap_or_else(|| p.previous());
    let funnels = if view == "goals" {
        goals::saved(&state.db, &ctx.site.id)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    } else {
        Vec::new()
    };
    let mut rest = q.rest.clone();
    goals::apply_saved(&mut rest, &funnels);
    let now = OffsetDateTime::now_utc();
    let tz = ctx.site.timezone.clone();
    let online = state.presence.ids(&ctx.site.id);
    let notes = (view.is_empty() && public.is_none()).then(|| {
        let (db, site, offset) = (state.db.clone(), ctx.site.id.clone(), ctx.offset);
        tokio::spawn(async move {
            let mut notes = crate::launches::between(&db, &site, from, to).await?;
            let lo = from.midnight().assume_offset(offset).unix_timestamp();
            let hi = (to + Duration::days(1))
                .midnight()
                .assume_offset(offset)
                .unix_timestamp();
            for (at, name) in crate::links::created_between(&db, &site, lo, hi).await? {
                if let Ok(t) = OffsetDateTime::from_unix_timestamp(at) {
                    notes.push((t.to_offset(offset).date(), format!("Tracked link: {name}")));
                }
            }
            notes.sort_by_key(|n| n.0);
            Ok::<_, sqlx::Error>(notes)
        })
    });
    // The Overview cards that read their own tables run while the main pass builds the charts.
    let early = view.is_empty().then(|| {
        let at = |d: Date| d.midnight().assume_offset(ctx.offset).unix_timestamp();
        let (db, site) = (state.db.clone(), ctx.site.id.clone());
        let (lo, hi) = (at(from), at(to + Duration::days(1)) - 1);
        let links = tokio::spawn({
            let (db, site) = (db.clone(), site.clone());
            async move { crate::links::site_links(&db, &site).await }
        });
        let bots = tokio::spawn({
            let (db, site) = (db.clone(), site.clone());
            async move { crate::crawlers::hits(&db, &site, lo, hi).await }
        });
        let own = public.is_none().then(|| {
            let spend = tokio::spawn({
                let (db, site) = (db.clone(), site.clone());
                async move { crate::spend::load(&db, &site).await }
            });
            let (store, sid, per) = (state.events.clone(), site.clone(), p.clone());
            let pays = tokio::spawn(blocking(move || {
                let page =
                    store.payment_list(&sid, &per, crate::stats::PaymentFilter::All, 500, 0)?;
                let seen = customers::journeys(&*store, &sid, &page.rows, window_days)?;
                anyhow::Ok((page, seen))
            }));
            let (store, sid, per) = (state.events.clone(), site.clone(), p.clone());
            let goals = tokio::spawn(blocking(move || goal_card::load(&*store, &sid, &per)));
            let (store, sid, per) = (state.events.clone(), site.clone(), p.clone());
            let read = tokio::spawn(blocking(move || store.reading(&sid, &per)));
            let (db, sid) = (state.db.clone(), site.clone());
            let speed = tokio::spawn(async move { crate::speed::stored(&db, &sid).await });
            let (store, sid, per) = (state.events.clone(), site.clone(), p.clone());
            let almost = tokio::spawn(blocking(move || store.almost_paid(&sid, &per)));
            let earlier = filters.is_empty().then(|| {
                let days = (to - from).whole_days() + 1;
                let before = Period {
                    from: from - Duration::days(days),
                    to: from - Duration::days(1),
                    tz: p.tz.clone(),
                };
                let (store, sid) = (state.events.clone(), site.clone());
                tokio::spawn(blocking(move || {
                    store.breakdown(&sid, &before, Dimension::Channel)
                }))
            });
            (spend, pays, goals, read, speed, almost, earlier)
        });
        (links, bots, own)
    });
    let data = blocking(move || {
        let f = filter_of(&*store, &id, &pq, &wanted)?;
        let split = store.payment_split(&id, &pq)?;
        let mut overview = store.overview_in(&id, &pq, &f)?;
        if let Some(vs) = &vs {
            overview.previous = store.overview_in(&id, vs, &f)?.current;
        }
        let all = if f.is_empty() {
            None
        } else {
            Some(store.overview(&id, &pq)?.current)
        };
        let data = match view {
            "" => {
                let mut report = store.report_in(&id, &pq, &f)?;
                if let Some(vs) = &vs {
                    report.previous_days = store.timeseries_in(&id, vs, &f)?;
                }
                let mut cache: Vec<(Option<Dimension>, Vec<BreakdownRow>)> = vec![
                    (Some(Dimension::Channel), report.channels.clone()),
                    (Some(Dimension::LandingPage), report.landing_pages.clone()),
                    (Some(Dimension::Country), report.countries.clone()),
                ];
                let mut rows_of = |d: Option<Dimension>| -> anyhow::Result<Vec<BreakdownRow>> {
                    if let Some(c) = cache.iter().find(|c| c.0 == d) {
                        return Ok(c.1.clone());
                    }
                    let rows = match d {
                        Some(d) => store.breakdown_in(&id, &pq, d, &f)?,
                        None => store.last_pages_in(&id, &pq, &f)?,
                    };
                    cache.push((d, rows.clone()));
                    Ok(rows)
                };
                let mut tabs = Vec::new();
                for t in cards::all_tabs() {
                    let rows = if t == cards::Tab::Money {
                        store.money_pages_in(&id, &pq, &f)?
                    } else {
                        rows_of(t.dimension())?
                    };
                    let mut kids = match t.kids() {
                        Some(d) => rows_of(Some(d))?,
                        None => Vec::new(),
                    };
                    if t == cards::Tab::Channel {
                        let direct = rows_of(Some(Dimension::DirectKind))?;
                        kids.extend(direct.into_iter().filter(|r| !r.unattributed).filter_map(
                            |mut r| {
                                r.key = Some(format!("Direct|{}", r.key?));
                                Some(r)
                            },
                        ));
                    }
                    tabs.push((rows, kids));
                }
                let sources = rows_of(Some(Dimension::ChannelSource))?;
                let hours = if pq.from == pq.to {
                    Some((
                        store.hourly(&id, &pq, &f)?,
                        store.hourly(&id, &hour_vs, &f)?,
                    ))
                } else {
                    None
                };
                let channels = if f.is_empty() {
                    report.channels.clone()
                } else {
                    store.breakdown(&id, &pq, Dimension::Channel)?
                };
                let visitors = all.as_ref().unwrap_or(&overview.current).visitors;
                let attributed: f64 = channels
                    .iter()
                    .filter(|r| !r.unattributed)
                    .map(|r| r.revenue_usd)
                    .sum();
                let avg = (visitors > 0 && attributed > 0.0).then(|| attributed / visitors as f64);
                Data::Overview(Box::new(report), tabs, hours, avg, sources)
            }
            "goals" => Data::Goals(goals::load(&*store, &id, &pq, &f, &rest)?),
            "visitors" => {
                Data::Visitors(views::load_visitors(&*store, &id, &pq, &tz, now, online)?)
            }
            "payments" => Data::Payments(views::load_payments(
                &*store,
                &id,
                &pq,
                window_days,
                &f,
                now,
            )?),
            _ => Data::Retention(
                Box::new(store.retention(&id, &pq, now)?),
                store.mrr(&id, &pq, now)?,
            ),
        };
        let ret = match public {
            Some(_) => Some((store.retention(&id, &pq, now)?, store.mrr(&id, &pq, now)?)),
            None => None,
        };
        let plans = match public {
            Some(_) => Vec::new(),
            None => store.plans(&id)?,
        };
        Ok((split, overview, all, data, ret, plans))
    })
    .await?;
    let (split, overview, all, data, ret, plans) = data;
    let hide = public == Some(true);
    let cur = &overview.current;
    let filter_label = filters
        .iter()
        .map(|(k, v)| chip_view(k, v).1)
        .collect::<Vec<_>>()
        .join(", ");
    let site_url = |page: &str| sites::app_path(&ctx.site.domain, page);
    let chips: Vec<FilterChip> = filters
        .iter()
        .map(|(k, v)| FilterChip {
            field: field_name(k),
            label: match *k {
                "page" | "viewed" if !v.starts_with('!') => v.clone(),
                _ => chip_view(k, v).1,
            },
            href: href(&[(k, "")]),
        })
        .collect();
    let cleared: Vec<(&'static str, String)> =
        FILTERS.iter().map(|(k, _)| (*k, String::new())).collect();
    let quick: Vec<Opt> = [
        ("Everyone", None),
        ("Paying customers", Some(("spent_over", "0"))),
        ("New visitors", Some(("visit", "new"))),
        ("AI visitors", Some(("channel", "AI"))),
    ]
    .into_iter()
    .map(|(label, f)| {
        let mut set = cleared.clone();
        set.extend(f.map(|(k, v)| (k, v.to_string())));
        Opt {
            label: label.into(),
            href: filter_href(&set),
            on: match f {
                None => filters.is_empty(),
                Some((k, v)) => matches!(filters.as_slice(), [(a, b)] if *a == k && b == v),
            },
            count: String::new(),
        }
    })
    .collect();
    let clear_href = if filters.is_empty() {
        String::new()
    } else {
        filter_href(&cleared)
    };
    let segments: Vec<Opt> = saved_segments
        .iter()
        .map(|sg| {
            let mut set = cleared.clone();
            set.extend(sg.filters.iter().cloned());
            Opt {
                label: sg.name.clone(),
                href: filter_href(&set),
                on: sg.filters == filters,
                count: String::new(),
            }
        })
        .collect();
    let segment_id = saved_segments
        .iter()
        .find(|sg| sg.filters == filters)
        .map(|sg| sg.id.clone())
        .unwrap_or_default();
    let mut segment_fields = picked.params();
    if !view.is_empty() {
        segment_fields.push(("view", view.into()));
    }
    let range_fields = segment_fields.clone();
    segment_fields.extend(filters.iter().cloned());
    let rules = filters
        .iter()
        .zip(&chips)
        .map(|((k, v), c)| (*k, c.field, v.clone(), c.label.clone()))
        .collect();
    let visitors_href = match filters.as_slice() {
        [(k @ ("channel" | "source"), v)] => {
            let mut set: Vec<(&str, String)> = picked
                .params()
                .into_iter()
                .map(|(k, v)| (k, encode(&v)))
                .collect();
            set.push((k, encode(v)));
            let set: Vec<(&str, &str)> = set.iter().map(|(k, v)| (*k, v.as_str())).collect();
            super::href(&site_url("visitors"), &set)
        }
        _ => String::new(),
    };
    let mut shell = ctx.shell;
    shell.usage = picked.usage(cur.visitors);
    shell.keep = picked.query();
    if view == "goals" {
        shell.nav = "goals";
    }
    let mut page = DashboardPage {
        title: "Dashboard",
        view,
        live_href: href(&[("view", "visitors"), ("vtab", "")]),
        matching: matching(
            &split,
            (!providers.is_empty()).then_some(syncing),
            &ctx.site.domain,
            window_days,
        ),
        range: RangeMenu {
            vs_form: view.is_empty() && public.is_none(),
            ..picked.menu(today, ctx.first_day, &base, &raw)
        },
        report_href: site_url("report"),
        quick,
        chips,
        clear_href,
        fields: Vec::new(),
        segments,
        segment_id,
        segment_fields,
        rules,
        range_fields,
        visitors_href,
        privacy: ctx.site.cookieless,
        waiting: None,
        setup: None,
        insight: None,
        worth: Vec::new(),
        kpis: Vec::new(),
        earlier: String::new(),
        unmatched: String::new(),
        trend: Vec::new(),
        trend_on: false,
        charts: Vec::new(),
        chart_tabs: Vec::new(),
        cards: Vec::new(),
        ai: None,
        profit: None,
        topay: None,
        reading: None,
        speed: None,
        almost: None,
        verdicts: Vec::new(),
        why: None,
        goals: None,
        goal_card: None,
        customers: None,
        visitors: None,
        payments: None,
        retention: None,
        shell,
    };
    if !ctx.site.track_revenue && !page.matching.connected {
        page.quick.retain(|o| o.label != "Paying customers");
    }
    match data {
        Data::Overview(report, tabs, hours, avg, sources) => {
            let setup = &report.setup;
            let since = setup.first_event.map(|t| t.to_offset(ctx.offset).date());
            let age = since.map_or(0, |d| (today - d).whole_days());
            let young = since.is_none() || cur.visitors < 100 && age <= 30;
            let empty = setup.first_event.is_none() && setup.payments == 0;
            if empty && public.is_none() {
                page.waiting = Some(Waiting {
                    domain: ctx.site.domain.clone(),
                    snippet: format!(
                        "<script defer src=\"{}/v.js\"\n  data-site=\"{}\"{}></script>",
                        state.config.base_url,
                        ctx.site.domain,
                        if ctx.site.cookieless {
                            " data-cookieless"
                        } else {
                            ""
                        }
                    ),
                    install_href: site_url("setup/script"),
                    sample_href: site_url("sample"),
                });
            }
            let paid_total: u64 = split.iter().map(|s| s.first_payments + s.renewals).sum();
            let unmatched: u64 = split.iter().map(|s| s.no_visitor + s.unseen).sum();
            let provider = providers.first().map(|p| provider_name(p));
            let step =
                |done: bool, label: &str, sub: String, act: &'static str, href: String| SetupStep {
                    done,
                    num: 0,
                    label: label.into(),
                    sub,
                    act,
                    href,
                };
            let fresh = empty || ctx.site.sample_data;
            let mut steps = if fresh {
                vec![
                    step(
                        true,
                        "Site added",
                        ctx.site.domain.clone(),
                        "",
                        String::new(),
                    ),
                    step(
                        false,
                        "Add the script",
                        "Waiting for the first pageview".into(),
                        "Install guide",
                        site_url("setup/script"),
                    ),
                ]
            } else {
                vec![step(
                    true,
                    "Script installed",
                    since
                        .map(|d| format!("First visit on {}", day(d)))
                        .unwrap_or_else(|| "Payments arrived before any visit".into()),
                    "",
                    String::new(),
                )]
            };
            // Off with nothing connected: no payments or checkout steps.
            let revenue = ctx.site.track_revenue || provider.is_some();
            steps.extend(revenue.then(|| match provider {
                Some(name) => step(
                    true,
                    "Payments connected",
                    format!("{name}, read-only key"),
                    "",
                    String::new(),
                ),
                None => step(
                    false,
                    "Connect payments",
                    "Read-only key for Stripe, Dodo Payments, Polar, LemonSqueezy, Creem, RevenueCat, Paddle, WooCommerce or Shopify".into(),
                    "Connect",
                    site_url("setup/payments"),
                ),
            }));
            steps.extend(revenue.then(|| match &setup.first_match {
                Some(_) if paid_total > 0 => step(
                    true,
                    "Checkout linked to visitors",
                    format!(
                        "{} of {} matched",
                        group(paid_total - unmatched),
                        plural(paid_total, "payment")
                    ),
                    "",
                    String::new(),
                ),
                Some(_) => step(
                    true,
                    "Checkout linked to visitors",
                    "Payments match their visits".into(),
                    "",
                    String::new(),
                ),
                None => step(
                    false,
                    "Link checkout",
                    "One line so every payment matches a visit".into(),
                    "How it works",
                    site_url("setup/checkout"),
                ),
            }));
            let linked = setup.first_match.is_some() || !revenue;
            let warning = match (linked, paid_total) {
                (true, _) => String::new(),
                (false, 0) => "Required: until checkout is linked, payments cannot be credited to the visit that brought them.".into(),
                (false, n) => format!(
                    "Required: {} arrived and none matched a visit, so no channel gets credit. Pass the visitor ID at checkout.",
                    plural(n, "payment")
                ),
            };
            if !fresh {
                steps.push(step(
                    setup.has_goals,
                    "Track a goal",
                    "Signups or trials show which channels convert before anyone pays".into(),
                    "Add a goal",
                    href(&[("view", "goals")]),
                ));
            }
            for (i, s) in steps.iter_mut().enumerate() {
                s.num = i + 1;
            }
            let done = steps.iter().filter(|s| s.done).count();
            if public.is_none()
                && (fresh || !linked || (age <= 14 && !dismissed && done < steps.len()))
            {
                let next_href = steps
                    .iter()
                    .find(|s| !s.done && !s.href.is_empty())
                    .map(|s| s.href.clone())
                    .unwrap_or_default();
                page.setup = Some(SetupCard {
                    title: if fresh {
                        format!("Get {} tracking", ctx.site.domain)
                    } else {
                        "Finish setting up".into()
                    },
                    count: format!("{done} of {} done", steps.len()),
                    steps,
                    warning,
                    dismiss: if fresh || !linked {
                        String::new()
                    } else {
                        site_url("setup/dismiss")
                    },
                    next_href,
                });
            }

            if public.is_none() && filters.is_empty() && !empty {
                page.worth = insight::cards(
                    cur,
                    avg,
                    &report.channels,
                    &insight::ai_rows(&sources),
                    &report.landing_pages,
                )
                .into_iter()
                .map(|c| {
                    let (subject, title) = match c.title.split_once(' ') {
                        Some((path, rest)) if path.starts_with('/') => {
                            (path.to_string(), rest.to_string())
                        }
                        _ => (String::new(), c.title),
                    };
                    WorthCard {
                        href: filter_href(&[(c.filter.0, c.filter.1)]),
                        key: c.key,
                        tone: c.tone,
                        subject,
                        title,
                        text: c.text,
                        link: c.link,
                    }
                })
                .collect();
            }
            page.insight = if !filters.is_empty() {
                let pv = cur.revenue_per_visitor;
                Some((
                    format!(
                        "{filter_label} brought {} and {} in revenue.",
                        plural(cur.visitors, "visitor"),
                        money(cur.revenue_usd)
                    ),
                    match (pv, all.as_ref().and_then(|a| a.revenue_per_visitor)) {
                        (Some(pv), Some(a)) => format!(
                            "That is {} per visitor, {:.1}x your site average. Remove the filter to see everything again.",
                            usd(pv),
                            pv / a
                        ),
                        _ => "Remove the filter to see everything again.".into(),
                    },
                ))
            } else if empty || !page.worth.is_empty() {
                None
            } else {
                insight::summary(
                    cur,
                    avg,
                    &report.channels,
                    &insight::ai_rows(&sources),
                    &report.landing_pages,
                )
                .or_else(|| {
                    let m = setup.first_match.as_ref().filter(|_| young)?;
                    Some((
                        format!(
                            "Your first sale came from {}: {}.",
                            source_of(m).0,
                            super::amount(m)
                        ),
                        "Too early for trends. The numbers start to mean something after about 100 visitors and 10 payments.".into(),
                    ))
                })
            };
            page.kpis = kpis(
                cur,
                &overview.previous,
                all.as_ref(),
                &filter_label,
                compare,
                young && filters.is_empty(),
                since,
                from,
                page.matching.connected.then_some(page.matching.syncing),
            );
            let (when, before) = match rkey {
                "today" => ("today", "today".to_string()),
                "yesterday" => ("yesterday", "yesterday".to_string()),
                _ => ("in this range", day(from)),
            };
            if !ctx.site.track_revenue && !page.matching.connected {
                page.kpis
                    .retain(|k| matches!(k.label, "Visitors" | "Avg visit time"));
            }
            if cur.visitors == 0 && cur.payments > 0 {
                for k in page
                    .kpis
                    .iter_mut()
                    .filter(|k| k.label == "Revenue per visitor")
                {
                    k.note = if when == "in this range" {
                        "No visitors in this range".into()
                    } else {
                        format!("No visitors yet {when}")
                    };
                }
            }
            let earlier: f64 = split.iter().map(|s| s.earlier_usd).sum();
            if earlier > 0.0 && filters.is_empty() && !hide {
                page.earlier = format!(
                    "{} {when} came from visits before {before}. Revenue counts on the payment date.",
                    money(earlier)
                );
            }
            if public.is_none() && filters.is_empty() {
                let unattributed: f64 = report
                    .channels
                    .iter()
                    .filter(|r| r.unattributed)
                    .map(|r| r.revenue_usd)
                    .sum();
                page.unmatched = unmatched_line(cur, unattributed, &split, window_days);
            }

            let picked = match q.chart.as_deref() {
                Some("channel") => 1,
                Some("total") => 2,
                _ => 0,
            };
            let (mut s, prev) = match &hours {
                Some((h, ph)) => (
                    chart::Series {
                        points: h.clone(),
                        weekly: false,
                        notes: Vec::new(),
                    },
                    chart::Series {
                        points: ph.clone(),
                        weekly: false,
                        notes: Vec::new(),
                    },
                ),
                None => (
                    chart::series(&report.days),
                    chart::series(&report.previous_days),
                ),
            };
            if let Some(n) = notes {
                s.notes = joined(n.await)?;
            }
            // Today is still filling up: an empty today ends the chart a day early, else its bar is marked.
            let mut partial =
                hours.is_none() && !s.weekly && s.points.last().is_some_and(|d| d.date == today);
            if partial
                && s.points.len() > 2
                && s.points
                    .last()
                    .is_some_and(|d| d.visitors == 0 && d.payments == 0)
            {
                s.points.pop();
                partial = false;
            }
            let show_prev = compare && !young && filters.is_empty();
            let hatch = pre(&p, since, &report.days);
            let unit = if hours.is_some() {
                "hour"
            } else if s.weekly {
                "week"
            } else {
                "day"
            };
            let total: f64 = s.points.iter().map(|d| d.revenue_usd).sum();
            let visits: u64 = s.points.iter().map(|d| d.visitors).sum();
            let prev_total: f64 = prev.points.iter().map(|d| d.revenue_usd).sum();
            let best = s
                .points
                .iter()
                .filter(|d| d.revenue_usd > 0.0)
                .max_by(|a, b| a.revenue_usd.total_cmp(&b.revenue_usd));
            let kinds = [
                ("channel", "By channel", Kind::Channel),
                ("total", "Cumulative", Kind::Total),
            ];
            let weekly = s.weekly;
            let day_href = |d: Date| {
                let end = if weekly { d + Duration::days(6) } else { d };
                let set = [
                    ("range", String::new()),
                    ("from", d.to_string()),
                    ("to", end.min(to).to_string()),
                ];
                filter_href(&set)
            };
            let day_link: Option<&(dyn Fn(Date) -> String + Sync)> =
                (public.is_none() && hours.is_none()).then_some(&day_href);
            // Every chart and metric is rendered so switching needs no reload.
            let metrics: Vec<Metric> = Metric::ALL
                .into_iter()
                .filter(|m| !(hide && *m == Metric::PerVisitor))
                .collect();
            let chosen = q
                .rest
                .get("metric")
                .and_then(|k| Metric::from_key(k))
                .filter(|m| metrics.contains(m))
                .unwrap_or(Metric::Visitors);
            page.trend_on = picked == 0;
            let hatched = hatch.as_ref().map(|(f, l)| (*f, l.as_str()));
            let against = show_prev.then_some(&prev);
            let only = (!filters.is_empty()).then_some(filter_label.as_str());
            // The seven charts render at once, one thread each.
            let (trends, revenues): (Vec<String>, Vec<String>) = std::thread::scope(|sc| {
                let trends: Vec<_> = metrics
                    .iter()
                    .map(|&m| {
                        let s = &s;
                        sc.spawn(move || {
                            chart::trend(s, against, m, hatched, partial, hide, day_link)
                        })
                    })
                    .collect();
                let revenues: Vec<_> = kinds
                    .iter()
                    .map(|&(_, _, kind)| {
                        let s = &s;
                        sc.spawn(move || {
                            chart::revenue(s, against, kind, hatched, only, hide, day_link)
                        })
                    })
                    .collect();
                let done = |h: Vec<std::thread::ScopedJoinHandle<'_, String>>| {
                    h.into_iter().map(|h| h.join().unwrap()).collect()
                };
                (done(trends), done(revenues))
            });
            for (m, svg) in metrics.into_iter().zip(trends) {
                let title = match (m, hours.is_some()) {
                    (Metric::Revenue, true) => "Revenue per hour".to_string(),
                    (Metric::Visitors, true) => "Visitors per hour".to_string(),
                    _ => m.label().to_string(),
                };
                let compared = if show_prev {
                    format!(
                        " The dashed line is {}.",
                        match vs_dates {
                            Some((a, b)) => span(a, b),
                            None => format!("the previous {} {unit}s", prev.points.len()),
                        }
                    )
                } else {
                    String::new()
                };
                let note = if total <= 0.0 && visits == 0 {
                    "Nothing to show yet.".into()
                } else if m == Metric::Visitors {
                    format!("Visitors per {unit}.{compared}")
                } else if m == Metric::Revenue && total <= 0.0 {
                    format!(
                        "No revenue {when}. The bars are visitors per {unit}, on the right axis."
                    )
                } else if m == Metric::Revenue && hide {
                    format!("Amounts are hidden. Hover for each {unit}'s share of the revenue.")
                } else if m == Metric::Revenue {
                    match best {
                        Some(b) => format!(
                            "Best {unit}{}: {}, {} from {}.{compared}",
                            if filters.is_empty() {
                                String::new()
                            } else {
                                format!(" for {filter_label}")
                            },
                            match b.hour {
                                Some(h) => format!("{h:02}:00"),
                                None => day(b.date),
                            },
                            money(b.revenue_usd),
                            plural(b.payments, "payment"),
                        ),
                        None => String::new(),
                    }
                } else {
                    format!("The bars are visitors per {unit}, on the right axis.{compared}")
                };
                page.trend.push(TrendPanel {
                    key: m.key(),
                    title,
                    svg,
                    note,
                    on: m == chosen,
                });
            }
            page.chart_tabs.push(Opt {
                label: "Trend".into(),
                href: format!("{}#revenue", href(&[("chart", "")])),
                on: picked == 0,
                count: String::new(),
            });
            for (i, ((k, label, kind), svg)) in kinds.into_iter().zip(revenues).enumerate() {
                let i = i + 1;
                let title = match kind {
                    Kind::Channel => "Revenue by channel",
                    Kind::Total => "Revenue so far this period",
                };
                let note = if total <= 0.0 && visits == 0 {
                    "Nothing to show yet.".into()
                } else if total <= 0.0 {
                    format!("No revenue {when}.")
                } else if hide && kind == Kind::Total {
                    format!("Amounts are hidden. Hover for each {unit}'s share of the revenue.")
                } else {
                    match kind {
                        Kind::Channel if !filters.is_empty() => format!(
                            "Showing {filter_label} only. Remove the filter to see every channel."
                        ),
                        Kind::Channel => "Hover a bar to see the split.".into(),
                        Kind::Total if show_prev && prev_total > 0.0 => {
                            let pct = (total / prev_total - 1.0) * 100.0;
                            format!(
                                "You are at {}, {:.0}% {} {} ({}).",
                                money(total),
                                pct.abs(),
                                if pct >= 0.0 { "ahead of" } else { "behind" },
                                match vs_dates {
                                    Some((a, b)) => span(a, b),
                                    None => "the previous period".into(),
                                },
                                money(prev_total)
                            )
                        }
                        Kind::Total => format!("{} so far this period.", money(total)),
                    }
                };
                page.charts.push(ChartPanel {
                    title,
                    svg,
                    note,
                    on: i == picked,
                });
                page.chart_tabs.push(Opt {
                    label: label.to_string(),
                    href: format!("{}#revenue", href(&[("chart", k)])),
                    on: i == picked,
                    count: String::new(),
                });
            }
            for k in &mut page.kpis {
                let m = match k.label {
                    "Revenue" => Metric::Revenue,
                    "Revenue per visitor" => Metric::PerVisitor,
                    "New customers" => Metric::Customers,
                    "Visitors" => Metric::Visitors,
                    "Conversion" => Metric::Conversion,
                    _ => continue,
                };
                if !page.trend.iter().any(|t| t.key == m.key()) {
                    continue;
                }
                let vals: Vec<Option<f64>> = s.points.iter().map(|p| m.value(p)).collect();
                k.key = m.key();
                match chart::spark_points(&vals) {
                    Some(pts) => {
                        k.spark = chart::smooth(&pts);
                        k.area = format!("{}L100,24L0,24Z", k.spark);
                        let n = pts.len() as f64 - 1.0;
                        let at = |p: &DayPoint| match p.hour {
                            Some(h) => format!("{h:02}:00"),
                            None => day(p.date),
                        };
                        k.tips = pts
                            .iter()
                            .zip(&s.points)
                            .zip(&vals)
                            .map(|((&(x, y), p), v)| {
                                let left = (x - 50.0 / n).max(0.0);
                                let width = (x + 50.0 / n).min(100.0) - left;
                                Tip {
                                    left,
                                    width,
                                    x: (x - left) / width * 100.0,
                                    bottom: (24.0 - y) / 24.0 * 100.0,
                                    label: format!(
                                        "{}: {}",
                                        at(p),
                                        v.map_or_else(|| "–".into(), |v| m.text(v))
                                    ),
                                }
                            })
                            .collect();
                        if let (Some(a), Some(b)) = (s.points.first(), s.points.last()) {
                            k.dates = (at(a), at(b));
                        }
                    }
                    None => k.spark = chart::spark(&vals),
                }
                k.href = format!("{}#revenue", href(&[("metric", m.key())]));
                k.on = m == chosen;
            }
            let base_numbers = cards::Base {
                visitors: cur.visitors,
                revenue: cur.revenue_usd,
                avg,
                warn_small: !young,
                hide,
            };
            let mut left = tabs.as_slice();
            page.cards = picks
                .iter()
                .zip(cards::SPECS.iter())
                .map(|(pick, spec)| {
                    let (mine, rest) = left.split_at(spec.tabs.len());
                    left = rest;
                    cards::card(pick, mine, &base_numbers, &base, &params, &filter_href)
                })
                .collect();
            if public.is_none() {
                page.fields = cards::filter_fields(&tabs, &filters, &filter_href);
                if let Some(plan) = cards::plan_field(&plans, &filters, &filter_href) {
                    if plan.on {
                        page.fields.iter_mut().for_each(|f| f.on = false);
                    }
                    page.fields.push(plan);
                }
            }
            let Some((links, bots, own)) = early else {
                return Err(StatusCode::SERVICE_UNAVAILABLE);
            };
            let links = joined(links.await)?;
            cards::with_links(
                &mut page.cards,
                &links,
                &state.config.base_url,
                &match public {
                    Some(_) => String::new(),
                    None => crate::sites::app_path(&ctx.site.domain, "links"),
                },
                q.rest.get("new_link").map(String::as_str),
                q.rest.get("link_error").map(String::as_str),
            );
            if public.is_none() {
                let share = format!(
                    "{}{}",
                    crate::sites::app_path(&ctx.site.domain, "share-card"),
                    page.shell.keep
                );
                if let Some(p) = page
                    .cards
                    .iter_mut()
                    .find(|c| c.key == "channels")
                    .and_then(|c| c.panels.first_mut())
                {
                    p.share = share;
                }
            }
            let at = |d: Date| d.midnight().assume_offset(ctx.offset).unix_timestamp();
            let bots = joined(bots.await)?;
            let mut ai = cards::ai_card(
                &sources,
                &tabs[0].0,
                &bots,
                &base_numbers,
                &report.days,
                (show_prev).then_some(report.previous_days.as_slice()),
                &filter_href,
                now,
            );
            if public.is_none() {
                let range = (at(from), at(to + Duration::days(1)) - 1);
                let inputs = answers::Inputs::load(&state, &ctx.site.id, (from, to), range)
                    .await
                    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
                let drawer = |a: crate::answers::Assistant| {
                    format!(
                        "{}?from={from}&to={to}",
                        site_url(&format!("answers/{}", a.as_str()))
                    )
                };
                ai.answers = Some(answers::tab(
                    &inputs,
                    &bots,
                    &sources,
                    drawer,
                    format!("{}#ai-answers", site_url("settings")),
                    state.config.hosted,
                ));
            }
            if let Some((spend, pays, goals, read, speed, almost, earlier)) = own {
                let spend = joined(spend.await)?;
                page.profit = crate::spend::profit_card(
                    &report.channels,
                    &crate::spend::parse(&spend),
                    crate::spend::fees(&spend),
                    (to - from).whole_days() + 1,
                );
                let (pays, seen) = joined(pays.await)?;
                page.topay = crate::topay::pay_card(&pays.rows);
                let names = Names::load(&state.db, &ctx.site.id, customers::keys(&pays.rows))
                    .await
                    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
                page.customers = (page.matching.connected || !pays.rows.is_empty()).then(|| {
                    customers::card(&pays.rows, &seen, &names, &ctx.site.domain, cur.visitors)
                });
                let goals = joined(goals.await)?;
                page.goal_card = Some(goal_card::card(
                    &goals,
                    q.rest.get("goals").is_some_and(|v| v == "list"),
                    cur.visitors,
                    |v| href(&[("goals", v)]),
                ));
                let read = joined(read.await)?;
                page.speed = crate::speed::card(&joined(speed.await)?);
                page.reading = crate::reading::card(
                    &read,
                    q.rest.get("rd").is_some_and(|v| v == "buyers"),
                    (
                        format!("{}#reading", href(&[("rd", "")])),
                        format!("{}#reading", href(&[("rd", "buyers")])),
                    ),
                );
                let almost = joined(almost.await)?;
                page.almost = crate::almost::card(
                    &almost,
                    &report.channels,
                    q.rest.get("ap").is_some_and(|v| v == "pages"),
                    (
                        format!("{}#almost", href(&[("ap", "")])),
                        format!("{}#almost", href(&[("ap", "pages")])),
                    ),
                );
                if let Some(earlier) = earlier {
                    let earlier = joined(earlier.await)?;
                    page.why = crate::why::revenue_change(
                        cur.revenue_usd,
                        overview.previous.revenue_usd,
                        &report.channels,
                        &earlier,
                    );
                    page.verdicts = crate::verdict::verdicts(&report.channels, &earlier);
                }
            }
            cards::ai_tabs(&mut ai, q.rest.get("ai").map(String::as_str), |v| {
                href(&[("ai", v)])
            });
            page.ai = Some(ai);
        }
        Data::Goals(g) => {
            page.goals = Some(goals::view(
                &g,
                cur,
                (p.to - p.from).whole_days() + 1,
                ctx.first_day.is_none(),
                &href,
                &raw,
                &base,
                &funnels,
            ));
        }
        Data::Visitors(v) => {
            let names = Names::load(&state.db, &ctx.site.id, views::visitor_keys(&v))
                .await
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            page.visitors = Some(views::visitors_view(
                v,
                &names,
                &ctx.site.domain,
                ctx.offset,
                &q.rest,
                &href,
                page.shell.live,
                page.matching.connected || !ctx.site.track_revenue,
            ));
        }
        Data::Payments(v) => {
            let names = Names::load(&state.db, &ctx.site.id, views::payer_keys(&v))
                .await
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
            page.payments = Some(views::payments_view(
                v,
                &names,
                &ctx.site.domain,
                ctx.offset,
            ));
        }
        Data::Retention(r, mrr) => {
            page.retention = Some(views::retention_view(&r, mrr.as_ref(), &q.rest, &href));
        }
    }
    if let Some((r, mrr)) = &ret {
        page.retention = Some(views::retention_view(r, mrr.as_ref(), &q.rest, &href));
    }
    if public.is_none() {
        return Ok(render(page));
    }
    if hide {
        hide_amounts(&mut page, cur, &overview.previous);
    }
    // Rows do not filter here, so drop the hints that say they do.
    for p in page.cards.iter_mut().flat_map(|c| &mut c.panels) {
        let kept: Vec<&str> = p
            .foot
            .split(". ")
            .filter(|s| !s.starts_with("Click"))
            .collect();
        p.foot = match kept.join(". ") {
            f if f.is_empty() || f.ends_with('.') => f,
            f => format!("{f}."),
        };
    }
    let url = format!("{}{base}", state.config.base_url);
    let (og_title, og_desc) = og(&ctx.site.domain, cur, &page.range.label, hide);
    let mut res = render(PublicPage {
        domain: ctx.site.domain.clone(),
        icon: page.shell.icon,
        og_image: format!("{}/assets/art/og-share.jpg", state.config.base_url),
        url,
        og_title,
        og_desc,
        live: page.shell.live,
        range_label: page.range.label,
        ranges: page.range.ranges,
        insight: page.insight,
        worth: Vec::new(),
        kpis: page.kpis,
        earlier: page.earlier,
        unmatched: String::new(),
        trend: page.trend,
        trend_on: page.trend_on,
        charts: page.charts,
        chart_tabs: page.chart_tabs,
        cards: page.cards,
        ai: page.ai,
        profit: page.profit,
        topay: page.topay,
        reading: None,
        speed: None,
        almost: None,
        verdicts: Vec::new(),
        why: page.why,
        retention: page.retention,
        goal_card: None,
        customers: None,
    });
    // Off means gone right away, so nothing may keep a copy.
    res.headers_mut()
        .insert(header::CACHE_CONTROL, "no-cache".parse().unwrap());
    Ok(res)
}

/// Title and description for link previews; amounts only when the owner shows them.
fn og(domain: &str, cur: &Totals, range: &str, hide: bool) -> (String, String) {
    let range = range.to_lowercase().replace("last", "in the last");
    let lead = if hide {
        format!("{} {range}.", plural(cur.visitors, "visitor"))
    } else {
        format!(
            "{} in revenue from {} {range}.",
            money(cur.revenue_usd),
            plural(cur.visitors, "visitor")
        )
    };
    (
        format!("{domain} revenue dashboard"),
        format!("{lead} See which channels bring paying customers, live on Virling."),
    )
}

/// Swaps revenue amounts for shares and ratios on the public page.
fn hide_amounts(page: &mut DashboardPage, cur: &Totals, prev: &Totals) {
    page.kpis.retain(|k| k.label != "Revenue per visitor");
    for k in &mut page.kpis {
        match k.label {
            "Revenue" => {
                let (tone, change) = delta(Some(cur.revenue_usd), Some(prev.revenue_usd));
                *k = if change.is_empty() {
                    kpi(
                        "Revenue growth",
                        "–".into(),
                        String::new(),
                        "",
                        "needs revenue in the previous period".into(),
                    )
                } else {
                    kpi(
                        "Revenue growth",
                        change,
                        String::new(),
                        tone,
                        "against the previous period".into(),
                    )
                };
            }
            "Visitors" => k.note = String::new(),
            _ => {}
        }
    }
    page.insight = page.insight.take().and_then(|(lead, fix)| {
        let lead = match lead.split_once(". ") {
            Some((first, _)) if lead.contains('$') => format!("{first}."),
            _ => lead,
        };
        (!lead.contains('$')).then_some((lead, fix))
    });
    if let Some(rt) = page.retention.as_mut().filter(|rt| !rt.refunds) {
        rt.col2 = "";
        for r in &mut rt.rows {
            r.val2 = String::new();
        }
        rt.foot = rt
            .foot
            .split(". ")
            .find(|s| s.starts_with("Average still paying"))
            .map(|s| format!("{}.", s.trim_end_matches('.')))
            .unwrap_or_default();
    }
}

/// Id, timezone, cookieless, window, hide revenue, and the favicon's fetch time.
type PublicSite = (String, String, bool, i64, bool, Option<i64>);

/// The read-only dashboard at /share/{domain}; a 404 unless the owner turned it on.
pub async fn public(
    State(state): State<AppState>,
    Path(domain): Path<String>,
    Query(q): Query<DashboardQuery>,
) -> Response {
    let row: Result<Option<PublicSite>, _> = sqlx::query_as(
        "SELECT s.id, s.timezone, s.cookieless, s.window_days, s.public_hide_revenue, i.fetched_at
         FROM sites s LEFT JOIN site_icons i ON i.site_id = s.id AND i.body IS NOT NULL
         WHERE s.domain = ? AND s.public_dashboard = 1 AND s.sample_data = 0",
    )
    .bind(&domain)
    .fetch_optional(&state.db)
    .await;
    let (id, timezone, cookieless, window_days, hide, icon) = match row {
        Ok(Some(r)) => r,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let store = state.events.clone();
    let (sid, tz) = (id.clone(), timezone.clone());
    let live = state.presence.count(&id);
    let clock =
        blocking(move || Ok((store.utc_offset(&tz)?, store.first_event(&sid)?, live))).await;
    let (offset, first, live) = match clock {
        Ok(c) => c,
        Err(code) => return code.into_response(),
    };
    let ctx = Ctx {
        shell: Shell {
            domain: domain.clone(),
            initial: domain[..1].to_ascii_uppercase(),
            icon: icon
                .map(|v| format!("/share/{domain}/icon?v={v}"))
                .unwrap_or_default(),
            sites: Vec::new(),
            nav: "dashboard",
            plan: String::new(),
            usage: String::new(),
            keep: String::new(),
            email: String::new(),
            avatar: String::new(),
            live,
            agency: false,
            sample: None,
            banner: String::new(),
            revenue: true,
        },
        site: Site {
            id,
            domain,
            timezone,
            cookieless,
            consent: false,
            client: None,
            same_visit: String::new(),
            return_minutes: 5,
            sample_data: false,
            ignore_ips: String::new(),
            track_revenue: true,
        },
        today: OffsetDateTime::now_utc().to_offset(offset).date(),
        first_day: first.map(|t| t.to_offset(offset).date()),
        offset,
        user: String::new(),
    };
    page(
        state,
        ctx,
        q,
        window_days,
        true,
        (Vec::new(), false),
        Some(hide),
    )
    .await
    .unwrap_or_else(|code| code.into_response())
}

enum Data {
    Overview(
        Box<crate::stats::Report>,
        Vec<(Vec<BreakdownRow>, Vec<BreakdownRow>)>,
        Option<(Vec<DayPoint>, Vec<DayPoint>)>,
        Option<f64>,
        Vec<BreakdownRow>,
    ),
    Goals(goals::GoalsData),
    Visitors(views::VisitorsData),
    Payments(views::PaymentsData),
    Retention(
        Box<crate::retention::Retention>,
        Option<crate::retention::Mrr>,
    ),
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::super::daterange::preset;
    use super::*;

    #[test]
    fn new_customers_are_counted_since_the_range_start() {
        let t = Totals {
            new_customers: 2,
            ..Default::default()
        };
        // The script went live Oct 18 (Asia/Kolkata), the payments synced from Oct 14, the range is 7 days.
        let k = kpis(
            &t,
            &Totals::default(),
            None,
            "",
            true,
            true,
            Some(date!(2026 - 10 - 18)),
            preset("7d", date!(2026 - 10 - 18), None).unwrap().0,
            Some(false),
        );
        let new = k.iter().find(|k| k.label == "New customers").unwrap();
        assert_eq!(new.note, "since Oct 12");
    }

    #[test]
    fn the_hatch_never_covers_a_day_with_data() {
        let p = Period {
            from: date!(2026 - 10 - 12),
            to: date!(2026 - 10 - 18),
            tz: "Asia/Kolkata".into(),
        };
        let mut days: Vec<DayPoint> = (0..7)
            .map(|i| DayPoint {
                date: p.from + time::Duration::days(i),
                visitors: 0,
                payments: 0,
                customers: 0,
                revenue_usd: 0.0,
                converted: 0,
                matched_revenue_usd: 0.0,
                conversion: None,
                revenue_per_visitor: None,
                hour: None,
                by_channel: Vec::new(),
            })
            .collect();
        let live = Some(date!(2026 - 10 - 18));
        assert_eq!(
            pre(&p, live, &days),
            Some((
                6.0 / 7.0,
                "Not tracking yet. Script went live Oct 18.".into()
            ))
        );
        days[2].payments = 2;
        days[2].revenue_usd = 2.98;
        assert_eq!(
            pre(&p, live, &days),
            Some((2.0 / 7.0, "Not tracking yet. First payment Oct 14.".into()))
        );
        assert_eq!(pre(&p, None, &days).unwrap().0, 2.0 / 7.0);
        days[0].visitors = 1;
        assert_eq!(pre(&p, live, &days), None);
    }

    #[test]
    fn revenue_follows_the_provider_connection() {
        let note = |sync: Option<bool>| {
            let k = kpis(
                &Totals::default(),
                &Totals::default(),
                None,
                "",
                true,
                true,
                None,
                date!(2026 - 10 - 12),
                sync,
            );
            k.into_iter().find(|k| k.label == "Revenue").unwrap().note
        };
        assert_eq!(note(None), "connect payments to see revenue");
        assert_eq!(note(Some(true)), "Syncing payments…");
        assert_eq!(note(Some(false)), "no payments in this range");
        let m = matching(&[], Some(true), "x.com", 30);
        assert!(m.connected && m.syncing);
        assert_eq!(m.title, "Syncing payments…");
        let m = matching(&[], Some(false), "x.com", 30);
        assert!(m.connected && !m.syncing);
        assert_eq!(m.label, "No payments yet");
    }

    #[test]
    fn previews_hide_amounts_when_asked() {
        let t = Totals {
            visitors: 1200,
            revenue_usd: 480.0,
            ..Default::default()
        };
        let (title, desc) = og("x.com", &t, "Last 30 days", false);
        assert_eq!(title, "x.com revenue dashboard");
        assert!(desc.starts_with("$480 in revenue from 1,200 visitors in the last 30 days."));
        let (_, desc) = og("x.com", &t, "Last 30 days", true);
        assert!(desc.starts_with("1,200 visitors in the last 30 days.") && !desc.contains('$'));
    }

    #[test]
    fn matching_counts_and_fixes() {
        let split = [ProviderSplit {
            provider: "stripe".into(),
            first_payments: 20,
            renewals: 30,
            no_visitor: 2,
            unseen: 1,
            ..Default::default()
        }];
        let m = matching(&split, Some(false), "x.com", 30);
        assert_eq!((m.bold.as_str(), m.label.as_str()), ("94%", " matched"));
        assert_eq!(m.fixes.len(), 2);
        assert_eq!(
            m.fixes[0].code,
            "client_reference_id: req.cookies.virling_vid"
        );
        assert!(m.fixes[1].code.is_empty());
        assert!(!matching(&[], None, "x.com", 30).connected);
    }

    #[test]
    fn unmatched_line_gives_share_and_reasons() {
        let split = [ProviderSplit {
            no_visitor: 2,
            unseen: 1,
            ..Default::default()
        }];
        let t = Totals {
            revenue_usd: 200.0,
            matched_revenue_usd: 120.0,
            ..Default::default()
        };
        assert_eq!(
            unmatched_line(&t, 50.0, &split, 30),
            "75% of revenue is matched to a visit. 2 payments had no visitor ID, 1 payment had no visit in the 30 days before paying."
        );
        assert_eq!(unmatched_line(&t, 0.0, &split, 30), "");
        assert_eq!(unmatched_line(&Totals::default(), 0.0, &[], 30), "");
    }
}
