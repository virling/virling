use time::macros::datetime;

use super::*;
use crate::events::{DuckStore, Event, EventStore, Payment};
use crate::providers::Subscription;

const NOW: OffsetDateTime = datetime!(2026-10-16 12:00 UTC);

fn customer() -> Customer {
    Customer {
        first: NOW - Duration::days(45),
        first_payment_usd: 10.0,
        net_usd: 10.0,
        refunded_usd: 0.0,
        any_refund: false,
        last_kept: Some(NOW - Duration::days(45)),
        gap: None,
        subscribed: None,
        unattributed: false,
        channel: Some("Social".into()),
        referrer_host: Some("x.com".into()),
        campaign: None,
        in_range: true,
        payments: 1,
        first_source: Some("x.com".into()),
    }
}

#[test]
fn still_paying_trusts_the_provider_then_payment_recency() {
    let days = |n| Some(NOW - Duration::days(n));
    let c = Customer {
        last_kept: days(36),
        ..customer()
    };
    assert!(c.still_paying(NOW), "monthly within interval plus grace");
    let c = Customer {
        last_kept: days(38),
        ..customer()
    };
    assert!(!c.still_paying(NOW));
    let c = Customer {
        last_kept: days(38),
        subscribed: Some(true),
        ..customer()
    };
    assert!(c.still_paying(NOW), "a live subscription wins");
    let c = Customer {
        last_kept: days(1),
        subscribed: Some(false),
        ..customer()
    };
    assert!(!c.still_paying(NOW), "a cancelled subscription wins");
    let c = Customer {
        last_kept: days(300),
        gap: Some(Duration::days(365)),
        ..customer()
    };
    assert!(c.still_paying(NOW), "yearly interval from the payment gap");
    let c = Customer {
        last_kept: None,
        ..customer()
    };
    assert!(!c.still_paying(NOW), "every payment refunded");
}

#[test]
fn churn_window_edges() {
    let at = |n: i64| Customer {
        first: NOW - Duration::days(n),
        last_kept: Some(NOW - Duration::days(n)),
        ..customer()
    };
    assert!(at(30).in_churn_cohort(NOW));
    assert!(!at(60).in_churn_cohort(NOW));
    assert!(at(59).in_churn_cohort(NOW));
    assert!(!at(29).in_churn_cohort(NOW));
    assert!(
        at(30).churned(NOW),
        "the first payment itself is not activity"
    );
    let renewed = Customer {
        last_kept: Some(NOW - Duration::days(30) + Duration::seconds(1)),
        ..at(45)
    };
    assert!(!renewed.churned(NOW));
    let live = Customer {
        subscribed: Some(true),
        ..at(45)
    };
    assert!(!live.churned(NOW));
}

fn row(label: &str, customers: u64, still: u64, avg: f64) -> RetentionRow {
    RetentionRow {
        key: Some(label.into()),
        label: label.into(),
        customers,
        still_paying: still,
        avg_ltv_usd: Some(avg),
        ..Default::default()
    }
}

fn report(rows: Vec<RetentionRow>, day_one: bool) -> Retention {
    let total = RetentionRow {
        customers: rows.iter().map(|r| r.customers).sum(),
        still_paying: rows.iter().map(|r| r.still_paying).sum(),
        ..Default::default()
    };
    let rows = shares(rows, &total);
    Retention {
        days_of_data: if day_one { 20 } else { 200 },
        day_one,
        total,
        channels: Vec::new(),
        referrers: rows,
        campaigns: Vec::new(),
        sources: Vec::new(),
        headline: None,
        status_sources: Vec::new(),
    }
}

#[test]
fn headline_picks_the_biggest_true_gap() {
    let r = report(
        vec![
            row("X", 60, 5, 20.0),
            row("Hacker News", 30, 12, 90.0),
            row("Google", 10, 3, 40.0),
        ],
        false,
    );
    assert_eq!(
        headline(&r).as_deref(),
        Some("X sent 60% of your customers but only 25% of the ones still paying.")
    );
    let r = report(
        vec![
            row("X", 50, 18, 20.0),
            row("Hacker News", 40, 2, 90.0),
            row("Google", 10, 0, 40.0),
        ],
        false,
    );
    assert_eq!(
        headline(&r).as_deref(),
        Some("X sent 50% of your customers but 90% of the ones still paying.")
    );
}

