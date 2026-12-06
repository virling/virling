use super::*;

#[test]
fn last_pages_credit_the_page_viewed_before_paying() {
    let (_dir, store) = store();
    let page = |v: &str, s: &str, ts, path: &str| {
        let mut e = visit(v, s, ts, "Direct");
        e.path = path.into();
        e
    };
    store
        .insert_events(&[
            page("v1", "a", T - Duration::hours(2), "/"),
            page("v1", "a", T - Duration::hours(1), "/pricing"),
            page("v1", "a", T + Duration::minutes(5), "/thanks"),
            page("v2", "b", T - Duration::hours(1), "/pricing"),
            page("v3", "c", T - Duration::hours(3), "/compare"),
        ])
        .unwrap();
    store
        .upsert_payments(&[
            pay("p1", T, Some("v1"), None),
            pay("p2", T, Some("v3"), None),
            pay("p3", T, None, None),
        ])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    let rows = store
        .last_pages_in("s", &period(), &Filter::default())
        .unwrap();
    let got: Vec<_> = rows
        .iter()
        .map(|r| (r.label.as_str(), r.visitors, r.payments, r.revenue_usd))
        .collect();
    assert_eq!(got, [("/pricing", 2, 1, 100.0), ("/compare", 1, 1, 100.0)]);
    assert_eq!(rows[0].revenue_per_visitor, Some(50.0));
}

#[test]
fn visit_time_averages_visits_with_two_events() {
    let (_dir, store) = store();
    let mut more = visit("v1", "a", T + Duration::minutes(4), "Social");
    more.path = "/more".into();
    let mut longer = visit("v2", "b", T + Duration::minutes(10), "Social");
    longer.path = "/more".into();
    store
        .insert_events(&[
            visit("v1", "a", T, "Social"),
            more,
            visit("v2", "b", T, "Social"),
            longer,
            visit("v3", "c", T, "Paid"),
        ])
        .unwrap();
    let o = store.overview("s", &period()).unwrap();
    assert_eq!(o.current.avg_visit_secs, Some(420.0));
    assert_eq!(o.previous.avg_visit_secs, None);
    let rows = store.breakdown("s", &period(), Dimension::Channel).unwrap();
    let secs = |l: &str| rows.iter().find(|r| r.label == l).unwrap().avg_visit_secs;
    assert_eq!(secs("Social"), Some(420.0));
    assert_eq!(secs("Paid"), None);
}

#[test]
fn report_loads_everything_for_a_range() {
    let (_dir, store) = store();
    let mut goal = visit("v3", "c", T, "Direct");
    goal.kind = "goal".into();
    goal.name = Some("signup".into());
    store
        .insert_events(&[
            visit("v1", "a", T - Duration::days(2), "Social"),
            visit("v1", "a2", T - Duration::hours(1), "Direct"),
            visit("v2", "b", T - Duration::days(2), "Paid"),
            visit("v3", "c", T, "Direct"),
            goal,
        ])
        .unwrap();
    store
        .upsert_payments(&[pay("p1", T, Some("v1"), None), pay("p2", T, None, None)])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    let r = store.report("s", &period()).unwrap();
    assert_eq!(r.overview.current.sessions, 4);
    assert_eq!(r.overview.current.conversion, Some(1.0 / 3.0));
    assert_eq!(r.days.len(), 61);
    assert_eq!(r.previous_days.len(), 61);
    assert_eq!(r.previous_days[0].date, date!(2026 - 07 - 02));
    let day = r.days.iter().find(|d| d.date == T.date()).unwrap();
    assert_eq!(
        day.by_channel,
        vec![(None, 100.0), (Some("Social".to_string()), 100.0)]
    );
    let split: f64 = day.by_channel.iter().map(|c| c.1).sum();
    assert_eq!(split, day.revenue_usd);
    assert_eq!((day.visitors, day.customers), (2, 2));
    assert_eq!(day.conversion, Some(0.5));
    assert_eq!(day.revenue_per_visitor, Some(50.0), "matched revenue only");
    let cur = &r.overview.current;
    assert_eq!((cur.converted, cur.matched_payments), (1, 1));
    assert_eq!(cur.revenue_per_visitor, Some(100.0 / 3.0));
    assert_eq!(r.channels[0].label, "Social");
    assert_eq!(r.referrers[0].label, "news.ycombinator.com");
    assert!(r.landing_pages.iter().any(|p| p.label == "/a"));
    assert_eq!(r.countries[0].key.as_deref(), Some("DE"));
    assert!(
        r.channel_sources
            .contains(&("Social".into(), vec!["Hacker News".into()]))
    );
    assert_eq!(r.setup.first_event, Some(T - Duration::days(2)));
    assert!(r.setup.has_goals);
    assert_eq!(r.setup.payments, 2);
    assert_eq!(
        r.setup
            .first_match
            .map(|p| p.provider_payment_id)
            .as_deref(),
        Some("p1")
    );
}

