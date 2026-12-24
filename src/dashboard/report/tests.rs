use time::macros::date;

use super::*;

fn row(key: &str, visitors: u64, revenue: f64) -> BreakdownRow {
    BreakdownRow {
        key: Some(key.into()),
        label: key.into(),
        unattributed: false,
        visitors,
        payments: 1,
        customers: 1,
        refunded: 0,
        revenue_usd: revenue,
        revenue_per_visitor: (visitors > 0).then_some(revenue / visitors as f64),
        avg_visit_secs: None,
    }
}

fn design_sources() -> Vec<BreakdownRow> {
    vec![
        row("AI|chatgpt.com", 122, 412.0),
        row("Organic search|google.com", 284, 398.0),
        row("Direct|", 210, 205.0),
        row("AI|claude.ai", 46, 151.0),
        row("Organic search|bing.com", 22, 72.0),
        row("AI|perplexity.ai", 38, 64.0),
        row("Social|x.com", 61, 15.0),
        row("Referral|a.dev", 20, 30.0),
        row("Referral|b.dev", 15, 20.0),
        row("Referral|c.dev", 14, 14.0),
        row("Referral|d.dev", 12, 10.0),
        row("Referral|e.dev", 8, 8.0),
    ]
}

#[test]
fn weeks_run_monday_to_sunday() {
    assert_eq!(week_start(date!(2026 - 10 - 16)), date!(2026 - 10 - 12));
    assert_eq!(week_start(date!(2026 - 10 - 12)), date!(2026 - 10 - 12));
    assert_eq!(week_start(date!(2026 - 10 - 18)), date!(2026 - 10 - 12));
    assert_eq!(last_week(date!(2026 - 10 - 16)), date!(2026 - 10 - 05));
    assert_eq!(last_week(date!(2026 - 10 - 12)), date!(2026 - 10 - 05));
    let today = date!(2026 - 10 - 16);
    assert_eq!(pick_week(today, None), date!(2026 - 10 - 05));
    assert_eq!(pick_week(today, Some("2026-09-30")), date!(2026 - 09 - 28));
    assert_eq!(pick_week(today, Some("2026-10-13")), date!(2026 - 10 - 05));
    assert_eq!(pick_week(today, Some("nope")), date!(2026 - 10 - 05));
    assert_eq!(
        week_label(date!(2026 - 10 - 05)),
        "Mon Oct 5 to Sun Oct 11, 2026"
    );
    assert_eq!(
        week_label(date!(2026 - 12 - 28)),
        "Mon Dec 28, 2026 to Sun Jan 3, 2027"
    );
    let p = week_period(date!(2026 - 10 - 05), "UTC");
    assert_eq!(
        (p.from, p.to),
        (date!(2026 - 10 - 05), date!(2026 - 10 - 11))
    );
    assert_eq!(p.previous().from, date!(2026 - 09 - 28));
    let opts = week_opts(today, date!(2026 - 09 - 28), "/r/t");
    assert_eq!(opts[0].href, "/r/t");
    assert_eq!(opts[1].href, "/r/t?week=2026-09-28");
    assert!(opts[1].on && !opts[0].on);
}

#[test]
fn small_referrers_fold_into_other_sites() {
    let s = sources(&design_sources());
    let labels: Vec<String> = s.iter().map(|s| s.label()).collect();
    assert_eq!(
        labels,
        [
            "chatgpt.com",
            "google.com",
            "Direct",
            "claude.ai",
            "Other sites",
            "bing.com",
            "perplexity.ai",
            "x.com"
        ]
    );
    assert_eq!(s[4].kind(), "5 smaller referrers");
    assert_eq!((s[4].visitors, s[4].revenue), (69, 82.0));
    assert_eq!(s[2].kind(), "Typed or bookmarked");
    assert_eq!(s[0].kind(), "AI assistant");
    assert_eq!(
        sources(&design_sources()[..8]).len(),
        8,
        "one extra is not folded"
    );
}

