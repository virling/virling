//! The revenue chart: bars per channel with hover tips.

use super::*;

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
                        Fixed(x0(i)),
                        base = Fixed(base),
                        bw = Fixed(bw),
                        h = Fixed(h)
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
                            Fixed(w * (i as f64 + 0.5)),
                            Fixed(y(*v))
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
