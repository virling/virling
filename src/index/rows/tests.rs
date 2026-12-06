use time::Duration;

use super::*;
use crate::index::tests::{SITE, check, filters, seeded};
use crate::{stats, visitors};

#[test]
fn rows_match_sql() {
    let (_dir, store, today) = seeded();
    let ix = store.index_for_test(SITE);
    let ix = ix.read().unwrap();
    let conn = store.conn_for_test();
    let z = Zones::default();
    let all = Period {
        from: today - Duration::days(4000),
        to: today + Duration::days(1),
        tz: "UTC".into(),
    };
    let mut people: Vec<String> = Vec::new();
    for tz in ["UTC", "America/New_York"] {
        for (from, to) in [
            (today, today),
            (today - Duration::days(1), today),
            (today - Duration::days(29), today),
            (today - Duration::days(400), today),
            (today - Duration::days(45), today - Duration::days(40)),
        ] {
            let p = Period {
                from,
                to,
                tz: tz.into(),
            };
            let at = format!("{tz} {from}..{to}");
            for f in filters() {
                for filter in [
                    PaymentFilter::All,
                    PaymentFilter::Attributed,
                    PaymentFilter::Unattributed,
                    PaymentFilter::Refunded,
                ] {
                    for (limit, offset) in [(10, 0), (7, 3), (100_000, 0)] {
                        let what = format!("payment_list {at} {filter:?} {f:?} {limit} {offset}");
                        let sql = stats::payment_list(&conn, SITE, &p, filter, limit, offset, &f)
                            .unwrap();
                        let index =
                            read::payment_list(&ix, &z, &conn, &p, filter, limit, offset, &f)
                                .unwrap();
                        check(&what, index, sql);
                    }
                }
            }
            check(
                &format!("payment_summary {at}"),
                read::payment_summary(&ix, &z, &conn, &p).unwrap(),
                stats::payment_summary(&conn, SITE, &p).unwrap(),
            );
            let sorted = |mut v: Vec<PathPay>| {
                v.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
                v
            };
            check(
                &format!("path_to_purchase {at}"),
                read::path_to_purchase(&ix, &z, &conn, &p)
                    .unwrap()
                    .map(sorted),
                sorted(stats::path_to_purchase(&conn, SITE, &p).unwrap()),
            );
            check(
                &format!("almost_paid {at}"),
                read::almost_paid(&ix, &z, &conn, &p).unwrap(),
                crate::almost::almost_paid(&conn, SITE, &p).unwrap(),
            );
            let goals = stats::goal_counts(&conn, SITE, &p).unwrap();
            check(
                &format!("goal_counts {at}"),
                read::goal_counts(&ix, &z, &conn, &p).unwrap(),
                goals.clone(),
            );
            for g in &goals {
                for (limit, offset) in [(10, 0), (100_000, 0)] {
                    let sql = stats::goal_list(&conn, SITE, &p, &g.name, limit, offset).unwrap();
                    let who: Vec<Who> = sql
                        .1
                        .iter()
                        .map(|r| Who {
                            visitor_id: Some(r.visitor_id.clone()),
                            session_id: Some(r.session_id.clone()),
                            ts: r.ts,
                        })
                        .collect();
                    check(
                        &format!("goal_list {at} {}", g.name),
                        read::goal_list(&ix, &z, &conn, &p, &g.name, limit, offset).unwrap(),
                        sql,
                    );
                    check(
                        &format!("goal activity {at}"),
                        read::activity(&ix, &z, &conn, tz, &who).unwrap(),
                        stats::activity(&conn, SITE, tz, &who).unwrap(),
                    );
                }
            }
            let channel = stats::breakdown(
                &conn,
                SITE,
                &p,
                stats::Dimension::Channel,
                &Filter::default(),
            )
            .unwrap()
            .into_iter()
            .find_map(|r| r.key);
            let goal = goals.first().map(|g| g.name.clone());
            let hosts: Vec<String> = visitors::facets(&conn, SITE, &p)
                .unwrap()
                .sources
                .into_iter()
                .filter_map(|s| s.1)
                .take(3)
                .collect();
            for vf in [
                VisitorFilter::default(),
                VisitorFilter {
                    sort: Some("pages".into()),
                    ..Default::default()
                },
                VisitorFilter {
                    sort: Some("revenue".into()),
                    ..Default::default()
                },
                VisitorFilter {
                    search: Some("pricing".into()),
                    sort: Some("visits".into()),
                    ..Default::default()
                },
                VisitorFilter {
                    paid: Some(true),
                    ..Default::default()
                },
                VisitorFilter {
                    paid: Some(false),
                    ..Default::default()
                },
                VisitorFilter {
                    clicked_out: Some(true),
                    ..Default::default()
                },
                VisitorFilter {
                    clicked_out: Some(false),
                    ..Default::default()
                },
                VisitorFilter {
                    goal: goal.clone(),
                    ..Default::default()
                },
                VisitorFilter {
                    channel: channel.clone(),
                    ..Default::default()
                },
                VisitorFilter {
                    hosts: Some(hosts.clone()),
                    ..Default::default()
                },
            ] {
                for (limit, offset) in [(50, 0), (25, 25), (100_000, 0)] {
                    let sql = visitors::visitor_list(&conn, SITE, &p, &vf, limit, offset).unwrap();
                    let who: Vec<Who> = sql
                        .rows
                        .iter()
                        .map(|r| Who {
                            visitor_id: Some(r.visitor_id.clone()),
                            session_id: None,
                            ts: r.last_seen,
                        })
                        .collect();
                    if limit == 50 {
                        people.extend(sql.rows.iter().map(|r| r.visitor_id.clone()));
                        check(
                            &format!("visitor activity {at}"),
                            read::activity(&ix, &z, &conn, tz, &who).unwrap(),
                            stats::activity(&conn, SITE, tz, &who).unwrap(),
                        );
                    }
                    check(
                        &format!("visitor_list {at} {vf:?} {limit} {offset}"),
                        read::visitor_list(&ix, &z, &conn, &p, &vf, limit, offset).unwrap(),
                        sql,
                    );
                }
            }
        }
    }
    let pays = stats::payment_list(
        &conn,
        SITE,
        &all,
        PaymentFilter::All,
        100_000,
        0,
        &Filter::default(),
    )
    .unwrap();
    let who: Vec<Who> = pays.rows.iter().map(Who::of).collect();
    check(
        "payment activity",
        read::activity(&ix, &z, &conn, "Asia/Kolkata", &who).unwrap(),
        stats::activity(&conn, SITE, "Asia/Kolkata", &who).unwrap(),
    );
    for r in &pays.rows {
        for window in [1, 30, 90] {
            check(
                &format!("journey {} {window}", r.provider_payment_id),
                Some(
                    ix.journey(&r.provider, &r.provider_payment_id, window)
                        .unwrap(),
                ),
                stats::journey(&conn, SITE, &r.provider, &r.provider_payment_id, window)
                    .unwrap()
                    .unwrap(),
            );
        }
        people.extend(r.visitor.clone());
    }
    people.sort();
    people.dedup();
    assert!(
        pays.rows.len() > 50 && people.len() > 100,
        "{} {}",
        pays.rows.len(),
        people.len()
    );
    eprintln!(
        "checked {} payments and {} visitors",
        pays.rows.len(),
        people.len()
    );
    people.push("no-such-visitor".into());
    for v in &people {
        check(
            &format!("timeline {v}"),
            Some(ix.timeline(v)),
            visitors::timeline(&conn, SITE, v).unwrap(),
        );
    }
}

