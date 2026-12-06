use super::*;

fn payment(id: &str, refunded: i64) -> Payment {
    Payment {
        site_id: "s".into(),
        provider: "stripe".into(),
        provider_payment_id: id.into(),
        ts: OffsetDateTime::from_unix_timestamp(1_760_000_000).unwrap(),
        amount: 2900,
        currency: "usd".into(),
        amount_usd: Some(29.0),
        refunded,
        status: if refunded > 0 {
            "refunded".into()
        } else {
            "paid".into()
        },
        visitor_id: Some("v1".into()),
        customer_id: Some("cus_1".into()),
        is_renewal: false,
        plan: None,
    }
}

#[test]
fn a_resync_without_a_rate_keeps_the_usd_amount() {
    let dir = tempfile::tempdir().unwrap();
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    store.upsert_payments(&[payment("pi_1", 0)]).unwrap();
    store
        .upsert_payments(&[Payment {
            amount_usd: None,
            ..payment("pi_1", 0)
        }])
        .unwrap();
    let period = Period {
        from: time::macros::date!(2025 - 01 - 01),
        to: time::macros::date!(2026 - 12 - 31),
        tz: "UTC".into(),
    };
    let rows = store
        .payment_list("s", &period, PaymentFilter::All, 10, 0)
        .unwrap()
        .rows;
    assert_eq!(rows[0].net_usd, Some(29.0));
}

#[test]
fn a_sync_without_a_plan_keeps_the_stored_one() {
    let dir = tempfile::tempdir().unwrap();
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    store
        .upsert_payments(&[Payment {
            plan: Some("Pro".into()),
            ..payment("pi_1", 0)
        }])
        .unwrap();
    store.upsert_payments(&[payment("pi_1", 0)]).unwrap();
    let plan: Option<String> = store
        .conn
        .lock()
        .unwrap()
        .query_row("SELECT plan FROM payments", [], |r| r.get(0))
        .unwrap();
    assert_eq!(plan.as_deref(), Some("Pro"));
}

#[test]
fn upserts_are_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    store
        .upsert_payments(&[payment("pi_1", 0), payment("pi_2", 0)])
        .unwrap();
    store.upsert_payments(&[payment("pi_1", 2900)]).unwrap();
    let period = Period {
        from: time::macros::date!(2025 - 01 - 01),
        to: time::macros::date!(2026 - 12 - 31),
        tz: "UTC".into(),
    };
    let rows = store
        .payment_list("s", &period, PaymentFilter::All, 10, 0)
        .unwrap()
        .rows;
    assert_eq!(rows.len(), 2);
    let pi_1 = rows
        .iter()
        .find(|p| p.provider_payment_id == "pi_1")
        .unwrap();
    assert_eq!((pi_1.refunded, pi_1.net_usd), (2900, Some(0.0)));
}
#[test]
fn refresh_recredits_only_changed_customers() {
    let dir = tempfile::tempdir().unwrap();
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    let at = OffsetDateTime::from_unix_timestamp(1_760_000_000).unwrap();
    let visit = |visitor: &str| Event {
        site_id: "s".into(),
        ts: at - Duration::days(1),
        visitor_id: visitor.into(),
        session_id: format!("{visitor}-s"),
        kind: "pageview".into(),
        name: None,
        path: "/".into(),
        referrer_host: Some("reddit.com".into()),
        utm_source: None,
        utm_medium: None,
        utm_campaign: None,
        utm_content: None,
        utm_term: None,
        channel: "Social".into(),
        country: None,
        device: "Desktop".into(),
        browser: "Firefox".into(),
        os: "macOS".into(),
        region: None,
        city: None,
        host: None,
        language: None,
        direct: None,
    };
    store.insert_events(&[visit("v1"), visit("v2")]).unwrap();
    let other = Payment {
        visitor_id: Some("v2".into()),
        customer_id: Some("cus_2".into()),
        ..payment("pi_2", 0)
    };
    store
        .upsert_payments(&[payment("pi_1", 0), other.clone()])
        .unwrap();
    let refresh = || {
        store
            .refresh_attribution("s", "last_non_direct", 90)
            .unwrap()
    };
    let credit = || -> Vec<(String, Option<String>)> {
        let conn = store.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT provider_payment_id, session_id FROM attribution ORDER BY 1")
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert!(refresh(), "new payments are credited");
    assert!(!refresh(), "nothing changed since");
    store.upsert_payments(&[other]).unwrap();
    assert!(!refresh(), "an unchanged re-read is not a change");

    // Marks pi_2's row, which only a full rebuild may touch.
    store
        .conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE attribution SET session_id = 'kept' WHERE provider_payment_id = 'pi_2'",
            [],
        )
        .unwrap();
    let renewal = Payment {
        ts: at + Duration::days(30),
        visitor_id: None,
        is_renewal: true,
        ..payment("pi_3", 0)
    };
    store.upsert_payments(&[renewal]).unwrap();
    assert!(refresh());
    let pick = |s: &str| Some(s.to_string());
    assert_eq!(
        credit(),
        [
            ("pi_1".into(), pick("v1-s")),
            ("pi_2".into(), pick("kept")),
            ("pi_3".into(), pick("v1-s")),
        ],
        "the renewal inherits its customer's first payment; other customers are left alone"
    );
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    assert_eq!(credit()[1], ("pi_2".into(), pick("v2-s")));
}

