use serde::Serialize;
use serde_json::Value;
use time::{Date, Duration, OffsetDateTime};

use super::*;
use crate::events::{DuckStore, EventStore};
use crate::stats::{self, Dimension, Period, Step};
use crate::visitors;

pub(super) const SITE: &str = "site";

/// Equal JSON, with floats equal to 1e-6.
pub(super) fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-6
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

/// Rows keyed by label, since float sums can swap rows whose revenue ties.
fn by_label(v: &Value) -> Option<Vec<(String, Value)>> {
    let rows = v.as_array()?;
    let mut keyed: Vec<(String, Value)> = rows
        .iter()
        .map(|r| {
            Some((
                format!("{}{}", r.get("label")?, r.get("unattributed")?),
                r.clone(),
            ))
        })
        .collect::<Option<_>>()?;
    keyed.sort_by(|a, b| a.0.cmp(&b.0));
    Some(keyed)
}

pub(super) fn check<T: Serialize>(what: &str, index: Option<T>, sql: T) {
    let Some(index) = index else { return };
    let (a, b) = (
        serde_json::to_value(index).unwrap(),
        serde_json::to_value(sql).unwrap(),
    );
    if let (Some(x), Some(y)) = (by_label(&a), by_label(&b)) {
        assert_eq!(x.len(), y.len(), "{what}\nindex: {a}\nsql:   {b}");
        for ((k, p), (_, q)) in x.iter().zip(&y) {
            assert!(same(p, q), "{what} {k}\nindex: {p}\nsql:   {q}");
        }
        return;
    }
    assert!(same(&a, &b), "{what}\nindex: {a}\nsql:   {b}");
}

/// The demo seed, half read by the index from the snapshot and half appended through insert_events.
pub(super) fn seeded() -> (tempfile::TempDir, DuckStore, Date) {
    let dir = tempfile::tempdir().unwrap();
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    let now = OffsetDateTime::now_utc();
    let (mut events, payments, subscriptions) = crate::demo::seed(SITE, now);
    events.sort_by_key(|e| e.ts);
    let later = events.split_off(events.len() / 2);
    store.insert_events(&events).unwrap();
    store.upsert_payments(&payments).unwrap();
    store
        .replace_subscriptions(SITE, "stripe", &subscriptions)
        .unwrap();
    store
        .rebuild_attribution(SITE, "last_non_direct", 90)
        .unwrap();
    store.load_index(SITE);
    for chunk in later.chunks(997) {
        store.insert_events(chunk).unwrap();
    }
    (dir, store, now.date())
}

/// The full time zone and range matrix runs in CI; local runs skip the 400 day range and one zone.
pub(super) fn full_matrix() -> bool {
    std::env::var_os("CI").is_some()
}

pub(super) fn filters() -> Vec<Filter> {
    let one = |col: &'static str, v: Option<&str>| Filter {
        first: vec![(col, vec![v.map(str::to_string)])],
        viewed: None,
        ..Default::default()
    };
    vec![
        Filter::default(),
        one("channel", Some("Organic search")),
        one("referrer_host", None),
        Filter {
            first: vec![
                ("country", vec![Some("US".into()), Some("DE".into())]),
                ("device", vec![Some("Desktop".into())]),
            ],
            viewed: None,
            ..Default::default()
        },
        Filter {
            first: Vec::new(),
            viewed: Some("/pricing".into()),
            ..Default::default()
        },
        one("channel", Some("no such channel")),
        Filter {
            returning: Some(true),
            ..Default::default()
        },
        Filter {
            returning: Some(false),
            ..one("channel", Some("Organic search"))
        },
        Filter {
            spent: Some((0.0, None)),
            ..Default::default()
        },
        Filter {
            except: vec![("channel", vec![Some("Organic search".into())])],
            ..Default::default()
        },
        Filter {
            except: vec![("referrer_host", vec![None])],
            ..one("device", Some("Desktop"))
        },
        Filter {
            spent: Some((10.0, Some(60.0))),
            ..Default::default()
        },
        Filter {
            plan: Some("Pro".into()),
            ..Default::default()
        },
        Filter {
            plan: Some("Team".into()),
            ..one("channel", Some("Organic search"))
        },
        Filter {
            plan: Some("no such plan".into()),
            ..Default::default()
        },
    ]
}

