//! Server-side SVG charts. The plot is a stretched 1000x1000 SVG; labels, markers and tooltips are HTML on top.
use std::fmt::Write;

use time::Date;
use time::macros::format_description;

use crate::dashboard::{group, money};
use crate::stats::DayPoint;

mod revenue;
mod trend;

pub use revenue::{Kind, revenue};
pub use trend::{Metric, trend};

const BLUE: &str = "#6F8FF7";
const ORANGE: &str = "var(--revenue)";
/// The visitor line and bars.
const SOFT: &str = "var(--visitors)";
const NS: &str = r#" vector-effect="non-scaling-stroke""#;

/// Prints like `f64` with a precision, skipping std's slow exact path for plain chart numbers.
pub struct Fixed(pub f64);

impl std::fmt::Display for Fixed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let v = self.0;
        let (Some(d @ 1..=3), None, false) = (f.precision(), f.width(), f.sign_plus()) else {
            return v.fmt(f);
        };
        let scale = 10u64.pow(d as u32);
        let s = v * scale as f64;
        // Negatives, huge values and near ties go to std, so the output is always the same.
        if v.is_sign_negative() || !(0.0..1e9).contains(&s) || (s.fract() - 0.5).abs() < 1e-6 {
            return v.fmt(f);
        }
        let r = s.round() as u64;
        write!(f, "{}.{:0d$}", r / scale, r % scale)
    }
}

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
        Fixed((1.0 - yf) * 100.0)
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
                    Fixed(i as f64 / n as f64 * 100.0),
                    Fixed(1.0 / n as f64 * 100.0),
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
                        swatch(SOFT, "ln"),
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

#[cfg(test)]
mod tests;
