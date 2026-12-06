//! Card rows from breakdown rows, and the Timing heatmap.

use super::*;

fn none_label(tab: Tab) -> (&'static str, &'static str) {
    match tab {
        Tab::Campaign => ("No campaign", "Visits without UTM tags"),
        Tab::Keyword => ("No search term", "Visits without utm_term"),
        Tab::City => ("Unknown city", ""),
        _ => ("Unknown", ""),
    }
}

pub(super) fn item(tab: Tab, r: &BreakdownRow) -> Item {
    let key = r.key.clone();
    let (none, none_sub) = none_label(tab);
    let v = |k: &str| key.clone().unwrap_or_else(|| k.to_string());
    let (icon, name, sub, mono, filter): (String, String, String, bool, Vec<(&str, String)>) =
        match tab {
            Tab::Channel => (
                icons::source(&r.label, 16),
                r.label.clone(),
                String::new(),
                false,
                vec![("channel", v(""))],
            ),
            Tab::Source => {
                let k = key.clone().unwrap_or_default();
                let (channel, host) = k.rsplit_once('|').unwrap_or((&k, ""));
                if host.is_empty() {
                    (
                        icons::source(channel, 16),
                        channel.to_string(),
                        "No referrer".into(),
                        false,
                        vec![("channel", channel.to_string())],
                    )
                } else {
                    (
                        icons::source(host, 16),
                        host.to_string(),
                        channel.to_string(),
                        false,
                        vec![("source", host.to_string())],
                    )
                }
            }
            Tab::Campaign | Tab::Keyword => {
                let param = if tab == Tab::Campaign {
                    "campaign"
                } else {
                    "keyword"
                };
                match &key {
                    Some(k) => (
                        icons::glyph(
                            if tab == Tab::Campaign {
                                "paid"
                            } else {
                                "search"
                            },
                            16,
                            "var(--ink-2)",
                        ),
                        k.clone(),
                        String::new(),
                        false,
                        vec![(param, k.clone())],
                    ),
                    None => (
                        icons::glyph("globe", 16, "var(--ink-2)"),
                        none.into(),
                        none_sub.into(),
                        false,
                        vec![(param, "(none)".into())],
                    ),
                }
            }
            Tab::Landing | Tab::Before | Tab::Money => {
                let path = v("");
                let sub = match tab {
                    Tab::Before => {
                        format!(
                            "{} before paying",
                            crate::dashboard::plural(r.payments, "payment")
                        )
                    }
                    Tab::Money if r.payments == 0 => "No revenue yet".into(),
                    Tab::Money => format!(
                        "Read before {}",
                        crate::dashboard::plural(r.payments, "payment")
                    ),
                    _ => String::new(),
                };
                let param = if tab == Tab::Landing {
                    "page"
                } else {
                    "viewed"
                };
                (
                    icons::glyph("page", 16, "var(--ink-2)"),
                    path.clone(),
                    sub,
                    true,
                    vec![(param, path)],
                )
            }
            Tab::Country => {
                let code = v("");
                (
                    icons::flag(&code),
                    icons::country(&code),
                    String::new(),
                    false,
                    vec![("country", code)],
                )
            }
            Tab::City => {
                let k = key.clone().unwrap_or_default();
                let (code, city) = k.split_once('|').unwrap_or(("", &k));
                (
                    icons::flag(code),
                    city.to_string(),
                    icons::country(code),
                    false,
                    vec![("city", city.to_string())],
                )
            }
            Tab::Language => {
                let tag = v("");
                (
                    language_icon(&tag),
                    language_name(&tag),
                    tag.clone(),
                    false,
                    vec![("language", tag)],
                )
            }
            Tab::Device => {
                let d = v("");
                (
                    icons::device(&d),
                    d.clone(),
                    String::new(),
                    false,
                    vec![("device", d)],
                )
            }
            Tab::Weekday => {
                let n: usize = v("").parse().unwrap_or(1);
                (
                    String::new(),
                    WEEKDAYS[n.clamp(1, 7) - 1].to_string(),
                    String::new(),
                    false,
                    Vec::new(),
                )
            }
            Tab::Hour => unreachable!("the Hour tab is a grid"),
            Tab::Browser | Tab::Os => {
                let n = v("");
                let param = if tab == Tab::Browser { "browser" } else { "os" };
                (
                    icons::ua(&n),
                    n.clone(),
                    String::new(),
                    false,
                    vec![(param, n)],
                )
            }
        };
    Item {
        icon,
        name,
        sub,
        mono,
        filter,
        row: r.clone(),
    }
}

