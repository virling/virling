use super::*;

#[test]
fn reopening_moves_stored_visits_to_their_current_channel() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("e.duckdb");
    let visit = |session: &str, host: &str, channel: &str| Event {
        site_id: "s".into(),
        ts: OffsetDateTime::from_unix_timestamp(1_760_000_000).unwrap(),
        visitor_id: session.into(),
        session_id: session.into(),
        kind: "pageview".into(),
        name: None,
        path: "/".into(),
        referrer_host: Some(host.into()),
        utm_source: None,
        utm_medium: None,
        utm_campaign: None,
        utm_content: None,
        utm_term: None,
        channel: channel.into(),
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
    DuckStore::open(&path)
        .unwrap()
        .insert_events(&[
            visit("a", "news.ycombinator.com", "Social"),
            visit("b", "x.com", "Social"),
        ])
        .unwrap();
    let store = DuckStore::open(&path).unwrap();
    let mut channels: Vec<String> = store.dump().into_iter().map(|r| r.1).collect();
    channels.sort();
    assert_eq!(channels, ["Communities", "Social"]);
    let conn = store.conn.lock().unwrap();
    let touched: String = conn
        .query_row(
            "SELECT channel FROM first_touches WHERE visitor_id = 'a'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(touched, "Communities");
}

#[test]
fn pending_first_pageviews_are_read_and_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("e.duckdb");
    let now = OffsetDateTime::now_utc();
    let mut events = crate::demo::seed("s", now).0;
    events.retain(|e| e.ts > now - Duration::minutes(30));
    let sessions: std::collections::HashSet<_> = events
        .iter()
        .filter(|e| e.kind == "pageview")
        .map(|e| &e.session_id)
        .collect();
    assert!(!sessions.is_empty());
    let touches = |conn: &Connection| -> usize {
        conn.query_row("SELECT count(*) FROM touches", [], |r| r.get::<_, i64>(0))
            .unwrap() as usize
    };
    let store = DuckStore::open(&path).unwrap();
    store.insert_events(&events).unwrap();
    assert_eq!(touches(&store.read().unwrap()), sessions.len());
    drop(store);
    let other = dir.path().join("f.duckdb");
    let store = DuckStore::open(&other).unwrap();
    store.insert_events(&events).unwrap();
    assert!(store.pending.lock().unwrap().len() > 0);
    drop(store);
    let store = DuckStore::open(&other).unwrap();
    assert_eq!(touches(&store.conn.lock().unwrap()), sessions.len());
}

#[test]
fn utc_offsets_match_duckdb() {
    let dir = tempfile::tempdir().unwrap();
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    for tz in [
        "UTC",
        "America/New_York",
        "Asia/Kolkata",
        "Asia/Kathmandu",
        "Australia/Lord_Howe",
    ] {
        let secs: i64 = store
            .read()
            .unwrap()
            .query_row(
                "SELECT (epoch_us(timezone(?, now())) - epoch_us(timezone('UTC', now()))) // 1000000",
                params![tz],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            store.utc_offset(tz).unwrap().whole_seconds() as i64,
            secs,
            "{tz}"
        );
    }
    assert!(store.utc_offset("Not/AZone").is_err());
}
