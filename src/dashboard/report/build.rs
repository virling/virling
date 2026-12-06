//! The report chart and building the view from a week's data.

use super::*;

/// Days of the week with the revenue chart, its email bars and the best-day sentence.
pub(super) fn chart(
    days: &[DayPoint],
    monday: Date,
    accent: &str,
) -> (String, Vec<DayBar>, String) {
    const NAMES: [(&str, &str); 7] = [
        ("Mon", "Monday"),
        ("Tue", "Tuesday"),
        ("Wed", "Wednesday"),
        ("Thu", "Thursday"),
        ("Fri", "Friday"),
        ("Sat", "Saturday"),
        ("Sun", "Sunday"),
    ];
    let week: Vec<(Date, f64, u64, u64)> = (0..7)
        .map(|i| {
            let date = monday + Duration::days(i);
            days.iter()
                .find(|d| d.date == date)
                .map_or((date, 0.0, 0, 0), |d| {
                    (date, d.revenue_usd.max(0.0), d.visitors, d.payments)
                })
        })
        .collect();
    let rmax = week.iter().map(|d| d.1).fold(0.0, f64::max);
    let vmax = week.iter().map(|d| d.2).max().unwrap_or(0);
    let vmin = week.iter().map(|d| d.2).min().unwrap_or(0);
    let best = (rmax > 0.0)
        .then(|| week.iter().position(|d| d.1 == rmax))
        .flatten();
    let col = 760.0 / 7.0;
    let cx = |i: usize| col / 2.0 + col * i as f64;
    let mut svg = String::from(
        r##"<path d="M0 206H760" style="stroke:var(--rule)" stroke-width="1"></path>"##,
    );
    let mut bars = Vec::new();
    for (i, d) in week.iter().enumerate() {
        let h = if rmax > 0.0 { d.1 / rmax * 148.3 } else { 0.0 };
        if h > 0.0 {
            svg.push_str(&format!(
                r#"<rect x="{:.1}" y="{:.1}" width="56" height="{h:.1}" rx="{:.1}" fill="{accent}" fill-opacity="{}"></rect>"#,
                cx(i) - 28.0,
                206.0 - h,
                h.min(12.0) / 2.0,
                if Some(i) == best { "1" } else { "0.32" }
            ));
        }
        svg.push_str(&format!(
            r##"<text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="13" font-weight="600" style="fill:var(--ink)" font-family="Schibsted Grotesk, sans-serif">{}</text>"##,
            cx(i),
            198.0 - h,
            whole(d.1)
        ));
        bars.push(DayBar {
            name: NAMES[i].0,
            date: super::super::day(d.0),
            revenue: whole(d.1),
            height: (d.1 / rmax.max(1.0) * 120.0).round() as u32,
            best: Some(i) == best,
        });
    }
    if vmax > 0 {
        let y = |v: u64| 206.0 - v as f64 / vmax as f64 * 145.1;
        let points: Vec<String> = week
            .iter()
            .enumerate()
            .map(|(i, d)| format!("{:.1} {:.1}", cx(i), y(d.2)))
            .collect();
        svg.push_str(&format!(
            r##"<path d="M{}" fill="none" style="stroke:var(--visitors)" stroke-width="1.6" stroke-dasharray="4 4"></path>"##,
            points.join(" L")
        ));
        for (i, d) in week.iter().enumerate() {
            svg.push_str(&format!(
                r##"<circle cx="{:.1}" cy="{:.1}" r="3" style="fill:var(--paper);stroke:var(--visitors)" stroke-width="1.6"></circle>"##,
                cx(i),
                y(d.2)
            ));
        }
    }
    for (i, d) in week.iter().enumerate() {
        svg.push_str(&format!(
            r##"<text x="{x:.1}" y="226" text-anchor="middle" font-size="12" style="fill:var(--ink-2)" font-family="Schibsted Grotesk, sans-serif">{}</text><text x="{x:.1}" y="242" text-anchor="middle" font-size="11" fill="#8A909A" font-family="Geist Mono, monospace">{}</text>"##,
            NAMES[i].0,
            super::super::day(d.0),
            x = cx(i)
        ));
    }
    let sentence = match best {
        Some(i) => {
            let d = &week[i];
            let crowd = if vmax == vmin {
                ""
            } else if d.2 == vmin {
                ", on the fewest visitors of the week"
            } else if d.2 == vmax {
                ", on the most visitors of the week"
            } else {
                ""
            };
            format!(
                "{} was the best day: {} from {}{crowd}.",
                NAMES[i].1,
                whole(d.1),
                plural(d.3, "payment")
            )
        }
        None => "No payments came in this week.".into(),
    };
    let label = format!(
        "Revenue per day as bars and visitors per day as a line, Monday {} to Sunday {}. {}",
        super::super::day(monday),
        super::super::day(monday + Duration::days(6)),
        esc(&sentence)
    );
    (
        format!(
            r#"<svg viewBox="0 0 760 250" width="100%" role="img" aria-label="{label}" class="r2-chart">{svg}</svg>"#
        ),
        bars,
        sentence,
    )
}

