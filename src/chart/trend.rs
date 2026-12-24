//! Sparklines and the trend chart.

use super::*;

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
            Metric::Conversion => format!("{:.1}%", Fixed(v)),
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

/// A monotone cubic path through `p`, so the curve never overshoots a day's value.
pub(super) fn smooth(p: &[(f64, f64)]) -> String {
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
    let mut d = format!("M{:.1},{:.1}", Fixed(p[0].0), Fixed(p[0].1));
    for i in 0..n - 1 {
        let dx = (p[i + 1].0 - p[i].0) / 3.0;
        let _ = write!(
            d,
            "C{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}",
            Fixed(p[i].0 + dx),
            Fixed(p[i].1 + t[i] * dx),
            Fixed(p[i + 1].0 - dx),
            Fixed(p[i + 1].1 - t[i + 1] * dx),
            Fixed(p[i + 1].0),
            Fixed(p[i + 1].1)
        );
    }
    d
}

/// Bars of `metric` with visitors as a line, a chosen comparison period dashed, and notes as markers.
/// Visitors as the metric drops the line and draws the bars on the left axis.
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
    let chosen = chosen(cur, prev);
    let bw = w * 0.49;
    let color = if bars_only { SOFT } else { ORANGE };
    for (i, v) in vals.iter().enumerate() {
        let h = v.unwrap_or(0.0).max(0.0) / top * 1000.0;
        let _ = write!(
            svg,
            r#"<rect x="{:.1}" y="{:.1}" width="{bw:.1}" height="{h:.1}" rx="4" ry="13" style="fill:{color}"{}/>"#,
            Fixed(w * i as f64 + (w - bw) / 2.0),
            Fixed(1000.0 - h),
            if partial && i + 1 == pts.len() {
                r#" fill-opacity="0.45""#
            } else {
                ""
            },
            bw = Fixed(bw),
            h = Fixed(h)
        );
    }
    if let Some(pv) = prev_vals
        .as_ref()
        .filter(|_| chosen.is_some() && top_val > 0.0)
    {
        let mut d = String::new();
        let mut pen = false;
        for (i, v) in pv.iter().enumerate() {
            if let Some(v) = v {
                let _ = write!(
                    d,
                    "{}{:.1},{:.1}",
                    if pen { "L" } else { "M" },
                    Fixed(w * (i as f64 + 0.5)),
                    Fixed(y(*v))
                );
            }
            pen = v.is_some();
        }
        let _ = write!(
            svg,
            r#"<path d="{d}" fill="none" style="stroke:var(--ink-4)" stroke-width="1.5" stroke-dasharray="5 5"{NS}/>"#
        );
    }
    let line = !bars_only && vmax > 0;
    if line {
        let at: Vec<(f64, f64)> = pts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                (
                    w * (i as f64 + 0.5),
                    1000.0 - p.visitors as f64 / vtop * 1000.0,
                )
            })
            .collect();
        let d = smooth(&at);
        let _ = write!(
            svg,
            r#"<path d="{d}" fill="none" style="stroke:var(--paper);stroke-opacity:.65" stroke-width="5"{NS}/><path d="{d}" fill="none" style="stroke:{SOFT}" stroke-width="2.5" stroke-linecap="round"{NS}/>"#
        );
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
    for (i, h) in hov.0.iter().enumerate() {
        cols.push_str(&h.head);
        if partial && i + 1 == pts.len() {
            cols.push_str(r#"<span class="d">So far today</span>"#);
        }
        if !bars_only {
            row(
                &mut cols,
                &swatch(ORANGE, ""),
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
        if line {
            cols.push_str(&marker(pts[i].visitors as f64 / vtop, SOFT));
        }
        let _ = write!(cols, "</{}>", h.tag);
    }
    let mut legend = Vec::new();
    if !bars_only {
        legend.push(format!("{}{}", swatch(ORANGE, ""), metric.label()));
    }
    legend.push(format!(
        "{}Visitors",
        swatch(SOFT, if bars_only { "" } else { "ln" })
    ));
    if let Some((a, b)) = chosen.filter(|_| prev_vals.is_some()) {
        legend.push(format!(
            r#"<i class="sw ln dash"></i>{} to {}"#,
            short(a),
            short(b)
        ));
    }
    let chart = frame(
        if line { "rev trend dual" } else { "rev trend" },
        &format!("{} per {unit}", metric.label()),
        &axis(top, step, |t| {
            if hide {
                String::new()
            } else {
                metric.tick(t, step)
            }
        }),
        &if !line {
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
