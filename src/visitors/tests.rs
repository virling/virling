use time::macros::{date, datetime};

use super::*;
use crate::events::{DuckStore, Event, EventStore, Payment};

const T: OffsetDateTime = datetime!(2026-10-01 12:00 UTC);

#[test]
fn each_visit_gets_a_verdict_with_reasons() {
    let page = |secs| Step::Page {
        ts: T,
        path: "/".into(),
        secs,
    };
    let visit = |pageviews, secs: u64, steps| Visit {
        start: T,
        end: T + time::Duration::seconds(secs as i64),
        channel: "Direct".into(),
        referrer_host: None,
        source: "Direct".into(),
        campaign: None,
        pageviews,
        steps,
    };
    let (v, why) = visit(3, 120, vec![page(Some(40)), page(Some(60))]).verdict();
    assert_eq!(v, "Looks human");
    assert_eq!(why, ["viewed 3 pages", "stayed 1m 40s on its pages"]);
    assert_eq!(visit(1, 0, vec![page(None)]).verdict().0, "Suspect");
    assert_eq!(visit(1, 5, vec![page(Some(5))]).verdict().0, "Unusual");
}

fn store() -> (tempfile::TempDir, DuckStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    (dir, store)
}

fn ev(visitor: &str, session: &str, mins: i64, kind: &str, path: &str) -> Event {
    let (name, referrer_host, channel) = match kind {
        "exit" => (Some(path.to_string()), None, "Direct"),
        "goal" => (Some(path.to_string()), None, "Direct"),
        _ if session == "s1" => (None, Some("news.ycombinator.com".into()), "Social"),
        _ => (None, None, "Direct"),
    };
    Event {
        site_id: "s".into(),
        ts: T + Duration::minutes(mins),
        visitor_id: visitor.into(),
        session_id: session.into(),
        kind: kind.into(),
        name,
        path: if matches!(kind, "exit" | "goal") {
            "/pricing".into()
        } else {
            path.into()
        },
        referrer_host,
        utm_source: None,
        utm_medium: None,
        utm_campaign: None,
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

fn pay(id: &str, mins: i64, visitor: Option<&str>, renewal: bool) -> Payment {
    Payment {
        site_id: "s".into(),
        provider: "stripe".into(),
        provider_payment_id: id.into(),
        ts: T + Duration::minutes(mins),
        amount: 2900,
        currency: "usd".into(),
        amount_usd: Some(29.0),
        refunded: 0,
        status: "paid".into(),
        visitor_id: visitor.map(Into::into),
        customer_id: Some("cus_1".into()),
        is_renewal: renewal,
        plan: None,
    }
}

fn period() -> Period {
    Period {
        from: date!(2026 - 09 - 01),
        to: date!(2026 - 12 - 31),
        tz: "UTC".into(),
    }
}

/// v1 lands from HN, reads two pages, clicks out to GitHub; v2 leaves from /docs.
fn seed(store: &DuckStore) {
    store
        .insert_events(&[
            ev("v1", "s1", 0, "pageview", "/"),
            ev("v1", "s1", 2, "pageview", "/pricing"),
            ev("v1", "s1", 3, "goal", "signup"),
            ev("v1", "s1", 5, "exit", "github.com/virling/virling"),
            ev("v2", "s9", 10, "pageview", "/docs"),
            ev("v2", "s9", 14, "leave", "/docs"),
        ])
        .unwrap();
}

fn list(store: &DuckStore, filter: VisitorFilter) -> Vec<VisitorRow> {
    store
        .visitor_list("s", &period(), &filter, 50, 0)
        .unwrap()
        .rows
}

#[test]
fn landing_intent_search_and_sort() {
    let (_dir, store) = store();
    seed(&store);
    store
        .insert_events(&[
            ev("v3", "s3", 20, "pageview", "/blog/x"),
            ev("v3", "s3", 21, "pageview", "/blog/y"),
            ev("v3", "s3", 22, "exit", "buy.stripe.com/abc"),
        ])
        .unwrap();
    let rows = list(&store, VisitorFilter::default());
    let v1 = rows.iter().find(|r| r.visitor_id == "v1").unwrap();
    assert_eq!(v1.landing_page.as_deref(), Some("/"));
    assert!(v1.pricing && !v1.checkout);
    let v3 = rows.iter().find(|r| r.visitor_id == "v3").unwrap();
    assert!(v3.checkout && !v3.pricing);
    let find = |q: &str| {
        list(
            &store,
            VisitorFilter {
                search: Some(q.into()),
                ..Default::default()
            },
        )
        .into_iter()
        .map(|r| r.visitor_id)
        .collect::<Vec<_>>()
    };
    assert_eq!(find("/docs"), ["v2"]);
    assert_eq!(find("ycombinator"), ["v1"]);
    let by_pages = list(
        &store,
        VisitorFilter {
            sort: Some("pages".into()),
            ..Default::default()
        },
    );
    assert_eq!(by_pages[0].pageviews, 2);
    assert_eq!(by_pages[2].visitor_id, "v2");
}

#[test]
fn exit_page_and_link_per_visitor() {
    let (_dir, store) = store();
    seed(&store);
    let rows = list(&store, VisitorFilter::default());
    assert_eq!(rows.len(), 2);
    let (v2, v1) = (&rows[0], &rows[1]);
    assert_eq!(v2.visitor_id, "v2", "latest seen first");
    assert_eq!(v2.exit_page.as_deref(), Some("/docs"));
    assert_eq!(v2.exit_link, None);
    assert_eq!(v1.exit_page.as_deref(), Some("/pricing"));
    assert_eq!(v1.exit_link.as_deref(), Some("github.com/virling/virling"));
    assert_eq!((v1.visits, v1.pageviews), (1, 2));
    assert_eq!(
        (v1.source.as_str(), v1.goals.clone()),
        ("Hacker News", vec!["signup".to_string()])
    );
    let out = list(
        &store,
        VisitorFilter {
            clicked_out: Some(true),
            ..Default::default()
        },
    );
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].visitor_id, "v1");
    let left = list(
        &store,
        VisitorFilter {
            clicked_out: Some(false),
            ..Default::default()
        },
    );
    assert_eq!(left[0].visitor_id, "v2");
    let hn = list(
        &store,
        VisitorFilter {
            hosts: Some(vec!["news.ycombinator.com".into()]),
            ..Default::default()
        },
    );
    assert_eq!(hn.len(), 1);
    let direct = list(
        &store,
        VisitorFilter {
            channel: Some("Direct".into()),
            goal: None,
            ..Default::default()
        },
    );
    assert_eq!(direct[0].visitor_id, "v2");
    let goal = list(
        &store,
        VisitorFilter {
            goal: Some("signup".into()),
            ..Default::default()
        },
    );
    assert_eq!(goal[0].visitor_id, "v1");
}

