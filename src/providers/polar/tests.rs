use super::*;

#[test]
fn compat_metadata_key_is_a_fallback() {
    let map = |v: Value| v.as_object().unwrap().clone();
    let alias = map(serde_json::json!({"datafast_visitor_id": "v_alias"}));
    assert_eq!(vid(&alias).as_deref(), Some("v_alias"));
    let both = map(serde_json::json!({"datafast_visitor_id": "v_alias", "virling_vid": "v_own"}));
    assert_eq!(vid(&both).as_deref(), Some("v_own"));
}

#[test]
fn subscription_status_decides_live() {
    let list: List<PolarSubscription> =
        serde_json::from_str(include_str!("../fixtures/polar_subscriptions.json")).unwrap();
    assert_eq!(list.pagination.max_page, 1);
    let subs: Vec<Subscription> = list
        .items
        .into_iter()
        .map(PolarSubscription::into_subscription)
        .collect();
    assert_eq!(
        (
            subs[0].amount,
            subs[0].currency.as_deref(),
            subs[0].monthly()
        ),
        (Some(1500), Some("usd"), Some(1500.0))
    );
    assert_eq!(
        (subs[1].interval_count, subs[1].monthly()),
        (1, Some(1250.0))
    );
    let subs: Vec<(String, bool)> = subs.into_iter().map(|s| (s.status, s.live)).collect();
    let want: Vec<(String, bool)> = [
        ("active", true),
        ("trialing", true),
        ("past_due", true),
        ("canceled", false),
        ("unpaid", false),
        ("incomplete", false),
    ]
    .iter()
    .map(|(s, l)| (s.to_string(), *l))
    .collect();
    assert_eq!(subs, want);
}
use crate::providers::{Provider, e2e};
use time::macros::datetime;

const ORDERS: &str = include_str!("../fixtures/polar_orders.json");
const REFUNDS: &str = include_str!("../fixtures/polar_refunds.json");

fn orders() -> List<Order> {
    serde_json::from_str(ORDERS).unwrap()
}

fn cursor(now: OffsetDateTime) -> Cursor {
    Cursor::new(Env::Production, now)
}

#[test]
fn maps_orders_from_fixture() {
    let now = datetime!(2026-09-08 00:00 UTC);
    let mut cur = cursor(now);
    let (payments, more) = cur.orders_step(orders(), now);
    assert!(more);
    assert_eq!(payments.len(), 5);

    let plain = &payments[0];
    assert_eq!(
        plain.provider_payment_id,
        "8f1c2d4e-5a6b-4c7d-8e9f-0a1b2c3d4e5f"
    );
    assert_eq!(plain.ts, datetime!(2026-09-01 10:15:30.123456 UTC));
    assert_eq!((plain.amount, plain.refunded), (4900, 0));
    assert_eq!(plain.currency, "usd");
    assert_eq!(plain.status, "paid");
    assert_eq!(plain.visitor_id, None);
    assert_eq!(plain.plan.as_deref(), Some("Pro license"));
    assert_eq!(
        plain.customer_id.as_deref(),
        Some("c0000000-0000-4000-8000-000000000001")
    );
    assert!(!plain.is_renewal);

    let partial = &payments[1];
    assert_eq!(partial.status, "partially_refunded");
    assert_eq!((partial.amount, partial.refunded), (9000, 3000));
    assert_eq!(partial.currency, "eur");
    assert_eq!(partial.visitor_id.as_deref(), Some("vid_abc123"));

    let refunded = &payments[2];
    assert_eq!(refunded.status, "refunded");
    assert_eq!(refunded.refunded, refunded.amount);
    assert_eq!(refunded.visitor_id.as_deref(), Some("vid_from_field"));

    let renewal = &payments[3];
    assert!(renewal.is_renewal);
    assert_eq!(renewal.amount, 2000);
    assert_eq!(renewal.visitor_id.as_deref(), Some("vid_customer"));

    let trial = &payments[4];
    assert_eq!(
        (
            trial.status.as_str(),
            trial.amount,
            trial.visitor_id.as_deref()
        ),
        (TRIAL, 0, Some("vid_trial"))
    );
}

#[test]
fn checkout_link_reference_is_the_visitor() {
    let mut v = orders_json_items()[0].clone();
    v["metadata"] = serde_json::json!({ "reference_id": "vlink1234567" });
    let Mapped::Payment(p) = map_order(serde_json::from_value(v.clone()).unwrap()) else {
        panic!("a paid order is a payment");
    };
    assert_eq!(p.visitor_id.as_deref(), Some("vlink1234567"));
    v["metadata"] =
        serde_json::json!({ "reference_id": "not a visitor!", "virling_vid": "vown12345678" });
    let Mapped::Payment(p) = map_order(serde_json::from_value(v).unwrap()) else {
        panic!("a paid order is a payment");
    };
    assert_eq!(p.visitor_id.as_deref(), Some("vown12345678"));
}

#[test]
fn orders_step_advances_watermark_and_tracks_pending() {
    let now = datetime!(2026-09-08 00:00 UTC);
    let mut cur = cursor(now);
    cur.orders_step(orders(), now);
    assert_eq!(cur.phase, Phase::Refunds);
    assert_eq!(cur.orders_after, datetime!(2026-09-07 00:00 UTC));
    assert_eq!(cur.orders_page, 1);
    assert_eq!(
        cur.pending,
        vec![(
            "cc000000-0000-4000-8000-000000000005".to_string(),
            now.unix_timestamp()
        )]
    );
}