#[test]
fn headline_falls_back_to_ltv_and_hides_when_thin() {
    let even = vec![
        row("X", 40, 10, 20.0),
        row("Hacker News", 30, 8, 64.0),
        row("Google", 30, 7, 30.0),
    ];
    assert_eq!(
        headline(&report(even.clone(), false)).as_deref(),
        Some("A customer from Hacker News is worth 3.2x one from X so far.")
    );
    assert_eq!(headline(&report(even, true)), None, "LTV waits on day one");
    let thin = vec![row("X", 12, 1, 20.0), row("Hacker News", 3, 3, 90.0)];
    assert_eq!(headline(&report(thin, false)), None);
}

fn store() -> (tempfile::TempDir, DuckStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    (dir, store)
}

fn visit(visitor: &str, ts: OffsetDateTime, host: &str, channel: &str) -> Event {
    Event {
        site_id: "s".into(),
        ts,
        visitor_id: visitor.into(),
        session_id: format!("{visitor}-{}", ts.unix_timestamp()),
        kind: "pageview".into(),
        name: None,
        path: "/".into(),
        referrer_host: Some(host.into()),
        utm_source: None,
        utm_medium: None,
        utm_campaign: Some("launch".into()),
        utm_content: None,
        utm_term: None,
        channel: channel.into(),
        country: None,
        device: "Desktop".into(),
        browser: "Firefox".into(),
        os: "macOS".into(),
        region: None,
        city: None,
        host: None,
        language: None,
        direct: None,
    }
}

fn pay(id: &str, customer: &str, visitor: Option<&str>, days_ago: i64, refunded: i64) -> Payment {
    Payment {
        site_id: "s".into(),
        provider: "stripe".into(),
        provider_payment_id: id.into(),
        ts: NOW - Duration::days(days_ago),
        amount: 1000,
        currency: "usd".into(),
        amount_usd: Some(10.0),
        refunded,
        status: match refunded {
            0 => "paid",
            1000 => "refunded",
            _ => "partially_refunded",
        }
        .into(),
        visitor_id: visitor.map(Into::into),
        customer_id: Some(customer.into()),
        is_renewal: false,
        plan: None,
    }
}

fn renewal(p: Payment) -> Payment {
    Payment {
        is_renewal: true,
        ..p
    }
}

fn period() -> Period {
    Period {
        from: (NOW - Duration::days(89)).date(),
        to: NOW.date(),
        tz: "UTC".into(),
    }
}

#[test]
fn ltv_is_net_of_refunds_and_renewals_stay_with_the_first_channel() {
    let (_d, store) = store();
    store
        .insert_events(&[
            visit(
                "v_hn",
                NOW - Duration::days(81),
                "news.ycombinator.com",
                "Social",
            ),
            visit("v_x", NOW - Duration::days(81), "x.com", "Social"),
            visit(
                "v_hn",
                NOW - Duration::days(21),
                "www.google.com",
                "Organic search",
            ),
        ])
        .unwrap();
    store
        .upsert_payments(&[
            pay("a1", "cus_hn", Some("v_hn"), 80, 0),
            renewal(pay("a2", "cus_hn", None, 50, 1000)),
            renewal(pay("a3", "cus_hn", Some("v_hn"), 20, 500)),
            pay("b1", "cus_x", Some("v_x"), 80, 0),
            renewal(pay("old", "cus_old", None, 10, 0)),
        ])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 30)
        .unwrap();
    let r = store.retention("s", &period(), NOW).unwrap();
    assert_eq!(
        r.total.customers, 2,
        "a customer first seen on a renewal is not acquired here"
    );
    let hn = r
        .referrers
        .iter()
        .find(|x| x.label == "Hacker News")
        .unwrap();
    assert_eq!((hn.customers, hn.still_paying), (1, 1));
    assert!((hn.net_ltv_usd - 15.0).abs() < 1e-9, "{hn:?}");
    assert!((hn.refunded_usd - 15.0).abs() < 1e-9);
    assert!((hn.first_payment_usd - 10.0).abs() < 1e-9);
    assert_eq!(hn.refund_rate, Some(1.0));
    assert!(r.referrers.iter().all(|x| x.label != "Google"));
    let x = r.referrers.iter().find(|x| x.label == "X").unwrap();
    assert_eq!((x.customers, x.still_paying, x.net_ltv_usd), (1, 0, 10.0));
    assert_eq!(x.refund_rate, Some(0.0));
    assert_eq!(r.channels.len(), 1);
    assert_eq!(r.channels[0].customers, 2);
    assert_eq!(r.channels[0].share_still_paying, Some(1.0));
    assert_eq!(r.campaigns[0].label, "launch");
    assert_eq!(
        r.status_sources,
        [StatusSource {
            provider: "stripe".into(),
            subscription_status: false
        }]
    );
    assert_eq!((r.days_of_data, r.day_one), (80, false));
}