#[test]
fn a_later_page_cancels_an_earlier_exit_click() {
    let (_dir, store) = store();
    store
        .insert_events(&[
            ev("v1", "s1", 0, "pageview", "/"),
            ev("v1", "s1", 1, "exit", "github.com/virling"),
            ev("v1", "s1", 2, "pageview", "/blog"),
        ])
        .unwrap();
    let rows = list(&store, VisitorFilter::default());
    assert_eq!(rows[0].exit_page.as_deref(), Some("/blog"));
    assert_eq!(rows[0].exit_link, None);
}

#[test]
fn paid_filter_and_lifetime_revenue_include_renewals() {
    let (_dir, store) = store();
    seed(&store);
    store
        .upsert_payments(&[
            pay("p1", 20, Some("v1"), false),
            pay("p2", 60 * 24 * 30, None, true),
        ])
        .unwrap();
    let paid = list(
        &store,
        VisitorFilter {
            paid: Some(true),
            ..Default::default()
        },
    );
    assert_eq!(paid.len(), 1);
    assert_eq!((paid[0].payments, paid[0].revenue_usd), (2, 58.0));
    assert_eq!(paid[0].who, "c:stripe:cus_1", "named like the payment rows");
    let unpaid = list(
        &store,
        VisitorFilter {
            paid: Some(false),
            ..Default::default()
        },
    );
    assert_eq!(
        (unpaid[0].visitor_id.as_str(), unpaid[0].who.as_str()),
        ("v2", "v:v2")
    );
}