#[test]
fn ids_keep_their_strings_and_order() {
    let ids = [
        "4f9c2e1a-0b7d-4c3e-9a8f-1e2d3c4b5a69",
        "4F9C2E1A-0B7D-4C3E-9A8F-1E2D3C4B5A69",
        "vmh3k2x9a8b7c6d5e4f",
        "a-visitor-id-that-is-longer-than-22",
        "",
    ];
    for s in ids {
        let id = Id::from(s);
        assert_eq!(id.to_string(), s);
        assert_eq!(id.key(), key(s));
    }
    assert!(matches!(Id::from(ids[0]), Id::Uuid(_)));
    assert!(matches!(Id::from(ids[2]), Id::Short(..)));
    let mut sorted: Vec<Id> = ids.iter().map(|s| Id::from(*s)).collect();
    sorted.sort();
    let mut want = ids.to_vec();
    want.sort();
    assert_eq!(sorted.iter().map(Id::to_string).collect::<Vec<_>>(), want);
    assert_eq!(std::mem::size_of::<Id>(), 24);
}

#[test]
fn index_reads_match_sql() {
    let (_dir, store, today) = seeded();
    let ix = store.index_for_test(SITE);
    let ix = ix.read().unwrap();
    let conn = store.conn_for_test();
    let z = Zones::default();
    for tz in ["UTC", "America/New_York", "Asia/Kolkata"] {
        for (from, to) in [
            (today, today),
            (today - Duration::days(6), today),
            (today - Duration::days(29), today),
            (today - Duration::days(89), today),
            (today - Duration::days(400), today),
            (today - Duration::days(45), today - Duration::days(40)),
        ] {
            let p = Period {
                from,
                to,
                tz: tz.into(),
            };
            let all = filters();
            let few = if (to - from).whole_days() == 29 || from == to {
                &all[..]
            } else {
                &all[..1]
            };
            for f in few {
                let f = f.clone();
                let at = format!("{tz} {from}..{to} {f:?}");
                check(
                    &format!("overview {at}"),
                    read::overview(&ix, &z, &conn, &p, &f).unwrap(),
                    stats::overview(&conn, SITE, &p, &f).unwrap(),
                );
                check(
                    &format!("timeseries {at}"),
                    read::timeseries(&ix, &z, &conn, &p, &f).unwrap(),
                    stats::timeseries(&conn, SITE, &p, &f).unwrap(),
                );
                check(
                    &format!("hourly {at}"),
                    read::hourly(&ix, &z, &conn, &p, &f).unwrap(),
                    stats::hourly(&conn, SITE, &p, &f).unwrap(),
                );
                for d in [
                    Dimension::Channel,
                    Dimension::Referrer,
                    Dimension::LandingPage,
                    Dimension::Country,
                    Dimension::Campaign,
                    Dimension::Keyword,
                    Dimension::ChannelSource,
                    Dimension::Page,
                    Dimension::Browser,
                    Dimension::Os,
                    Dimension::Device,
                    Dimension::PageSource,
                    Dimension::CountryCity,
                    Dimension::DeviceOs,
                    Dimension::Language,
                    Dimension::Weekday,
                    Dimension::WeekdayHour,
                    Dimension::DirectKind,
                ] {
                    check(
                        &format!("breakdown {d:?} {at}"),
                        read::breakdown(&ix, &z, &conn, &p, d, &f).unwrap(),
                        stats::breakdown(&conn, SITE, &p, d, &f).unwrap(),
                    );
                }
                check(
                    &format!("last_pages {at}"),
                    read::last_pages(&ix, &z, &conn, &p, &f).unwrap(),
                    stats::last_pages(&conn, SITE, &p, &f).unwrap(),
                );
                check(
                    &format!("money_pages {at}"),
                    read::money_pages(&ix, &z, &conn, &p, &f).unwrap(),
                    stats::money_pages(&conn, SITE, &p, &f).unwrap(),
                );
                check(
                    &format!("channel_sources {at}"),
                    read::channel_sources(&ix, &z, &conn, &p, &f).unwrap(),
                    stats::channel_sources(&conn, SITE, &p, &f).unwrap(),
                );
            }
            check(
                &format!("payment_split {tz} {from}..{to}"),
                read::payment_split(&ix, &z, &conn, &p).unwrap(),
                stats::payment_split(&conn, SITE, &p).unwrap(),
            );
            check(
                &format!("facets {tz} {from}..{to}"),
                read::facets(&ix, &z, &conn, &p).unwrap(),
                visitors::facets(&conn, SITE, &p).unwrap(),
            );
        }
    }
}

