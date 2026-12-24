//! The AI card.

use super::*;

/// The AI card: share of visitors against share of revenue, and one row per AI company.
pub struct AiCard {
    pub(crate) visitors_share: f64,
    pub(crate) revenue_share: f64,
    pub(crate) rows: Vec<AiRow>,
    /// "AI revenue +40% vs previous period", empty without a trend.
    pub(crate) trend: String,
    /// SVG path of AI's share of revenue per point, in a 100 by 24 box; empty without revenue.
    pub(crate) spark: String,
    /// Greyed logos for the empty state.
    pub(crate) logos: Vec<String>,
    pub(crate) docs: &'static str,
    /// Some AI crawler read a page in the range.
    pub(crate) crawled: bool,
    /// The Answers tab, signed in only.
    pub(crate) answers: Option<crate::dashboard::answers::AnswersTab>,
    /// The Funnel tab: one row per AI company, filled once the Answers tab is known.
    pub(crate) cash: Vec<CashRow>,
    pub(crate) tabs: Vec<AiTab>,
}

/// One tab of the AI card; `panel` is the id of the panel it shows.
pub struct AiTab {
    pub(crate) label: &'static str,
    pub(crate) href: String,
    pub(crate) panel: &'static str,
    pub(crate) on: bool,
}

/// Fills the AI card's tabs and its Funnel rows; `pick` is the `ai` query value.
pub fn ai_tabs(ai: &mut AiCard, pick: Option<&str>, href: impl Fn(&str) -> String) {
    ai.cash = ai_cash(ai);
    let all = [
        ("Answers", "answers", "ai-answers"),
        ("Crawls", "", "ai-crawls"),
        ("Funnel", "funnel", "ai-funnel"),
    ];
    let shown: Vec<_> = all
        .into_iter()
        .filter(|t| t.1 != "answers" || ai.answers.is_some())
        .collect();
    let on = shown.iter().position(|t| Some(t.1) == pick).unwrap_or(0);
    ai.tabs = shown
        .into_iter()
        .enumerate()
        .map(|(i, (label, key, panel))| AiTab {
            label,
            href: format!("{}#ai", href(key)),
            panel,
            on: i == on,
        })
        .collect();
}

/// One AI company: visitors and revenue from its assistants, pages its crawlers read.
pub struct AiRow {
    pub(crate) bar: BarRow,
    /// Name of the company's logo, for rendering it again elsewhere.
    pub(crate) logo: String,
    pub(crate) pages: String,
    /// "GPTBot, ChatGPT-User", empty without a crawler.
    pub(crate) bots: String,
    /// Each crawler's kind, hits, pages, most read page and last visit.
    pub(crate) pages_title: String,
}

/// The company behind an assistant source and the name its logo goes by.
pub(crate) fn ai_company(source: &str) -> (String, String) {
    let s = source.to_ascii_lowercase();
    let known: [(&[&str], &str, &str); 6] = [
        (&["openai", "chatgpt"], "OpenAI", "openai"),
        (&["claude", "anthropic"], "Anthropic", "anthropic"),
        (&["perplexity"], "Perplexity", "perplexity"),
        (&["gemini", "google"], "Google", "google"),
        (&["copilot", "microsoft"], "Microsoft", "copilot"),
        (&["deepseek"], "DeepSeek", "deepseek"),
    ];
    known
        .iter()
        .find(|(keys, _, _)| keys.iter().any(|k| s.contains(k)))
        .map(|(_, c, l)| (c.to_string(), l.to_string()))
        .unwrap_or_else(|| (source_name(source), source.to_string()))
}

/// One AI company on the AI to cash card.
pub struct CashRow {
    pub(crate) icon: String,
    pub(crate) name: String,
    pub(crate) pages: String,
    /// "7 of 20" answers that name the site, or a dash.
    pub(crate) named: String,
    pub(crate) visitors: String,
    pub(crate) revenue: String,
    /// Revenue against the top row, in percent.
    pub(crate) share: f64,
}