#[test]
fn a_repeat_customer_is_new_once_across_all_time() {
    let dir = tempfile::tempdir().unwrap();
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    let at = |d: time::Date| d.with_hms(12, 0, 0).unwrap().assume_utc();
    let (aug, oct) = (
        time::macros::date!(2026 - 08 - 21),
        time::macros::date!(2026 - 10 - 14),
    );
    let first = Payment {
        ts: at(aug),
        provider: "dodo".into(),
        ..payment("pay_aug", 0)
    };
    let again = Payment {
        ts: at(oct),
        provider_payment_id: "pay_oct".into(),
        ..first.clone()
    };
    // The later payment syncs first, as a range-limited sync would.
    store.upsert_payments(std::slice::from_ref(&again)).unwrap();
    store.upsert_payments(&[first, again.clone()]).unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    store.load_index("s");
    let conn = store.read().unwrap();
    for (from, new, renewals) in [(aug, 1, 1), (oct, 0, 1)] {
        let p = Period {
            from,
            to: oct,
            tz: "UTC".into(),
        };
        let split = store.payment_split("s", &p).unwrap();
        assert_eq!(
            (split[0].first_payments, split[0].renewals),
            (new, renewals),
            "{from}"
        );
        assert_eq!(split, stats::payment_split(&conn, "s", &p).unwrap());
        let f = Filter::default();
        let o = store.overview_in("s", &p, &f).unwrap();
        assert_eq!(o.current.new_customers, new, "{from}");
        assert_eq!(o, stats::overview(&conn, "s", &p, &f).unwrap());
    }
    drop(conn);
    drop(store);
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    store.upsert_payments(&[again]).unwrap();
    let renewal: bool = store
        .read()
        .unwrap()
        .query_row(
            "SELECT is_renewal FROM payments WHERE provider_payment_id = 'pay_oct'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(renewal, "a re-sync keeps the repeat payment a renewal");
}

#[test]
fn inr_totals_equal_the_rows_shown() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("e.duckdb");
    let day = |d: u8, h: u8| {
        time::macros::date!(2026 - 08 - 10)
            .replace_day(d)
            .unwrap()
            .with_hms(h, 0, 0)
            .unwrap()
            .assume_utc()
    };
    // Stored before conversions were rounded: each shows as $7.40, unrounded they sum to $22.21.
    let inr = |id: &str, ts: OffsetDateTime, refunded: i64| Payment {
        ts,
        amount: 65000,
        currency: "inr".into(),
        amount_usd: Some(7.4049),
        refunded,
        status: if refunded > 0 {
            "partially_refunded".into()
        } else {
            "paid".into()
        },
        ..payment(id, 0)
    };
    {
        let store = DuckStore::open(&path).unwrap();
        store
            .upsert_payments(&[
                inr("pay_1", day(11, 9), 0),
                inr("pay_2", day(11, 15), 0),
                inr("pay_3", day(12, 9), 0),
                inr("pay_4", day(13, 9), 21667),
            ])
            .unwrap();
    }
    let store = DuckStore::open(&path).unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    let p = Period {
        from: time::macros::date!(2026 - 08 - 10),
        to: time::macros::date!(2026 - 08 - 16),
        tz: "Asia/Kolkata".into(),
    };
    let shown = |usd: f64| crate::dashboard::money(usd);
    let rows = store
        .payment_list("s", &p, PaymentFilter::All, 10, 0)
        .unwrap()
        .rows;
    assert!(rows.iter().all(|r| r.amount_usd == Some(7.4)));
    let row_cents: i64 = rows
        .iter()
        .map(|r| (r.net_usd.unwrap() * 100.0).round() as i64)
        .sum();
    let summary = store.payment_summary("s", &p).unwrap();
    assert_eq!(shown(summary.net_usd), shown(row_cents as f64 / 100.0));
    assert_eq!(shown(summary.net_usd), "$27.13");
    assert_eq!(
        shown(summary.net_usd + summary.refunded_usd),
        shown(4.0 * 7.4)
    );
    let days = stats::timeseries(&store.read().unwrap(), "s", &p, &Filter::default()).unwrap();
    let day_cents: i64 = days
        .iter()
        .map(|d| (d.revenue_usd * 100.0).round() as i64)
        .sum();
    let total = store.overview("s", &p).unwrap().current.revenue_usd;
    assert_eq!(shown(total), shown(day_cents as f64 / 100.0));
    assert_eq!(shown(total), "$27.13");
}

