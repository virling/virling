use time::macros::{date, datetime};

use super::*;
use crate::events::DuckStore;

fn view(visitor: &str, minute: i64) -> Event {
    Event {
        site_id: "s".into(),
        ts: datetime!(2026-10-01 12:00 UTC) + time::Duration::minutes(minute),
        visitor_id: visitor.into(),
        session_id: format!("{visitor}-s"),
        kind: "pageview".into(),
        name: None,
        path: "/".into(),
        referrer_host: Some("news.ycombinator.com".into()),
        utm_source: None,
        utm_medium: None,
        utm_campaign: None,
        utm_content: None,
        utm_term: None,
        channel: "Social".into(),
        country: Some("DE".into()),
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

fn pay(id: &str, visitor: &str) -> Payment {
    Payment {
        site_id: "s".into(),
        provider: "stripe".into(),
        provider_payment_id: id.into(),
        ts: datetime!(2026-10-01 13:00 UTC),
        amount: 1000,
        currency: "usd".into(),
        amount_usd: Some(10.0),
        refunded: 0,
        status: "paid".into(),
        visitor_id: Some(visitor.into()),
        customer_id: Some(format!("cus_{visitor}")),
        is_renewal: false,
        plan: None,
    }
}

fn period() -> Period {
    Period {
        from: date!(2026 - 09 - 01),
        to: date!(2026 - 10 - 31),
        tz: "UTC".into(),
    }
}

#[test]
fn cached_reads_match_the_store_and_follow_new_data() {
    let dir = tempfile::tempdir().unwrap();
    let cached = Cached {
        window: Duration::ZERO,
        ..Cached::new(DuckStore::open(&dir.path().join("e.duckdb")).unwrap())
    };
    cached.insert_events(&[view("v1", 0)]).unwrap();
    let p = period();
    let first = cached.report("s", &p).unwrap();
    assert_eq!(first, cached.inner.report("s", &p).unwrap());
    assert_eq!(
        cached.report("s", &p).unwrap(),
        first,
        "a repeat read is served"
    );
    assert_eq!(cached.counts(), (1, 1));

    cached.insert_events(&[view("v2", 5)]).unwrap();
    assert_eq!(cached.overview("s", &p).unwrap().current.visitors, 2);
    assert_eq!(cached.report("s", &p).unwrap().overview.current.visitors, 2);

    assert_eq!(
        cached
            .payment_list("s", &p, PaymentFilter::All, 10, 0)
            .unwrap()
            .total,
        0
    );
    cached.upsert_payments(&[pay("pi_1", "v1")]).unwrap();
    cached
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    let list = cached
        .payment_list("s", &p, PaymentFilter::All, 10, 0)
        .unwrap();
    assert_eq!(list.total, 1);
    assert_eq!(
        list,
        cached
            .inner
            .payment_list("s", &p, PaymentFilter::All, 10, 0)
            .unwrap()
    );
    assert!(
        list.rows[0].touch.is_some(),
        "attribution reaches the cached row"
    );
    assert_eq!(
        cached.timeline("s", "v1").unwrap(),
        cached.inner.timeline("s", "v1").unwrap()
    );
}

#[test]
fn a_write_to_one_site_keeps_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let cached = Cached::new(DuckStore::open(&dir.path().join("e.duckdb")).unwrap());
    let p = period();
    cached.overview("other", &p).unwrap();
    cached.insert_events(&[view("v1", 0)]).unwrap();
    let state = cached.state.lock().unwrap();
    assert!(state.entries.keys().any(|(site, _)| site == "other"));
    assert_eq!(state.generations.get("s"), Some(&1));
}

#[tokio::test]
async fn live_events_move_a_site_once_per_window() {
    let dir = tempfile::tempdir().unwrap();
    let cached = Cached {
        window: Duration::from_millis(300),
        ..Cached::new(DuckStore::open(&dir.path().join("e.duckdb")).unwrap())
    };
    let mut changes = cached.subscribe().unwrap();
    let p = period();
    cached.insert_events(&[view("v1", 0)]).unwrap();
    assert_eq!(cached.generation("s"), 1, "the first event shows at once");
    assert_eq!(cached.overview("s", &p).unwrap().current.visitors, 1);
    cached.insert_events(&[view("v2", 5)]).unwrap();
    cached.insert_events(&[view("v3", 6)]).unwrap();
    assert_eq!(cached.generation("s"), 1);
    assert_eq!(cached.overview("s", &p).unwrap().current.visitors, 1);
    assert_eq!(changes.try_recv().unwrap(), "s");
    assert!(
        changes.try_recv().is_err(),
        "later events wait for the window"
    );
    let moved = tokio::time::timeout(Duration::from_secs(2), changes.recv())
        .await
        .expect("the window ends with one change")
        .unwrap();
    assert_eq!(moved, "s");
    assert_eq!(cached.generation("s"), 2);
    assert_eq!(cached.overview("s", &p).unwrap().current.visitors, 3);
}