/// Per AI company: pages its crawlers read, answers naming the site, visitors it sent and revenue.
pub fn ai_cash(ai: &AiCard) -> Vec<CashRow> {
    let answers = ai.answers.as_ref().map_or(&[][..], |a| &a.rows);
    let mut rows: Vec<CashRow> = ai
        .rows
        .iter()
        .map(|r| CashRow {
            icon: icons::source(&r.logo, 16),
            name: r.bar.name.clone(),
            pages: r.pages.clone(),
            named: answers
                .iter()
                .find(|a| a.company == r.bar.name)
                .map_or_else(|| "\u{2013}".into(), |a| a.mentioned.clone()),
            visitors: r.bar.visitors.clone(),
            revenue: r.bar.revenue.clone(),
            share: r.bar.share,
        })
        .collect();
    for a in answers {
        if a.mentioned != "\u{2013}" && !rows.iter().any(|r| r.name == a.company) {
            rows.push(CashRow {
                icon: icons::source(&ai_company(a.company).1, 16),
                name: a.company.into(),
                pages: "0".into(),
                named: a.mentioned.clone(),
                visitors: a.visitors.clone(),
                revenue: a.revenue.clone(),
                share: 0.0,
            });
        }
    }
    rows.truncate(ASSISTANTS);
    let top = rows.iter().map(|r| r.share).fold(0.0, f64::max);
    if top > 0.0 {
        for r in &mut rows {
            r.share = r.share / top * 100.0;
        }
    }
    rows
}

fn ai_revenue(days: &[DayPoint]) -> f64 {
    days.iter()
        .flat_map(|d| &d.by_channel)
        .filter(|(c, _)| c.as_deref() == Some("AI"))
        .map(|(_, v)| v)
        .sum()
}

/// A company's assistant hosts and crawlers, summed.
struct Company {
    name: String,
    logo: String,
    row: BreakdownRow,
    hosts: Vec<(String, u64)>,
    bots: Vec<&'static str>,
    pages: u64,
    detail: Vec<String>,
}

