//! One visitor's timeline page.

use super::*;

pub enum StepView {
    Page {
        time: String,
        path: String,
        stay: String,
    },
    Goal {
        time: String,
        name: String,
    },
    Left {
        time: String,
        icon: String,
        domain: String,
    },
    Back {
        time: String,
    },
    Exit {
        time: String,
        page: String,
        icon: String,
        link: String,
    },
    Pay(PayStep),
}

pub struct PayStep {
    time: String,
    amount: String,
    renewal: bool,
    status: &'static str,
    status_class: &'static str,
    refunded: String,
    provider_icon: String,
    provider: &'static str,
    /// "Credited to Google by visitor ID", or "Not attributed".
    credit: String,
    href: String,
}

pub struct VisitView {
    n: usize,
    date: String,
    length: String,
    icon: String,
    source: String,
    channel: String,
    campaign: String,
    pages: String,
    after_paid: bool,
    /// Looks human, Unusual or Suspect, with why.
    verdict: &'static str,
    why: String,
    steps: Vec<StepView>,
}

pub enum EntryView {
    Visit(VisitView),
    Pay(PayStep),
}

#[derive(Template)]
#[template(path = "visitor.html")]
struct VisitorPage {
    shell: Shell,
    title: &'static str,
    back: String,
    name: String,
    avatar: String,
    paid: bool,
    revenue: String,
    payments: String,
    flag: String,
    country: String,
    device: String,
    os_icon: String,
    os: String,
    browser_icon: String,
    browser: String,
    visitor_id: String,
    summary: String,
    time_on_site: String,
    first_seen: String,
    last_seen: String,
    first_icon: String,
    first_source: String,
    first_channel: String,
    visits: String,
    pageviews: String,
    goals: String,
    exit: String,
    entries: Vec<EntryView>,
}

/// "45s", "3m 05s", "1h 12m"
pub(crate) fn stay(secs: i64) -> String {
    match secs.max(0) {
        s @ 0..60 => format!("{s}s"),
        s @ 60..3600 => format!("{}m {:02}s", s / 60, s % 60),
        s => format!("{}h {:02}m", s / 3600, s % 3600 / 60),
    }
}

/// A visit's length from its first to its last event; a dash when it has one event.
pub(super) fn length(len: Duration) -> String {
    if len <= Duration::ZERO {
        "–".into()
    } else if len < Duration::minutes(1) {
        "under a minute".into()
    } else {
        duration(len)
    }
}

fn clock(ts: OffsetDateTime, offset: UtcOffset) -> String {
    ts.to_offset(offset)
        .format(format_description!("[hour]:[minute]:[second]"))
        .unwrap_or_default()
}

fn pay_step(p: &PaymentRow, domain: &str, time: String) -> PayStep {
    let (status, status_class) = status(&p.status);
    PayStep {
        time,
        amount: amount(p),
        renewal: p.is_renewal,
        status,
        status_class,
        refunded: match p.amount_usd {
            Some(usd) if p.refunded > 0 && p.amount > 0 => {
                money(usd * p.refunded as f64 / p.amount as f64)
            }
            _ => String::new(),
        },
        provider_icon: icons::provider(&p.provider, 14),
        provider: provider_short(&p.provider),
        credit: match (&p.touch, &p.visitor_id) {
            (Some(t), Some(_)) => format!("Credited to {} by visitor ID", t.source),
            (Some(t), None) => format!("Credited to {} through the customer", t.source),
            (None, _) => "Not attributed".into(),
        },
        href: format!(
            "{}/{}/{}",
            sites::app_path(domain, "payments"),
            p.provider,
            enc(&p.provider_payment_id)
        ),
    }
}

fn timeline_view(t: &Timeline, domain: &str, offset: UtcOffset) -> Vec<EntryView> {
    let first_paid = t.payments.first().map(|p| p.ts);
    let mut n = 0;
    t.entries
        .iter()
        .map(|e| match e {
            Entry::Payment(p) => EntryView::Pay(pay_step(p, domain, local(p.ts, offset))),
            Entry::Visit(v) => {
                n += 1;
                let len = v.end - v.start;
                let (verdict, why) = v.verdict();
                EntryView::Visit(VisitView {
                    verdict,
                    why: why.join(", "),
                    n,
                    date: local(v.start, offset),
                    length: length(len),
                    icon: icons::source(&v.source, 16),
                    channel: if v.channel == v.source {
                        String::new()
                    } else {
                        v.channel.clone()
                    },
                    source: v.source.clone(),
                    campaign: v.campaign.clone().unwrap_or_default(),
                    pages: plural(v.pageviews, "page"),
                    after_paid: first_paid.is_some_and(|t| v.start > t),
                    steps: v
                        .steps
                        .iter()
                        .map(|s| match s {
                            Step::Page { ts, path, secs } => StepView::Page {
                                time: clock(*ts, offset),
                                path: path.clone(),
                                stay: secs.map(stay).unwrap_or_default(),
                            },
                            Step::Goal { ts, name } => StepView::Goal {
                                time: clock(*ts, offset),
                                name: name.clone(),
                            },
                            Step::Left { ts, domain } => StepView::Left {
                                time: clock(*ts, offset),
                                icon: icons::source(domain, 16),
                                domain: domain.clone(),
                            },
                            Step::Back { ts } => StepView::Back {
                                time: clock(*ts, offset),
                            },
                            Step::Exit { ts, page, link } => StepView::Exit {
                                time: clock(*ts, offset),
                                page: page.clone(),
                                icon: link
                                    .as_deref()
                                    .map(|l| icons::source(l.split('/').next().unwrap_or(l), 16))
                                    .unwrap_or_default(),
                                link: link.clone().unwrap_or_default(),
                            },
                            Step::Payment(p) => {
                                StepView::Pay(pay_step(p, domain, clock(p.ts, offset)))
                            }
                        })
                        .collect(),
                })
            }
        })
        .collect()
}

