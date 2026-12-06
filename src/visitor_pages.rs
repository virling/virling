use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use time::macros::format_description;
use time::{Duration, OffsetDateTime, UtcOffset};

use crate::alias::Names;
use crate::app::AppState;
use crate::auth::Account;
use crate::channel::{source_domain, source_name};
use crate::dashboard::{
    Opt, PER_PAGE, RangeArgs, RangeMenu, Shell, ago, amount, blocking, day, duration, group, href,
    link, load, load_ranged, local, money, payer_key, plural, provider_short, status,
};
use crate::icons;
use crate::onboarding::render;
use crate::sites;
use crate::stats::{Activity, PaymentRow, Who};
use crate::visitors::{Entry, Step, Timeline, VisitorFilter, VisitorRow};

mod list;
mod timeline;
pub use list::*;
pub use timeline::*;

/// Percent-encodes a query value or path segment.
fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

pub fn visitor_href(domain: &str, visitor_id: &str) -> String {
    format!(
        "{}/{}",
        sites::app_path(domain, "visitors"),
        enc(visitor_id)
    )
}

#[derive(Deserialize, Default)]
pub struct VisitorsQuery {
    range: Option<String>,
    from: Option<String>,
    to: Option<String>,
    compare: Option<String>,
    channel: Option<String>,
    source: Option<String>,
    goal: Option<String>,
    exit: Option<String>,
    paid: Option<String>,
    q: Option<String>,
    sort: Option<String>,
    page: Option<u32>,
}

/// An option in a filter dropdown, with an optional logo.
pub struct MenuOpt {
    label: String,
    icon: String,
    href: String,
    on: bool,
    count: String,
}

pub struct VisitorView {
    href: String,
    name: String,
    avatar: String,
    paid: bool,
    /// Flag, browser and OS logos, each with its name for the tooltip.
    flag: String,
    place: String,
    browser_icon: String,
    browser: String,
    os_icon: String,
    os: String,
    /// "/pricing", or "/blog/x → /pricing" when the visit ended elsewhere.
    pages: String,
    /// "Started checkout" or "Viewed pricing" for visitors who haven't paid.
    intent: &'static str,
    icon: String,
    source: String,
    channel: String,
    visits: String,
    pageviews: String,
    last_seen: String,
    last_full: String,
    exit_link: String,
    goals: Vec<String>,
    more_goals: usize,
    revenue: String,
}

/// A sortable column header.
pub struct SortHead {
    label: &'static str,
    href: String,
    on: bool,
}

#[derive(Template)]
#[template(path = "visitors.html")]
struct VisitorsPage {
    shell: Shell,
    title: &'static str,
    range: RangeMenu,
    source_label: String,
    all_sources: MenuOpt,
    sources: Vec<MenuOpt>,
    channels: Vec<MenuOpt>,
    goal_label: String,
    goals: Vec<MenuOpt>,
    exits: Vec<Opt>,
    paid: Vec<Opt>,
    filters_on: usize,
    search: String,
    /// Range and filter params kept by the search form.
    keep: Vec<(String, String)>,
    heads: Vec<SortHead>,
    /// Columns with no data in this view are left out.
    events: bool,
    revenue: bool,
    cols: String,
    rows: Vec<VisitorView>,
    /// Rows refresh live only on the first page in the default order.
    live_rows: bool,
    filtered: bool,
    clear_href: String,
    showing: String,
    prev: String,
    next: String,
}

fn visitor_view(
    v: &VisitorRow,
    a: &Activity,
    names: &Names,
    domain: &str,
    offset: UtcOffset,
    now: OffsetDateTime,
) -> VisitorView {
    let alias = names.get(&v.who);
    let known = |s: &Option<String>| s.clone().filter(|s| s != "Unknown").unwrap_or_default();
    let (browser, os) = (known(&a.browser), known(&a.os));
    let landing = v.landing_page.clone().unwrap_or_default();
    let exit = v.exit_page.clone().unwrap_or_default();
    VisitorView {
        href: visitor_href(domain, &v.visitor_id),
        name: alias.name,
        avatar: alias.avatar,
        paid: v.payments > 0,
        flag: a.country.as_deref().map(icons::flag).unwrap_or_default(),
        place: a.country.as_deref().map(icons::country).unwrap_or_default(),
        browser_icon: if browser.is_empty() {
            String::new()
        } else {
            icons::ua(&browser)
        },
        os_icon: if os.is_empty() {
            String::new()
        } else {
            icons::ua(&os)
        },
        browser,
        os,
        pages: if exit.is_empty() || exit == landing {
            landing
        } else {
            format!("{landing} → {exit}")
        },
        intent: match (v.payments > 0, v.checkout, v.pricing) {
            (false, true, _) => "Started checkout",
            (false, false, true) => "Viewed pricing",
            _ => "",
        },
        icon: icons::source(&v.source, 16),
        channel: if v.channel == v.source {
            String::new()
        } else {
            v.channel.clone()
        },
        source: v.source.clone(),
        visits: group(v.visits),
        pageviews: group(v.pageviews),
        last_seen: ago(v.last_seen, now),
        last_full: local(v.last_seen, offset),
        exit_link: v.exit_link.clone().unwrap_or_default(),
        goals: v.goals.iter().take(2).cloned().collect(),
        more_goals: v.goals.len().saturating_sub(2),
        revenue: if v.payments > 0 {
            money(v.revenue_usd)
        } else {
            String::new()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_read_naturally() {
        assert_eq!(stay(45), "45s");
        assert_eq!(stay(125), "2m 05s");
        assert_eq!(stay(3720), "1h 02m");
    }

    #[test]
    fn visit_length_is_a_dash_when_unknown() {
        assert_eq!(length(Duration::ZERO), "–");
        assert_eq!(length(Duration::seconds(30)), "under a minute");
        assert_eq!(length(Duration::minutes(5)), "5 minutes");
    }

    #[test]
    fn hrefs_encode_ids() {
        assert_eq!(
            visitor_href("example.com", "a b/c"),
            "/app/example.com/visitors/a%20b%2Fc"
        );
    }
}
