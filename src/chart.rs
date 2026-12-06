//! Server-side SVG charts. The plot is a stretched 1000x1000 SVG; labels, markers and tooltips are HTML on top.
use std::fmt::Write;

use time::Date;
use time::macros::format_description;

use crate::dashboard::{group, money};
use crate::stats::DayPoint;

const BLUE: &str = "var(--visitors)";
const ORANGE: &str = "var(--revenue)";
const NS: &str = r#" vector-effect="non-scaling-stroke""#;

/// "$1,200" on whole-dollar steps, else "$0.50".
fn tick(t: f64, step: f64) -> String {
    if step >= 1.0 {
        format!("${}", group(t.round() as u64))
    } else {
        format!("${t:.2}")
    }
}

/// Points to plot: days, or weeks when the range is longer than 120 days.
pub struct Series {
    pub points: Vec<DayPoint>,
    pub weekly: bool,
    /// Launches and other notes, by local day.
    pub notes: Vec<(Date, String)>,
}

pub fn series(days: &[DayPoint]) -> Series {
    if days.len() <= 120 {
        return Series {
            points: days.to_vec(),
            weekly: false,
            notes: Vec::new(),
        };
    }
    let points = days
        .chunks(7)
        .map(|week| {
            let mut p = week[0].clone();
            for d in &week[1..] {
                p.visitors += d.visitors;
                p.payments += d.payments;
                p.customers += d.customers;
                p.revenue_usd += d.revenue_usd;
                p.converted += d.converted;
                p.matched_revenue_usd += d.matched_revenue_usd;
                for (channel, revenue) in &d.by_channel {
                    match p.by_channel.iter_mut().find(|c| c.0 == *channel) {
                        Some(c) => c.1 += revenue,
                        None => p.by_channel.push((channel.clone(), *revenue)),
                    }
                }
            }
            p.by_channel
                .sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let visitors = (p.visitors > 0).then_some(p.visitors as f64);
            p.conversion = visitors.map(|v| p.converted as f64 / v);
            p.revenue_per_visitor = visitors.map(|v| p.matched_revenue_usd / v);
            p
        })
        .collect();
    Series {
        points,
        weekly: true,
        notes: Vec::new(),
    }
}