#[test]
fn empty_site_has_no_setup_facts() {
    let (_dir, store) = store();
    let r = store.report("s", &period()).unwrap();
    assert_eq!(r.setup.first_event, None);
    assert!(!r.setup.has_goals && r.setup.first_match.is_none());
    assert!(r.days.iter().all(|d| d.conversion.is_none()));
}

#[test]
fn payments_carry_first_touch_and_journey_device() {
    let (_dir, store) = store();
    let mut later = visit("v1", "s2", T - Duration::days(1), "Referral");
    later.browser = "Chrome".into();
    later.country = Some("IN".into());
    store
        .insert_events(&[visit("v1", "s1", T - Duration::days(6), "Social"), later])
        .unwrap();
    let mut renewal = pay("p2", T + Duration::days(30), None, Some("cus_1"));
    renewal.is_renewal = true;
    store
        .upsert_payments(&[
            pay("p1", T, Some("v1"), Some("cus_1")),
            renewal,
            pay("p3", T, None, None),
        ])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    let rows = store
        .payment_list("s", &period(), PaymentFilter::All, 10, 0)
        .unwrap()
        .rows;
    let first = |id: &str| {
        rows.iter()
            .find(|p| p.provider_payment_id == id)
            .unwrap()
            .first_touch
            .as_ref()
            .map(|f| f.source.clone())
    };
    assert_eq!(first("p1").as_deref(), Some("Hacker News"));
    assert_eq!(first("p2").as_deref(), Some("Hacker News"));
    assert_eq!(first("p3"), None);
    let j = store.journey("s", "stripe", "p1", 90).unwrap().unwrap();
    assert_eq!(j.country.as_deref(), Some("IN"));
    assert_eq!(j.browser.as_deref(), Some("Chrome"));
    assert_eq!(j.device.as_deref(), Some("Desktop"));
    assert_eq!(j.sessions.len(), 2);
}

#[test]
fn payment_summary_matches_filters() {
    let (_dir, store) = store();
    store
        .insert_events(&[visit("v1", "s1", T - Duration::days(1), "Social")])
        .unwrap();
    let mut partial = pay("p2", T, None, Some("cus_1"));
    partial.refunded = 2500;
    let mut full = pay("p3", T, None, Some("cus_1"));
    full.refunded = 10000;
    store
        .upsert_payments(&[pay("p1", T, Some("v1"), None), partial, full])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    let s = store.payment_summary("s", &period()).unwrap();
    assert_eq!(
        (s.payments, s.attributed, s.unattributed, s.refunded),
        (3, 1, 2, 2)
    );
    assert_eq!(s.customers, 2);
    assert_eq!((s.net_usd, s.refunded_usd), (175.0, 125.0));
    for (filter, n) in [
        (PaymentFilter::Attributed, s.attributed),
        (PaymentFilter::Unattributed, s.unattributed),
        (PaymentFilter::Refunded, s.refunded),
    ] {
        assert_eq!(
            store
                .payment_list("s", &period(), filter, 0, 0)
                .unwrap()
                .total,
            n
        );
    }
}

#[test]
fn days_follow_site_timezone() {
    let (_dir, store) = store();
    store
        .insert_events(&[visit("v1", "s1", datetime!(2026-10-01 20:00 UTC), "Direct")])
        .unwrap();
    store
        .upsert_payments(&[pay("p1", datetime!(2026-10-01 20:00 UTC), None, None)])
        .unwrap();
    let p = Period {
        from: date!(2026 - 10 - 01),
        to: date!(2026 - 10 - 02),
        tz: "Asia/Kolkata".into(),
    };
    let days = store.timeseries("s", &p).unwrap();
    assert_eq!(days.len(), 2);
    assert_eq!((days[0].visitors, days[0].revenue_usd), (0, 0.0));
    assert_eq!(
        (days[1].date, days[1].visitors, days[1].revenue_usd),
        (date!(2026 - 10 - 02), 1, 100.0)
    );
    assert_eq!(p.previous().from, date!(2026 - 09 - 29));
}