#[test]
fn index_follows_out_of_order_events() {
    let dir = tempfile::tempdir().unwrap();
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    let now = OffsetDateTime::now_utc();
    let (mut events, payments, _) = crate::demo::seed(SITE, now);
    events.sort_by_key(|e| e.ts);
    let later = events.split_off(events.len() / 2);
    store.insert_events(&events).unwrap();
    store.upsert_payments(&payments).unwrap();
    store
        .rebuild_attribution(SITE, "last_non_direct", 90)
        .unwrap();
    store.load_index(SITE);
    // The rest newest first, plus earlier pageviews of stored sessions.
    let mut early: Vec<Event> = events
        .iter()
        .filter(|e| e.kind == "pageview")
        .step_by(5)
        .cloned()
        .collect();
    for (i, e) in early.iter_mut().enumerate() {
        e.ts -= Duration::seconds(1 + i as i64 % 3);
        e.path = ["/", "/pricing", "/early"][i % 3].into();
    }
    // Sessions begun before the split, and half the others, arrive in order; the rest out of order.
    let begun: HashSet<&str> = events.iter().map(|e| e.session_id.as_str()).collect();
    let (in_order, mut later): (Vec<Event>, Vec<Event>) = later.into_iter().partition(|e| {
        begun.contains(e.session_id.as_str()) || key(&e.session_id).is_multiple_of(2)
    });
    later.reverse();
    // Checkout clicks, some before their session's pageviews.
    let mut order: Vec<Event> = later
        .iter()
        .filter(|e| e.kind == "pageview")
        .step_by(7)
        .map(|e| Event {
            kind: "exit".into(),
            name: Some("buy.stripe.com/tallybird".into()),
            ts: e.ts + Duration::seconds(5),
            ..e.clone()
        })
        .collect();
    // Goals, some before their session's pageviews.
    order.extend(
        later
            .iter()
            .filter(|e| e.kind == "pageview")
            .step_by(11)
            .map(|e| Event {
                kind: "goal".into(),
                name: Some(["signup", "demo_booked"][e.ts.second() as usize % 2].into()),
                ts: e.ts + Duration::seconds(3),
                ..e.clone()
            }),
    );
    order.extend(later);
    order.extend(early);
    let today = now.date();
    let periods: Vec<Period> = ["UTC", "Asia/Kolkata"]
        .into_iter()
        .flat_map(|tz| {
            [
                (today, today),
                (today - Duration::days(29), today),
                (today - Duration::days(400), today),
                (today - Duration::days(45), today - Duration::days(40)),
            ]
            .map(|(from, to)| Period {
                from,
                to,
                tz: tz.into(),
            })
        })
        .collect();
    let funnels = [
        vec![Step::Visit, Step::Paid],
        vec![Step::Visit, Step::Goal("signup".into()), Step::Paid],
        vec![
            Step::Visit,
            Step::Goal("signup".into()),
            Step::Goal("demo_booked".into()),
            Step::Paid,
        ],
        vec![Step::Visit, Step::Page("/pricing".into()), Step::Visit],
    ];
    // Reads before and between the appends, so kept results must follow them.
    let warm = |store: &DuckStore| {
        let ix = store.index_for_test(SITE);
        let ix = ix.read().unwrap();
        let conn = store.conn_for_test();
        let z = Zones::default();
        for p in &periods {
            let f = Filter::default();
            read::money_pages(&ix, &z, &conn, p, &f).unwrap();
            read::breakdown(&ix, &z, &conn, p, Dimension::Weekday, &f).unwrap();
            read::timeseries(&ix, &z, &conn, p, &f).unwrap();
            read::breakdown(&ix, &z, &conn, p, Dimension::Channel, &f).unwrap();
            for steps in &funnels {
                goals::read::funnel(&ix, &z, &conn, p, steps, &f).unwrap();
            }
            goals::read::goal_table(&ix, &z, &conn, p, &[], &f).unwrap();
            read::breakdown(&ix, &z, &conn, p, Dimension::Page, &f).unwrap();
            read::overview(&ix, &z, &conn, p, &f).unwrap();
            read::channel_sources(&ix, &z, &conn, p, &f).unwrap();
            rows::read::almost_paid(&ix, &z, &conn, p).unwrap();
        }
    };
    warm(&store);
    for (i, chunk) in in_order.chunks(23).enumerate() {
        store.insert_events(chunk).unwrap();
        if i % 30 == 0 {
            warm(&store);
        }
    }
    {
        let ix = store.index_for_test(SITE);
        let ix = ix.read().unwrap();
        let conn = store.conn_for_test();
        let z = Zones::default();
        let f = Filter::default();
        for p in &periods {
            for d in [
                Dimension::Channel,
                Dimension::Page,
                Dimension::Country,
                Dimension::WeekdayHour,
            ] {
                check(
                    &format!("in order {d:?} {p:?}"),
                    read::breakdown(&ix, &z, &conn, p, d, &f).unwrap(),
                    stats::breakdown(&conn, SITE, p, d, &f).unwrap(),
                );
            }
            check(
                &format!("in order money_pages {p:?}"),
                read::money_pages(&ix, &z, &conn, p, &f).unwrap(),
                stats::money_pages(&conn, SITE, p, &f).unwrap(),
            );
            check(
                &format!("in order overview {p:?}"),
                read::overview(&ix, &z, &conn, p, &f).unwrap(),
                stats::overview(&conn, SITE, p, &f).unwrap(),
            );
            check(
                &format!("in order channel_sources {p:?}"),
                read::channel_sources(&ix, &z, &conn, p, &f).unwrap(),
                stats::channel_sources(&conn, SITE, p, &f).unwrap(),
            );
            check(
                &format!("in order timeseries {p:?}"),
                read::timeseries(&ix, &z, &conn, p, &f).unwrap(),
                stats::timeseries(&conn, SITE, p, &f).unwrap(),
            );
            check(
                &format!("in order almost_paid {p:?}"),
                rows::read::almost_paid(&ix, &z, &conn, p).unwrap(),
                crate::almost::almost_paid(&conn, SITE, p).unwrap(),
            );
        }
    }
    for (i, chunk) in order.chunks(37).enumerate() {
        store.insert_events(chunk).unwrap();
        if i % 40 == 0 {
            warm(&store);
        }
    }
    let ix = store.index_for_test(SITE);
    let ix = ix.read().unwrap();
    let conn = store.conn_for_test();
    let z = Zones::default();
    // Last warmed first, while their kept first views are still there.
    for p in periods.iter().rev() {
        for steps in &funnels {
            check(
                &format!("funnel {steps:?} {p:?}"),
                goals::read::funnel(&ix, &z, &conn, p, steps, &Filter::default()).unwrap(),
                stats::funnel(&conn, SITE, p, steps, &Filter::default()).unwrap(),
            );
        }
        check(
            &format!("goal_table {p:?}"),
            goals::read::goal_table(&ix, &z, &conn, p, &[], &Filter::default()).unwrap(),
            stats::goal_table(&conn, SITE, p, &[], &Filter::default()).unwrap(),
        );
    }
    for p in &periods {
        {
            let p = p.clone();
            let f = Filter::default();
            let at = format!("{} {}..{}", p.tz, p.from, p.to);
            check(
                &format!("timeseries {at}"),
                read::timeseries(&ix, &z, &conn, &p, &f).unwrap(),
                stats::timeseries(&conn, SITE, &p, &f).unwrap(),
            );
            for d in [
                Dimension::Channel,
                Dimension::Referrer,
                Dimension::LandingPage,
                Dimension::Country,
                Dimension::ChannelSource,
                Dimension::Page,
                Dimension::PageSource,
                Dimension::DeviceOs,
                Dimension::Weekday,
                Dimension::WeekdayHour,
            ] {
                check(
                    &format!("breakdown {d:?} {at}"),
                    read::breakdown(&ix, &z, &conn, &p, d, &f).unwrap(),
                    stats::breakdown(&conn, SITE, &p, d, &f).unwrap(),
                );
            }
            check(
                &format!("last_pages {at}"),
                read::last_pages(&ix, &z, &conn, &p, &f).unwrap(),
                stats::last_pages(&conn, SITE, &p, &f).unwrap(),
            );
            check(
                &format!("money_pages {at}"),
                read::money_pages(&ix, &z, &conn, &p, &f).unwrap(),
                stats::money_pages(&conn, SITE, &p, &f).unwrap(),
            );
            check(
                &format!("channel_sources {at}"),
                read::channel_sources(&ix, &z, &conn, &p, &f).unwrap(),
                stats::channel_sources(&conn, SITE, &p, &f).unwrap(),
            );
            check(
                &format!("overview {at}"),
                read::overview(&ix, &z, &conn, &p, &f).unwrap(),
                stats::overview(&conn, SITE, &p, &f).unwrap(),
            );
            check(
                &format!("almost_paid {at}"),
                rows::read::almost_paid(&ix, &z, &conn, &p).unwrap(),
                crate::almost::almost_paid(&conn, SITE, &p).unwrap(),
            );
        }
    }
}

