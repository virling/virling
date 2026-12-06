use super::*;

#[test]
fn subscription_status_decides_live() {
    let list: List<DodoSubscriptionRow> =
        serde_json::from_str(include_str!("../fixtures/dodo_subscriptions.json")).unwrap();
    let subs: Vec<Subscription> = list
        .items
        .into_iter()
        .map(DodoSubscriptionRow::into_subscription)
        .collect();
    assert_eq!(
        (
            subs[0].amount,
            subs[0].currency.as_deref(),
            subs[0].interval.as_deref()
        ),
        (Some(1500), Some("USD"), Some("month"))
    );
    assert_eq!(subs[0].monthly(), Some(1500.0));
    assert_eq!(
        (subs[1].interval_count, subs[1].monthly()),
        (2, Some(3000.0))
    );
    let subs: Vec<(String, String, bool)> = subs
        .into_iter()
        .map(|s| (s.customer_id, s.status, s.live))
        .collect();
    let want = [
        ("cus_Wn4cTb6Jk1Ps", "active", true),
        ("cus_Hold00000001", "on_hold", true),
        ("cus_Gone00000001", "cancelled", false),
        ("cus_Gone00000002", "expired", false),
        ("cus_Gone00000003", "failed", false),
        ("cus_Pend00000001", "pending", false),
    ];
    let want: Vec<(String, String, bool)> = want
        .iter()
        .map(|(c, s, l)| (c.to_string(), s.to_string(), *l))
        .collect();
    assert_eq!(subs, want);
}
use crate::providers::{Provider, e2e};
use time::macros::datetime;

fn payments() -> Vec<DodoPayment> {
    serde_json::from_str::<List<DodoPayment>>(include_str!("../fixtures/dodo_payments.json"))
        .unwrap()
        .items
}

#[test]
fn plain_payment_with_visitor_id() {
    let p = &payments()[0];
    let f = p.to_fetched(p.refunded_from_list().unwrap(), false);
    assert_eq!(
        f,
        Fetched {
            provider_payment_id: "pay_gr4RizvMOXFJ6xca3y2tU".into(),
            ts: datetime!(2026-09-01 10:30 UTC),
            amount: 2999,
            currency: "USD".into(),
            refunded: 0,
            status: "paid".into(),
            visitor_id: Some("v_3f9a1c".into()),
            customer_id: Some("cus_Gq9lbBQ4pZ7c".into()),
            is_renewal: false,
            plan: None,
            email: None,
        }
    );
}

#[test]
fn fully_refunded_from_list() {
    let p = &payments()[1];
    let f = p.to_fetched(p.refunded_from_list().unwrap(), false);
    assert_eq!(f.refunded, 4900);
    assert_eq!(f.status, "refunded");
    assert_eq!(f.currency, "EUR");
    assert_eq!(f.visitor_id, None);
}

#[test]
fn partial_refund_needs_detail() {
    assert_eq!(payments()[2].refunded_from_list(), None);
    let p: DodoPayment =
        serde_json::from_str(include_str!("../fixtures/dodo_payment_partial.json")).unwrap();
    let f = p.to_fetched(p.refunded_from_detail(), false);
    assert_eq!(f.refunded, 2500);
    assert_eq!(f.status, "partially_refunded");
    assert_eq!(f.visitor_id.as_deref(), Some("v_3f9a1c"));
}

#[test]
fn lost_dispute_counts_as_refunded() {
    let mut p = payments().remove(3);
    assert_eq!(p.refunded_from_list(), Some(0));
    p.dispute_status = Some("dispute_lost".into());
    assert_eq!(p.refunded_from_list(), Some(1500));
    p.disputes = vec![DodoDispute {
        dispute_status: "dispute_accepted".into(),
    }];
    assert_eq!(p.refunded_from_detail(), 1500);
}

fn subscription_payments() -> Vec<DodoPayment> {
    let list: List<DodoPayment> =
        serde_json::from_str(include_str!("../fixtures/dodo_subscription_payments.json")).unwrap();
    list.items
}

