//! The read-only dashboard anyone can open at /share/{domain}.

use askama::Template;
use axum::http::header;

use super::data::Loaded;
use super::kpis::kpi;
use super::*;

/// The public page, built from the dashboard page.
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
    matching: Matching,
    show_match: bool,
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

/// The public page from a filled dashboard page: amounts hidden when asked, and no filter hints.
pub(super) fn public_page(h: &Here<'_>, mut page: DashboardPage, loaded: &Loaded) -> Response {
    let &Here {
        state,
        site,
        hide,
        base,
        ..
    } = h;
    let (cur, overview) = (&loaded.overview.current, &loaded.overview);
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
    let (og_title, og_desc) = og(&site.domain, cur, &page.range.label, hide);
    let mut res = render(PublicPage {
        domain: site.domain.clone(),
        icon: page.shell.icon,
        og_image: format!("{}/assets/art/og-share.jpg", state.config.base_url),
        url,
        og_title,
        og_desc,
        live: page.shell.live,
        matching: page.matching,
        show_match: false,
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
    res
}

/// Title and description for link previews; amounts only when the owner shows them.
pub(super) fn og(domain: &str, cur: &Totals, range: &str, hide: bool) -> (String, String) {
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
