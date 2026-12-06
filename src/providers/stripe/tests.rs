use super::*;
use crate::providers::{Provider, e2e};

fn charge(id: &str) -> Charge {
    let list: List<Charge> =
        serde_json::from_str(include_str!("../fixtures/stripe_charges.json")).unwrap();
    assert!(!list.has_more);
    list.data.into_iter().find(|c| c.id == id).unwrap()
}

/// The invoice the fixture invoice payments link to the charge's PaymentIntent.
fn invoice(c: &Charge) -> Option<Invoice> {
    let pi = c.payment_intent.as_ref()?.id();
    let list: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/stripe_invoice_payments.json")).unwrap();
    let item = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["payment"]["payment_intent"] == pi.as_str())?;
    Some(
        serde_json::from_value::<InvoicePayment>(item.clone())
            .unwrap()
            .invoice,
    )
}

fn fetched(c: &Charge, session: Option<&Session>, lost: i64) -> Option<Fetched> {
    to_fetched(c, invoice(c).as_ref(), session, lost)
}

fn sessions() -> Vec<Session> {
    let list: List<Session> =
        serde_json::from_str(include_str!("../fixtures/stripe_checkout_sessions.json")).unwrap();
    list.data
}

#[test]
fn plain_charge() {
    let f = fetched(&charge("ch_3MmlLrLkdIwHu7ix0snN0B15"), None, 0).unwrap();
    assert_eq!(f.provider_payment_id, "ch_3MmlLrLkdIwHu7ix0snN0B15");
    assert_eq!(f.ts.unix_timestamp(), 1679090539);
    assert_eq!(f.amount, 1099);
    assert_eq!(f.currency, "usd");
    assert_eq!(f.refunded, 0);
    assert_eq!(f.status, "paid");
    assert_eq!(f.visitor_id, None);
    assert_eq!(f.customer_id, None);
    assert!(!f.is_renewal);
}

#[test]
fn refunded_charges() {
    let full = fetched(&charge("ch_3NrefundFull0000000000"), None, 0).unwrap();
    assert_eq!((full.refunded, full.status.as_str()), (2000, "refunded"));
    let part = fetched(&charge("ch_3NrefundPart0000000000"), None, 0).unwrap();
    assert_eq!(
        (part.refunded, part.status.as_str()),
        (500, "partially_refunded")
    );
    assert_eq!(part.currency, "eur");
    let capture = fetched(&charge("ch_3NpartialCapture00000"), None, 0).unwrap();
    assert_eq!(
        (capture.amount, capture.refunded, capture.status.as_str()),
        (2000, 500, "partially_refunded")
    );
}

#[test]
fn lost_dispute_counts_as_refunded() {
    let f = fetched(&charge("ch_3MmlLrLkdIwHu7ix0snN0B15"), None, 1099).unwrap();
    assert_eq!((f.refunded, f.status.as_str()), (1099, "refunded"));
}

#[test]
fn payer_email_from_billing_details_or_receipt() {
    let mut c = charge("ch_3NmetadataVid000000000");
    assert_eq!(fetched(&c, None, 0).unwrap().email, None);
    c.receipt_email = Some("Receipt@Example.com".into());
    assert_eq!(
        fetched(&c, None, 0).unwrap().email.as_deref(),
        Some("Receipt@Example.com")
    );
    c.billing_details = Some(BillingDetails {
        email: Some("pay@example.com".into()),
    });
    assert_eq!(
        fetched(&c, None, 0).unwrap().email.as_deref(),
        Some("pay@example.com")
    );
}

#[test]
fn client_reference_id_from_checkout_session() {
    let c = charge("ch_3NcheckoutLink00000000");
    let f = fetched(&c, sessions().first(), 0).unwrap();
    assert_eq!(f.visitor_id.as_deref(), Some("v_4f2a9c1e"));
    assert_eq!(f.customer_id.as_deref(), Some("cus_NffrFeUfNV2Hib"));
    assert_eq!(
        c.payment_intent.map(|p| p.id()).as_deref(),
        Some("pi_3NcheckoutLink00000000")
    );
}

#[test]
fn plan_from_invoice_product_or_checkout_line() {
    let create = invoice(&charge("ch_3NsubCreate00000000000")).unwrap();
    assert_eq!(create.product().as_deref(), Some("prod_NproPlan0000"));
    let s = sessions();
    assert_eq!(s[0].plan().as_deref(), Some("Lifetime license"));
    assert_eq!(s[1].plan(), None);
}

#[test]
fn session_metadata_beats_client_reference_id() {
    let s = sessions();
    assert_eq!(session_visitor(&s[1]).as_deref(), Some("v_meta_session"));
}

#[test]
fn metadata_virling_vid_on_charge() {
    let c = charge("ch_3NmetadataVid000000000");
    let f = fetched(&c, sessions().first(), 0).unwrap();
    assert_eq!(f.visitor_id.as_deref(), Some("v_from_charge_meta"));
}