#[test]
fn first_charge_after_a_free_trial_is_not_a_renewal() {
    let sub: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/dodo_subscription.json")).unwrap();
    assert_eq!(sub["trial_period_days"], 14);
    let paid = subscription_payments();
    let first = first_paid(&paid);
    assert_eq!(
        first,
        Some((
            datetime!(2026-09-15 09:00:04 UTC),
            "pay_Fz2kT7bN4wQ8vC1mX5rL9".into()
        )),
        "the $0 trial start is not the first payment"
    );
    let flags: Vec<_> = paid.iter().map(|p| is_renewal(p, first.as_ref())).collect();
    assert_eq!(flags, [true, false, false]);
    assert!(!is_renewal(&paid[0], None), "no earlier payment found");
    let f = paid[0].to_fetched(0, true);
    assert!(f.is_renewal);
    assert_eq!(f.customer_id.as_deref(), Some("cus_Wn4cTb6Jk1Ps"));
}

#[test]
fn compat_metadata_key_is_a_fallback() {
    let mut p = subscription_payments().remove(0);
    p.metadata.remove("virling_vid");
    p.metadata
        .insert("datafast_visitor_id".into(), "v_alias".into());
    assert_eq!(
        p.to_fetched(0, false).visitor_id.as_deref(),
        Some("v_alias")
    );
    p.metadata.insert("virling_vid".into(), "v_own".into());
    assert_eq!(p.to_fetched(0, false).visitor_id.as_deref(), Some("v_own"));
}

#[test]
fn renewals_and_plan_changes_keep_the_first_channel() {
    let paid = subscription_payments();
    let mut first = subscription_payments().remove(1);
    first.metadata.insert("virling_vid".into(), "v_sub".into());
    let mut upgrade = subscription_payments().remove(0);
    upgrade.payment_id = "pay_upgrade".into();
    upgrade.created_at = datetime!(2026-09-20 14:00 UTC);
    let anchor = first_paid(&paid);
    let fetched: Vec<Fetched> = [first, upgrade, subscription_payments().remove(0)]
        .iter()
        .map(|p| p.to_fetched(0, is_renewal(p, anchor.as_ref())))
        .collect();
    let flags: Vec<_> = fetched.iter().map(|f| f.is_renewal).collect();
    assert_eq!(flags, [false, true, true]);
    assert!(fetched[1..].iter().all(|f| f.visitor_id.is_none()));
    e2e::site(Provider::Dodo, fetched, "v_sub").assert_all_reddit();
}

#[test]
fn free_trial_start_credits_the_later_payments() {
    assert!(
        trial_start(&payments()[0]).is_none(),
        "one-time payments are not trials"
    );
    let mut start = payments().remove(3);
    start.payment_id = "pay_trial".into();
    start.total_amount = 0;
    start.created_at = datetime!(2026-09-01 09:00 UTC);
    start.metadata.insert("virling_vid".into(), "v_sub".into());
    let trial = trial_start(&start).unwrap();
    assert_eq!((trial.status.as_str(), trial.amount), (TRIAL, 0));
    let mut first = payments().remove(3);
    first.payment_id = "pay_first".into();
    first.created_at = datetime!(2026-09-15 09:00 UTC);
    let fetched = vec![
        trial,
        first.to_fetched(0, false),
        payments()[3].to_fetched(0, true),
    ];
    let site = e2e::site(Provider::Dodo, fetched, "v_sub");
    site.assert_all_reddit();
    assert_eq!(site.payments(), 2, "the trial start is not a payment");
}

#[test]
fn refunds_page_dedupes_payments() {
    let r: List<DodoRefund> =
        serde_json::from_str(include_str!("../fixtures/dodo_refunds.json")).unwrap();
    assert_eq!(
        refunded_payment_ids(&r.items),
        ["pay_Pt5sR9vLmQ2wXy7kZ3aB4", "pay_7Hj2KdQwXz1mNbV5cR8tY"]
    );
}

