//! The dashboard page: range, filters, matching, and the five views.

use std::collections::HashMap;

use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use time::{Date, Duration, OffsetDateTime};

use super::daterange::{Picked, RangeMenu, span};
use super::{
    Ctx, Opt, Shell, answers, blocking, cards, count_delta, customers, day, delta, encode,
    goal_card, goals, group, insight, link, load, money, plural, provider_name, source_of, usd,
    views, visit_time,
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

mod charts;
mod data;
mod filters;
mod header;
mod kpis;
mod matching;
mod overview;
mod share;
mod side;
#[cfg(test)]
mod tests;

pub(super) use filters::filter_of;
pub use share::public;

use data::{Data, Load};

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
    left: chart::Fixed,
    width: chart::Fixed,
    x: chart::Fixed,
    bottom: chart::Fixed,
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

/// What every part of the page reads: the site, the range, the filters and the links between them.
#[derive(Clone, Copy)]
struct Here<'a> {
    state: &'a AppState,
    site: &'a Site,
    offset: time::UtcOffset,
    today: Date,
    first_day: Option<Date>,
    q: &'a DashboardQuery,
    picked: &'a Picked,
    p: &'a Period,
    rkey: &'static str,
    from: Date,
    to: Date,
    compare: bool,
    vs_dates: Option<(Date, Date)>,
    view: &'static str,
    /// Some(hide revenue) on the public page.
    public: Option<bool>,
    hide: bool,
    window_days: i64,
    dismissed: bool,
    providers: &'a [String],
    syncing: bool,
    now: OffsetDateTime,
    filters: &'a [(&'static str, String)],
    filter_label: &'a str,
    picks: &'a [cards::Pick],
    raw: &'a [(&'static str, String)],
    base: &'a str,
    params: &'a [(&'a str, &'a str)],
}

impl Here<'_> {
    fn href(&self, set: &[(&str, &str)]) -> String {
        link(self.base, self.params, set)
    }

    fn filter_href(&self, set: &[(&'static str, String)]) -> String {
        if self.public.is_some() {
            return String::new();
        }
        let set: Vec<(&str, String)> = set.iter().map(|(k, v)| (*k, encode(v))).collect();
        let set: Vec<(&str, &str)> = set.iter().map(|(k, v)| (*k, v.as_str())).collect();
        link(self.base, self.params, &set)
    }

    fn site_url(&self, page: &str) -> String {
        sites::app_path(&self.site.domain, page)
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
    let notes = (view.is_empty() && public.is_none()).then(|| data::notes(&state, &ctx, from, to));
    let early = view
        .is_empty()
        .then(|| data::early(&state, &ctx, &p, (from, to), public, &filters, window_days));
    let (loaded, data) = blocking(move || {
        data::load(Load {
            store,
            id,
            pq,
            wanted,
            vs,
            hour_vs,
            view,
            rest,
            tz,
            now,
            online,
            window_days,
            public,
        })
    })
    .await?;
    let filter_label = filters
        .iter()
        .map(|(k, v)| filters::chip_view(k, v).1)
        .collect::<Vec<_>>()
        .join(", ");
    let h = Here {
        state: &state,
        site: &ctx.site,
        offset: ctx.offset,
        today,
        first_day: ctx.first_day,
        q: &q,
        picked: &picked,
        p: &p,
        rkey,
        from,
        to,
        compare,
        vs_dates,
        view,
        public,
        hide: public == Some(true),
        window_days,
        dismissed,
        providers: &providers,
        syncing,
        now,
        filters: &filters,
        filter_label: &filter_label,
        picks: &picks,
        raw: &raw,
        base: &base,
        params: &params,
    };
    let href = |set: &[(&str, &str)]| h.href(set);
    let cur = &loaded.overview.current;
    let mut page = header::page(&h, &loaded, &saved_segments, ctx.shell);
    match data {
        Data::Overview(board) => {
            overview::fill(&h, &mut page, &loaded, board, notes, early).await?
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
    if let Some((r, mrr)) = &loaded.ret {
        page.retention = Some(views::retention_view(r, mrr.as_ref(), &q.rest, &href));
    }
    if public.is_none() {
        return Ok(render(page));
    }
    Ok(share::public_page(&h, page, &loaded))
}