#[test]
fn compat_metadata_key_is_a_fallback() {
    let mut c = charge("ch_3NmetadataVid000000000");
    c.metadata.remove("virling_vid");
    c.metadata
        .insert("datafast_visitor_id".into(), "v_alias".into());
    let f = fetched(&c, None, 0).unwrap();
    assert_eq!(f.visitor_id.as_deref(), Some("v_alias"));
    c.metadata.insert("virling_vid".into(), "v_own".into());
    let f = fetched(&c, None, 0).unwrap();
    assert_eq!(f.visitor_id.as_deref(), Some("v_own"));
}

#[test]
fn payment_intent_metadata_is_last_resort() {
    let c = charge("ch_3NintentMeta0000000000");
    assert_eq!(
        c.payment_intent.as_ref().unwrap().id(),
        "pi_3NintentMeta0000000000"
    );
    let f = fetched(&c, None, 0).unwrap();
    assert_eq!(f.visitor_id.as_deref(), Some("v_from_intent_meta"));
    let f = fetched(&c, sessions().first(), 0).unwrap();
    assert_eq!(f.visitor_id.as_deref(), Some("v_4f2a9c1e"));
}

#[test]
fn renewal_invoice() {
    let renewal = fetched(&charge("ch_3NrenewalCycle00000000"), None, 0).unwrap();
    assert!(renewal.is_renewal);
    assert_eq!(renewal.customer_id.as_deref(), Some("cus_NffrFeUfNV2Hib"));
    let first = charge("ch_3NsubCreate00000000000");
    assert!(!fetched(&first, None, 0).unwrap().is_renewal);
    assert_eq!(
        invoice(&first).unwrap().subscription().as_deref(),
        Some("sub_1MowQVLkdIwHu7ixeRlqHVzs")
    );
    assert!(invoice(&charge("ch_3NcheckoutLink00000000")).is_none());
}

fn upgrade() -> Fetched {
    let mut c = charge("ch_3NrenewalCycle00000000");
    c.id = "ch_3NsubUpdate00000000000".into();
    c.created -= 30 * 86_400;
    let mut inv = invoice(&c).unwrap();
    inv.billing_reason = Some("subscription_update".into());
    to_fetched(&c, Some(&inv), None, 0).unwrap()
}

#[test]
fn renewals_and_upgrades_keep_the_first_channel() {
    let first = charge("ch_3NsubCreate00000000000");
    let payments = vec![
        fetched(&first, sessions().first(), 0).unwrap(),
        upgrade(),
        fetched(&charge("ch_3NrenewalCycle00000000"), None, 0).unwrap(),
    ];
    assert_eq!(payments[0].visitor_id.as_deref(), Some("v_4f2a9c1e"));
    assert!(payments[1..].iter().all(|p| p.visitor_id.is_none()));
    e2e::site(Provider::Stripe, payments, "v_4f2a9c1e").assert_all_reddit();
}

#[test]
fn failed_first_attempt_is_not_the_first_payment() {
    let mut failed = charge("ch_3NsubCreate00000000000");
    failed.id = "ch_3NsubCreateFailed00000".into();
    failed.status = "failed".into();
    failed.created -= 3600;
    let payments = vec![
        fetched(&failed, None, 0).unwrap(),
        fetched(&charge("ch_3NsubCreate00000000000"), sessions().first(), 0).unwrap(),
        fetched(&charge("ch_3NrenewalCycle00000000"), None, 0).unwrap(),
    ];
    let site = e2e::site(Provider::Stripe, payments, "v_4f2a9c1e");
    let renewal = site.touch("ch_3NrenewalCycle00000000");
    assert_eq!(renewal.map(|t| t.session_id).as_deref(), Some("reddit"));
}

#[test]
fn renewal_without_attributed_first_or_customer_is_unattributed() {
    let first = charge("ch_3NsubCreate00000000000");
    let renewal = charge("ch_3NrenewalCycle00000000");
    let payments = vec![
        fetched(&first, None, 0).unwrap(),
        fetched(&renewal, None, 0).unwrap(),
    ];
    let site = e2e::site(Provider::Stripe, payments, "v_4f2a9c1e");
    assert_eq!(site.touch("ch_3NsubCreate00000000000"), None);
    assert_eq!(site.touch("ch_3NrenewalCycle00000000"), None);

    let mut orphan = charge("ch_3NrenewalCycle00000000");
    orphan.customer = None;
    let payments = vec![
        fetched(&first, sessions().first(), 0).unwrap(),
        fetched(&orphan, None, 0).unwrap(),
    ];
    let site = e2e::site(Provider::Stripe, payments, "v_4f2a9c1e");
    assert!(site.touch("ch_3NsubCreate00000000000").is_some());
    assert_eq!(site.touch("ch_3NrenewalCycle00000000"), None);
}