#[test]
fn concurrent_appends_keep_touches_exact() {
    let dir = tempfile::tempdir().unwrap();
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    let (mut events, _, _) = crate::demo::seed("site", OffsetDateTime::now_utc());
    events.sort_by_key(|e| e.ts);
    let mut later = events.split_off(events.len() / 2);
    store.insert_events(&events).unwrap();
    store.load_index("site");
    // Earlier pageviews of stored sessions, then the rest out of order in mixed batches.
    let mut early: Vec<Event> = events
        .iter()
        .filter(|e| e.kind == "pageview")
        .step_by(7)
        .cloned()
        .collect();
    for (i, e) in early.iter_mut().enumerate() {
        e.ts -= time::Duration::seconds(1 + i as i64 % 3);
        e.path = format!("/early{}", i % 2);
    }
    later.extend(early);
    later.reverse();
    let total = (events.len() + later.len()) as u64;
    std::thread::scope(|scope| {
        for t in 0..8 {
            let mine: Vec<Event> = later.iter().skip(t).step_by(8).cloned().collect();
            let store = &store;
            scope.spawn(move || {
                let mut rest = &mine[..];
                let mut n = t + 1;
                while !rest.is_empty() {
                    let (chunk, tail) = rest.split_at(n.min(rest.len()));
                    store.insert_events(chunk).unwrap();
                    rest = tail;
                    n = n % 20 + 1;
                }
            });
        }
    });
    assert_eq!(store.count_events("site").unwrap(), total);
    let conn = store.read().unwrap();
    for (table, key) in [("touches", "session_id"), ("first_touches", "visitor_id")] {
        let rebuilt = format!(
            "SELECT {TOUCH_COLUMNS} FROM events WHERE kind = 'pageview'
                QUALIFY row_number() OVER (PARTITION BY site_id, {key} ORDER BY ts, path) = 1"
        );
        let differ: i64 = conn
            .query_row(
                &format!(
                    "SELECT (SELECT count(*) FROM (SELECT {TOUCH_COLUMNS} FROM {table} EXCEPT {rebuilt}))
                            + (SELECT count(*) FROM ({rebuilt} EXCEPT SELECT {TOUCH_COLUMNS} FROM {table}))"
                ),
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(differ, 0, "{table}");
    }
    let today = OffsetDateTime::now_utc().date();
    let p = Period {
        from: today - time::Duration::days(29),
        to: today,
        tz: "UTC".into(),
    };
    let f = Filter::default();
    let counts = |rows: Vec<BreakdownRow>| {
        let mut v: Vec<_> = rows
            .into_iter()
            .map(|r| (r.label, r.visitors, r.payments))
            .collect();
        v.sort();
        v
    };
    let sql = stats::breakdown(&conn, "site", &p, Dimension::Page, &f).unwrap();
    assert!(!sql.is_empty());
    assert_eq!(
        counts(store.breakdown_in("site", &p, Dimension::Page, &f).unwrap()),
        counts(sql)
    );
    let (a, b) = (
        store.overview("site", &p).unwrap().current,
        stats::overview(&conn, "site", &p, &f).unwrap().current,
    );
    assert_eq!(
        (a.visitors, a.sessions, a.payments),
        (b.visitors, b.sessions, b.payments)
    );
}
#[test]
fn events_written_while_the_index_loads_count_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    let (mut events, _, _) = crate::demo::seed("site", OffsetDateTime::now_utc());
    events.sort_by_key(|e| e.ts);
    let later = events.split_off(events.len() / 2);
    store.insert_events(&events).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for chunk in later.chunks(5) {
                store.insert_events(chunk).unwrap();
            }
        });
        while !store.settled("site") {
            std::thread::yield_now();
        }
    });
    let p = Period {
        from: time::macros::date!(2000 - 01 - 01),
        to: OffsetDateTime::now_utc().date(),
        tz: "UTC".into(),
    };
    let all = crate::visitors::VisitorFilter::default();
    let index = store.visitor_list("site", &p, &all, 1_000_000, 0).unwrap();
    let sql = crate::visitors::visitor_list(&store.read().unwrap(), "site", &p, &all, 1_000_000, 0)
        .unwrap();
    let views = |page: &crate::visitors::VisitorPage| -> u64 {
        page.rows.iter().map(|r| r.pageviews).sum()
    };
    assert_eq!((index.total, views(&index)), (sql.total, views(&sql)));
}

