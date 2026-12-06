use time::macros::{date, datetime};

use super::*;
use crate::events::{DuckStore, Event, EventStore, Payment};

mod reports;

const T: OffsetDateTime = datetime!(2026-10-01 12:00 UTC);

fn store() -> (tempfile::TempDir, DuckStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    (dir, store)
}

/// One pageview starting session `session` of `visitor` at `ts` from `channel`.
fn visit(visitor: &str, session: &str, ts: OffsetDateTime, channel: &str) -> Event {
    let referrer_host = match channel {
        "Social" => Some("news.ycombinator.com".to_string()),
        "Referral" => Some("someblog.dev".to_string()),
        _ => None,
    };
    Event {
        site_id: "s".into(),
        ts,
        visitor_id: visitor.into(),
        session_id: session.into(),
        kind: "pageview".into(),
        name: None,
        path: format!("/{session}"),
        referrer_host,
        utm_source: None,
        utm_medium: None,
        utm_campaign: (channel == "Paid").then(|| "launch".to_string()),
        utm_content: None,
        utm_term: None,
        channel: channel.into(),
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

fn pay(id: &str, ts: OffsetDateTime, visitor: Option<&str>, customer: Option<&str>) -> Payment {
    Payment {
        site_id: "s".into(),
        provider: "stripe".into(),
        provider_payment_id: id.into(),
        ts,
        amount: 10000,
        currency: "usd".into(),
        amount_usd: Some(100.0),
        refunded: 0,
        status: "paid".into(),
        visitor_id: visitor.map(Into::into),
        customer_id: customer.map(Into::into),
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

fn touches(store: &DuckStore) -> Vec<(String, Option<String>)> {
    store
        .payment_list("s", &period(), PaymentFilter::All, 100, 0)
        .unwrap()
        .rows
        .into_iter()
        .map(|p| (p.provider_payment_id, p.touch.map(|t| t.session_id)))
        .collect()
}

fn credited(store: &DuckStore) -> Option<String> {
    touches(store).into_iter().next().unwrap().1
}

#[test]
fn last_non_direct_and_first_touch() {
    let (_dir, store) = store();
    store
        .insert_events(&[
            visit("v1", "social", T - Duration::days(10), "Social"),
            visit("v1", "referral", T - Duration::days(5), "Referral"),
            visit("v1", "direct", T - Duration::days(1), "Direct"),
            visit("v1", "after", T + Duration::hours(1), "Paid"),
        ])
        .unwrap();
    store
        .upsert_payments(&[pay("p1", T, Some("v1"), None)])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    assert_eq!(credited(&store).as_deref(), Some("referral"));
    store.rebuild_attribution("s", "first_touch", 90).unwrap();
    assert_eq!(credited(&store).as_deref(), Some("social"));
    let touch = store
        .payment_list("s", &period(), PaymentFilter::All, 1, 0)
        .unwrap()
        .rows[0]
        .touch
        .clone()
        .unwrap();
    assert_eq!(touch.source, "Hacker News");
    assert_eq!(touch.landing_page.as_deref(), Some("/social"));
    store.rebuild_attribution("s", "last_touch", 90).unwrap();
    assert_eq!(credited(&store).as_deref(), Some("direct"));
    assert!(store.rebuild_attribution("s", "linear", 90).is_err());
}

#[test]
fn all_direct_falls_back_to_latest_direct() {
    let (_dir, store) = store();
    store
        .insert_events(&[
            visit("v1", "d1", T - Duration::days(10), "Direct"),
            visit("v1", "d2", T - Duration::days(2), "Direct"),
        ])
        .unwrap();
    store
        .upsert_payments(&[pay("p1", T, Some("v1"), None)])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    assert_eq!(credited(&store).as_deref(), Some("d2"));
}

#[test]
fn sessions_outside_window_are_ignored() {
    let (_dir, store) = store();
    store
        .insert_events(&[
            visit("v1", "old", T - Duration::days(40), "Social"),
            visit("v1", "recent", T - Duration::days(1), "Direct"),
        ])
        .unwrap();
    store
        .upsert_payments(&[pay("p1", T, Some("v1"), None)])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 30)
        .unwrap();
    assert_eq!(credited(&store).as_deref(), Some("recent"));
    store
        .rebuild_attribution("s", "last_non_direct", 60)
        .unwrap();
    assert_eq!(credited(&store).as_deref(), Some("old"));
}

#[test]
fn renewals_inherit_first_payment() {
    let (_dir, store) = store();
    store
        .insert_events(&[
            visit("v1", "first", T - Duration::days(3), "Social"),
            visit("v2", "other", T + Duration::days(29), "Referral"),
        ])
        .unwrap();
    let mut renewal = pay("p2", T + Duration::days(30), Some("v2"), Some("cus_1"));
    renewal.is_renewal = true;
    let mut orphan = pay("p3", T + Duration::days(30), None, Some("cus_2"));
    orphan.is_renewal = true;
    store
        .upsert_payments(&[pay("p1", T, Some("v1"), Some("cus_1")), renewal, orphan])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    let mut got = touches(&store);
    got.sort();
    assert_eq!(
        got,
        vec![
            ("p1".into(), Some("first".into())),
            ("p2".into(), Some("first".into())),
            ("p3".into(), None),
        ]
    );
}

#[test]
fn renewals_copy_the_models_choice_for_the_first_payment() {
    let (_dir, store) = store();
    store
        .insert_events(&[
            visit("v1", "social", T - Duration::days(10), "Social"),
            visit("v1", "referral", T - Duration::days(2), "Referral"),
            visit("v1", "direct", T - Duration::days(1), "Direct"),
        ])
        .unwrap();
    let mut renewal = pay("p2", T + Duration::days(29), None, Some("cus_1"));
    renewal.is_renewal = true;
    store
        .upsert_payments(&[pay("p1", T, Some("v1"), Some("cus_1")), renewal])
        .unwrap();
    for (model, session) in [
        ("last_non_direct", "referral"),
        ("first_touch", "social"),
        ("last_touch", "direct"),
    ] {
        store.rebuild_attribution("s", model, 90).unwrap();
        let mut got = touches(&store);
        got.sort();
        let want = Some(session.to_string());
        assert_eq!(
            got,
            vec![("p1".into(), want.clone()), ("p2".into(), want)],
            "{model}"
        );
    }
}

#[test]
fn renewal_of_unattributed_first_payment_stays_unattributed() {
    let (_dir, store) = store();
    store
        .insert_events(&[visit("v1", "s1", T - Duration::days(1), "Social")])
        .unwrap();
    let mut renewal = pay("p2", T + Duration::days(29), None, Some("cus_1"));
    renewal.is_renewal = true;
    store
        .upsert_payments(&[pay("p1", T, None, Some("cus_1")), renewal])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    assert!(touches(&store).iter().all(|(_, t)| t.is_none()));
    let r = store.report("s", &period()).unwrap();
    let unattributed = r.channels.iter().find(|c| c.unattributed).unwrap();
    assert_eq!(
        (unattributed.payments, unattributed.revenue_usd),
        (2, 200.0)
    );
    assert!(r.channels.iter().all(|c| c.unattributed || c.payments == 0));
}

#[test]
fn same_customer_on_two_providers_is_two_customers() {
    let (_dir, store) = store();
    store
        .insert_events(&[visit("v1", "s1", T - Duration::days(1), "Social")])
        .unwrap();
    let mut moved = pay("p2", T + Duration::days(29), None, Some("cus_1"));
    moved.provider = "polar".into();
    moved.is_renewal = true;
    store
        .upsert_payments(&[pay("p1", T, Some("v1"), Some("cus_1")), moved])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    let mut got = touches(&store);
    got.sort();
    assert_eq!(
        got,
        vec![("p1".into(), Some("s1".into())), ("p2".into(), None)]
    );
    assert_eq!(store.overview("s", &period()).unwrap().current.customers, 2);
    assert_eq!(store.payment_summary("s", &period()).unwrap().customers, 2);
}

#[test]
fn unattributed_payments_still_count() {
    let (_dir, store) = store();
    store
        .insert_events(&[visit("v1", "s1", T - Duration::days(1), "Social")])
        .unwrap();
    store
        .upsert_payments(&[
            pay("p1", T, Some("v1"), None),
            pay("p2", T, None, Some("cus_9")),
            pay("p3", T, Some("never-seen"), None),
        ])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    let page = store
        .payment_list("s", &period(), PaymentFilter::Unattributed, 10, 0)
        .unwrap();
    assert_eq!(page.total, 2);
    let o = store.overview("s", &period()).unwrap();
    assert_eq!(o.current.payments, 3);
    assert_eq!(o.current.revenue_usd, 300.0);
    assert_eq!(o.current.customers, 3);
    assert_eq!(o.current.visitors, 1);
}

#[test]
fn refunds_reduce_net_revenue() {
    let (_dir, store) = store();
    let mut partial = pay("p1", T, None, None);
    partial.refunded = 2500;
    let mut full = pay("p2", T, None, None);
    full.refunded = 10000;
    let mut no_fx = pay("p3", T, None, None);
    no_fx.amount_usd = None;
    store.upsert_payments(&[partial, full, no_fx]).unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    let o = store.overview("s", &period()).unwrap();
    assert_eq!(o.current.payments, 3);
    assert_eq!(o.current.revenue_usd, 75.0);
    let refunded = store
        .payment_list("s", &period(), PaymentFilter::Refunded, 10, 0)
        .unwrap();
    assert_eq!(refunded.total, 2);
    let net: Vec<_> = refunded.rows.iter().map(|p| p.net_usd).collect();
    assert!(net.contains(&Some(75.0)) && net.contains(&Some(0.0)));
}

#[test]
fn channel_breakdown_sums_to_overview() {
    let (_dir, store) = store();
    store
        .insert_events(&[
            visit("v1", "a", T - Duration::days(2), "Social"),
            visit("v2", "b", T - Duration::days(2), "Paid"),
            visit("v3", "c", T - Duration::days(2), "Direct"),
            visit("v4", "d", T - Duration::days(2), "Social"),
        ])
        .unwrap();
    let mut refunded = pay("p2", T, Some("v2"), None);
    refunded.refunded = 5000;
    let mut no_fx = pay("p4", T, Some("v1"), None);
    no_fx.amount_usd = None;
    store
        .upsert_payments(&[
            pay("p1", T, Some("v1"), None),
            refunded,
            pay("p3", T, None, None),
            no_fx,
        ])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    let o = store.overview("s", &period()).unwrap();
    let rows = store.breakdown("s", &period(), Dimension::Channel).unwrap();
    let revenue: f64 = rows.iter().map(|r| r.revenue_usd).sum();
    let payments: u64 = rows.iter().map(|r| r.payments).sum();
    assert_eq!(revenue, o.current.revenue_usd);
    assert_eq!(payments, o.current.payments);
    assert_eq!(rows[0].label, "Social");
    assert_eq!(rows[0].visitors, 2);
    assert_eq!(rows[0].revenue_per_visitor, Some(50.0));
    assert!(
        rows.iter()
            .any(|r| r.unattributed && r.revenue_usd == 100.0)
    );
    let referrers = store
        .breakdown("s", &period(), Dimension::Referrer)
        .unwrap();
    let mut referrers = referrers;
    referrers.sort_by_key(|r| std::cmp::Reverse(r.visitors));
    assert_eq!(referrers[0].label, "news.ycombinator.com");
}

#[test]
fn referrer_aliases_share_one_domain_row() {
    let (_dir, store) = store();
    let mut events = Vec::new();
    for (i, host) in ["t.co", "twitter.com", "www.x.com"].iter().enumerate() {
        let mut e = visit(&format!("v{i}"), &format!("s{i}"), T, "Social");
        e.referrer_host = Some((*host).to_string());
        events.push(e);
    }
    store.insert_events(&events).unwrap();
    let referrers = store
        .breakdown("s", &period(), Dimension::Referrer)
        .unwrap();
    let mut referrers = referrers;
    referrers.sort_by_key(|r| std::cmp::Reverse(r.visitors));
    assert_eq!(referrers.len(), 1);
    assert_eq!(referrers[0].label, "x.com");
    assert_eq!(referrers[0].visitors, 3);
}

#[test]
fn ai_referrers_carry_revenue() {
    let (_dir, store) = store();
    let mut events = Vec::new();
    for (i, host) in ["chatgpt.com", "chat.openai.com", "claude.ai"]
        .iter()
        .enumerate()
    {
        let mut e = visit(&format!("v{i}"), &format!("s{i}"), T, "AI");
        e.referrer_host = Some((*host).to_string());
        events.push(e);
    }
    store.insert_events(&events).unwrap();
    store
        .upsert_payments(&[
            pay("p1", T, Some("v0"), None),
            pay("p2", T, Some("v1"), None),
            pay("p3", T, Some("v2"), None),
        ])
        .unwrap();
    store.rebuild_attribution("s", "first_touch", 90).unwrap();
    let referrers = store
        .breakdown("s", &period(), Dimension::Referrer)
        .unwrap();
    let row = |label: &str| referrers.iter().find(|r| r.label == label).unwrap();
    assert_eq!(
        (row("chatgpt.com").visitors, row("chatgpt.com").revenue_usd),
        (2, 200.0)
    );
    assert_eq!(row("claude.ai").revenue_usd, 100.0);
}

#[test]
fn journey_lists_sessions_in_order() {
    let (_dir, store) = store();
    let mut goal = visit(
        "v1",
        "s2",
        T - Duration::days(1) + Duration::minutes(2),
        "Direct",
    );
    goal.kind = "goal".into();
    goal.name = Some("signup".into());
    let mut second_page = visit(
        "v1",
        "s2",
        T - Duration::days(1) + Duration::minutes(1),
        "Direct",
    );
    second_page.path = "/pricing".into();
    store
        .insert_events(&[
            goal,
            second_page,
            visit("v1", "s2", T - Duration::days(1), "Direct"),
            visit("v1", "s1", T - Duration::days(4), "Social"),
            visit("v1", "s0", T - Duration::days(200), "Paid"),
        ])
        .unwrap();
    store
        .upsert_payments(&[pay("p1", T, Some("v1"), None)])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    let j = store.journey("s", "stripe", "p1", 90).unwrap().unwrap();
    let ids: Vec<_> = j.sessions.iter().map(|s| s.session_id.as_str()).collect();
    assert_eq!(ids, ["s1", "s2"]);
    assert!(j.sessions[0].credited && !j.sessions[1].credited);
    assert_eq!(j.sessions[0].source, "Hacker News");
    assert_eq!(j.sessions[1].paths, ["/s2", "/pricing"]);
    assert_eq!(j.sessions[1].goals, ["signup"]);
    assert_eq!(j.last_page.as_deref(), Some("/pricing"));
    assert!(store.journey("s", "stripe", "nope", 90).unwrap().is_none());
}