#[test]
fn time_on_page_from_next_page_or_leave() {
    let (_dir, store) = store();
    seed(&store);
    let t = store.timeline("s", "v2").unwrap().unwrap();
    let v = t.visits().next().unwrap();
    assert!(matches!(&v.steps[0], Step::Page { path, secs: Some(240), .. } if path == "/docs"));
    assert!(
        matches!(&v.steps[1], Step::Exit { page, link: None, .. } if page == "/docs"),
        "left from /docs"
    );
    let t = store.timeline("s", "v1").unwrap().unwrap();
    let v = t.visits().next().unwrap();
    let secs: Vec<Option<i64>> = v
        .steps
        .iter()
        .filter_map(|s| match s {
            Step::Page { secs, .. } => Some(*secs),
            _ => None,
        })
        .collect();
    assert_eq!(secs, vec![Some(120), Some(180)]);
    assert!(
        matches!(v.steps.last(), Some(Step::Exit { link: Some(l), .. }) if l == "github.com/virling/virling")
    );
    assert!(
        v.steps
            .iter()
            .any(|s| matches!(s, Step::Goal { name, .. } if name == "signup"))
    );
    assert_eq!(v.source, "Hacker News");
}

#[test]
fn page_without_leave_has_unknown_time() {
    let (_dir, store) = store();
    store
        .insert_events(&[ev("v1", "s1", 0, "pageview", "/")])
        .unwrap();
    let t = store.timeline("s", "v1").unwrap().unwrap();
    let v = t.visits().next().unwrap();
    assert!(matches!(v.steps[0], Step::Page { secs: None, .. }));
}

#[test]
fn visits_split_after_thirty_idle_minutes() {
    let (_dir, store) = store();
    store
        .insert_events(&[
            ev("v1", "s1", 0, "pageview", "/"),
            ev("v1", "s1", 29, "pageview", "/a"),
            ev("v1", "s2", 60, "pageview", "/b"),
            ev("v1", "s2", 61, "leave", "/b"),
        ])
        .unwrap();
    let t = store.timeline("s", "v1").unwrap().unwrap();
    let visits: Vec<_> = t.visits().collect();
    assert_eq!(visits.len(), 2);
    assert_eq!(visits[0].pageviews, 2);
    assert_eq!(visits[1].source, "Direct");
    assert!(
        matches!(&visits[0].steps[1], Step::Page { secs: None, .. }),
        "the next visit does not count as time on page"
    );
    assert!(store.timeline("s", "nobody").unwrap().is_none());
}

#[test]
fn payments_sit_in_place_on_the_timeline() {
    let (_dir, store) = store();
    seed(&store);
    store
        .insert_events(&[ev("v1", "s3", 60 * 24 * 3, "pageview", "/changelog")])
        .unwrap();
    let mut refunded = pay("p1", 8, Some("v1"), false);
    refunded.refunded = 2900;
    refunded.status = "refunded".into();
    let mut other = pay("other", 9, Some("v2"), false);
    other.customer_id = Some("cus_2".into());
    store
        .upsert_payments(&[refunded, pay("p2", 60 * 24 * 30, None, true), other])
        .unwrap();
    let t = store.timeline("s", "v1").unwrap().unwrap();
    assert_eq!(t.payments.len(), 2);
    let kinds: Vec<&str> = t
        .entries
        .iter()
        .map(|e| match e {
            Entry::Visit(_) => "visit",
            Entry::Payment(_) => "payment",
        })
        .collect();
    assert_eq!(
        kinds,
        vec!["visit", "visit", "payment"],
        "renewal after the later visit"
    );
    let Entry::Visit(first) = &t.entries[0] else {
        unreachable!()
    };
    let order: Vec<&str> = first
        .steps
        .iter()
        .map(|s| match s {
            Step::Page { .. } => "page",
            Step::Goal { .. } => "goal",
            Step::Left { .. } => "left",
            Step::Back { .. } => "back",
            Step::Exit { .. } => "exit",
            Step::Payment(_) => "payment",
        })
        .collect();
    assert_eq!(order, vec!["page", "page", "goal", "exit", "payment"]);
    assert!(matches!(&first.steps[4], Step::Payment(p) if p.refunded == 2900));
    let Entry::Payment(renewal) = &t.entries[2] else {
        unreachable!()
    };
    assert!(renewal.is_renewal);
    assert_eq!(
        renewal.visitor.as_deref(),
        Some("v1"),
        "linked back by customer"
    );
}