#[test]
fn subscription_status_overrides_payment_recency() {
    let (_d, store) = store();
    store
        .upsert_payments(&[
            pay("a1", "cus_live", None, 45, 0),
            pay("b1", "cus_cancelled", None, 45, 0),
            renewal(pay("b2", "cus_cancelled", None, 15, 0)),
            pay("c1", "cus_grace", None, 45, 0),
            pay("d1", "cus_ended", None, 45, 0),
            pay("e1", "cus_refunded", None, 40, 1000),
        ])
        .unwrap();
    let sub = |id: &str, customer: &str, live: bool, ends: Option<i64>| Subscription {
        subscription_id: id.into(),
        customer_id: customer.into(),
        status: "x".into(),
        live,
        ends_at: ends.map(|d| NOW + Duration::days(d)),
        amount: None,
        currency: None,
        interval: None,
        interval_count: 1,
        mrr_usd: None,
    };
    store
        .replace_subscriptions(
            "s",
            "stripe",
            &[
                sub("s1", "cus_live", true, None),
                sub("s2", "cus_cancelled", false, None),
                sub("s3", "cus_grace", true, Some(3)),
                sub("s4", "cus_ended", true, Some(-1)),
            ],
        )
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 30)
        .unwrap();
    let r = store.retention("s", &period(), NOW).unwrap();
    let t = &r.total;
    assert_eq!((t.customers, t.still_paying), (5, 2), "live and grace");
    assert_eq!(
        (t.churn_customers, t.churned),
        (5, 2),
        "cancelled but paid 15 days ago"
    );
    assert_eq!(t.churn_30d, Some(0.4));
    assert_eq!(r.channels[0].label, "Unattributed");
    assert!(r.status_sources[0].subscription_status);
    assert!(r.day_one);
    assert_eq!(store.mrr("s", &period(), NOW).unwrap(), None, "no prices");
    store.replace_subscriptions("s", "stripe", &[]).unwrap();
    let r = store.retention("s", &period(), NOW).unwrap();
    assert_eq!(
        r.total.still_paying, 1,
        "only the renewal 15 days ago is recent"
    );
}

#[test]
fn mrr_counts_paying_subscriptions_now() {
    let (_d, store) = store();
    store
        .upsert_payments(&[
            pay("a1", "cus_new", None, 10, 0),
            pay("b1", "cus_old", None, 200, 0),
            renewal(pay("b2", "cus_old", None, 20, 0)),
        ])
        .unwrap();
    let sub = |id: &str, customer: &str, status: &str, live: bool, usd: f64| Subscription {
        subscription_id: id.into(),
        customer_id: customer.into(),
        status: status.into(),
        live,
        ends_at: None,
        amount: Some(2900),
        currency: Some("usd".into()),
        interval: Some("month".into()),
        interval_count: 1,
        mrr_usd: Some(usd),
    };
    store
        .replace_subscriptions(
            "s",
            "stripe",
            &[
                sub("s1", "cus_new", "active", true, 29.0),
                sub("s2", "cus_new", "active", true, 10.0),
                sub("s3", "cus_old", "past_due", true, 79.0),
                sub("s4", "cus_trial", "trialing", true, 29.0),
                sub("s5", "cus_gone", "canceled", false, 29.0),
            ],
        )
        .unwrap();
    let m = store.mrr("s", &period(), NOW).unwrap().unwrap();
    assert_eq!(
        (m.usd, m.customers),
        (49.0, 2),
        "cus_old's latest $10 charge, cus_new's two list prices"
    );
    assert_eq!(
        (m.cohort_usd, m.cohort_customers),
        (39.0, 1),
        "cus_old first paid before the range"
    );
}