pub async fn timeline(
    State(state): State<AppState>,
    account: Account,
    Path((domain, visitor_id)): Path<(String, String)>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "visitors").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let store = state.events.clone();
    let id = ctx.site.id.clone();
    let vid = visitor_id.clone();
    let t = match blocking(move || store.timeline(&id, &vid)).await {
        Ok(Some(t)) => t,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(code) => return code.into_response(),
    };
    let visits: Vec<_> = t.visits().collect();
    let first = visits.first();
    let pageviews: u64 = visits.iter().map(|v| v.pageviews).sum();
    let goals = visits
        .iter()
        .flat_map(|v| &v.steps)
        .filter(|s| matches!(s, Step::Goal { .. }))
        .count() as u64;
    let last_exit = visits
        .iter()
        .rev()
        .flat_map(|v| v.steps.iter().rev())
        .filter_map(|s| match s {
            Step::Exit { page, link, .. } => Some(match link {
                Some(l) => format!("Clicked out to {l}"),
                None => format!("Left from {page}"),
            }),
            _ => None,
        })
        .next()
        .unwrap_or_default();
    let on_site = visits
        .iter()
        .fold(Duration::ZERO, |a, v| a + (v.end - v.start));
    let landing = first
        .and_then(|v| {
            v.steps.iter().find_map(|s| match s {
                Step::Page { path, .. } => Some(path.clone()),
                _ => None,
            })
        })
        .unwrap_or_default();
    let leaving = visits
        .iter()
        .rev()
        .flat_map(|v| v.steps.iter().rev())
        .find_map(|s| match s {
            Step::Exit { page, link, .. } => Some(match link {
                Some(l) => format!("clicked out to {l}"),
                None => format!("leaving from {page}"),
            }),
            _ => None,
        });
    let revenue: f64 = t.payments.iter().filter_map(|p| p.net_usd).sum();
    let last = visits.last().map(|v| v.end);
    let now = OffsetDateTime::now_utc();
    let first_source = first.map(|v| v.source.clone()).unwrap_or_default();
    let mut summary = format!("First came from {first_source}");
    if let Some(v) = first.filter(|v| v.channel != v.source) {
        summary += &format!(" ({})", v.channel);
    }
    if !landing.is_empty() {
        summary += &format!(", landed on {landing}");
    }
    if let (Some(l), Some(at)) = (leaving, last) {
        summary += &format!(". Last seen {l} {}", ago(at, now));
    }
    summary += &format!(". {}", plural(visits.len() as u64, "visit"));
    if on_site > Duration::ZERO {
        summary += &format!(", {} on site in total", stay(on_site.whole_seconds()));
    }
    summary += ".";
    let known = |s: &Option<String>| s.clone().filter(|s| s != "Unknown").unwrap_or_default();
    let (browser, os, device) = (known(&t.browser), known(&t.os), known(&t.device));
    let key = match t.payments.first() {
        Some(p) => payer_key(p),
        None => format!("v:{}", t.visitor_id),
    };
    let alias = match Names::load(&state.db, &ctx.site.id, vec![key.clone()]).await {
        Ok(n) => n.get(&key),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    render(VisitorPage {
        title: "Visitor",
        back: sites::app_path(&ctx.site.domain, "visitors"),
        name: alias.name,
        avatar: alias.avatar,
        paid: !t.payments.is_empty(),
        revenue: money(revenue),
        payments: plural(t.payments.len() as u64, "payment"),
        flag: t.country.as_deref().map(icons::flag).unwrap_or_default(),
        country: t.country.as_deref().map(icons::country).unwrap_or_default(),
        device,
        os_icon: if os.is_empty() {
            String::new()
        } else {
            icons::ua(&os)
        },
        os,
        browser_icon: if browser.is_empty() {
            String::new()
        } else {
            icons::ua(&browser)
        },
        browser,
        visitor_id: t.visitor_id.clone(),
        summary: if first.is_some() {
            summary
        } else {
            String::new()
        },
        time_on_site: if on_site > Duration::ZERO {
            stay(on_site.whole_seconds())
        } else {
            "–".into()
        },
        first_seen: first
            .map(|v| day(v.start.to_offset(ctx.offset).date()))
            .unwrap_or_default(),
        last_seen: last.map(|t| ago(t, now)).unwrap_or_default(),
        first_icon: first
            .map(|v| icons::source(&v.source, 16))
            .unwrap_or_default(),
        first_source,
        first_channel: first
            .filter(|v| v.channel != v.source)
            .map(|v| v.channel.clone())
            .unwrap_or_default(),
        visits: group(visits.len() as u64),
        pageviews: group(pageviews),
        goals: group(goals),
        exit: last_exit,
        entries: timeline_view(&t, &ctx.site.domain, ctx.offset),
        shell: ctx.shell,
    })
}
