//! The Overview's trend and revenue charts, and the sparklines on the KPI tiles.

use super::data::{Board, Notes};
use super::kpis::pre;
use super::overview::Facts;
use super::*;

/// Fills the trend panels, revenue charts and KPI sparklines; true when the previous period is drawn.
pub(super) async fn charts(
    h: &Here<'_>,
    page: &mut DashboardPage,
    board: &Board,
    facts: &Facts,
    notes: Option<Notes>,
) -> Result<bool, StatusCode> {
    let &Here {
        q,
        p,
        today,
        to,
        compare,
        vs_dates,
        public,
        hide,
        filters,
        filter_label,
        ..
    } = h;
    let &Facts { since, young, when } = facts;
    let (report, hours) = (&board.report, &board.hours);
    let href = |set: &[(&str, &str)]| h.href(set);
    let filter_href = |set: &[(&'static str, String)]| h.filter_href(set);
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
    let hatch = pre(p, since, &report.days);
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
    let only = (!filters.is_empty()).then_some(filter_label);
    let hov = chart::hovers(&s, against, day_link);
    let trends: Vec<String> = metrics
        .iter()
        .map(|&m| chart::trend(&s, against, m, hatched, partial, hide, &hov))
        .collect();
    let revenues: Vec<String> = kinds
        .iter()
        .map(|&(_, _, kind)| chart::revenue(&s, against, kind, hatched, only, hide, &hov))
        .collect();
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
            format!("No revenue {when}. The bars are visitors per {unit}, on the right axis.")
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
                Kind::Channel if !filters.is_empty() => {
                    format!("Showing {filter_label} only. Remove the filter to see every channel.")
                }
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
                            left: chart::Fixed(left),
                            width: chart::Fixed(width),
                            x: chart::Fixed((x - left) / width * 100.0),
                            bottom: chart::Fixed((24.0 - y) / 24.0 * 100.0),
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
    Ok(show_prev)
}
