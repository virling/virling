use time::macros::date;

use super::super::daterange::preset;
use super::kpis::{kpis, pre};
use super::matching::{matching, unmatched_line};
use super::share::og;
use super::*;

#[test]
fn new_customers_are_counted_since_the_range_start() {
    let t = Totals {
        new_customers: 2,
        ..Default::default()
    };
    // The script went live Oct 18 (Asia/Kolkata), the payments synced from Oct 14, the range is 7 days.
    let k = kpis(
        &t,
        &Totals::default(),
        None,
        "",
        true,
        true,
        Some(date!(2026 - 10 - 18)),
        preset("7d", date!(2026 - 10 - 18), None).unwrap().0,
        Some(false),
    );
    let new = k.iter().find(|k| k.label == "New customers").unwrap();
    assert_eq!(new.note, "since Oct 12");
}

#[test]
fn the_hatch_never_covers_a_day_with_data() {
    let p = Period {
        from: date!(2026 - 10 - 12),
        to: date!(2026 - 10 - 18),
        tz: "Asia/Kolkata".into(),
    };
    let mut days: Vec<DayPoint> = (0..7)
        .map(|i| DayPoint {
            date: p.from + time::Duration::days(i),
            visitors: 0,
            payments: 0,
            customers: 0,
            revenue_usd: 0.0,
            converted: 0,
            matched_revenue_usd: 0.0,
            conversion: None,
            revenue_per_visitor: None,
            hour: None,
            by_channel: Vec::new(),
        })
        .collect();
    let live = Some(date!(2026 - 10 - 18));
    assert_eq!(
        pre(&p, live, &days),
        Some((
            6.0 / 7.0,
            "Not tracking yet. Script went live Oct 18.".into()
        ))
    );
    days[2].payments = 2;
    days[2].revenue_usd = 2.98;
    assert_eq!(
        pre(&p, live, &days),
        Some((2.0 / 7.0, "Not tracking yet. First payment Oct 14.".into()))
    );
    assert_eq!(pre(&p, None, &days).unwrap().0, 2.0 / 7.0);
    days[0].visitors = 1;
    assert_eq!(pre(&p, live, &days), None);
}

#[test]
fn revenue_follows_the_provider_connection() {
    let note = |sync: Option<bool>| {
        let k = kpis(
            &Totals::default(),
            &Totals::default(),
            None,
            "",
            true,
            true,
            None,
            date!(2026 - 10 - 12),
            sync,
        );
        k.into_iter().find(|k| k.label == "Revenue").unwrap().note
    };
    assert_eq!(note(None), "connect payments to see revenue");
    assert_eq!(note(Some(true)), "Syncing payments…");
    assert_eq!(note(Some(false)), "no payments in this range");
    let m = matching(&[], Some(true), "x.com", 30);
    assert!(m.connected && m.syncing);
    assert_eq!(m.title, "Syncing payments…");
    let m = matching(&[], Some(false), "x.com", 30);
    assert!(m.connected && !m.syncing);
    assert_eq!(m.label, "No payments yet");
}

#[test]
fn previews_hide_amounts_when_asked() {
    let t = Totals {
        visitors: 1200,
        revenue_usd: 480.0,
        ..Default::default()
    };
    let (title, desc) = og("x.com", &t, "Last 30 days", false);
    assert_eq!(title, "x.com revenue dashboard");
    assert!(desc.starts_with("$480 in revenue from 1,200 visitors in the last 30 days."));
    let (_, desc) = og("x.com", &t, "Last 30 days", true);
    assert!(desc.starts_with("1,200 visitors in the last 30 days.") && !desc.contains('$'));
}

#[test]
fn matching_counts_and_fixes() {
    let split = [ProviderSplit {
        provider: "stripe".into(),
        first_payments: 20,
        renewals: 30,
        no_visitor: 2,
        unseen: 1,
        ..Default::default()
    }];
    let m = matching(&split, Some(false), "x.com", 30);
    assert_eq!((m.bold.as_str(), m.label.as_str()), ("94%", " matched"));
    assert_eq!(m.fixes.len(), 2);
    assert_eq!(
        m.fixes[0].code,
        "client_reference_id: req.cookies.virling_vid"
    );
    assert!(m.fixes[1].code.is_empty());
    assert!(!matching(&[], None, "x.com", 30).connected);
}

#[test]
fn unmatched_line_gives_share_and_reasons() {
    let split = [ProviderSplit {
        no_visitor: 2,
        unseen: 1,
        ..Default::default()
    }];
    let t = Totals {
        revenue_usd: 200.0,
        matched_revenue_usd: 120.0,
        ..Default::default()
    };
    assert_eq!(
        unmatched_line(&t, 50.0, &split, 30),
        "75% of revenue is matched to a visit. 2 payments had no visitor ID, 1 payment had no visit in the 30 days before paying."
    );
    assert_eq!(unmatched_line(&t, 0.0, &split, 30), "");
    assert_eq!(unmatched_line(&Totals::default(), 0.0, &[], 30), "");
}
