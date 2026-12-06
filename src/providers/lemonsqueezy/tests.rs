use super::*;

#[test]
fn signature_is_hmac_sha256_hex() {
    // RFC 4231 test case 2.
    assert_eq!(
        signature("Jefe", b"what do ya want for nothing?"),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
    let long = "k".repeat(100);
    assert_eq!(signature(&long, b"x").len(), 64);
}

#[test]
fn compat_custom_data_key_is_a_fallback() {
    let body = include_str!("../fixtures/lemonsqueezy_webhook_order.json")
        .replace("virling_vid", "datafast_visitor_id");
    let f = webhook_payment(body.as_bytes()).unwrap().unwrap();
    assert_eq!(f.visitor_id.as_deref(), Some("v_8c1f2e"));
}

#[test]
fn webhook_order_carries_the_visitor() {
    let body = include_bytes!("../fixtures/lemonsqueezy_webhook_order.json");
    let f = webhook_payment(body).unwrap().unwrap();
    assert_eq!(f.provider_payment_id, "order_104");
    assert_eq!(f.visitor_id.as_deref(), Some("v_8c1f2e"));
    assert_eq!((f.amount, f.status.as_str()), (2460, "paid"));
    assert_eq!(f.plan.as_deref(), Some("Tallybird Pro"));
    let other = br#"{"meta":{"event_name":"subscription_updated"},"data":{"type":"subscriptions","id":"9","attributes":{}}}"#;
    assert!(webhook_payment(other).unwrap().is_none());
}

#[test]
fn subscription_status_decides_live() {
    let list: SubscriptionList =
        serde_json::from_str(include_str!("../fixtures/lemonsqueezy_subscriptions.json")).unwrap();
    assert!(list.links.next.is_none());
    let price: One<PriceAttributes> =
        serde_json::from_str(include_str!("../fixtures/lemonsqueezy_price.json")).unwrap();
    let store: One<StoreAttributes> =
        serde_json::from_str(include_str!("../fixtures/lemonsqueezy_store.json")).unwrap();
    let prices = HashMap::from([(77, price.data.attributes)]);
    let currencies = HashMap::from([(1, store.data.attributes.currency)]);
    let subs: Vec<Subscription> = list
        .data
        .into_iter()
        .filter_map(|r| to_subscription(r, &prices, &currencies))
        .collect();
    // Two seats at 90.00 a year.
    assert_eq!(
        (
            subs[0].amount,
            subs[0].currency.as_deref(),
            subs[0].interval.as_deref()
        ),
        (Some(18000), Some("EUR"), Some("year"))
    );
    assert_eq!(subs[0].monthly(), Some(1500.0));
    assert_eq!(
        (subs[1].amount, subs[1].currency.as_deref()),
        (None, Some("EUR"))
    );
    let subs: Vec<(String, bool, bool)> = subs
        .into_iter()
        .map(|s| (s.status, s.live, s.ends_at.is_some()))
        .collect();
    let want: Vec<(String, bool, bool)> = [
        ("active", true, false),
        ("on_trial", true, false),
        ("past_due", true, false),
        ("cancelled", true, true),
        ("expired", false, false),
        ("paused", false, false),
        ("unpaid", false, false),
    ]
    .iter()
    .map(|(s, l, e)| (s.to_string(), *l, *e))
    .collect();
    assert_eq!(subs, want);
}
use crate::providers::{Provider, e2e};
use time::macros::datetime;

const ORDERS: &str = include_str!("../fixtures/lemonsqueezy_orders.json");
const INVOICES: &str = include_str!("../fixtures/lemonsqueezy_invoices.json");

fn cursor(stage: Stage, floor: OffsetDateTime) -> Cursor {
    Cursor {
        stage,
        page: 1,
        scan: Scan {
            floor: floor.unix_timestamp(),
            started: 0,
            refund_scan: 0,
        },
    }
}

fn decode(page: &Page) -> Cursor {
    serde_json::from_str(page.cursor.as_deref().unwrap()).unwrap()
}

#[test]
fn parses_orders() {
    let page = step(
        cursor(Stage::Orders, datetime!(2026-09-01 0:00 UTC)),
        serde_json::from_str(ORDERS).unwrap(),
    )
    .unwrap();
    assert_eq!(
        page.payments,
        vec![
            Fetched {
                provider_payment_id: "order_104".into(),
                ts: datetime!(2026-10-10 08:15:02 UTC),
                amount: 2460,
                currency: "eur".into(),
                refunded: 0,
                status: "paid".into(),
                visitor_id: Some("v_8c1f2e".into()),
                customer_id: Some("31".into()),
                is_renewal: false,
                plan: None,
                email: None,
            },
            Fetched {
                provider_payment_id: "order_103".into(),
                ts: datetime!(2026-10-08 17:45:53 UTC),
                amount: 1199,
                currency: "usd".into(),
                refunded: 1199,
                status: "refunded".into(),
                visitor_id: None,
                customer_id: Some("30".into()),
                is_renewal: false,
                plan: None,
                email: None,
            },
            Fetched {
                provider_payment_id: "order_102".into(),
                ts: datetime!(2026-10-05 09:00 UTC),
                amount: 5000,
                currency: "gbp".into(),
                refunded: 1500,
                status: "partially_refunded".into(),
                visitor_id: None,
                customer_id: Some("29".into()),
                is_renewal: false,
                plan: None,
                email: None,
            },
        ]
    );
    assert!(page.more);
    assert_eq!(decode(&page).stage, Stage::Orders);
    assert_eq!(decode(&page).page, 2);
}

fn resource(json: &str, id: &str) -> Resource {
    let list: List = serde_json::from_str(json).unwrap();
    list.data.into_iter().find(|r| r.id == id).unwrap()
}

#[test]
fn renewals_and_upgrades_keep_the_first_channel() {
    let mut upgrade = resource(INVOICES, "77");
    upgrade.id = "78".into();
    upgrade.attributes.billing_reason = Some("updated".into());
    upgrade.attributes.created_at = datetime!(2026-10-11 09:00 UTC);
    let payments = vec![
        to_fetched(resource(ORDERS, "104"), false).unwrap(),
        to_fetched(upgrade, true).unwrap(),
        to_fetched(resource(INVOICES, "77"), true).unwrap(),
    ];
    assert_eq!(payments[0].visitor_id.as_deref(), Some("v_8c1f2e"));
    assert!(
        payments[1..]
            .iter()
            .all(|p| p.is_renewal && p.visitor_id.is_none())
    );
    e2e::site(Provider::LemonSqueezy, payments, "v_8c1f2e").assert_all_reddit();
}

#[test]
fn renewal_without_customer_is_unattributed() {
    let mut orphan = resource(INVOICES, "77");
    orphan.attributes.customer_id = None;
    let payments = vec![
        to_fetched(resource(ORDERS, "104"), false).unwrap(),
        to_fetched(orphan, true).unwrap(),
    ];
    let site = e2e::site(Provider::LemonSqueezy, payments, "v_8c1f2e");
    assert!(site.touch("order_104").is_some());
    assert_eq!(site.touch("invoice_77"), None);
}

#[test]
fn parses_renewal_invoices_and_skips_initial() {
    let page = step(
        cursor(Stage::Invoices, datetime!(2026-05-01 0:00 UTC)),
        serde_json::from_str(INVOICES).unwrap(),
    )
    .unwrap();
    let ids: Vec<_> = page
        .payments
        .iter()
        .map(|p| p.provider_payment_id.as_str())
        .collect();
    assert_eq!(ids, ["invoice_77", "invoice_75"]);
    let renewal = &page.payments[0];
    assert!(renewal.is_renewal);
    assert_eq!(renewal.amount, 999);
    assert_eq!(renewal.customer_id.as_deref(), Some("31"));
    let partial = &page.payments[1];
    assert_eq!(
        (
            partial.status.as_str(),
            partial.refunded,
            partial.currency.as_str()
        ),
        ("partially_refunded", 900, "eur")
    );
    assert!(!page.more);
    assert_eq!(decode(&page).stage, Stage::Idle);
}

#[test]
fn stops_at_floor() {
    let page = step(
        cursor(Stage::Orders, datetime!(2026-10-06 0:00 UTC)),
        serde_json::from_str(ORDERS).unwrap(),
    )
    .unwrap();
    assert_eq!(page.payments.len(), 2);
    assert!(page.more);
    let next = decode(&page);
    assert_eq!((next.stage, next.page), (Stage::Invoices, 1));
}

#[test]
fn idle_cursor_restarts_with_bounded_floor() {
    let now = 1_800_000_000;
    let idle = Cursor {
        stage: Stage::Idle,
        page: 1,
        scan: Scan::backfill(now - 60),
    };
    let next = idle.clone().resume(now);
    assert_eq!((next.stage, next.page), (Stage::Orders, 1));
    assert_eq!(next.scan, idle.scan.next(now));
}

#[test]
fn first_sync_backfills_90_days() {
    let c = Cursor::backfill(1_800_000_000);
    assert_eq!(c.scan, Scan::backfill(1_800_000_000));
    assert_eq!(c.stage, Stage::Orders);
}