#[test]
fn activity_counts_sessions_per_day_before_the_payment() {
    let (_dir, store) = store();
    let mut late = visit("v1", "c", T - Duration::hours(1), "Direct");
    late.os = "iOS".into();
    late.device = "Mobile".into();
    store
        .insert_events(&[
            visit("v1", "a", T - Duration::days(20), "Social"),
            visit("v1", "b", T - Duration::days(3), "Referral"),
            late,
            visit("v1", "d", T + Duration::hours(1), "Direct"),
        ])
        .unwrap();
    let who = Who {
        visitor_id: Some("v1".into()),
        session_id: None,
        ts: T,
    };
    let nobody = Who {
        visitor_id: None,
        session_id: None,
        ts: T,
    };
    let got = store.activity("s", "UTC", &[who, nobody]).unwrap();
    let mut want = vec![0; ACTIVITY_DAYS];
    want[ACTIVITY_DAYS - 4] = 1;
    want[ACTIVITY_DAYS - 1] = 1;
    assert_eq!(got[0].days, want, "older and later visits are left out");
    assert_eq!(got[0].os.as_deref(), Some("iOS"));
    assert_eq!(got[0].device.as_deref(), Some("Mobile"));
    assert_eq!(got[0].country.as_deref(), Some("DE"));
    assert_eq!(got[1].days, vec![0; ACTIVITY_DAYS]);
    assert_eq!(got[1].os, None);
}

#[test]
fn goal_completions_list_source_and_spend() {
    let (_dir, store) = store();
    let mut goal = visit("v1", "b", T + Duration::minutes(5), "Direct");
    goal.kind = "goal".into();
    goal.name = Some("signup".into());
    goal.referrer_host = None;
    store
        .insert_events(&[
            visit("v1", "a", T - Duration::days(2), "Direct"),
            visit("v1", "b", T, "Social"),
            goal,
        ])
        .unwrap();
    store
        .upsert_payments(&[pay("p1", T + Duration::hours(1), Some("v1"), None)])
        .unwrap();
    let counts = store.goal_counts("s", &period()).unwrap();
    assert_eq!(
        counts,
        vec![GoalCount {
            name: "signup".into(),
            completions: 1
        }]
    );
    let (total, rows) = store.goal_list("s", &period(), "signup", 10, 0).unwrap();
    assert_eq!(total, 1);
    assert_eq!(
        rows[0].source, "Hacker News",
        "the session's landing source"
    );
    assert_eq!(rows[0].first_ts, Some(T - Duration::days(2)));
    assert_eq!(rows[0].spent_usd, 100.0);
    assert!(
        store
            .goal_list("s", &period(), "nope", 10, 0)
            .unwrap()
            .1
            .is_empty()
    );
}

#[test]
fn breakdowns_cover_every_card_tab() {
    let (_dir, store) = store();
    let mut a = visit("v1", "a", T, "Social");
    a.utm_campaign = Some("launch".into());
    a.utm_term = Some("invoices".into());
    a.region = Some("Bavaria".into());
    a.city = Some("Munich".into());
    a.host = Some("docs.example.com".into());
    a.os = "iOS".into();
    a.language = Some("de-DE".into());
    let mut second = visit("v1", "a", T + Duration::minutes(1), "Social");
    second.path = "/pricing".into();
    let mut exit = visit("v1", "a", T + Duration::minutes(2), "Social");
    exit.kind = "exit".into();
    exit.name = Some("github.com/acme".into());
    let b = visit("v2", "b", T, "Direct");
    store.insert_events(&[a, second, exit, b]).unwrap();
    store
        .upsert_payments(&[pay("p1", T + Duration::hours(1), Some("v1"), Some("c1"))])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 30)
        .unwrap();
    let rows = |d| store.breakdown("s", &period(), d).unwrap();
    let find = |d, key: &str| {
        rows(d)
            .into_iter()
            .find(|r| r.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{d:?} {key}"))
    };
    let campaign = find(Dimension::Campaign, "launch");
    assert_eq!((campaign.visitors, campaign.customers), (1, 1));
    assert_eq!(campaign.revenue_usd, 100.0);
    assert_eq!(find(Dimension::Keyword, "invoices").visitors, 1);
    assert_eq!(find(Dimension::Page, "/pricing").revenue_usd, 100.0);
    assert_eq!(find(Dimension::LandingPage, "/a").revenue_usd, 100.0);
    assert!(
        rows(Dimension::LandingPage)
            .iter()
            .all(|r| r.key.as_deref() != Some("/pricing"))
    );
    assert_eq!(find(Dimension::Os, "iOS").visitors, 1);
    assert_eq!(find(Dimension::Os, "macOS").revenue_usd, 0.0);
    let de = find(Dimension::Language, "de-DE");
    assert_eq!((de.visitors, de.revenue_usd), (1, 100.0));
    assert_eq!(
        find(Dimension::ChannelSource, "Social|news.ycombinator.com").revenue_usd,
        100.0
    );
    assert_eq!(find(Dimension::ChannelSource, "Direct|").visitors, 1);
}