/// Nested rows of `parent` from a "parent|rest" breakdown.
pub(super) fn kid_items(tab: Tab, parent: &Item, kids: &[BreakdownRow]) -> Vec<Item> {
    let Some(pk) = parent.row.key.as_deref() else {
        return Vec::new();
    };
    let prefix = format!("{pk}|");
    let mut out: Vec<Item> = kids
        .iter()
        .filter(|r| !r.unattributed)
        .filter_map(|r| {
            let rest = r.key.as_deref()?.strip_prefix(&prefix)?;
            let (icon, name, filter) = match tab {
                Tab::Channel if pk == "Direct" && !rest.is_empty() => (
                    icons::glyph("direct", 16, "var(--ink-2)"),
                    rest.to_string(),
                    vec![("direct", rest.to_string())],
                ),
                Tab::Channel if !rest.is_empty() => (
                    icons::source(rest, 16),
                    rest.to_string(),
                    vec![("source", rest.to_string())],
                ),
                Tab::Landing => {
                    let (channel, host) = rest.rsplit_once('|').unwrap_or((rest, ""));
                    let mut f = parent.filter.clone();
                    if host.is_empty() {
                        f.push(("channel", channel.to_string()));
                        (icons::source(channel, 16), channel.to_string(), f)
                    } else {
                        f.push(("source", host.to_string()));
                        (icons::source(host, 16), host.to_string(), f)
                    }
                }
                Tab::Country if !rest.is_empty() => (
                    icons::glyph("pin", 16, "var(--ink-2)"),
                    rest.to_string(),
                    vec![("city", rest.to_string())],
                ),
                Tab::Device if !rest.is_empty() => (
                    icons::ua(rest),
                    rest.to_string(),
                    vec![("os", rest.to_string())],
                ),
                _ => return None,
            };
            Some(Item {
                icon,
                name,
                sub: String::new(),
                mono: false,
                filter,
                row: r.clone(),
            })
        })
        .collect();
    if tab == Tab::Landing {
        let mut merged: Vec<Item> = Vec::new();
        for i in out {
            match merged.iter_mut().find(|m| m.name == i.name) {
                Some(m) => {
                    m.row.visitors += i.row.visitors;
                    m.row.payments += i.row.payments;
                    m.row.revenue_usd += i.row.revenue_usd;
                }
                None => merged.push(i),
            }
        }
        out = merged;
    }
    out.sort_by(|a, b| {
        b.row
            .revenue_usd
            .total_cmp(&a.row.revenue_usd)
            .then(b.row.visitors.cmp(&a.row.visitors))
    });
    out.truncate(if pk == "Direct" { 6 } else { KIDS });
    out
}

pub(super) fn bar(i: &Item, base: &Base, kid: bool, href: String, id: String) -> BarRow {
    let r = &i.row;
    let pv = if r.visitors > 0 {
        r.revenue_usd / r.visitors as f64
    } else {
        0.0
    };
    let x = base
        .avg
        .filter(|a| *a > 0.0 && r.visitors > 0 && r.revenue_usd > 0.0)
        .map(|a| pv / a);
    let (_, sr) = shares(r, base);
    BarRow {
        id,
        icon: i.icon.clone(),
        name: i.name.clone(),
        sub: i.sub.clone(),
        mono: i.mono,
        kid,
        visitors: group(r.visitors),
        revenue: if base.hide {
            format!("{:.0}%", sr * 100.0)
        } else {
            crate::dashboard::cash(r.revenue_usd)
        },
        per_visitor: if base.hide {
            x.map_or_else(|| "–".into(), |x| format!("{x:.1}x"))
        } else if r.visitors == 0 {
            "–".into()
        } else if r.revenue_usd > 0.0 {
            usd(pv)
        } else {
            "$0".into()
        },
        visit: if kid {
            String::new()
        } else {
            r.avg_visit_secs.map_or_else(|| "–".into(), visit_time)
        },
        earlier: r.visitors == 0 && r.revenue_usd > 0.0,
        small: base.warn_small
            && !kid
            && r.visitors > 0
            && r.visitors < SMALL
            && r.revenue_usd > 0.0,
        ratio: x
            .filter(|_| !base.hide)
            .map(|x| format!("{x:.1}x"))
            .unwrap_or_default(),
        tone: x.map_or("", tone),
        refund: String::new(),
        href,
        kids: Vec::new(),
        copy: String::new(),
        more: false,
        logos: Vec::new(),
        others: 0,
        share: (sr * 100.0).min(100.0),
    }
}

/// Every weekday in order, empty ones included.
pub(super) fn whole_week(mut items: Vec<Item>) -> Vec<Item> {
    if items.is_empty() {
        return items;
    }
    (1..=7)
        .map(|d| d.to_string())
        .map(
            |k| match items.iter().position(|i| i.row.key.as_deref() == Some(&k)) {
                Some(n) => items.swap_remove(n),
                None => item(
                    Tab::Weekday,
                    &BreakdownRow {
                        key: Some(k),
                        label: String::new(),
                        unattributed: false,
                        visitors: 0,
                        payments: 0,
                        customers: 0,
                        refunded: 0,
                        revenue_usd: 0.0,
                        revenue_per_visitor: None,
                        avg_visit_secs: None,
                    },
                ),
            },
        )
        .collect()
}