#[test]
fn free_trial_checkout_credits_the_first_charge() {
    let list: List<Event> =
        serde_json::from_str(include_str!("../fixtures/stripe_events.json")).unwrap();
    let trials = trial_starts(&list.data);
    assert_eq!(trials.len(), 1);
    assert_eq!(
        (
            trials[0].status.as_str(),
            trials[0].amount,
            trials[0].visitor_id.as_deref()
        ),
        (TRIAL, 0, Some("v_4f2a9c1e"))
    );
    let first = fetched(&charge("ch_3NrenewalCycle00000000"), None, 0).unwrap();
    assert!(first.is_renewal && first.visitor_id.is_none());
    let payments = trials.into_iter().chain([first]).collect();
    let site = e2e::site(Provider::Stripe, payments, "v_4f2a9c1e");
    site.assert_all_reddit();
    assert_eq!(site.payments(), 1, "the trial start is not a payment");
}

#[test]
fn failed_pending_and_uncaptured() {
    let failed = fetched(&charge("ch_3Nfailed000000000000000"), None, 0).unwrap();
    assert_eq!((failed.status.as_str(), failed.refunded), ("failed", 0));
    assert!(fetched(&charge("ch_3Npending00000000000000"), None, 0).is_none());
    assert!(fetched(&charge("ch_3Nuncaptured0000000000"), None, 0).is_none());
}

#[test]
fn events_pick_changed_charges() {
    let list: List<Event> =
        serde_json::from_str(include_str!("../fixtures/stripe_events.json")).unwrap();
    let ids = charges_to_refetch(&list.data, 1_690_000_000);
    let expected: BTreeMap<String, i64> = [
        ("ch_1AZtxr2eZvKYlo2CJDX8whov".to_string(), 1000),
        ("ch_3NrefundFull0000000000".to_string(), 0),
        ("ch_3NwonDispute0000000000".to_string(), 0),
    ]
    .into();
    assert_eq!(ids, expected);
}

#[test]
fn sweep_pages_then_raises_floor() {
    let mut s = Sweep::new(1000);
    assert!(!s.advance(Some(5000), Some("ch_b"), true));
    assert_eq!(s.after.as_deref(), Some("ch_b"));
    assert!(s.advance(Some(3000), Some("ch_a"), false));
    assert_eq!(s, Sweep::new(5000 - OVERLAP_SECS));
    assert!(s.advance(None, None, false));
    assert_eq!(s.floor, 5000 - OVERLAP_SECS);
}

#[test]
fn cursor_round_trips() {
    let c = Cursor {
        phase: Phase::Events,
        charges: Sweep::new(1),
        events: Sweep {
            floor: 2,
            after: Some("evt_1".into()),
            next_floor: Some(3),
        },
    };
    let s = serde_json::to_string(&c).unwrap();
    assert_eq!(serde_json::from_str::<Cursor>(&s).unwrap(), c);
}

#[test]
fn subscription_status_decides_live() {
    let list: List<StripeSubscription> =
        serde_json::from_str(include_str!("../fixtures/stripe_subscriptions.json")).unwrap();
    let subs: Vec<(String, bool)> = list
        .data
        .iter()
        .filter_map(to_subscription)
        .map(|s| (s.status, s.live))
        .collect();
    assert_eq!(
        subs,
        [
            ("active".to_string(), true),
            ("trialing".to_string(), true),
            ("past_due".to_string(), true),
            ("canceled".to_string(), false),
            ("unpaid".to_string(), false),
            ("incomplete_expired".to_string(), false),
            ("paused".to_string(), false),
        ]
    );
    let first = to_subscription(&list.data[0]).unwrap();
    assert_eq!(first.customer_id, "cus_NffrFeUfNV2Hib");
    assert_eq!(first.ends_at, None);
    // 29.00 a month plus three seats at 120.00 a year: 59.00 a month, billed monthly.
    assert_eq!(
        (
            first.amount,
            first.currency.as_deref(),
            first.interval.as_deref()
        ),
        (Some(5900), Some("eur"), Some("month"))
    );
    assert_eq!(first.monthly(), Some(5900.0));
    let quarterly = to_subscription(&list.data[1]).unwrap();
    assert_eq!(
        (quarterly.amount, quarterly.interval_count),
        (Some(9000), 3)
    );
    assert_eq!(quarterly.monthly(), Some(3000.0));
    let metered = to_subscription(&list.data[2]).unwrap();
    assert_eq!((metered.amount, metered.monthly()), (None, None));
    assert_eq!(to_subscription(&list.data[3]).unwrap().amount, None);
}

#[test]
fn rejects_wrong_keys() {
    assert_eq!(
        key_format_error("sk_live_abc"),
        Some("Use a restricted read-only key, not a secret key.")
    );
    assert!(key_format_error("pk_live_abc").is_some());
    assert!(key_format_error("rk_live_abc").is_none());
    assert!(key_format_error("rk_test_abc").is_none());
}

#[test]
fn revoked_key_reads_like_connect() {
    let body = r#"{"error":{"message":"Invalid API Key provided: rk_test_****9X2b"}}"#;
    assert_eq!(
        failure("/charges", reqwest::StatusCode::UNAUTHORIZED, body.into()),
        REJECTED
    );
    assert_eq!(
        failure(
            "/charges",
            reqwest::StatusCode::TOO_MANY_REQUESTS,
            r#"{"error":{"message":"Slow down"}}"#.into()
        ),
        "Stripe /charges returned 429 Too Many Requests: Slow down"
    );
}