#[test]
fn orders_step_pages_when_full() {
    let now = datetime!(2026-09-08 00:00 UTC);
    let mut cur = cursor(now);
    let one = &orders_json_items()[0];
    let items: Vec<Value> = (0..LIMIT).map(|_| one.clone()).collect();
    let body =
        serde_json::json!({"items": items, "pagination": {"total_count": 250, "max_page": 3}});
    let (payments, more) = cur.orders_step(serde_json::from_value(body).unwrap(), now);
    assert!(more);
    assert_eq!(payments.len(), LIMIT as usize);
    assert_eq!(cur.phase, Phase::Orders);
    assert_eq!(cur.orders_page, 2);
    assert_eq!(cur.orders_after, now - Duration::days(90));
}

fn orders_json_items() -> Vec<Value> {
    let v: Value = serde_json::from_str(ORDERS).unwrap();
    v["items"].as_array().unwrap().clone()
}

/// The fixture's trial order as a paid one; other reasons get `id`, `created_at` and no visitor ID.
fn subscription_order(id: &str, created_at: &str, reason: &str) -> Fetched {
    let mut v = orders_json_items()[5].clone();
    v["net_amount"] = 2000.into();
    if reason != "subscription_create" {
        v["id"] = id.into();
        v["created_at"] = created_at.into();
        v["billing_reason"] = reason.into();
        v["metadata"] = Value::Object(Map::new());
    }
    match map_order(serde_json::from_value(v).unwrap()) {
        Mapped::Payment(f) => *f,
        _ => panic!("{id} is not a payment"),
    }
}

#[test]
fn renewals_and_upgrades_keep_the_first_channel() {
    let payments = vec![
        subscription_order("first", "", "subscription_create"),
        subscription_order("upgrade", "2026-09-20T00:00:00Z", "subscription_update"),
        subscription_order("renewal", "2026-12-07T00:00:00Z", "subscription_cycle"),
    ];
    assert_eq!(payments[0].visitor_id.as_deref(), Some("vid_trial"));
    assert!(
        payments[1..]
            .iter()
            .all(|p| p.is_renewal && p.visitor_id.is_none())
    );
    e2e::site(Provider::Polar, payments, "vid_trial").assert_all_reddit();
}

#[test]
fn free_trial_start_credits_the_later_orders() {
    let trial = match map_order(serde_json::from_value(orders_json_items()[5].clone()).unwrap()) {
        Mapped::Payment(f) => *f,
        _ => panic!("the trial start is kept"),
    };
    let payments = vec![
        trial,
        subscription_order("first", "2026-09-21T00:00:00Z", "subscription_cycle"),
        subscription_order("renewal", "2026-10-21T00:00:00Z", "subscription_cycle"),
    ];
    let site = e2e::site(Provider::Polar, payments, "vid_trial");
    site.assert_all_reddit();
    assert_eq!(site.payments(), 2, "the trial start is not a payment");
}

#[test]
fn refunds_queue_orders_and_hold_on_pending() {
    let now = datetime!(2026-09-11 00:00 UTC);
    let mut cur = cursor(now);
    cur.phase = Phase::Refunds;
    cur.refunds_after = datetime!(2026-09-05 00:00 UTC);
    let more = cur.refunds_step(serde_json::from_str(REFUNDS).unwrap(), now);
    assert!(more);
    assert_eq!(cur.phase, Phase::Recheck);
    assert_eq!(cur.queue, vec!["9a2b3c4d-1111-4222-8333-444455556666"]);
    assert_eq!(
        cur.refunds_after,
        datetime!(2026-09-10 12:00 UTC) - Duration::nanoseconds(1)
    );
}

#[test]
fn refunds_without_news_finish_round() {
    let now = datetime!(2026-09-11 00:00 UTC);
    let mut cur = cursor(now);
    cur.phase = Phase::Refunds;
    let more = cur.refunds_step(serde_json::from_str(REFUNDS).unwrap(), now);
    assert!(!more);
    assert_eq!(cur.phase, Phase::Orders);
    assert!(cur.queue.is_empty());
    assert_eq!(cur.refunds_after, now);
}

#[test]
fn recheck_emits_refunded_order_and_resolves_pending() {
    let now = datetime!(2026-09-20 00:00 UTC);
    let mut cur = cursor(now);
    cur.phase = Phase::Recheck;
    cur.pending = vec![
        (
            "cc000000-0000-4000-8000-000000000005".into(),
            now.unix_timestamp(),
        ),
        ("gone".into(), now.unix_timestamp()),
    ];
    let items = orders_json_items();
    let mut paid = items[4].clone();
    paid["status"] = "paid".into();
    let fetched: Vec<Order> = vec![
        serde_json::from_value(items[1].clone()).unwrap(),
        serde_json::from_value(paid).unwrap(),
    ];
    let checked = vec![
        "9a2b3c4d-1111-4222-8333-444455556666".to_string(),
        "cc000000-0000-4000-8000-000000000005".to_string(),
        "gone".to_string(),
    ];
    let (payments, more) = cur.recheck_step(&checked, fetched, now);
    assert!(!more);
    assert_eq!(cur.phase, Phase::Orders);
    assert_eq!(payments.len(), 2);
    assert_eq!(payments[0].refunded, 3000);
    assert!(payments[1].is_renewal);
    assert!(cur.pending.is_empty());
}

#[test]
fn cursor_round_trips() {
    let now = datetime!(2026-09-11 00:00:00.5 UTC);
    let mut cur = Cursor::new(Env::Sandbox, now);
    cur.refund_hold = Some(now);
    let json = serde_json::to_string(&cur).unwrap();
    assert!(json.contains("\"env\":\"sandbox\""));
    assert_eq!(serde_json::from_str::<Cursor>(&json).unwrap(), cur);
}