#[test]
fn removing_sample_data_leaves_real_rows_and_the_index_exact() {
    let dir = tempfile::tempdir().unwrap();
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    let now = OffsetDateTime::now_utc();
    let (events, payments, subs) = crate::demo::sample("site", now);
    let sample_events = events.len() as u64;
    store.insert_events(&events).unwrap();
    store.upsert_payments(&payments).unwrap();
    store.replace_subscriptions("site", SAMPLE, &subs).unwrap();
    let mut real = events[0].clone();
    real.visitor_id = "realvisitor1".into();
    real.session_id = "realsession1".into();
    store.insert_events(&[real]).unwrap();
    store.load_index("site");
    let p = Period {
        from: time::macros::date!(2000 - 01 - 01),
        to: now.date(),
        tz: "UTC".into(),
    };
    assert!(store.overview("site", &p).unwrap().current.payments > 0);
    store.remove_sample("site").unwrap();
    store.remove_sample("site").unwrap();
    assert_eq!(store.count_events("site").unwrap(), 1);
    store.load_index("site");
    let o = store.overview("site", &p).unwrap().current;
    assert_eq!((o.visitors, o.payments), (1, 0));
    assert!(sample_events > 1);
    let left: i64 = store
        .read()
        .unwrap()
        .query_row(
            "SELECT (SELECT count(*) FROM payments) + (SELECT count(*) FROM subscriptions)
                 + (SELECT count(*) FROM attribution) + (SELECT count(*) FROM touches WHERE session_id LIKE 'sample-%')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(left, 0);
}