#[test]
fn filters_scope_numbers_to_matching_sessions() {
    let (_dir, store) = store();
    let mut pricing = visit("v1", "a", T + Duration::minutes(1), "Social");
    pricing.path = "/pricing".into();
    let mut goal = visit("v1", "a", T + Duration::minutes(2), "Social");
    goal.kind = "goal".into();
    goal.name = Some("signup".into());
    store
        .insert_events(&[
            visit("v1", "a", T, "Social"),
            pricing,
            goal,
            visit("v2", "b", T, "Direct"),
        ])
        .unwrap();
    store
        .upsert_payments(&[
            pay("p1", T + Duration::hours(1), Some("v1"), None),
            pay("p2", T + Duration::hours(1), None, None),
        ])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 30)
        .unwrap();
    let social = Filter {
        first: vec![("channel", vec![Some("Social".into())])],
        viewed: None,
        ..Default::default()
    };
    let t = store.overview_in("s", &period(), &social).unwrap().current;
    assert_eq!((t.visitors, t.payments, t.revenue_usd), (1, 1, 100.0));
    let quoted = Filter {
        first: vec![("channel", vec![Some("x' OR '1'='1".into())])],
        viewed: None,
        ..Default::default()
    };
    assert_eq!(
        store
            .overview_in("s", &period(), &quoted)
            .unwrap()
            .current
            .visitors,
        0
    );
    let viewed = Filter {
        first: Vec::new(),
        viewed: Some("/pricing".into()),
        ..Default::default()
    };
    let rows = store
        .breakdown_in("s", &period(), Dimension::Channel, &viewed)
        .unwrap();
    assert_eq!(rows.len(), 1);
    let list = store
        .payment_list_in("s", &period(), PaymentFilter::All, 10, 0, &social)
        .unwrap();
    assert_eq!(list.total, 1);

    let steps = [
        Step::Visit,
        Step::Page("/pricing".into()),
        Step::Goal("signup".into()),
        Step::Paid,
    ];
    let f = store
        .funnel("s", &period(), &steps, &Filter::default())
        .unwrap();
    let counts: Vec<u64> = f.iter().map(|c| c.visitors).collect();
    assert_eq!(counts, [2, 1, 1, 1]);
    assert_eq!(f[3].median_secs, Some(3480.0));
    let goals = store
        .goal_table("s", &period(), &["/pricing".into()], &Filter::default())
        .unwrap();
    let signup = goals.iter().find(|g| g.key == "goal:signup").unwrap();
    assert_eq!((signup.completions, signup.visitors), (1, 1));
    assert_eq!(signup.channels, [("Social".to_string(), 1)]);

    let split = store.payment_split("s", &period()).unwrap();
    assert_eq!(
        (
            split[0].first_payments,
            split[0].no_visitor,
            split[0].unseen
        ),
        (2, 1, 0)
    );
    let day = Period {
        from: T.date(),
        to: T.date(),
        tz: "UTC".into(),
    };
    let hours = store.hourly("s", &day, &Filter::default()).unwrap();
    assert_eq!(hours.len(), 24);
    assert_eq!((hours[12].visitors, hours[13].revenue_usd), (2, 200.0));
}