#[test]
fn timelines_with_returns_match_sql() {
    use crate::events::{DuckStore, Event, EventStore};
    use crate::visitors::{Entry, Step};
    let dir = tempfile::tempdir().unwrap();
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    let t0 = time::OffsetDateTime::now_utc() - Duration::days(1);
    let ev = |v: &str, s: &str, secs: i64, kind: &str, path: &str, name: Option<&str>| Event {
        site_id: SITE.into(),
        ts: t0 + Duration::seconds(secs),
        visitor_id: v.into(),
        session_id: s.into(),
        kind: kind.into(),
        name: name.map(Into::into),
        path: path.into(),
        referrer_host: (secs == 0).then(|| "news.ycombinator.com".into()),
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
    };
    // r1 clicks out to x.com and comes back by Back, then returns 15 minutes later as a new visit.
    let r1 = |s, secs, kind, path, name| ev("r1", s, secs, kind, path, name);
    store
        .insert_events(&[
            r1("a", 0, "pageview", "/", None),
            r1("a", 60, "exit", "/", Some("x.com/virling")),
            r1("a", 60, "leave", "/", None),
            r1("a", 179, "back", "/", None),
            r1("a", 180, "pageview", "/", None),
            r1("a", 240, "pageview", "/pricing", None),
            r1("a", 300, "leave", "/pricing", None),
            r1("b", 1200, "pageview", "/", None),
        ])
        .unwrap();
    store.load_index(SITE);
    // r2 spends 10 minutes on checkout and comes back to the same visit.
    let r2 = |secs, kind, path| ev("r2", "c", secs, kind, path, None);
    store
        .insert_events(&[
            r2(0, "pageview", "/pricing"),
            r2(30, "leave", "/pricing"),
            r2(629, "back", "/welcome"),
            r2(630, "pageview", "/welcome"),
        ])
        .unwrap();
    let ix = store.index_for_test(SITE);
    let ix = ix.read().unwrap();
    let conn = store.conn_for_test();
    for v in ["r1", "r2"] {
        check(
            &format!("timeline {v}"),
            Some(ix.timeline(v)),
            visitors::timeline(&conn, SITE, v).unwrap(),
        );
    }
    let kinds = |v: &str| -> Vec<Vec<&'static str>> {
        let t = ix.timeline(v).unwrap();
        t.entries
            .iter()
            .filter_map(|e| match e {
                Entry::Visit(v) => Some(
                    v.steps
                        .iter()
                        .map(|s| match s {
                            Step::Page { .. } => "page",
                            Step::Left { domain, .. } if domain == "x.com" => "left x.com",
                            Step::Back { .. } => "back",
                            Step::Exit { .. } => "exit",
                            _ => "other",
                        })
                        .collect(),
                ),
                Entry::Payment(_) => None,
            })
            .collect()
    };
    assert_eq!(
        kinds("r1"),
        vec![
            vec!["page", "left x.com", "back", "page", "page", "exit"],
            vec!["page", "exit"],
        ]
    );
    assert_eq!(kinds("r2"), vec![vec!["page", "back", "page", "exit"]]);
    let t = ix.timeline("r1").unwrap();
    let Entry::Visit(first) = &t.entries[0] else {
        unreachable!()
    };
    assert!(
        matches!(first.steps[0], Step::Page { secs: Some(60), .. }),
        "time away is not time on page"
    );
}
