use super::*;

#[test]
fn digest_shows_stats_and_channels() {
    let alert = Alert {
        subject: "Yesterday on example.com",
        base: "https://app.virling.com",
        domain: "example.com",
        when: day_name(time::macros::date!(2026 - 11 - 02)),
        kicker: "Daily digest",
        headline: "$120 from 3 sales".into(),
        note: String::new(),
        kpis: vec![
            ("Visitors", "97".into()),
            ("Sales", "3".into()),
            ("Revenue", "$120".into()),
        ],
        rows_title: "Top channels",
        rows: vec![("Organic search".into(), "90 visitors".into(), "$80".into())],
        link: "https://app.virling.com/app/example.com",
        action: "Open the dashboard",
        footer: alerts_footer("example.com"),
        footer_link: ALERTS_LINK,
        settings: "https://app.virling.com/app/example.com/settings#alerts".into(),
    };
    let html = alert.render().unwrap();
    assert!(html.contains("Monday, 2 November"));
    assert!(html.contains("$120 from 3 sales"));
    assert!(html.contains("Organic search"));
    assert!(html.contains("/settings#alerts"));
}

fn row(label: &str, visitors: u64, payments: u64, revenue_usd: f64) -> BreakdownRow {
    BreakdownRow {
        key: Some(label.to_string()),
        label: label.to_string(),
        unattributed: false,
        visitors,
        payments,
        customers: payments,
        refunded: 0,
        revenue_usd,
        revenue_per_visitor: None,
        avg_visit_secs: None,
    }
}

fn totals(visitors: u64, payments: u64, revenue_usd: f64) -> Totals {
    Totals {
        visitors,
        payments,
        revenue_usd,
        ..Default::default()
    }
}

fn headlines(found: Vec<Change>) -> Vec<String> {
    found.into_iter().map(|c| c.headline).collect()
}

#[test]
fn a_normal_day_sends_nothing() {
    let week = totals(700, 14, 1400.0);
    let found = detect(
        &totals(100, 2, 200.0),
        &week,
        &[row("Search", 100, 2, 200.0)],
        &[row("Search", 700, 14, 1400.0)],
        &[row("google.com", 100, 2, 200.0)],
        &[row("google.com", 3000, 60, 6000.0)],
    );
    assert!(found.is_empty());
}

#[test]
fn no_visitors_after_a_busy_week_is_only_a_tracking_alert() {
    let found = detect(
        &totals(0, 0, 0.0),
        &totals(700, 14, 1400.0),
        &[],
        &[row("Search", 700, 14, 1400.0)],
        &[],
        &[],
    );
    assert_eq!(headlines(found), ["Tracking may have stopped"]);
}

#[test]
fn a_quiet_site_is_not_called_broken() {
    assert!(detect(&totals(0, 0, 0.0), &totals(14, 0, 0.0), &[], &[], &[], &[]).is_empty());
}

#[test]
fn revenue_moves_only_count_after_enough_payments() {
    let up = detect(
        &totals(100, 5, 500.0),
        &totals(700, 14, 1400.0),
        &[],
        &[],
        &[],
        &[],
    );
    assert_eq!(headlines(up), ["Revenue is well above usual"]);
    let down = detect(
        &totals(100, 1, 50.0),
        &totals(700, 14, 1400.0),
        &[],
        &[],
        &[],
        &[],
    );
    assert_eq!(headlines(down), ["Revenue is well below usual"]);
    let thin = detect(
        &totals(100, 5, 500.0),
        &totals(700, 3, 300.0),
        &[],
        &[],
        &[],
        &[],
    );
    assert!(thin.is_empty());
}

#[test]
fn channels_spike_and_fall_against_their_usual_day() {
    let week = totals(1400, 0, 0.0);
    let spike = detect(
        &totals(300, 0, 0.0),
        &week,
        &[row("Reddit", 90, 0, 0.0)],
        &[row("Reddit", 140, 0, 0.0)],
        &[],
        &[],
    );
    assert_eq!(headlines(spike), ["Reddit traffic is up sharply"]);
    let fall = detect(
        &totals(100, 0, 0.0),
        &week,
        &[row("Search", 10, 0, 0.0)],
        &[row("Search", 700, 0, 0.0)],
        &[],
        &[],
    );
    assert_eq!(headlines(fall), ["Search traffic is down sharply"]);
}

#[test]
fn a_referrer_is_new_only_with_no_buyers_before() {
    let today = [row("news.site", 12, 1, 49.0)];
    let week = totals(700, 0, 0.0);
    let first = detect(&totals(100, 1, 49.0), &week, &[], &[], &today, &[]);
    assert_eq!(headlines(first), ["news.site sent its first buyer"]);
    let past = [row("news.site", 40, 2, 98.0)];
    assert!(detect(&totals(100, 1, 49.0), &week, &[], &[], &today, &past).is_empty());
}