/// `accent` mixed with white, `alpha` of the way.
pub(super) fn tint(accent: &str, alpha: f64) -> String {
    let c = |i: usize| u8::from_str_radix(accent.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
    let mix = |v: u8| (255.0 - (255.0 - v as f64) * alpha).round() as u8;
    format!("#{:02X}{:02X}{:02X}", mix(c(1)), mix(c(3)), mix(c(5)))
}

/// Up to two initials of a name ("Fieldwork Studio" -> "FS").
pub(super) fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

pub(crate) fn build(site: &str, monday: Date, d: &Data, o: &Options) -> ReportView {
    let r = &d.report;
    let (cur, prev) = (&r.overview.current, &r.overview.previous);
    let avg = per_visitor(cur);
    let accent = if o.brand.accent.is_empty() {
        DEFAULT_ACCENT.to_string()
    } else {
        o.brand.accent.to_ascii_uppercase()
    };
    let totals = (cur.visitors as f64, cur.revenue_usd);
    let srcs = sources(&d.sources);
    let mut source_rows: Vec<Row> = srcs
        .iter()
        .map(|s| {
            row(
                s.icon(18),
                s.label(),
                s.kind(),
                false,
                s.visitors,
                s.revenue,
                avg,
                totals,
            )
        })
        .collect();
    let mut landing: Vec<BreakdownRow> = r
        .landing_pages
        .iter()
        .filter(|p| !p.unattributed && p.key.is_some())
        .cloned()
        .collect();
    sort_rows(&mut landing);
    let mut page_rows: Vec<Row> = landing
        .iter()
        .take(PAGE_ROWS)
        .map(|p| {
            row(
                (String::new(), String::new()),
                p.label.clone(),
                format!(
                    "{} of visitors landed here",
                    pct(p.visitors as f64, cur.visitors as f64)
                ),
                true,
                p.visitors,
                p.revenue_usd,
                avg,
                totals,
            )
        })
        .collect();
    let scale = source_rows
        .iter()
        .chain(&page_rows)
        .map(|r| r.vw.max(r.rw))
        .fold(0.0, f64::max);
    for r in source_rows.iter_mut().chain(page_rows.iter_mut()) {
        if scale > 0.0 {
            r.vw = r.vw / scale * 100.0;
            r.rw = r.rw / scale * 100.0;
        }
    }
    let (svg, days, best_day) = chart(&r.days, monday, &accent);
    let (lost_usd, lost_payments) = r
        .channels
        .iter()
        .filter(|c| c.unattributed)
        .fold((0.0, 0), |(u, n), c| (u + c.revenue_usd, n + c.payments));
    let mut credit = format!(
        "Each payment is credited to the {} within {} days.",
        if o.model == "first_touch" {
            "first visit"
        } else {
            "last non-direct visit"
        },
        o.window_days
    );
    if lost_payments > 0 {
        credit.push_str(&format!(
            " {} from {} had no matched visit, so it counts in the total but in no source.",
            money(lost_usd),
            plural(lost_payments, "payment")
        ));
    }
    ReportView {
        agency: o.brand.agency_name.clone(),
        initials: initials(&o.brand.agency_name),
        logo: o.brand.logo_url.clone(),
        tint: tint(&accent, 0.32),
        accent,
        site: site.to_string(),
        week: week_label(monday),
        week_short: week_short(monday),
        headline: headline(cur, prev, &r.channels),
        subline: subline(&srcs),
        kpis: kpis(cur, prev),
        chart: svg,
        days,
        best_day,
        avg_note: avg.map_or_else(String::new, |a| {
            format!(
                "Per visitor is compared with your average of {}. Green means a source pays better than average.",
                usd(a)
            )
        }),
        insights: [
            working(&srcs, avg),
            not_paying(&srcs, avg),
            best_page(&landing, &d.prev_pages, avg),
        ]
        .into_iter()
        .flatten()
        .collect(),
        verdicts: crate::verdict::verdicts(&r.channels, &d.prev_channels),
        segment: String::new(),
        sources: source_rows,
        pages: page_rows,
        note: o.note.to_string(),
        editable: o.editable,
        personal: o.personal,
        footer: o.brand.footer.clone(),
        credit,
        powered_by: o.brand.powered_by,
    }
}

/// Attribution model and window of a site.
pub(crate) async fn attribution(
    state: &AppState,
    site_id: &str,
) -> Result<(String, i64), StatusCode> {
    sqlx::query_as("SELECT attribution_model, window_days FROM sites WHERE id = ?")
        .bind(site_id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
}

/// The report of one week of `site`, as the client sees it unless `editable`.
pub(crate) async fn view(
    state: &AppState,
    site: &Site,
    monday: Date,
    editable: bool,
) -> Result<ReportView, StatusCode> {
    let (agency, _) = schedule::owner(&state.db, &site.id)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let (brand, note) = if agency {
        let brand = settings::brand(&state.db, &site.id)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let (_, note) = schedule::load(&state.db, &site.id)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        (brand, note)
    } else {
        let brand = Brand {
            powered_by: false,
            ..Brand::default()
        };
        (brand, String::new())
    };
    let (model, window_days) = attribution(state, &site.id).await?;
    let segment = super::super::segments::of_report(&state.db, &site.id)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let (name, filters) = segment.map(|s| (s.name, s.filters)).unwrap_or_default();
    let d = data(
        state,
        week_period(monday, &site.timezone),
        &site.id,
        filters,
    )
    .await?;
    let mut view = build(
        &site.domain,
        monday,
        &d,
        &Options {
            brand: &brand,
            note: &note,
            model: &model,
            window_days,
            editable: editable && agency,
            personal: !agency,
        },
    );
    view.segment = name;
    Ok(view)
}
