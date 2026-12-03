//! Generated one-line summaries for the dashboard's insight card and its Worth knowing cards.

use super::{group, money, usd};
use crate::channel;
use crate::stats::{BreakdownRow, Totals};

/// Below this many visitors or matched payments the card stays hidden.
const MIN_VISITORS: u64 = 50;
const MIN_MATCHED: u64 = 3;
/// A source or page needs this many visitors before its per-visitor value is quoted.
const MIN_ROW_VISITORS: u64 = 10;

pub struct AiRow {
    pub(super) name: String,
    pub(super) host: String,
    pub(super) visitors: u64,
    pub(super) revenue_usd: f64,
}

impl AiRow {
    fn per_visitor(&self) -> f64 {
        if self.visitors > 0 {
            self.revenue_usd / self.visitors as f64
        } else {
            0.0
        }
    }
}

/// The AI channel's sources from a channel-source breakdown, most visitors first.
pub fn ai_rows(sources: &[BreakdownRow]) -> Vec<AiRow> {
    let mut out: Vec<AiRow> = sources
        .iter()
        .filter_map(|r| {
            let host = r.key.as_deref()?.strip_prefix("AI|")?;
            (!host.is_empty() && r.visitors > 0).then(|| AiRow {
                name: channel::source_name(host),
                host: host.to_string(),
                visitors: r.visitors,
                revenue_usd: r.revenue_usd,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        b.visitors
            .cmp(&a.visitors)
            .then(b.revenue_usd.total_cmp(&a.revenue_usd))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

fn pct(n: f64, d: f64) -> String {
    if d > 0.0 {
        format!("{:.0}%", n / d * 100.0)
    } else {
        "0%".into()
    }
}

pub(super) fn times(x: f64) -> String {
    if (1.95..2.05).contains(&x) {
        "twice".into()
    } else if (2.95..3.05).contains(&x) {
        "three times".into()
    } else {
        format!("{x:.1}x")
    }
}

/// The AI channel when it has enough visitors, else None.
fn ai_channel(channels: &[BreakdownRow]) -> Option<&BreakdownRow> {
    channels
        .iter()
        .find(|r| !r.unattributed && r.key.as_deref() == Some("AI"))
        .filter(|r| r.visitors >= MIN_ROW_VISITORS)
}

/// The channel with the most revenue.
fn top_channel(channels: &[BreakdownRow]) -> Option<&BreakdownRow> {
    channels
        .iter()
        .filter(|r| !r.unattributed && r.key.is_some() && r.revenue_usd > 0.0)
        .max_by(|a, b| a.revenue_usd.total_cmp(&b.revenue_usd))
}

/// The AI source worth clearly more than `avg` per visitor.
fn best_ai(ai: &[AiRow], avg: f64) -> Option<&AiRow> {
    ai.iter()
        .filter(|r| r.visitors >= MIN_ROW_VISITORS)
        .max_by(|a, b| a.per_visitor().total_cmp(&b.per_visitor()))
        .filter(|r| r.per_visitor() / avg >= 1.15)
}

/// The channel worth clearly more than `avg` per visitor, with its value.
fn best_channel(channels: &[BreakdownRow], avg: f64) -> Option<(&BreakdownRow, f64)> {
    channels
        .iter()
        .filter(|r| !r.unattributed && r.key.is_some() && r.visitors >= MIN_ROW_VISITORS)
        .filter_map(|r| Some((r, r.revenue_per_visitor?)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .filter(|(_, pv)| pv / avg >= 1.15)
}

/// A busy landing page that earns clearly less than `avg` per visitor, with its multiple of it.
fn cheapest_fix<'a>(
    t: &Totals,
    landing: &'a [BreakdownRow],
    avg: f64,
) -> Option<(&'a BreakdownRow, f64)> {
    let busy = (t.visitors / 20).max(MIN_ROW_VISITORS * 2);
    landing
        .iter()
        .filter(|r| !r.unattributed && r.key.is_some() && r.visitors >= busy)
        .filter_map(|r| Some((r, r.revenue_per_visitor? / avg)))
        .min_by(|a, b| a.1.total_cmp(&b.1).then(b.0.visitors.cmp(&a.0.visitors)))
        .filter(|(_, x)| *x <= 0.85)
}

fn page_name(r: &BreakdownRow) -> &str {
    if r.label == "/" {
        "Your home page (/)"
    } else {
        &r.label
    }
}

/// The insight card's lead sentence and its "cheapest fix" line against `avg` per visitor, or None when data is too thin.
pub fn summary(
    t: &Totals,
    avg: Option<f64>,
    channels: &[BreakdownRow],
    ai: &[AiRow],
    landing: &[BreakdownRow],
) -> Option<(String, String)> {
    let avg = avg.filter(|a| *a > 0.0)?;
    if t.visitors < MIN_VISITORS || t.matched_payments < MIN_MATCHED {
        return None;
    }
    let ai_channel = ai_channel(channels);
    let mut lead = match ai_channel {
        Some(a) => format!(
            "AI assistants bring {} of your visitors and {} of your revenue.",
            pct(a.visitors as f64, t.visitors as f64),
            pct(a.revenue_usd, t.revenue_usd)
        ),
        None => {
            let top = top_channel(channels)?;
            format!(
                "{} brings {} of your visitors and {} of your revenue.",
                top.label,
                pct(top.visitors as f64, t.visitors as f64),
                pct(top.revenue_usd, t.revenue_usd)
            )
        }
    };
    if let Some(b) = best_ai(ai, avg).filter(|_| ai_channel.is_some()) {
        lead.push_str(&format!(
            " A {} visitor is worth {}, {} your average.",
            b.name,
            usd(b.per_visitor()),
            times(b.per_visitor() / avg)
        ));
    } else if let Some((r, pv)) = best_channel(channels, avg) {
        lead.push_str(&format!(
            " {} visitors are worth {}, {} your average.",
            r.label,
            usd(pv),
            times(pv / avg)
        ));
    }
    let fix = cheapest_fix(t, landing, avg)
        .map(|(r, x)| {
            format!(
                "{} gets {} visitors but earns {x:.1}x average. That page is your cheapest fix.",
                page_name(r),
                group(r.visitors)
            )
        })
        .unwrap_or_default();
    Some((lead, fix))
}

/// One Worth knowing card: a short title, a sentence, and the filter that shows the visitors behind it.
#[derive(Debug, PartialEq)]
pub struct Card {
    /// The number the card is about, shown large: "41%", "4.7x", "$359".
    pub(super) key: String,
    /// "good" for good news, "warn" for something to fix.
    pub(super) tone: &'static str,
    pub(super) title: String,
    pub(super) text: String,
    pub(super) link: String,
    pub(super) filter: (&'static str, String),
}

/// Up to four plain-language cards against `avg` per visitor; empty when data is too thin.
pub fn cards(
    t: &Totals,
    avg: Option<f64>,
    channels: &[BreakdownRow],
    ai: &[AiRow],
    landing: &[BreakdownRow],
) -> Vec<Card> {
    let mut out = Vec::new();
    let Some(avg) = avg.filter(|a| *a > 0.0) else {
        return out;
    };
    if t.visitors < MIN_VISITORS || t.matched_payments < MIN_MATCHED {
        return out;
    }
    let ai_channel = ai_channel(channels);
    if let Some(c) = ai_channel.or_else(|| top_channel(channels)) {
        let ai = ai_channel.is_some();
        out.push(Card {
            key: pct(c.revenue_usd, t.revenue_usd),
            tone: "good",
            title: format!(
                "{} brings {} of revenue",
                if ai { "AI" } else { c.label.as_str() },
                pct(c.revenue_usd, t.revenue_usd)
            ),
            text: format!(
                "{} {} of your visitors and {} of your revenue.",
                if ai {
                    "AI assistants bring"
                } else {
                    "It brings"
                },
                pct(c.visitors as f64, t.visitors as f64),
                pct(c.revenue_usd, t.revenue_usd)
            ),
            link: format!("See visitors from {}", c.label),
            filter: ("channel", c.key.clone().unwrap_or_default()),
        });
    }
    if let Some(b) = best_ai(ai, avg).filter(|_| ai_channel.is_some()) {
        out.push(Card {
            key: times(b.per_visitor() / avg),
            tone: "good",
            title: format!(
                "{} visitors are worth {}",
                b.name,
                times(b.per_visitor() / avg)
            ),
            text: format!(
                "A {} visitor brings {}, against your average of {}.",
                b.name,
                usd(b.per_visitor()),
                usd(avg)
            ),
            link: format!("See visitors from {}", b.name),
            filter: ("source", b.host.clone()),
        });
    } else if let Some((r, pv)) = best_channel(channels, avg) {
        out.push(Card {
            key: times(pv / avg),
            tone: "good",
            title: format!("{} visitors are worth {}", r.label, times(pv / avg)),
            text: format!(
                "A visitor from {} brings {}, against your average of {}.",
                r.label,
                usd(pv),
                usd(avg)
            ),
            link: format!("See visitors from {}", r.label),
            filter: ("channel", r.key.clone().unwrap_or_default()),
        });
    }
    let fix = cheapest_fix(t, landing, avg);
    if let Some((r, x)) = fix {
        out.push(Card {
            key: format!("{x:.1}x"),
            tone: "warn",
            title: format!("{} is your cheapest fix", page_name(r)),
            text: format!(
                "It gets {} visitors but earns {x:.1}x the average per visitor.",
                group(r.visitors)
            ),
            link: "See its visitors".into(),
            filter: ("page", r.key.clone().unwrap_or_default()),
        });
    }
    let top = landing
        .iter()
        .filter(|r| !r.unattributed && r.key.is_some() && r.revenue_usd > 0.0)
        .max_by(|a, b| a.revenue_usd.total_cmp(&b.revenue_usd))
        .filter(|r| fix.is_none_or(|(f, _)| f.key != r.key));
    if let Some(r) = top {
        out.push(Card {
            key: money(r.revenue_usd),
            tone: "good",
            title: format!("{} earns the most", page_name(r)),
            text: format!(
                "Visits that start there brought {}, {} of your revenue.",
                money(r.revenue_usd),
                pct(r.revenue_usd, t.revenue_usd)
            ),
            link: "See its visitors".into(),
            filter: ("page", r.key.clone().unwrap_or_default()),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str, visitors: u64, revenue_usd: f64) -> BreakdownRow {
        BreakdownRow {
            key: Some(key.into()),
            label: key.into(),
            unattributed: false,
            visitors,
            payments: 1,
            customers: 1,
            refunded: 0,
            revenue_usd,
            revenue_per_visitor: Some(revenue_usd / visitors as f64),
            avg_visit_secs: None,
        }
    }

    fn totals(visitors: u64, revenue: f64) -> Totals {
        Totals {
            visitors,
            revenue_usd: revenue,
            matched_payments: 10,
            revenue_per_visitor: Some(revenue / visitors as f64),
            ..Totals::default()
        }
    }

    #[test]
    fn ai_sentences_compare_shares_and_value() {
        let sources = [
            row("AI|chatgpt.com", 544, 1174.0),
            row("AI|claude.ai", 148, 447.0),
            row("AI|perplexity.ai", 164, 357.0),
            row("Organic search|google.com", 900, 1200.0),
        ];
        let ai = ai_rows(&sources);
        let names: Vec<_> = ai.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["ChatGPT", "Perplexity", "Claude"]);
        let t = totals(3167, 6121.0);
        let channels = [row("AI", 844, 1978.0), row("Organic search", 1228, 1717.0)];
        let landing = [row("/pricing", 619, 1200.0), row("/compare", 479, 570.0)];
        let home = [row("/pricing", 619, 1200.0), row("/", 479, 570.0)];
        let (_, fix) = summary(&t, t.revenue_per_visitor, &channels, &ai, &home).unwrap();
        assert!(
            fix.starts_with("Your home page (/) gets 479 visitors"),
            "{fix}"
        );
        let (lead, fix) = summary(&t, t.revenue_per_visitor, &channels, &ai, &landing).unwrap();
        assert_eq!(
            lead,
            "AI assistants bring 27% of your visitors and 32% of your revenue. A Claude visitor is worth $3.02, 1.6x your average."
        );
        assert_eq!(
            fix,
            "/compare gets 479 visitors but earns 0.6x average. That page is your cheapest fix."
        );
    }

    #[test]
    fn cards_link_to_the_visitors_behind_them() {
        let sources = [
            row("AI|chatgpt.com", 544, 1174.0),
            row("AI|claude.ai", 148, 447.0),
        ];
        let ai = ai_rows(&sources);
        let t = totals(3167, 6121.0);
        let channels = [row("AI", 844, 1978.0), row("Organic search", 1228, 1717.0)];
        let landing = [row("/pricing", 619, 1200.0), row("/compare", 479, 570.0)];
        let c = cards(&t, t.revenue_per_visitor, &channels, &ai, &landing);
        let titles: Vec<_> = c.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "AI brings 32% of revenue",
                "Claude visitors are worth 1.6x",
                "/compare is your cheapest fix",
                "/pricing earns the most"
            ]
        );
        assert_eq!(c[0].filter, ("channel", "AI".to_string()));
        assert_eq!(c[1].filter, ("source", "claude.ai".to_string()));
        assert_eq!(c[2].filter, ("page", "/compare".to_string()));
        assert!(cards(&totals(20, 100.0), Some(5.0), &channels, &ai, &landing).is_empty());
    }

    #[test]
    fn thin_data_hides_the_summary() {
        let channels = [row("Direct", 20, 100.0)];
        assert!(summary(&totals(20, 100.0), Some(5.0), &channels, &[], &[]).is_none());
    }
}
