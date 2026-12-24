//! KPI tiles, the headline and the insight rows of the weekly report.

use super::*;

/// Whole percent change, None when there is nothing to compare with.
fn change(cur: f64, prev: f64) -> Option<i64> {
    (prev > 0.0).then(|| ((cur - prev) / prev * 100.0).round() as i64)
}

pub(super) fn pct(n: f64, d: f64) -> String {
    if d > 0.0 {
        format!("{:.0}%", n / d * 100.0)
    } else {
        "0%".into()
    }
}

/// "$1,467" without cents, for chart labels.
pub(super) fn whole(v: f64) -> String {
    format!("${}", group(v.max(0.0).round() as u64))
}

fn kpi(
    label: &'static str,
    value: String,
    cur: Option<f64>,
    prev: Option<f64>,
    from: impl Fn(f64) -> String,
    falls: &'static str,
) -> Kpi {
    let (change, tone, note) = match (cur, prev) {
        (Some(c), Some(p)) => match change(c, p) {
            Some(x) => (
                if x == 0 {
                    "0%".into()
                } else {
                    format!("{x:+}%")
                },
                match x {
                    1.. => "up",
                    0 => "quiet",
                    _ => falls,
                },
                format!("from {}", from(p)),
            ),
            None => (String::new(), "", "none the week before".into()),
        },
        (None, _) => (String::new(), "", "no visitors this week".into()),
        (Some(_), None) => (String::new(), "", "none the week before".into()),
    };
    Kpi {
        label,
        value,
        change,
        tone,
        note,
    }
}

/// All revenue of the week over its visitors, the average the badges compare with.
pub(super) fn per_visitor(t: &Totals) -> Option<f64> {
    (t.visitors > 0).then_some(t.revenue_usd / t.visitors as f64)
}

pub(crate) fn kpis(cur: &Totals, prev: &Totals) -> Vec<Kpi> {
    let mut out = vec![
        kpi(
            "Revenue",
            money(cur.revenue_usd),
            Some(cur.revenue_usd),
            Some(prev.revenue_usd),
            money,
            "down",
        ),
        kpi(
            "New customers",
            group(cur.new_customers),
            Some(cur.new_customers as f64),
            Some(prev.new_customers as f64),
            |v| group(v as u64),
            "down",
        ),
        kpi(
            "Revenue per visitor",
            per_visitor(cur).map_or_else(|| "n/a".into(), usd),
            per_visitor(cur),
            per_visitor(prev),
            usd,
            "down",
        ),
        kpi(
            "Visitors",
            group(cur.visitors),
            Some(cur.visitors as f64),
            Some(prev.visitors as f64),
            |v| group(v as u64),
            "quiet",
        ),
    ];
    let rev = change(cur.revenue_usd, prev.revenue_usd).unwrap_or(0);
    let vis = change(cur.visitors as f64, prev.visitors as f64).unwrap_or(0);
    if vis < 0 && rev > 0 {
        out[3].note = "fewer visitors, more money".into();
    } else if vis > 0 && rev < 0 {
        out[3].note = "more visitors, less money".into();
    }
    out
}

/// The bold line under "The week in one line".
pub(crate) fn headline(cur: &Totals, prev: &Totals, channels: &[BreakdownRow]) -> String {
    if cur.revenue_usd <= 0.0 {
        return if cur.visitors > 0 {
            format!(
                "No payments came in this week, from {}.",
                plural(cur.visitors, "visitor")
            )
        } else {
            "No visits or payments this week.".into()
        };
    }
    let total = money(cur.revenue_usd);
    let mut line = match change(cur.revenue_usd, prev.revenue_usd) {
        Some(x) if x >= 1 => format!("Revenue rose {x}% to {total}."),
        Some(x) if x <= -1 => format!("Revenue fell {}% to {total}.", -x),
        Some(_) => format!("Revenue held steady at {total}."),
        None => format!("Revenue was {total} this week."),
    };
    let named = channels
        .iter()
        .filter(|r| !r.unattributed && r.key.is_some() && r.revenue_usd > 0.0);
    let ai = named.clone().find(|r| r.key.as_deref() == Some("AI"));
    let top = ai.or_else(|| named.max_by(|a, b| a.revenue_usd.total_cmp(&b.revenue_usd)));
    if let Some(c) = top.filter(|_| cur.visitors > 0) {
        let shares = format!(
            "{} of visitors and {} of the money",
            pct(c.visitors as f64, cur.visitors as f64),
            pct(c.revenue_usd, cur.revenue_usd)
        );
        let who = match c.key.as_deref().unwrap_or_default() {
            "AI" => "AI assistants sent",
            "Organic search" => "Search engines sent",
            "Social" => "Social posts sent",
            "Communities" => "Community threads sent",
            "Referral" => "Links on other sites sent",
            "Email" => "Emails sent",
            "Paid" => "Paid ads sent",
            _ => "Direct visits were",
        };
        line.push_str(&format!(" {who} {shares}."));
    }
    line
}

