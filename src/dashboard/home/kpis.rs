//! The KPI tiles and the "not tracking yet" hatch.

use super::matching::SYNCING;
use super::*;

pub(super) fn kpi(
    label: &'static str,
    value: String,
    delta: String,
    tone: &'static str,
    note: String,
) -> Kpi {
    Kpi {
        label,
        value,
        delta,
        tone,
        note,
        key: "",
        href: String::new(),
        spark: String::new(),
        area: String::new(),
        tips: Vec::new(),
        dates: (String::new(), String::new()),
        on: false,
    }
}

fn pv_text(t: &Totals) -> String {
    t.revenue_per_visitor.map_or_else(|| "–".into(), usd)
}

fn time_text(t: &Totals) -> String {
    t.avg_visit_secs.map_or_else(|| "–".into(), visit_time)
}

/// KPI tiles: against the previous period, the whole site when filtered, or early-data notes on a new site.
#[allow(clippy::too_many_arguments)]
pub(super) fn kpis(
    cur: &Totals,
    prev: &Totals,
    all: Option<&Totals>,
    filter_label: &str,
    compare: bool,
    young: bool,
    since: Option<Date>,
    start: Date,
    sync: Option<bool>,
) -> Vec<Kpi> {
    let pct = |t: &Totals| {
        t.conversion
            .map_or_else(|| "–".into(), |c| format!("{:.1}%", c * 100.0))
    };
    if let Some(all) = all {
        let share = |a: f64, b: f64| {
            if b > 0.0 {
                format!("{:.0}%", a / b * 100.0)
            } else {
                String::new()
            }
        };
        let times = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (Some(a), Some(b)) if b > 0.0 => Some(a / b),
            _ => None,
        };
        let x = times(cur.revenue_per_visitor, all.revenue_per_visitor);
        let cx = times(cur.conversion, all.conversion);
        return vec![
            kpi(
                "Revenue",
                money(cur.revenue_usd),
                share(cur.revenue_usd, all.revenue_usd),
                "flat",
                "of revenue".into(),
            ),
            kpi(
                "Revenue per visitor",
                pv_text(cur),
                x.map(|x| format!("{x:.1}x")).unwrap_or_default(),
                x.map_or("", cards::tone),
                all.revenue_per_visitor
                    .map(|a| format!("your average of {}", usd(a)))
                    .unwrap_or_default(),
            ),
            kpi(
                "New customers",
                group(cur.new_customers),
                String::new(),
                "",
                format!("credited to {filter_label}"),
            ),
            kpi(
                "Visitors",
                group(cur.visitors),
                share(cur.visitors as f64, all.visitors as f64),
                "flat",
                "of all visitors".into(),
            ),
            kpi(
                "Conversion",
                pct(cur),
                cx.map(|x| format!("{x:.1}x")).unwrap_or_default(),
                cx.map_or("", cards::tone),
                all.conversion
                    .map(|a| format!("your average of {:.1}%", a * 100.0))
                    .unwrap_or_default(),
            ),
            kpi(
                "Avg visit time",
                time_text(cur),
                String::new(),
                "",
                all.avg_visit_secs
                    .map(|a| format!("your average of {}", visit_time(a)))
                    .unwrap_or_default(),
            ),
        ];
    }
    if young {
        let since_txt = since.map(day).unwrap_or_default();
        let mut tiles = vec![
            kpi(
                "Revenue",
                money(cur.revenue_usd),
                String::new(),
                "",
                match sync {
                    _ if cur.payments > 0 => format!("from {}", plural(cur.payments, "payment")),
                    None => "connect payments to see revenue".into(),
                    Some(true) => SYNCING.into(),
                    Some(false) => "no payments in this range".into(),
                },
            ),
            kpi(
                "Revenue per visitor",
                pv_text(cur),
                if cur.revenue_per_visitor.is_some() {
                    "Early".into()
                } else {
                    String::new()
                },
                "flat",
                if cur.revenue_per_visitor.is_some() {
                    "settles after about 100 visitors".into()
                } else {
                    "needs visits and payments".into()
                },
            ),
            kpi(
                "New customers",
                group(cur.new_customers),
                String::new(),
                "",
                if cur.new_customers > 0 {
                    format!("since {}", day(start))
                } else {
                    "none yet".into()
                },
            ),
            kpi(
                "Visitors",
                group(cur.visitors),
                String::new(),
                "",
                if since_txt.is_empty() {
                    "waiting for the first visit".into()
                } else {
                    format!("since the script went live {since_txt}")
                },
            ),
            kpi(
                "Conversion",
                pct(cur),
                String::new(),
                "",
                if cur.conversion.is_some() {
                    "of visitors paid".into()
                } else {
                    "needs visits and payments".into()
                },
            ),
            kpi(
                "Avg visit time",
                time_text(cur),
                String::new(),
                "",
                "visits with 2 or more events".into(),
            ),
        ];
        if sync.is_none() && cur.payments == 0 {
            let revenue = tiles.remove(0);
            tiles.retain(|k| matches!(k.label, "Visitors" | "Avg visit time"));
            tiles.push(revenue);
        }
        return tiles;
    }
    let d = |c: Option<f64>, p: Option<f64>| {
        if compare {
            delta(c, p)
        } else {
            ("", String::new())
        }
    };
    let dc = |c: u64, p: u64| {
        if compare {
            count_delta(c, p)
        } else {
            ("", String::new())
        }
    };
    let from = |text: String| {
        if compare {
            format!("vs {text} last period")
        } else {
            String::new()
        }
    };
    let tile = |label, value, (tone, delta): (&'static str, String), note| {
        kpi(label, value, delta, tone, note)
    };
    vec![
        tile(
            "Revenue",
            money(cur.revenue_usd),
            d(Some(cur.revenue_usd), Some(prev.revenue_usd)),
            from(money(prev.revenue_usd)),
        ),
        tile(
            "Revenue per visitor",
            pv_text(cur),
            d(cur.revenue_per_visitor, prev.revenue_per_visitor),
            prev.revenue_per_visitor
                .map(|p| from(usd(p)))
                .unwrap_or_default(),
        ),
        tile(
            "New customers",
            group(cur.new_customers),
            dc(cur.new_customers, prev.new_customers),
            from(group(prev.new_customers)),
        ),
        tile(
            "Visitors",
            group(cur.visitors),
            dc(cur.visitors, prev.visitors),
            from(group(prev.visitors)),
        ),
        tile(
            "Conversion",
            pct(cur),
            d(cur.conversion, prev.conversion),
            match (cur.conversion, prev.conversion) {
                (None, _) if cur.visitors == 0 => "no visits in this range".into(),
                (None, _) => "none matched to a payment yet".into(),
                (_, Some(_)) => from(pct(prev)),
                _ => "of visitors paid".into(),
            },
        ),
        tile(
            "Avg visit time",
            time_text(cur),
            d(cur.avg_visit_secs, prev.avg_visit_secs),
            prev.avg_visit_secs
                .map(|p| from(visit_time(p)))
                .unwrap_or_default(),
        ),
    ]
}

/// Days before `first` and before any day with data, as a share of the period, for the "not tracking yet" hatch.
pub(super) fn pre(p: &Period, first: Option<Date>, days: &[DayPoint]) -> Option<(f64, String)> {
    let data = days
        .iter()
        .find(|d| d.visitors > 0 || d.payments > 0)
        .map(|d| d.date);
    let start = first.into_iter().chain(data).min();
    let days = ((p.to - p.from).whole_days() + 1) as f64;
    match start {
        None => Some((
            1.0,
            "Revenue per day shows up here after the first visit and payment.".into(),
        )),
        Some(f) if f > p.from && f <= p.to => Some((
            (f - p.from).whole_days() as f64 / days,
            if Some(f) == first {
                format!("Not tracking yet. Script went live {}.", day(f))
            } else {
                format!("Not tracking yet. First payment {}.", day(f))
            },
        )),
        _ => None,
    }
}
