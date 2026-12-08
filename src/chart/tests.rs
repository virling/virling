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

#[test]
fn fixed_prints_like_std() {
    let mut vals = vec![
        0.0,
        -0.0,
        -0.04,
        0.05,
        0.15,
        0.25,
        0.125,
        2.675,
        999.95,
        1e12,
        f64::NAN,
    ];
    vals.extend((0..200_000).map(|i| i as f64 * 0.0005 + (i % 7) as f64 / 3.0));
    for v in vals {
        for d in 1..=3 {
            assert_eq!(format!("{:.*}", d, Fixed(v)), format!("{v:.*}", d), "{v}");
        }
    }
}