/// The sentence under the headline: the top revenue source against the next one.
pub(crate) fn subline(srcs: &[Src]) -> String {
    let mut paying = srcs.iter().filter(|s| s.revenue > 0.0 && s.folded == 0);
    let Some(top) = paying.next() else {
        return String::new();
    };
    let Some(next) = paying.next() else {
        return format!("{} was your top revenue source this week.", top.name());
    };
    let r = top.visitors as f64 / next.visitors.max(1) as f64;
    let visitors = if next.visitors == 0 || r >= 0.95 {
        ""
    } else if r < 0.34 {
        ", with under a third of the visitors"
    } else if r < 0.45 {
        ", with under half the visitors"
    } else if r <= 0.55 {
        ", with half as many visitors"
    } else {
        ", with fewer visitors"
    };
    format!(
        "{} was your top revenue source this week, ahead of {}{visitors}.",
        top.name(),
        next.name()
    )
}

fn ratio(pv: Option<f64>, avg: Option<f64>) -> Option<f64> {
    Some(pv? / avg.filter(|a| *a > 0.0)?)
}

/// The source paying best per visitor, at 1.15x the average or more.
pub(crate) fn working(srcs: &[Src], avg: Option<f64>) -> Option<Insight> {
    let s = srcs
        .iter()
        .filter(|s| s.folded == 0 && s.visitors >= SMALL && s.revenue > 0.0)
        .filter_map(|s| Some((s, ratio(s.per_visitor(), avg)?)))
        .filter(|(_, x)| *x >= 1.15)
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    let (icon, src) = s.0.icon(18);
    Some(Insight {
        kind: "Working",
        class: "good",
        icon,
        src,
        title: s.0.title(),
        mono: false,
        text: format!(
            "{} visitors brought {}. That's {} per visitor, {} your average.",
            group(s.0.visitors),
            money(s.0.revenue),
            usd(s.0.per_visitor().unwrap_or(0.0)),
            times(s.1)
        ),
    })
}

/// The source paying worst per visitor, at half the average or less; direct visits can't be acted on.
pub(crate) fn not_paying(srcs: &[Src], avg: Option<f64>) -> Option<Insight> {
    let s = srcs
        .iter()
        .filter(|s| s.folded == 0 && s.visitors >= SMALL && s.host.is_some())
        .filter_map(|s| Some((s, ratio(s.per_visitor(), avg)?)))
        .filter(|(_, x)| *x <= 0.5)
        .min_by(|a, b| a.1.total_cmp(&b.1).then(b.0.visitors.cmp(&a.0.visitors)))?;
    let (s, x) = (s.0, s.1);
    let (icon, src) = s.icon(18);
    Some(Insight {
        kind: "Not paying off",
        class: "bad",
        icon,
        src,
        title: s.title(),
        mono: false,
        text: if s.revenue > 0.0 {
            format!(
                "{} visitors brought {}. That's {} per visitor, {} your average.",
                group(s.visitors),
                money(s.revenue),
                usd(s.per_visitor().unwrap_or(0.0)),
                times(x)
            )
        } else {
            format!("{} visitors and no payment yet.", group(s.visitors))
        },
    })
}

/// The landing page paying best per visitor, at 1.15x the average or more.
pub(crate) fn best_page(
    pages: &[BreakdownRow],
    prev_pages: &[BreakdownRow],
    avg: Option<f64>,
) -> Option<Insight> {
    let (p, x) = pages
        .iter()
        .filter(|r| !r.unattributed && r.key.is_some() && r.visitors >= SMALL)
        .filter_map(|r| Some((r, ratio(r.revenue_per_visitor, avg)?)))
        .filter(|(_, x)| *x >= 1.15)
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    let pv = usd(p.revenue_per_visitor.unwrap_or(0.0));
    let new = !prev_pages
        .iter()
        .any(|r| r.key == p.key && !r.unattributed && r.visitors > 0);
    Some(Insight {
        kind: "Best page",
        class: "page",
        icon: String::new(),
        src: String::new(),
        title: p.label.clone(),
        mono: true,
        text: if new {
            format!("{pv} per visitor in its first week.")
        } else {
            format!("{pv} per visitor, {} your average.", times(x))
        },
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn row(
    icon: (String, String),
    name: String,
    sub: String,
    mono: bool,
    visitors: u64,
    revenue: f64,
    avg: Option<f64>,
    totals: (f64, f64),
) -> Row {
    let pv = (visitors > 0).then_some(revenue / visitors as f64);
    let x = ratio(pv, avg);
    let share = |n: f64, t: f64| if t > 0.0 { n.max(0.0) / t } else { 0.0 };
    Row {
        icon: icon.0,
        src: icon.1,
        name,
        sub,
        mono,
        visitors: group(visitors),
        revenue: money(revenue),
        per_visitor: pv.map_or_else(|| "n/a".into(), usd),
        ratio: x.map(|x| format!("{x:.1}x")).unwrap_or_default(),
        tone: x.map_or("", tone),
        small: visitors < SMALL,
        vw: share(visitors as f64, totals.0),
        rw: share(revenue, totals.1),
    }
}