#[test]
fn cursor_round_trips() {
    let mut c = Cursor::start(Mode::Test, datetime!(2026-10-14 00:00 UTC));
    c.phase = Phase::Refunds;
    c.refunds.page = 3;
    assert_eq!(Cursor::decode(&c.encode()).unwrap(), c);
    assert!(Cursor::decode("garbage").is_err());
}

#[test]
fn backfills_then_polls_both_streams() {
    let now = datetime!(2026-10-14 00:00 UTC);
    let ts = now.unix_timestamp();
    let mut c = Cursor::start(Mode::Live, now);
    let start = c.payments.gte;
    assert_eq!(c.window(now).lte, start + 86_400);
    assert!(c.advance(true, now));
    assert_eq!(c.payments.page, 1);
    assert!(c.advance(false, now));
    assert_eq!(c.payments.gte, start + 86_400);
    for _ in 0..89 {
        assert_eq!(c.phase, Phase::Payments);
        c.window(now);
        assert!(c.advance(false, now));
    }
    assert_eq!(c.phase, Phase::Refunds);
    assert_eq!(c.payments.gte, ts - 1800);
    c.refunds.gte = ts - 600;
    assert_eq!(c.window(now).lte, ts);
    assert!(!c.advance(false, now));
    assert_eq!(c.phase, Phase::Payments);
    assert_eq!(c.refunds.gte, ts - 1800);
}

#[test]
fn rereads_a_month_of_payments_each_hour() {
    let poll = |c: &mut Cursor, now: OffsetDateTime| {
        let ts = now.unix_timestamp();
        c.phase = Phase::Payments;
        c.payments = Window {
            gte: ts - 1860,
            lte: ts,
            page: 0,
        };
        c.advance(false, now);
    };
    let mid = datetime!(2026-11-14 10:30:30 UTC);
    let mut c = Cursor::start(Mode::Live, mid);
    poll(&mut c, mid);
    assert_eq!(
        c.payments.gte,
        mid.unix_timestamp() - 1800,
        "same hour keeps the short overlap"
    );
    let turn = datetime!(2026-11-14 11:00:30 UTC);
    let ts = turn.unix_timestamp();
    poll(&mut c, turn);
    assert_eq!(
        c.payments.gte,
        ts - 30 * 86_400,
        "a new hour goes back 30 days"
    );
    c.phase = Phase::Payments;
    for _ in 0..29 {
        c.window(turn);
        assert!(c.advance(false, turn));
        assert_eq!(c.phase, Phase::Payments);
    }
    c.window(turn);
    c.advance(false, turn);
    assert_eq!(c.phase, Phase::Refunds);
    assert_eq!(
        c.payments.gte,
        ts - 1800,
        "the rescan ends back on the short overlap"
    );
}

#[test]
fn rereads_a_month_of_refunds_each_hour() {
    let turn = datetime!(2026-11-14 11:00:30 UTC);
    let ts = turn.unix_timestamp();
    let mut c = Cursor::start(Mode::Live, turn);
    c.phase = Phase::Refunds;
    c.refunds = Window {
        gte: ts - 1860,
        lte: ts,
        page: 0,
    };
    c.advance(false, turn);
    assert_eq!(c.refunds.gte, ts - 30 * 86_400);
}

#[test]
fn list_query_sends_rfc3339_dates() {
    let w = Window {
        gte: 1_785_062_742,
        lte: 1_785_149_142,
        page: 2,
    };
    let q = list_query(w).unwrap();
    assert!(q.contains(&("created_at_gte", "2026-07-26T10:45:42Z".to_string())));
    assert!(q.contains(&("created_at_lte", "2026-07-27T10:45:42Z".to_string())));
    assert!(q.contains(&("page_number", "2".to_string())));
}

#[test]
fn old_epoch_cursor_still_decodes() {
    let c = Cursor::decode("v1:live:r:1791972942,0,0:1785062742,0,0").unwrap();
    assert_eq!(c.phase, Phase::Refunds);
    assert_eq!(rfc3339(c.refunds.gte).unwrap(), "2026-07-26T10:45:42Z");
}