#[test]
fn insights_say_only_what_holds() {
    let s = sources(&design_sources());
    let avg = Some(1.72);
    let w = working(&s, avg).unwrap();
    assert_eq!(w.title, "ChatGPT answers");
    assert_eq!(
        w.text,
        "122 visitors brought $412. That's $3.38 per visitor, twice your average."
    );
    let n = not_paying(&s, avg).unwrap();
    assert_eq!(n.title, "Posts on x.com");
    assert_eq!(
        n.text,
        "61 visitors brought $15. That's $0.25 per visitor, 0.1x your average."
    );
    let pages = [
        row("/compare", 112, 268.0),
        row("/blog/late-payment-email-templates", 71, 186.0),
        row("/pricing", 150, 164.0),
    ];
    let b = best_page(&pages, &[row("/compare", 90, 100.0)], avg).unwrap();
    assert_eq!(b.title, "/blog/late-payment-email-templates");
    assert_eq!(b.text, "$2.62 per visitor in its first week.");
    let b = best_page(&pages, &pages, avg).unwrap();
    assert_eq!(b.text, "$2.62 per visitor, 1.5x your average.");

    let even = sources(&[
        row("AI|chatgpt.com", 100, 172.0),
        row("Social|x.com", 100, 150.0),
    ]);
    assert!(
        working(&even, avg).is_none(),
        "nobody pays 1.15x the average"
    );
    assert!(
        not_paying(&even, avg).is_none(),
        "nobody pays half the average"
    );
    assert!(working(&s, None).is_none() && best_page(&pages, &[], None).is_none());
    let small = sources(&[row("Organic search|bing.com", 22, 72.0)]);
    assert!(working(&small, avg).is_none(), "small samples stay out");
    let direct = sources(&[row("Direct|", 200, 10.0)]);
    assert!(
        not_paying(&direct, avg).is_none(),
        "direct can't be acted on"
    );
}

#[test]
fn sentences_follow_the_numbers() {
    let cur = Totals {
        visitors: 852,
        revenue_usd: 1467.0,
        new_customers: 38,
        matched_payments: 30,
        revenue_per_visitor: Some(1.72),
        ..Totals::default()
    };
    let prev = Totals {
        visitors: 906,
        revenue_usd: 1310.0,
        new_customers: 35,
        revenue_per_visitor: Some(1.45),
        ..Totals::default()
    };
    let channels = [
        row("AI", 206, 627.0),
        row("Organic search", 306, 470.0),
        row("Direct", 210, 205.0),
    ];
    assert_eq!(
        headline(&cur, &prev, &channels),
        "Revenue rose 12% to $1,467. AI assistants sent 24% of visitors and 43% of the money."
    );
    assert_eq!(
        subline(&sources(&design_sources())),
        "ChatGPT was your top revenue source this week, ahead of Google, with under half the visitors."
    );
    let k = kpis(&cur, &prev);
    assert_eq!((k[0].change.as_str(), k[0].tone), ("+12%", "up"));
    assert_eq!(k[0].note, "from $1,310");
    assert_eq!(
        (k[1].change.as_str(), k[1].note.as_str()),
        ("+9%", "from 35")
    );
    assert_eq!(
        (k[2].value.as_str(), k[2].change.as_str()),
        ("$1.72", "+19%")
    );
    assert_eq!((k[3].change.as_str(), k[3].tone), ("-6%", "quiet"));
    assert_eq!(k[3].note, "fewer visitors, more money");
    let flat = Totals::default();
    assert_eq!(
        headline(&flat, &flat, &[]),
        "No visits or payments this week."
    );
    let k = kpis(&flat, &flat);
    assert_eq!(k[0].note, "none the week before");
    assert_eq!(k[2].note, "no visitors this week");
}

#[test]
fn chart_names_the_best_day() {
    let monday = date!(2026 - 10 - 05);
    let day = |i: i64, visitors: u64, revenue: f64, payments: u64| DayPoint {
        date: monday + Duration::days(i),
        visitors,
        payments,
        customers: payments,
        revenue_usd: revenue,
        converted: 0,
        matched_revenue_usd: 0.0,
        conversion: None,
        revenue_per_visitor: None,
        hour: None,
        by_channel: Vec::new(),
    };
    let days = [
        day(0, 130, 73.0, 2),
        day(1, 140, 191.0, 4),
        day(2, 100, 0.0, 0),
        day(3, 70, 417.0, 9),
        day(4, 120, 0.0, 0),
        day(5, 110, 0.0, 0),
        day(6, 140, 217.0, 5),
    ];
    let (svg, bars, sentence) = chart(&days, monday, "#E8471C");
    assert_eq!(
        sentence,
        "Thursday was the best day: $417 from 9 payments, on the fewest visitors of the week."
    );
    assert!(svg.contains(r#"fill-opacity="1""#) && svg.contains(">$0<"));
    assert_eq!(bars.len(), 7);
    assert!(bars[3].best && bars[3].height == 120 && bars[2].height == 0);
    assert_eq!(tint("#E8471C", 0.32), "#F8C4B6");
    assert_eq!(initials("Fieldwork Studio"), "FS");
}