/// The Hour tab's grid: a row per weekday, a cell per hour.
pub struct Heat {
    /// Hour labels over the columns; empty for the hours left unlabeled.
    pub(crate) labels: Vec<String>,
    pub(crate) rows: Vec<HeatRow>,
    /// Runs of the busiest hours as (first hour, hours), outlined.
    pub(crate) busiest: Vec<(usize, usize)>,
}

pub struct HeatRow {
    pub(crate) day: &'static str,
    pub(crate) cells: Vec<HeatCell>,
}

pub struct HeatCell {
    pub(crate) class: String,
    pub(crate) tip: String,
}

type Cells<T> = [[T; 24]; 7];

/// Visitors and revenue per weekday and hour, from "weekday|hour" rows.
pub(super) fn cells_of(rows: &[BreakdownRow]) -> (Cells<u64>, Cells<f64>) {
    let (mut visitors, mut revenue) = ([[0; 24]; 7], [[0.0; 24]; 7]);
    for r in rows.iter().filter(|r| !r.unattributed) {
        let Some((d, h)) = r.key.as_deref().and_then(|k| k.split_once('|')) else {
            continue;
        };
        if let (Ok(d), Ok(h)) = (d.parse::<usize>(), h.parse::<usize>())
            && (1..=7).contains(&d)
            && h < 24
        {
            visitors[d - 1][h] += r.visitors;
            revenue[d - 1][h] += r.revenue_usd;
        }
    }
    (visitors, revenue)
}

/// The three hours with the most visitors over the week, in clock order.
fn busiest(visitors: &Cells<u64>) -> Vec<usize> {
    let total = |h: usize| visitors.iter().map(|d| d[h]).sum::<u64>();
    let mut hours: Vec<usize> = (0..24).filter(|h| total(*h) > 0).collect();
    hours.sort_by(|a, b| total(*b).cmp(&total(*a)).then(a.cmp(b)));
    let mut top: Vec<usize> = hours.into_iter().take(3).collect();
    top.sort();
    top
}

pub(super) fn heat(visitors: &Cells<u64>, revenue: &Cells<f64>, base: &Base) -> Heat {
    let max = visitors.iter().flatten().copied().max().unwrap_or(1).max(1);
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for h in busiest(visitors) {
        match runs.last_mut() {
            Some(r) if r.0 + r.1 == h => r.1 += 1,
            _ => runs.push((h, 1)),
        }
    }
    Heat {
        labels: (0..24)
            .map(|h| {
                if h % 3 == 0 {
                    format!("{h:02}")
                } else {
                    String::new()
                }
            })
            .collect(),
        rows: WEEKDAYS
            .iter()
            .enumerate()
            .map(|(d, name)| HeatRow {
                day: &name[..3],
                cells: (0..24)
                    .map(|h| {
                        let (v, r) = (visitors[d][h], revenue[d][h]);
                        let class = format!("c s{}", (v * 4).div_ceil(max));
                        let when = format!("{} {h:02}:00", &name[..3]);
                        let tip = if v == 0 {
                            format!("{when}: no visitors")
                        } else if base.hide {
                            format!("{when}: {}", crate::dashboard::plural(v, "visitor"))
                        } else {
                            format!(
                                "{when}: {}, {} revenue, {} per visitor",
                                crate::dashboard::plural(v, "visitor"),
                                money(r),
                                if r > 0.0 {
                                    usd(r / v as f64)
                                } else {
                                    "$0".into()
                                }
                            )
                        };
                        HeatCell { class, tip }
                    })
                    .collect(),
            })
            .collect(),
        busiest: runs,
    }
}

/// "Best time to post: 09:00, 14:00 and 15:00", from the three hours with the most visitors.
pub(super) fn best_hours(rows: &[BreakdownRow]) -> String {
    let hours: Vec<String> = busiest(&cells_of(rows).0)
        .iter()
        .map(|h| format!("{h:02}:00"))
        .collect();
    match hours.as_slice() {
        [] => String::new(),
        [only] => format!("Best time to post: {only}"),
        [head @ .., last] => format!("Best time to post: {} and {last}", head.join(", ")),
    }
}

/// Refunded share of a row's payments, "–" with none refunded.
pub(super) fn refund_rate(r: &BreakdownRow) -> String {
    if r.refunded == 0 || r.payments == 0 {
        return "–".into();
    }
    format!("{:.1}%", r.refunded as f64 / r.payments as f64 * 100.0)
}

fn shares(r: &BreakdownRow, base: &Base) -> (f64, f64) {
    let share = |n: f64, t: f64| if t > 0.0 { n / t } else { 0.0 };
    (
        share(r.visitors as f64, base.visitors as f64),
        share(r.revenue_usd.max(0.0), base.revenue),
    )
}