#[test]
fn bad_responses_are_errors() {
    let err = parse::<List<DodoPayment>>(
        "/payments",
        StatusCode::BAD_REQUEST,
        "Failed to deserialize query string: created_at_gte: input contains invalid characters",
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("HTTP 400"), "{err}");
    assert!(err.contains("created_at_gte"), "{err}");
    let err = parse::<List<DodoPayment>>("/payments", StatusCode::OK, "<html>oops</html>")
        .unwrap_err()
        .to_string();
    assert!(err.contains("HTTP 200"), "{err}");
    let ok: List<DodoRefund> = parse("/refunds", StatusCode::OK, r#"{"items":[]}"#).unwrap();
    assert!(ok.items.is_empty());
}

/// A local Dodo API with three payments: a one-time one for prod_keep, a subscription to prod_keep, and one for prod_other.
async fn product_mock() -> String {
    let pay = |id: &str, sub: Option<&str>| {
        serde_json::json!({
            "payment_id": id, "total_amount": 1000, "currency": "USD", "status": "succeeded",
            "customer": { "customer_id": format!("cus_{id}") }, "created_at": "2026-10-10T10:00:00Z",
            "metadata": {}, "subscription_id": sub
        })
    };
    let list = serde_json::json!({ "items": [pay("p1", None), pay("p2", Some("sub_a")), pay("p3", None)] });
    let detail = move |id: &str, product: &str| {
        let mut p = pay(id, None);
        p["product_cart"] = serde_json::json!([{ "product_id": product, "quantity": 1 }]);
        p
    };
    let app = axum::Router::new().fallback(move |uri: axum::http::Uri| {
        let list = list.clone();
        let (p1, p3) = (detail("p1", "prod_keep"), detail("p3", "prod_other"));
        async move {
            axum::Json(match uri.path() {
                "/payments/p1" => p1,
                "/payments/p3" => p3,
                "/subscriptions/sub_a" => serde_json::json!({ "product_id": "prod_keep" }),
                _ => list,
            })
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

async fn imported(base: &str, products: &[String]) -> Vec<String> {
    let base: &'static str = Box::leak(base.to_string().into_boxed_str());
    let client = reqwest::Client::new();
    let mut api = Api {
        client: &client,
        key: "k",
        base,
        lookups: 0,
        first_paid: HashMap::new(),
        products,
        sub_products: HashMap::new(),
    };
    let w = Window {
        gte: 1_790_000_000,
        lte: 1_790_086_400,
        page: 0,
    };
    let (n, payments) = api.payments_page(w).await.unwrap();
    assert_eq!(n, 3);
    payments
        .into_iter()
        .map(|p| p.provider_payment_id)
        .collect()
}

#[tokio::test]
async fn product_list_keeps_only_its_products() {
    let base = product_mock().await;
    assert_eq!(imported(&base, &[]).await, ["p1", "p2", "p3"]);
    assert_eq!(
        imported(&base, &["prod_keep".to_string()]).await,
        ["p1", "p2"],
        "the subscription's product counts for its payments"
    );
    assert!(imported(&base, &["prod_none".to_string()]).await.is_empty());
}

#[test]
fn subscriptions_follow_the_product_list() {
    let keep = ["prod_keep".to_string()];
    assert!(in_products(Some("prod_keep"), &keep));
    assert!(!in_products(Some("prod_other"), &keep));
    assert!(!in_products(None, &keep));
    assert!(in_products(None, &[]));
    assert_eq!(
        crate::providers::product_list(" pdt_a, pdt_b\npdt_a,,"),
        ["pdt_a", "pdt_b"]
    );
}

#[test]
fn auth_errors_are_readable() {
    assert!(error_message(StatusCode::UNAUTHORIZED).contains("rejected this API key"));
    assert!(error_message(StatusCode::FORBIDDEN).contains("not allowed to read"));
}