#[test]
fn last_touch_reads_match_sql() {
    let (_dir, store, today) = seeded();
    store.rebuild_attribution(SITE, "last_touch", 90).unwrap();
    let ix = store.index_for_test(SITE);
    let ix = ix.read().unwrap();
    let conn = store.conn_for_test();
    let z = Zones::default();
    for from in [today - Duration::days(29), today - Duration::days(400)] {
        let p = Period {
            from,
            to: today,
            tz: "UTC".into(),
        };
        let f = Filter::default();
        check(
            &format!("overview {from}"),
            read::overview(&ix, &z, &conn, &p, &f).unwrap(),
            stats::overview(&conn, SITE, &p, &f).unwrap(),
        );
        for d in [Dimension::Channel, Dimension::Referrer, Dimension::Country] {
            check(
                &format!("breakdown {d:?} {from}"),
                read::breakdown(&ix, &z, &conn, &p, d, &f).unwrap(),
                stats::breakdown(&conn, SITE, &p, d, &f).unwrap(),
            );
        }
        check(
            &format!("payment_split {from}"),
            read::payment_split(&ix, &z, &conn, &p).unwrap(),
            stats::payment_split(&conn, SITE, &p).unwrap(),
        );
    }
}

#[test]
fn setup_matches_sql() {
    let (_dir, store, _) = seeded();
    let ix = store.index_for_test(SITE);
    let conn = store.conn_for_test();
    assert_eq!(
        read::setup(&ix.read().unwrap()),
        stats::setup(&conn, SITE).unwrap()
    );
}

#[test]
fn store_reads_use_the_index_and_follow_new_events() {
    let (_dir, store, today) = seeded();
    let p = Period {
        from: today - Duration::days(29),
        to: today,
        tz: "UTC".into(),
    };
    let before = store.overview("site", &p).unwrap();
    let mut e = crate::demo::seed(SITE, OffsetDateTime::now_utc())
        .0
        .remove(0);
    e.ts = OffsetDateTime::now_utc();
    e.visitor_id = "brand-new-visitor".into();
    e.session_id = "brand-new-session".into();
    e.kind = "pageview".into();
    store.insert_events(&[e]).unwrap();
    let after = store.overview("site", &p).unwrap();
    assert_eq!(after.current.visitors, before.current.visitors + 1);
    let conn = store.conn_for_test();
    check(
        "overview",
        Some(after),
        stats::overview(&conn, SITE, &p, &Filter::default()).unwrap(),
    );
}