#[test]
fn mrr_is_what_discounted_inr_subscriptions_are_charged() {
    let (_d, store) = store();
    let inr = |id: &str, customer: &str, days_ago: i64, paise: i64, usd: f64| Payment {
        provider: "dodo".into(),
        amount: paise,
        currency: "inr".into(),
        amount_usd: Some(usd),
        ..pay(id, customer, None, days_ago, 0)
    };
    store
        .upsert_payments(&[
            inr("p1", "cus_a", 50, 11750, 1.3352),
            inr("p2", "cus_a", 5, 14156, 1.4907),
            inr("p3", "cus_b", 4, 14155, 1.4906),
            inr("p4", "cus_yearly", 4, 120000, 12.0),
        ])
        .unwrap();
    let sub = |id: &str, customer: &str, status: &str, amount: i64, interval: &str| {
        let live = status == "active";
        let months = if interval == "year" { 12.0 } else { 1.0 };
        Subscription {
            subscription_id: id.into(),
            customer_id: customer.into(),
            status: status.into(),
            live,
            ends_at: None,
            amount: Some(amount),
            currency: Some("usd".into()),
            interval: Some(interval.into()),
            interval_count: 1,
            mrr_usd: Some(amount as f64 / 100.0 / months),
        }
    };
    store
        .replace_subscriptions(
            "s",
            "dodo",
            &[
                sub("s1", "cus_a", "active", 4700, "month"),
                sub("s2", "cus_b", "active", 2900, "month"),
                sub("s3", "cus_a", "expired", 300, "month"),
                sub("s4", "cus_c", "failed", 600, "month"),
                sub("s5", "cus_yearly", "active", 24000, "year"),
                sub("s6", "cus_unpaid", "active", 900, "month"),
            ],
        )
        .unwrap();
    let m = store.mrr("s", &period(), NOW).unwrap().unwrap();
    assert!(
        (m.usd - (1.4907 + 1.4906 + 1.0 + 9.0)).abs() < 1e-9,
        "latest charges, a yearly one per month, the list price without a charge: {}",
        m.usd
    );
    assert_eq!(m.customers, 4);
    store.load_index("s");
    let ix = store.index_for_test("s");
    let conn = store.conn_for_test();
    let index = crate::index::retention::read::mrr(
        &ix.read().unwrap(),
        &Default::default(),
        &conn,
        &period(),
        NOW,
    )
    .unwrap()
    .flatten()
    .unwrap();
    let sql = mrr(&conn, "s", &period(), NOW).unwrap().unwrap();
    assert_eq!(
        (index.customers, index.cohort_customers),
        (sql.customers, sql.cohort_customers)
    );
    assert!((index.usd - sql.usd).abs() + (index.cohort_usd - sql.cohort_usd).abs() < 1e-9);
}

#[test]
fn lifetime_value_groups_by_first_source() {
    let c = |source: Option<&str>, net: f64, payments: u64| Customer {
        net_usd: net,
        payments,
        first_source: source.map(Into::into),
        ..customer()
    };
    let out_of_range = Customer {
        in_range: false,
        ..c(Some("Reddit"), 99.0, 1)
    };
    let rows = by_first_source(&[
        c(Some("Reddit"), 10.0, 1),
        c(Some("Reddit"), 30.0, 3),
        c(None, 5.0, 1),
        out_of_range,
    ]);
    assert_eq!(rows.len(), 2);
    let r = &rows[0];
    assert_eq!(r.source, "Reddit");
    assert_eq!((r.customers, r.renewals), (2, 2));
    assert_eq!(
        (r.lifetime_usd, r.avg_usd, r.repeat_share),
        (40.0, 20.0, 0.5)
    );
    assert_eq!(rows[1].source, "Unknown");
}