/// Builds the AI card from channel-source rows, crawler hits and the daily series.
#[allow(clippy::too_many_arguments)]
pub fn ai_card(
    sources: &[BreakdownRow],
    channels: &[BreakdownRow],
    bots: &[BotHits],
    base: &Base,
    days: &[DayPoint],
    prev: Option<&[DayPoint]>,
    filter_href: &FilterHref,
    now: OffsetDateTime,
) -> AiCard {
    let mut companies: Vec<Company> = Vec::new();
    let mut entry = |name: String, logo: String| -> usize {
        if let Some(i) = companies.iter().position(|c| c.name == name) {
            return i;
        }
        companies.push(Company {
            row: BreakdownRow {
                key: None,
                label: name.clone(),
                unattributed: false,
                visitors: 0,
                payments: 0,
                customers: 0,
                refunded: 0,
                revenue_usd: 0.0,
                revenue_per_visitor: None,
                avg_visit_secs: None,
            },
            name,
            logo,
            hosts: Vec::new(),
            bots: Vec::new(),
            pages: 0,
            detail: Vec::new(),
        });
        companies.len() - 1
    };
    let mut placed = Vec::new();
    for r in sources
        .iter()
        .filter(|r| !r.unattributed && (r.visitors > 0 || r.revenue_usd > 0.0))
    {
        if let Some(host) = r.key.as_deref().and_then(|k| k.strip_prefix("AI|"))
            && !host.is_empty()
        {
            let (name, logo) = ai_company(host);
            placed.push((entry(name, logo), r, host));
        }
    }
    let mut found = Vec::new();
    for b in bots {
        if let Some(c) = by_name(&b.bot) {
            let i = entry(c.company.into(), c.logo.into());
            let seen = OffsetDateTime::from_unix_timestamp(b.last_seen)
                .map(|t| crate::dashboard::ago(t, now))
                .unwrap_or_default();
            let detail = format!(
                "{} ({}): {} on {}, most read {}, last {seen}",
                c.name,
                c.kind.label(),
                crate::dashboard::plural(b.hits.max(0) as u64, "hit"),
                crate::dashboard::plural(b.pages.max(0) as u64, "page"),
                b.top_page
            );
            found.push((i, c.name, b.hits.max(0) as u64, detail));
        }
    }
    for (i, r, host) in placed {
        let c = &mut companies[i];
        c.row.visitors += r.visitors;
        c.row.payments += r.payments;
        c.row.customers += r.customers;
        c.row.revenue_usd += r.revenue_usd;
        c.hosts.push((host.to_string(), r.visitors));
    }
    for (i, name, hits, detail) in found {
        companies[i].pages += hits;
        companies[i].bots.push(name);
        companies[i].detail.push(detail);
    }
    companies.sort_by(|a, b| {
        (b.row.visitors, b.row.revenue_usd, b.pages)
            .partial_cmp(&(a.row.visitors, a.row.revenue_usd, a.pages))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let items: Vec<(Item, u64, String, String, String)> = companies
        .into_iter()
        .take(ASSISTANTS)
        .map(|c| {
            let top = c.hosts.iter().max_by_key(|h| h.1).map(|h| h.0.clone());
            let sub = if c.hosts.is_empty() {
                c.bots.join(", ")
            } else {
                let hosts: Vec<&str> = c.hosts.iter().map(|h| h.0.as_str()).collect();
                hosts.join(", ")
            };
            let item = Item {
                icon: icons::source(&c.logo, 16),
                name: c.name,
                sub,
                mono: false,
                filter: top.map(|h| vec![("source", h)]).unwrap_or_default(),
                row: c.row,
            };
            (
                item,
                c.pages,
                c.detail.join("; "),
                c.bots.join(", "),
                c.logo,
            )
        })
        .collect();
    // The AI channel row counts each visitor once, even one who came from two assistants.
    let (v, r) = channels
        .iter()
        .find(|c| c.key.as_deref() == Some("AI"))
        .map_or((0, 0.0), |c| (c.visitors, c.revenue_usd));
    let share = |n: f64, t: f64| if t > 0.0 { n / t * 100.0 } else { 0.0 };
    let rows: Vec<AiRow> = items
        .iter()
        .map(|(i, pages, title, bots, logo)| {
            let href = if i.filter.is_empty() {
                String::new()
            } else {
                filter_href(&i.filter)
            };
            AiRow {
                bar: bar(i, base, false, href, String::new()),
                pages: group(*pages),
                bots: bots.clone(),
                logo: logo.clone(),
                pages_title: title.clone(),
            }
        })
        .collect();
    let now = ai_revenue(days);
    let trend = match prev.map(ai_revenue) {
        Some(p) if p > 0.0 && now > 0.0 && ((now - p) / p).abs() >= 0.1 => {
            format!(
                "AI revenue {:+.0}% vs previous period",
                (now - p) / p * 100.0
            )
        }
        _ => String::new(),
    };
    let points: Vec<f64> = days
        .iter()
        .map(|d| {
            let ai: f64 = d
                .by_channel
                .iter()
                .filter(|(c, _)| c.as_deref() == Some("AI"))
                .map(|(_, v)| v)
                .sum();
            share(ai, d.revenue_usd) / 100.0
        })
        .collect();
    let spark = if now > 0.0 && points.len() > 1 {
        let n = (points.len() - 1) as f64;
        points
            .iter()
            .enumerate()
            .map(|(i, s)| {
                format!(
                    "{}{:.1},{:.1}",
                    if i == 0 { "M" } else { "L" },
                    i as f64 / n * 100.0,
                    22.0 - s * 20.0
                )
            })
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        String::new()
    };
    AiCard {
        visitors_share: share(v as f64, base.visitors as f64),
        revenue_share: share(r, base.revenue),
        rows,
        trend,
        spark,
        logos: ["openai", "anthropic", "perplexity", "google", "copilot"]
            .iter()
            .map(|l| icons::source(l, 18))
            .collect(),
        docs: "https://docs.virling.com/track/ai-crawlers",
        crawled: !bots.is_empty(),
        answers: None,
        cash: Vec::new(),
        tabs: Vec::new(),
    }
}