pub fn esc(s: &str) -> String {
    if !s.contains(['&', '<', '>', '"']) {
        return s.to_string();
    }
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Step and top of four even gridlines that cover `vmax`.
pub fn nice_ticks(vmax: f64, integer: bool) -> (f64, f64) {
    let raw = vmax / 4.0;
    let mut mag = if raw > 0.0 {
        10f64.powf(raw.log10().floor())
    } else {
        1.0
    };
    if integer {
        mag = mag.max(1.0);
    }
    let mut step = 10.0 * mag;
    for m in [1.0, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0] {
        let s = m * mag;
        if integer && s.fract() != 0.0 {
            continue;
        }
        if s * 4.0 >= vmax {
            step = s;
            break;
        }
    }
    (step, step * 4.0)
}

fn short(d: Date) -> String {
    d.format(format_description!("[month repr:short] [day padding:none]"))
        .unwrap_or_default()
}

fn tip_date(p: &DayPoint, weekly: bool) -> String {
    let d = p.date;
    if let Some(h) = p.hour {
        format!("{}, {h:02}:00", short(d))
    } else if weekly {
        format!("Week of {}", short(d))
    } else {
        d.format(format_description!(
            "[month repr:short] [day padding:none], [weekday repr:short]"
        ))
        .unwrap_or_default()
    }
}

/// Every point on short ranges, else up to five evenly spaced label indexes.
fn label_indexes(n: usize) -> Vec<usize> {
    if n <= 8 {
        return (0..n).collect();
    }
    let mut out: Vec<usize> = (0..5)
        .map(|k| ((k * n.saturating_sub(1)) as f64 / 4.0).round() as usize)
        .collect();
    out.dedup();
    out
}

fn grid(top: f64, step: f64) -> String {
    let mut s = String::new();
    for k in 1..=4 {
        let y = 1000.0 - k as f64 * step / top * 1000.0;
        let _ = write!(
            s,
            r##"<path d="M0,{y:.1}H1000" style="stroke:var(--grid)"{NS}/>"##
        );
    }
    let _ = write!(
        s,
        r##"<path d="M0,1000H1000" style="stroke:var(--axis)"{NS}/>"##
    );
    s
}

fn axis(top: f64, step: f64, label: impl Fn(f64) -> String) -> String {
    (0..=4)
        .map(|k| {
            let t = k as f64 * step;
            format!(
                r#"<span style="top:{:.2}%">{}</span>"#,
                (1.0 - t / top) * 100.0,
                esc(&label(t))
            )
        })
        .collect()
}

fn x_axis(points: &[DayPoint], centered: bool) -> String {
    let n = points.len();
    let at = if n == 24 && points[0].hour.is_some() {
        vec![0, 6, 12, 18, 23]
    } else {
        label_indexes(n)
    };
    // With every day labelled, odd days carry a class that phones hide so labels do not collide.
    let daily = at.len() == n && n > 5;
    at.into_iter()
        .map(|i| {
            let f = if centered {
                (i as f64 + 0.5) / n as f64
            } else if n > 1 {
                i as f64 / (n - 1) as f64
            } else {
                0.5
            };
            let edge = if f <= 0.001 {
                " class=\"s\""
            } else if f >= 0.999 {
                " class=\"e\""
            } else if daily && i % 2 == 1 {
                " class=\"o\""
            } else {
                ""
            };
            format!(
                r#"<span{edge} style="left:{:.2}%">{}</span>"#,
                f * 100.0,
                match points[i].hour {
                    Some(h) => format!("{h:02}:00"),
                    None => short(points[i].date),
                }
            )
        })
        .collect()
}

fn swatch(color: &str, kind: &str) -> String {
    format!(r#"<i class="sw {kind}" style="--c:{color}"></i>"#)
}

fn marker(yf: f64, color: &str) -> String {
    format!(
        r#"<span class="mk" style="top:{:.2}%;--c:{color}"></span>"#,
        (1.0 - yf) * 100.0
    )
}

fn frame(
    class: &str,
    label: &str,
    left: &str,
    right: &str,
    svg: &str,
    cols: &str,
    xa: &str,
) -> String {
    let right = if right.is_empty() {
        String::new()
    } else {
        format!(r#"<div class="ya r">{right}</div>"#)
    };
    format!(
        r#"<div class="chart {class}" role="img" aria-label="{}"><div class="ya">{left}</div>{right}<div class="plot"><svg viewBox="0 0 1000 1000" preserveAspectRatio="none" aria-hidden="true">{svg}</svg>{cols}</div><div class="xa">{xa}</div></div>"#,
        esc(label)
    )
}

fn top_channel(p: &DayPoint) -> String {
    let n = p.payments;
    let count = format!("{n} payment{}", if n == 1 { "" } else { "s" });
    match p.by_channel.first() {
        Some((Some(c), _)) if n > 1 => format!("{count}, most from {c}"),
        Some((Some(c), _)) => format!("{count} from {c}"),
        _ if n > 0 => count,
        _ => String::new(),
    }
}

/// A chosen comparison period, rather than the one just before, is labelled by its dates.
fn chosen(cur: &Series, prev: Option<&Series>) -> Option<(Date, Date)> {
    let gap = if cur.weekly { 7 } else { 1 };
    prev.and_then(|s| Some((s.points.first()?.date, s.points.last()?.date)))
        .filter(|(_, last)| {
            cur.points
                .first()
                .is_some_and(|f| (f.date - *last).whole_days() != gap)
        })
}

/// One point's hover parts that every chart of a series shares.
struct Hover {
    tag: &'static str,
    /// The column and tooltip opening tags, and the date.
    head: String,
    visitors: String,
    prev: String,
    notes: String,
    foot: String,
}

/// Hover parts of a series against `prev`, built once for all its charts; `day` links each day or week.
pub struct Hovers(Vec<Hover>);

pub fn hovers(
    cur: &Series,
    prev: Option<&Series>,
    day: Option<&(dyn Fn(Date) -> String + Sync)>,
) -> Hovers {
    let pts = &cur.points;
    let n = pts.len().max(1);
    let chosen = chosen(cur, prev);
    Hovers(
        pts.iter()
            .enumerate()
            .map(|(i, p)| {
                let xf = (i as f64 + 0.5) / n as f64;
                let date = esc(&tip_date(p, cur.weekly));
                let link = day.filter(|_| p.hour.is_none()).map(|f| f(p.date));
                let (tag, attr) = match &link {
                    Some(h) => (
                        "a",
                        format!(r#" href="{}" aria-label="Show {date}""#, esc(h)),
                    ),
                    None => ("div", String::new()),
                };
                let head = format!(
                    r#"<{tag} class="hov bar"{attr} style="left:{:.3}%;width:{:.3}%"><div class="tip{}"><span class="d">{date}</span>"#,
                    i as f64 / n as f64 * 100.0,
                    1.0 / n as f64 * 100.0,
                    if xf < 0.6 { "" } else { " l" },
                );
                let prev = match (chosen, prev.and_then(|s| s.points.get(i))) {
                    (Some(_), Some(q)) => short(q.date),
                    _ => "Previous period".into(),
                };
                let next = pts.get(i + 1).map(|q| q.date);
                let mut notes = String::new();
                for (_, name) in cur
                    .notes
                    .iter()
                    .filter(|(d, _)| p.hour.is_none() && *d >= p.date && next.is_none_or(|n| *d < n))
                {
                    let _ = write!(notes, r#"<div class="nt">{}</div>"#, esc(name));
                }
                let foot = top_channel(p);
                Hover {
                    tag,
                    head,
                    visitors: format!(
                        r#"<div class="row"><span>{}Visitors</span><b>{}</b></div>"#,
                        swatch("var(--visitors-tint)", ""),
                        esc(&group(p.visitors))
                    ),
                    prev,
                    notes,
                    foot: if foot.is_empty() {
                        foot
                    } else {
                        format!(r#"<div class="foot">{}</div>"#, esc(&foot))
                    },
                }
            })
            .collect(),
    )
}

/// How the dashboard's revenue chart draws a range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Revenue bars stacked by credited channel.
    Channel,
    /// Running total against the previous period.
    Total,
}

/// Color of a credited channel; None is Unattributed.
pub fn channel_color(channel: Option<&str>) -> &'static str {
    match channel {
        Some("AI") => BLUE,
        Some("Organic search") => "#F2A541",
        Some("Direct") => "var(--ink-2)",
        Some("Email") => "#1E7A4C",
        Some("Referral") => "#9B6BDB",
        Some("Social") => "#E36F9C",
        Some("Communities") => "#B5622E",
        Some("Paid") => "#0E9AA7",
        Some(_) => "var(--mute)",
        None => "var(--axis)",
    }
}

fn running(points: &[DayPoint]) -> Vec<f64> {
    points
        .iter()
        .scan(0.0, |t, p| {
            *t += p.revenue_usd;
            Some(*t)
        })
        .collect()
}

/// The dashboard's revenue chart and its legend. `prev` lines up the previous period by position,
/// `pre` hatches the first fraction of the plot with a note, `only` names an active filter,
/// `hidden` shows shares of the period's revenue instead of amounts, and `hov` is from `hovers` of `cur` and `prev`.
pub fn revenue(
    cur: &Series,
    prev: Option<&Series>,
    kind: Kind,
    pre: Option<(f64, &str)>,
    only: Option<&str>,
    hidden: bool,
    hov: &Hovers,
) -> String {
    let pts = &cur.points;
    let sum: f64 = pts.iter().map(|p| p.revenue_usd).sum();
    let amount = |v: f64| {
        if !hidden {
            money(v)
        } else if sum > 0.0 {
            format!("{:.0}%", v / sum * 100.0)
        } else {
            "0%".into()
        }
    };
    let n = pts.len().max(1);
    let w = 1000.0 / n as f64;
    let total = kind == Kind::Total;
    let vals: Vec<f64> = if total {
        running(pts)
    } else {
        pts.iter().map(|p| p.revenue_usd).collect()
    };
    let prev_vals: Option<Vec<f64>> = prev.filter(|_| total).map(|s| {
        if total {
            running(&s.points)
        } else {
            s.points.iter().map(|p| p.revenue_usd).collect()
        }
    });
    let chosen = chosen(cur, prev);
    let top_val = vals
        .iter()
        .chain(prev_vals.iter().flatten())
        .copied()
        .fold(0.0, f64::max);
    let (step, top) = nice_ticks(top_val * 1.05, true);
    let y = |v: f64| 1000.0 - v / top * 1000.0;
    let mut svg = grid(top, step);
    let bw = w * 0.62;
    let x0 = |i: usize| w * i as f64 + (w - bw) / 2.0;
    match kind {
        Kind::Channel => {
            for (i, p) in pts.iter().enumerate() {
                let mut base = 1000.0;
                for (c, v) in &p.by_channel {
                    let h = v.max(0.0) / top * 1000.0;
                    base -= h;
                    let fill = if only.is_some() {
                        ORANGE
                    } else {
                        channel_color(c.as_deref())
                    };
                    let _ = write!(
                        svg,
                        r#"<rect x="{:.1}" y="{base:.1}" width="{bw:.1}" height="{h:.1}" style="fill:{fill}"/>"#,
                        x0(i)
                    );
                }
            }
        }
        Kind::Total => {
            let path = |v: &[f64]| {
                v.iter()
                    .enumerate()
                    .map(|(i, v)| {
                        format!(
                            "{}{:.1},{:.1}",
                            if i == 0 { "M" } else { "L" },
                            w * (i as f64 + 0.5),
                            y(*v)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let d = path(&vals);
            if top_val > 0.0 {
                let _ = write!(
                    svg,
                    r##"<path d="{d} L{:.1},1000 L{:.1},1000 Z" style="fill:var(--revenue-soft)"/>"##,
                    w * (n as f64 - 0.5),
                    w * 0.5
                );
            }
            if let Some(pv) = &prev_vals {
                let _ = write!(
                    svg,
                    r##"<path d="{}" fill="none" style="stroke:var(--ink-4)" stroke-width="2" stroke-dasharray="5 5"{NS}/>"##,
                    path(&pv[..pv.len().min(n)])
                );
            }
            let _ = write!(
                svg,
                r#"<path d="{d}" fill="none" style="stroke:{ORANGE}" stroke-width="2.5" stroke-linejoin="round"{NS}/>"#
            );
        }
    }
    let unit = if pts.first().is_some_and(|p| p.hour.is_some()) {
        "hour"
    } else if cur.weekly {
        "week"
    } else {
        "day"
    };
    let mut cols = String::with_capacity(pts.len() * 600);
    if let Some((f, label)) = pre {
        let _ = write!(
            cols,
            r#"<div class="pre" style="width:{:.2}%"><span>{}</span></div>"#,
            f * 100.0,
            esc(label)
        );
    }
    let row = |s: &mut String, swatch: &str, name: &str, value: &str| {
        let _ = write!(
            s,
            r#"<div class="row"><span>{swatch}{name}</span><b>{}</b></div>"#,
            esc(value)
        );
    };
    for (i, (p, h)) in pts.iter().zip(&hov.0).enumerate() {
        cols.push_str(&h.head);
        row(
            &mut cols,
            &swatch(ORANGE, if total { "ln" } else { "" }),
            if total { "So far" } else { "Revenue" },
            &amount(vals[i]),
        );
        if let Some(pv) = prev_vals.as_ref().and_then(|v| v.get(i)) {
            row(
                &mut cols,
                &swatch("var(--ink-4)", "ln"),
                &h.prev,
                &amount(*pv),
            );
        }
        if kind == Kind::Channel && only.is_none() {
            for (c, v) in p.by_channel.iter().take(3) {
                row(
                    &mut cols,
                    &swatch(channel_color(c.as_deref()), ""),
                    &esc(c.as_deref().unwrap_or("Unmatched")),
                    &amount(*v),
                );
            }
        }
        cols.push_str(&h.notes);
        cols.push_str(&h.foot);
        cols.push_str("</div>");
        if !h.notes.is_empty() {
            cols.push_str(r#"<i class="nt"></i>"#);
        }
        if total {
            cols.push_str(&marker(vals[i] / top, ORANGE));
        }
        let _ = write!(cols, "</{}>", h.tag);
    }
    if total && top_val > 0.0 {
        let last = *vals.last().unwrap_or(&0.0);
        let _ = write!(
            cols,
            r#"<span class="end" style="left:{:.2}%;bottom:{:.2}%"></span>"#,
            (n as f64 - 0.5) / n as f64 * 100.0,
            last / top * 100.0
        );
        if total {
            let _ = write!(
                cols,
                r#"<span class="end-l" style="bottom:calc({:.2}% + 12px)">{} so far</span>"#,
                last / top * 100.0,
                amount(last)
            );
        }
    }
    let mut legend: Vec<String> = match kind {
        Kind::Channel => match only {
            Some(name) => vec![format!("{}{}", swatch(ORANGE, ""), esc(name))],
            None => {
                let mut seen: Vec<(Option<String>, f64)> = Vec::new();
                for (c, v) in pts.iter().flat_map(|p| &p.by_channel) {
                    match seen.iter_mut().find(|s| s.0 == *c) {
                        Some(s) => s.1 += v,
                        None => seen.push((c.clone(), *v)),
                    }
                }
                seen.sort_by(|a, b| b.1.total_cmp(&a.1));
                seen.iter()
                    .map(|(c, _)| {
                        format!(
                            "{}{}",
                            swatch(channel_color(c.as_deref()), ""),
                            esc(c.as_deref().unwrap_or("Unmatched"))
                        )
                    })
                    .collect()
            }
        },
        Kind::Total => vec![format!("{}This period", swatch(ORANGE, "ln"))],
    };
    if let Some((a, b)) = chosen.filter(|_| prev_vals.is_some()) {
        legend.push(format!(
            r#"<i class="sw ln dash"></i>{} to {}"#,
            short(a),
            short(b)
        ));
    } else if prev_vals.is_some() {
        legend.push(format!(
            r#"<i class="sw ln dash"></i>Previous {}"#,
            if pts.len() == 1 {
                unit.to_string()
            } else {
                format!("{} {unit}s", pts.len())
            }
        ));
    }
    let chart = frame(
        "rev",
        &format!("Revenue per {unit}"),
        &axis(top, step, |t| {
            if hidden { String::new() } else { tick(t, step) }
        }),
        "",
        &svg,
        &cols,
        &x_axis(pts, true),
    );
    format!(
        r#"<div class="legend">{}</div>{chart}"#,
        legend
            .iter()
            .map(|l| format!("<span>{l}</span>"))
            .collect::<String>()
    )
}

/// A KPI the trend chart draws as its line over the visitor bars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metric {
    Revenue,
    PerVisitor,
    Customers,
    Visitors,
    Conversion,
}

impl Metric {
    pub const ALL: [Metric; 5] = [
        Metric::Revenue,
        Metric::PerVisitor,
        Metric::Customers,
        Metric::Visitors,
        Metric::Conversion,
    ];

    /// The `metric` query value.
    pub fn key(self) -> &'static str {
        match self {
            Metric::Revenue => "revenue",
            Metric::PerVisitor => "rpv",
            Metric::Customers => "customers",
            Metric::Visitors => "visitors",
            Metric::Conversion => "conversion",
        }
    }

    pub fn from_key(key: &str) -> Option<Metric> {
        Metric::ALL.into_iter().find(|m| m.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Metric::Revenue => "Revenue",
            Metric::PerVisitor => "Revenue per visitor",
            Metric::Customers => "Customers",
            Metric::Visitors => "Visitors",
            Metric::Conversion => "Conversion",
        }
    }

    /// The point's value; None where it needs visitors the point does not have.
    pub fn value(self, p: &DayPoint) -> Option<f64> {
        match self {
            Metric::Revenue => Some(p.revenue_usd),
            Metric::PerVisitor => p.revenue_per_visitor,
            Metric::Customers => Some(p.customers as f64),
            Metric::Visitors => Some(p.visitors as f64),
            Metric::Conversion => p.conversion.map(|c| c * 100.0),
        }
    }

    fn money(self) -> bool {
        matches!(self, Metric::Revenue | Metric::PerVisitor)
    }

    pub fn text(self, v: f64) -> String {
        match self {
            Metric::Revenue => money(v),
            Metric::PerVisitor => crate::dashboard::usd(v),
            Metric::Customers | Metric::Visitors => group(v.round() as u64),
            Metric::Conversion => format!("{v:.1}%"),
        }
    }

    fn tick(self, t: f64, step: f64) -> String {
        match self {
            Metric::Revenue | Metric::PerVisitor => tick(t, step),
            Metric::Customers | Metric::Visitors => group(t.round() as u64),
            Metric::Conversion if step >= 1.0 => format!("{t:.0}%"),
            Metric::Conversion => format!("{t:.1}%"),
        }
    }
}

/// SVG path for a 100x24 sparkline; gaps where a value is missing.
pub fn spark(vals: &[Option<f64>]) -> String {
    let top = vals.iter().flatten().copied().fold(0.0, f64::max);
    let n = vals.len();
    if n < 2 || top <= 0.0 {
        return String::new();
    }
    let mut d = String::new();
    let mut pen = false;
    for (i, v) in vals.iter().enumerate() {
        match v {
            Some(v) => {
                let _ = write!(
                    d,
                    "{}{:.1},{:.1}",
                    if pen { "L" } else { "M" },
                    i as f64 / (n - 1) as f64 * 100.0,
                    22.0 - v.max(0.0) / top * 20.0
                );
                pen = true;
            }
            None => pen = false,
        }
    }
    d
}

/// Points of a 100x24 sparkline, or None when a value is missing or all are zero.
pub fn spark_points(vals: &[Option<f64>]) -> Option<Vec<(f64, f64)>> {
    let top = vals.iter().flatten().copied().fold(0.0, f64::max);
    let n = vals.len();
    if n < 2 || top <= 0.0 {
        return None;
    }
    vals.iter()
        .enumerate()
        .map(|(i, v)| {
            Some((
                i as f64 / (n - 1) as f64 * 100.0,
                22.0 - v.as_ref()?.max(0.0) / top * 20.0,
            ))
        })
        .collect()
}

/// A monotone cubic path through `p`, so the curve never overshoots a day's value.
pub fn smooth(p: &[(f64, f64)]) -> String {
    let n = p.len();
    if n < 2 {
        return String::new();
    }
    let m: Vec<f64> = p
        .windows(2)
        .map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0))
        .collect();
    let mut t = vec![0.0; n];
    t[0] = m[0];
    t[n - 1] = m[n - 2];
    for i in 1..n - 1 {
        t[i] = if m[i - 1] * m[i] <= 0.0 {
            0.0
        } else {
            (m[i - 1] + m[i]) / 2.0
        };
    }
    for i in 0..n - 1 {
        if m[i] == 0.0 {
            t[i] = 0.0;
            t[i + 1] = 0.0;
            continue;
        }
        let (a, b) = (t[i] / m[i], t[i + 1] / m[i]);
        let s = a * a + b * b;
        if s > 9.0 {
            let tau = 3.0 / s.sqrt();
            t[i] = tau * a * m[i];
            t[i + 1] = tau * b * m[i];
        }
    }
    let mut d = format!("M{:.1},{:.1}", p[0].0, p[0].1);
    for i in 0..n - 1 {
        let dx = (p[i + 1].0 - p[i].0) / 3.0;
        let _ = write!(
            d,
            "C{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}",
            p[i].0 + dx,
            p[i].1 + t[i] * dx,
            p[i + 1].0 - dx,
            p[i + 1].1 - t[i + 1] * dx,
            p[i + 1].0,
            p[i + 1].1
        );
    }
    d
}

/// Visitor bars with `metric` as a line, the previous period dashed, and notes as markers.
/// Visitors as the metric drops the line and keeps the bars on the left axis.
pub fn trend(
    cur: &Series,
    prev: Option<&Series>,
    metric: Metric,
    pre: Option<(f64, &str)>,
    partial: bool,
    hidden: bool,
    hov: &Hovers,
) -> String {
    let pts = &cur.points;
    let n = pts.len().max(1);
    let w = 1000.0 / n as f64;
    let bars_only = metric == Metric::Visitors;
    let vals: Vec<Option<f64>> = pts.iter().map(|p| metric.value(p)).collect();
    let prev_vals: Option<Vec<Option<f64>>> =
        prev.map(|s| s.points.iter().take(n).map(|p| metric.value(p)).collect());
    let sum: f64 = vals.iter().flatten().sum();
    let hide = hidden && metric.money();
    let amount = |v: f64| {
        if !hide {
            metric.text(v)
        } else if metric == Metric::Revenue && sum > 0.0 {
            format!("{:.0}%", v / sum * 100.0)
        } else {
            "–".into()
        }
    };
    let top_val = vals
        .iter()
        .chain(prev_vals.iter().flatten())
        .flatten()
        .copied()
        .fold(0.0, f64::max);
    let integer = matches!(metric, Metric::Customers | Metric::Visitors);
    let (step, top) = nice_ticks(top_val * 1.05, integer || metric == Metric::Revenue);
    let vmax = pts.iter().map(|p| p.visitors).max().unwrap_or(0);
    let (vstep, vtop) = if bars_only {
        (step, top)
    } else {
        nice_ticks(vmax as f64 * 1.05, true)
    };
    let y = |v: f64| 1000.0 - v / top * 1000.0;
    let mut svg = grid(top, step);
    let bw = w * 0.56;
    for (i, p) in pts.iter().enumerate() {
        let h = p.visitors as f64 / vtop * 1000.0;
        let _ = write!(
            svg,
            r#"<rect x="{:.1}" y="{:.1}" width="{bw:.1}" height="{h:.1}" rx="2" style="fill:var(--visitors-tint)"{}/>"#,
            w * i as f64 + (w - bw) / 2.0,
            1000.0 - h,
            if partial && i + 1 == pts.len() {
                r#" fill-opacity="0.45""#
            } else {
                ""
            }
        );
    }
    let path = |v: &[Option<f64>]| {
        let mut d = String::new();
        let mut pen = false;
        for (i, v) in v.iter().enumerate() {
            match v {
                Some(v) => {
                    let _ = write!(
                        d,
                        "{}{:.1},{:.1}",
                        if pen { "L" } else { "M" },
                        w * (i as f64 + 0.5),
                        y(*v)
                    );
                    pen = true;
                }
                None => pen = false,
            }
        }
        d
    };
    if let Some(pv) = prev_vals.as_ref().filter(|_| top_val > 0.0) {
        let _ = write!(
            svg,
            r#"<path d="{}" fill="none" style="stroke:var(--ink-4)" stroke-width="1.5" stroke-dasharray="5 5"{NS}/>"#,
            path(pv)
        );
    }
    if !bars_only && top_val > 0.0 {
        let _ = write!(
            svg,
            r#"<path d="{}" fill="none" style="stroke:{ORANGE}" stroke-width="2.25" stroke-linejoin="round" stroke-linecap="round"{NS}/>"#,
            path(&vals)
        );
    }
    let unit = if pts.first().is_some_and(|p| p.hour.is_some()) {
        "hour"
    } else if cur.weekly {
        "week"
    } else {
        "day"
    };
    let chosen = chosen(cur, prev);
    let mut cols = String::with_capacity(pts.len() * 600);
    if let Some((f, label)) = pre {
        let _ = write!(
            cols,
            r#"<div class="pre" style="width:{:.2}%"><span>{}</span></div>"#,
            f * 100.0,
            esc(label)
        );
    }
    let row = |s: &mut String, swatch: &str, name: &str, value: &str| {
        let _ = write!(
            s,
            r#"<div class="row"><span>{swatch}{name}</span><b>{}</b></div>"#,
            esc(value)
        );
    };
    for (i, h) in hov.0.iter().enumerate() {
        cols.push_str(&h.head);
        if partial && i + 1 == pts.len() {
            cols.push_str(r#"<span class="d">So far today</span>"#);
        }
        if !bars_only {
            row(
                &mut cols,
                &swatch(ORANGE, "ln"),
                metric.label(),
                &vals[i].map_or_else(|| "–".into(), amount),
            );
        }
        cols.push_str(&h.visitors);
        if let Some(pv) = prev_vals.as_ref().and_then(|v| v.get(i)) {
            row(
                &mut cols,
                &swatch("var(--ink-4)", "ln"),
                &h.prev,
                &pv.map_or_else(|| "–".into(), amount),
            );
        }
        cols.push_str(&h.notes);
        if metric == Metric::Revenue {
            cols.push_str(&h.foot);
        }
        cols.push_str("</div>");
        if !h.notes.is_empty() {
            cols.push_str(r#"<i class="nt"></i>"#);
        }
        if let Some(v) = vals[i].filter(|_| !bars_only && top_val > 0.0) {
            cols.push_str(&marker(v / top, ORANGE));
        }
        let _ = write!(cols, "</{}>", h.tag);
    }
    let mut legend = Vec::new();
    if !bars_only {
        legend.push(format!("{}{}", swatch(ORANGE, "ln"), metric.label()));
    }
    legend.push(format!("{}Visitors", swatch("var(--visitors-tint)", "")));
    if let Some((a, b)) = chosen.filter(|_| prev_vals.is_some()) {
        legend.push(format!(
            r#"<i class="sw ln dash"></i>{} to {}"#,
            short(a),
            short(b)
        ));
    } else if let Some(p) = prev.filter(|_| prev_vals.is_some()) {
        let days = p.points.len().max(pts.len());
        legend.push(format!(
            r#"<i class="sw ln dash"></i>Previous {}"#,
            if days == 1 {
                unit.to_string()
            } else {
                format!("{days} {unit}s")
            }
        ));
    }
    let dual = !bars_only && vmax > 0;
    let chart = frame(
        if dual { "rev trend dual" } else { "rev trend" },
        &format!("{} per {unit}", metric.label()),
        &axis(top, step, |t| {
            if hide {
                String::new()
            } else {
                metric.tick(t, step)
            }
        }),
        &if !dual {
            String::new()
        } else {
            axis(vtop, vstep, |t| group(t as u64))
        },
        &svg,
        &cols,
        &x_axis(pts, true),
    );
    format!(
        r#"<div class="legend">{}</div>{chart}"#,
        legend
            .iter()
            .map(|l| format!("<span>{l}</span>"))
            .collect::<String>()
    )
}

#[cfg(test)]
mod tests {
    use time::macros::date;

    use super::*;

    fn day(i: i64, visitors: u64, revenue: f64) -> DayPoint {
        DayPoint {
            date: date!(2026 - 09 - 15) + time::Duration::days(i),
            visitors,
            payments: (revenue > 0.0) as u64,
            customers: (revenue > 0.0) as u64,
            revenue_usd: revenue,
            converted: (revenue > 0.0) as u64,
            matched_revenue_usd: revenue,
            conversion: (visitors > 0).then(|| (revenue > 0.0) as u64 as f64 / visitors as f64),
            revenue_per_visitor: (visitors > 0).then(|| revenue / visitors as f64),
            hour: None,
            by_channel: if revenue > 0.0 {
                vec![
                    (Some("Referral".into()), revenue * 0.75),
                    (None, revenue * 0.25),
                ]
            } else {
                Vec::new()
            },
        }
    }

    fn days(n: i64) -> Vec<DayPoint> {
        (0..n)
            .map(|i| day(i, 100 + i as u64, 10.0 * i as f64))
            .collect()
    }

    fn count(html: &str, needle: &str) -> usize {
        html.matches(needle).count()
    }

    #[test]
    fn hourly_ticks_are_even() {
        let pts: Vec<DayPoint> = (0..24)
            .map(|h| DayPoint {
                hour: Some(h),
                ..day(0, 1, 0.0)
            })
            .collect();
        let axis = x_axis(&pts, true);
        for want in ["00:00", "06:00", "12:00", "18:00", "23:00"] {
            assert!(axis.contains(want), "{want}");
        }
        assert!(!axis.contains("17:00"));
    }

    #[test]
    fn ticks_are_round() {
        assert_eq!(nice_ticks(1000.0, true), (250.0, 1000.0));
        assert_eq!(nice_ticks(1234.0, true), (400.0, 1600.0));
        assert_eq!(nice_ticks(0.0, true), (1.0, 4.0));
        assert_eq!(nice_ticks(5.0, true), (2.0, 8.0));
        let (step, top) = nice_ticks(2.1, false);
        assert!((step - 0.6).abs() < 1e-9 && (top - 2.4).abs() < 1e-9);
    }

    #[test]
    fn long_ranges_become_weeks() {
        let d = days(365);
        let s = series(&d);
        assert!(s.weekly);
        assert_eq!(s.points.len(), 53);
        let total: f64 = s.points.iter().map(|p| p.revenue_usd).sum();
        let want: f64 = d.iter().map(|p| p.revenue_usd).sum();
        assert!((total - want).abs() < 1e-6);
        let split: f64 = s.points[1].by_channel.iter().map(|c| c.1).sum();
        assert!((split - s.points[1].revenue_usd).abs() < 1e-6);
        assert!(!series(&days(90)).weekly);
    }

    #[test]
    fn visitors_have_their_own_axis() {
        let s = Series {
            points: vec![day(0, 3, 0.0), day(1, 1, 0.0), day(2, 0, 0.0)],
            weekly: false,
            notes: Vec::new(),
        };
        let t = trend(
            &s,
            None,
            Metric::Revenue,
            None,
            false,
            false,
            &hovers(&s, None, None),
        );
        assert!(t.contains(r#"class="chart rev trend dual""#));
        assert!(t.contains(r#"<div class="ya r">"#));
        // Three visitors on a 0..4 count axis, not on the dollar axis.
        assert!(t.contains(r#"<span style="top:25.00%">3</span>"#));
        assert_eq!(count(&t, "<rect "), 3);
        let v = trend(
            &s,
            None,
            Metric::Visitors,
            None,
            false,
            false,
            &hovers(&s, None, None),
        );
        assert!(!v.contains("ya r") && !v.contains("dual"));
        let empty = Series {
            points: vec![day(0, 0, 0.0)],
            weekly: false,
            notes: Vec::new(),
        };
        assert!(
            !trend(
                &empty,
                None,
                Metric::Revenue,
                None,
                false,
                false,
                &hovers(&empty, None, None)
            )
            .contains("dual")
        );
    }

    #[test]
    fn trend_metrics_and_previous_period() {
        let d = days(7);
        let s = series(&d);
        let t = trend(
            &s,
            None,
            Metric::Revenue,
            None,
            false,
            false,
            &hovers(&s, None, None),
        );
        assert_eq!(count(&t, r#"class="mk""#), 7);
        assert!(!t.contains("stroke-dasharray"));
        let before = series(&(-7..0).map(|i| day(i, 1, 1.0)).collect::<Vec<_>>());
        let t = trend(
            &s,
            Some(&before),
            Metric::Revenue,
            None,
            false,
            false,
            &hovers(&s, Some(&before), None),
        );
        assert!(t.contains("stroke-dasharray") && t.contains("Previous 7 days"));
        assert!(t.contains("Previous period"));
        let short = series(&d[..6]);
        let t = trend(
            &short,
            Some(&before),
            Metric::Revenue,
            None,
            false,
            false,
            &hovers(&short, Some(&before), None),
        );
        assert!(
            t.contains("Previous 7 days"),
            "a trimmed today keeps the range"
        );
        let other = series(&(-40..-33).map(|i| day(i, 1, 1.0)).collect::<Vec<_>>());
        let t = trend(
            &s,
            Some(&other),
            Metric::Revenue,
            None,
            false,
            false,
            &hovers(&s, Some(&other), None),
        );
        assert!(t.contains("Aug 6 to Aug 12") && !t.contains("Previous"));
        let c = trend(
            &s,
            None,
            Metric::Conversion,
            None,
            false,
            false,
            &hovers(&s, None, None),
        );
        assert!(c.contains("Conversion per day") && c.contains('%'));
        let v = trend(
            &s,
            Some(&before),
            Metric::Visitors,
            None,
            false,
            false,
            &hovers(&s, Some(&before), None),
        );
        assert_eq!(count(&v, r#"class="mk""#), 0, "bars only");
        let hidden = trend(
            &s,
            None,
            Metric::Revenue,
            None,
            false,
            true,
            &hovers(&s, None, None),
        );
        assert!(!hidden.contains('$') && hidden.contains("29%"));
        let link = |d: Date| format!("?from={d}");
        let linked = trend(
            &s,
            None,
            Metric::Revenue,
            None,
            false,
            false,
            &hovers(&s, None, Some(&link)),
        );
        assert_eq!(count(&linked, r#"<a class="hov bar" href="?from="#), 7);
        assert_eq!(Metric::from_key("rpv"), Some(Metric::PerVisitor));
        assert_eq!(Metric::from_key("nope"), None);
    }

    #[test]
    fn revenue_kinds() {
        let d = days(7);
        let s = series(&d);
        let total = revenue(
            &s,
            None,
            Kind::Total,
            Some((0.5, "Not tracking yet")),
            None,
            false,
            &hovers(&s, None, None),
        );
        assert!(total.contains("$210 so far") && total.contains(r#"class="pre""#));
        let before = series(&(-7..0).map(|i| day(i, 1, 1.0)).collect::<Vec<_>>());
        let total = revenue(
            &s,
            Some(&before),
            Kind::Total,
            None,
            None,
            false,
            &hovers(&s, Some(&before), None),
        );
        assert!(total.contains("stroke-dasharray"));
        let split = revenue(
            &s,
            None,
            Kind::Channel,
            None,
            None,
            false,
            &hovers(&s, None, None),
        );
        assert!(split.contains("Referral") && split.contains("Unmatched"));
        let hidden = revenue(
            &s,
            None,
            Kind::Total,
            None,
            None,
            true,
            &hovers(&s, None, None),
        );
        assert!(hidden.contains("100% so far") && !hidden.contains('$'));
        assert_eq!(count(&split, "<a "), 0);
    }

    #[test]
    fn smooth_curves_pass_through_every_point() {
        assert_eq!(spark_points(&[Some(1.0), None]), None);
        let p = spark_points(&[Some(0.0), Some(2.0), Some(2.0)]).unwrap();
        assert_eq!(p, vec![(0.0, 22.0), (50.0, 2.0), (100.0, 2.0)]);
        let d = smooth(&p);
        assert!(
            d.starts_with("M0.0,22.0C") && d.ends_with("100.0,2.0"),
            "{d}"
        );
        assert_eq!(d.matches('C').count(), 2);
        assert!(!d.contains("1.9") && !d.contains(",-"), "no overshoot: {d}");
    }

    #[test]
    fn sparks_skip_gaps() {
        assert_eq!(spark(&[Some(1.0)]), "");
        assert_eq!(spark(&[Some(0.0), Some(0.0)]), "");
        assert_eq!(spark(&[Some(0.0), None, Some(2.0)]), "M0.0,22.0M100.0,2.0");
    }

    #[test]
    fn notes_mark_their_day_or_week() {
        let d = days(7);
        let mut s = series(&d);
        s.notes = vec![(d[2].date, "Show HN <post>".into())];
        let bars = trend(
            &s,
            None,
            Metric::Revenue,
            None,
            false,
            false,
            &hovers(&s, None, None),
        );
        assert_eq!(count(&bars, r#"<i class="nt">"#), 1);
        assert!(bars.contains(r#"<div class="nt">Show HN &lt;post&gt;</div>"#));
        let long = days(200);
        let mut w = series(&long);
        w.notes = vec![(long[9].date, "Price change".into())];
        let bars = trend(
            &w,
            None,
            Metric::Revenue,
            None,
            false,
            false,
            &hovers(&w, None, None),
        );
        let at = bars.find(r#"<div class="nt">"#).unwrap();
        assert_eq!(
            bars[..at].matches(r#"class="hov bar""#).count(),
            2,
            "second week"
        );
    }
    /// Every chart of the dashboard for a mix of series, hashed so a change to their HTML shows.
    fn rendered() -> Vec<u64> {
        let fnv = |s: &str| {
            s.bytes().fold(0xcbf29ce484222325u64, |h, b| {
                (h ^ b as u64).wrapping_mul(0x100000001b3)
            })
        };
        let mut daily = series(&days(10));
        daily.notes = vec![(daily.points[3].date, "Launch <b>".into())];
        let before = series(&(-10..0).map(|i| day(i, 50, 5.0)).collect::<Vec<_>>());
        let hours = Series {
            points: (0..24)
                .map(|h| DayPoint {
                    hour: Some(h),
                    ..day(0, h as u64, h as f64)
                })
                .collect(),
            weekly: false,
            notes: Vec::new(),
        };
        let weekly = series(&days(365));
        let other = series(&(-500..-135).map(|i| day(i, 7, 3.0)).collect::<Vec<_>>());
        let link = |d: Date| format!("/app/x?from={d}&to={d}&a=<b>");
        let link: &(dyn Fn(Date) -> String + Sync) = &link;
        let cases = [
            (
                &daily,
                Some(&before),
                Some((0.3, "Before <tracking>")),
                true,
                false,
                None,
                Some(link),
            ),
            (&hours, Some(&before), None, false, false, None, None),
            (
                &weekly,
                Some(&other),
                None,
                false,
                true,
                Some("AI"),
                Some(link),
            ),
            (&weekly, None, None, false, false, None, None),
        ];
        let mut out = Vec::new();
        for (s, prev, pre, partial, hidden, only, link) in cases {
            let hov = hovers(s, prev, link);
            for m in Metric::ALL {
                out.push(fnv(&trend(s, prev, m, pre, partial, hidden, &hov)));
            }
            for k in [Kind::Channel, Kind::Total] {
                out.push(fnv(&revenue(s, prev, k, pre, only, hidden, &hov)));
            }
        }
        out
    }

    #[test]
    fn charts_render_as_before() {
        assert_eq!(
            rendered(),
            [
                1349634941679274842,
                11984998861159059907,
                17785809231990178575,
                1120910575187447063,
                16473743724910287358,
                3074593997505393688,
                13940882545237049943,
                8041869467258523292,
                3012956159299797007,
                10995722456679158259,
                16587508758673316247,
                18032718556881386568,
                3348182868613251731,
                2401702586482677697,
                12202206083945935062,
                12725706670570407376,
                6262117408864509699,
                7773728630174913874,
                16049065496278753430,
                14725749484540809437,
                1444536705199259895,
                10943042198190207317,
                14530585002613579391,
                2896898756699835574,
                1926796467009549661,
                3449679637725753390,
                4782188564530535188,
                8554985896960763206
            ]
        );
    }
}
