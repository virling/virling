use std::path::PathBuf;

use time::macros::{date, datetime};

use super::*;
use crate::events::{DuckStore, Event, EventStore, Payment};
use crate::stats::{Filter, PaymentFilter, Period};

fn export() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/fixtures/plausible")
}

#[test]
fn reads_a_plausible_export() {
    let rows = plausible(&export()).unwrap();
    let sum = |kind: &str, label: Option<&str>| -> u64 {
        rows.iter()
            .filter(|r| r.kind == kind && r.label.as_deref() == label)
            .map(|r| r.visitors)
            .sum()
    };
    assert_eq!(sum("total", None), 30);
    assert_eq!(sum("channel", Some("Organic search")), 6);
    assert_eq!(sum("channel", Some("Direct")), 4);
    assert_eq!(sum("channel", Some("Communities")), 15);
    assert_eq!(sum("channel", Some("Email")), 5);
    assert_eq!(sum("referrer", Some("google.com")), 6);
    assert_eq!(sum("referrer", None), 4);
    assert_eq!(sum("country", Some("DE")), 20);
    assert_eq!(sum("page", Some("/pricing")), 7);
    assert_eq!(sum("device", Some("Mobile")), 20);
}

#[test]
fn reads_google_analytics_exports() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/fixtures/ga4");
    let (rows, skipped) = google_analytics(&dir).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    let sum = |kind: &str, label: Option<&str>| -> u64 {
        rows.iter()
            .filter(|r| r.kind == kind && r.label.as_deref() == label)
            .map(|r| r.visitors)
            .sum()
    };
    assert_eq!(sum("total", None), 30);
    assert_eq!(sum("channel", Some("Organic search")), 6);
    assert_eq!(sum("channel", Some("Direct")), 4);
    assert_eq!(sum("channel", Some("Communities")), 15);
    assert_eq!(sum("channel", Some("Email")), 5);
    assert_eq!(sum("referrer", Some("news.ycombinator.com")), 15);
    assert_eq!(sum("referrer", None), 4);
    assert_eq!(sum("page", Some("/pricing")), 7);
    assert_eq!(sum("country", Some("US")), 10);
    assert_eq!(sum("country", Some("DE")), 20);
    assert_eq!(sum("device", Some("Mobile")), 20);
    let day1 = rows
        .iter()
        .find(|r| r.kind == "total" && r.day == time::macros::date!(2024 - 01 - 01))
        .unwrap();
    assert_eq!((day1.pageviews, day1.visits), (25, 12));
}

fn ga_folder(files: &[(&str, &str)]) -> (Vec<Imported>, Vec<String>) {
    let dir = tempfile::tempdir().unwrap();
    for (name, body) in files {
        std::fs::write(dir.path().join(name), body).unwrap();
    }
    google_analytics(dir.path()).unwrap()
}

fn visitors(rows: &[Imported], kind: &str, label: Option<&str>) -> u64 {
    rows.iter()
        .filter(|r| r.kind == kind && r.label.as_deref() == label)
        .map(|r| r.visitors)
        .sum()
}

#[test]
fn ga_files_with_other_dimensions_are_skipped_not_counted_as_totals() {
    let (rows, skipped) = ga_folder(&[
        ("total.csv", "Date,Active users\n20240101,10\n"),
        (
            "channels.csv",
            "Date,Session default channel group,Active users\n20240101,Organic Search,6\n",
        ),
        ("cities.csv", "Date,City,Active users\n20240101,Berlin,4\n"),
    ]);
    assert_eq!(
        visitors(&rows, "total", None),
        10,
        "only the file without a dimension is a total"
    );
    assert_eq!(skipped.len(), 2, "{skipped:?}");
    assert!(
        skipped
            .iter()
            .any(|s| s.starts_with("cities.csv") && s.contains("City"))
    );
}

#[test]
fn ga_empty_dimension_cells_stay_in_their_breakdown() {
    let (rows, _) = ga_folder(&[
        (
            "countries.csv",
            "date,country,users\n2024-01-01,,3\n2024-01-01,Germany,2\n",
        ),
        ("sources.csv", "date,source,medium,users\n2024-01-01,,,4\n"),
    ]);
    assert_eq!(visitors(&rows, "total", None), 0);
    assert_eq!(visitors(&rows, "country", None), 3);
    assert_eq!(visitors(&rows, "country", Some("DE")), 2);
    assert_eq!(visitors(&rows, "channel", Some("Direct")), 4);
}

#[test]
fn ga_reads_the_first_table_and_a_bom_header() {
    let (rows, skipped) = ga_folder(&[(
        "report.csv",
        "\u{feff}# Report\n#\n\n\"Date\",\"Active users\"\n20240101,10\n\n# Second table\nDate,Views\n20240101,999\n",
    )]);
    assert!(skipped.is_empty(), "{skipped:?}");
    assert_eq!(visitors(&rows, "total", None), 10);
    assert_eq!(rows.iter().map(|r| r.pageviews).sum::<u64>(), 0);
}

#[test]
fn ga_names_map_to_tracked_labels() {
    for (name, code) in [
        ("Czechia", "CZ"),
        ("Turkey", "TR"),
        ("Bosnia & Herzegovina", "BA"),
        ("St. Lucia", "LC"),
        ("Côte d’Ivoire", "CI"),
        ("Myanmar (Burma)", "MM"),
        ("United States", "US"),
    ] {
        assert_eq!(ga_country(name).as_deref(), Some(code), "{name}");
    }
    let (rows, _) = ga_folder(&[(
        "sources.csv",
        "Date,Session source / medium,Active users\n20240101,google / organic,5\n20240101,facebook / referral,2\n20240101,hn / social,1\n",
    )]);
    assert_eq!(visitors(&rows, "referrer", Some("google.com")), 5);
    assert_eq!(visitors(&rows, "referrer", Some("facebook.com")), 2);
    assert_eq!(visitors(&rows, "referrer", Some("news.ycombinator.com")), 1);
    assert_eq!(visitors(&rows, "channel", Some("Organic search")), 5);
}

#[test]
fn imported_days_show_on_the_dashboard_but_never_earn_credit() {
    let dir = tempfile::tempdir().unwrap();
    let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
    let rows = plausible(&export()).unwrap();
    store.replace_imported("s", &rows).unwrap();
    let p = Period {
        from: date!(2024 - 01 - 01),
        to: date!(2024 - 01 - 31),
        tz: "UTC".into(),
    };
    let o = store.overview("s", &p).unwrap();
    assert_eq!((o.current.visitors, o.current.sessions), (30, 34));
    let r = store.report("s", &p).unwrap();
    let day = r
        .days
        .iter()
        .find(|d| d.date == date!(2024 - 01 - 02))
        .unwrap();
    assert_eq!(day.visitors, 20);
    let hn = r
        .channels
        .iter()
        .find(|c| c.label == "Communities")
        .unwrap();
    assert_eq!((hn.visitors, hn.payments, hn.revenue_usd), (15, 0, 0.0));
    let day2 = Period {
        from: date!(2024 - 01 - 02),
        to: date!(2024 - 01 - 02),
        tz: "UTC".into(),
    };
    let o = store.overview("s", &day2).unwrap();
    assert_eq!((o.current.visitors, o.previous.visitors), (20, 10));
    let later = Period {
        from: date!(2025 - 01 - 01),
        to: date!(2025 - 01 - 31),
        tz: "UTC".into(),
    };
    assert_eq!(store.overview("s", &later).unwrap().current.visitors, 0);
    let filtered = Filter {
        first: vec![("channel", vec![Some("Direct".into())])],
        viewed: None,
        ..Default::default()
    };
    assert_eq!(
        store
            .overview_in("s", &p, &filtered)
            .unwrap()
            .current
            .visitors,
        0
    );

    store
        .upsert_payments(&[Payment {
            site_id: "s".into(),
            provider: "stripe".into(),
            provider_payment_id: "p1".into(),
            ts: datetime!(2024-01-02 12:00 UTC),
            amount: 900,
            currency: "usd".into(),
            amount_usd: Some(9.0),
            refunded: 0,
            status: "paid".into(),
            visitor_id: Some("v1".into()),
            customer_id: None,
            is_renewal: false,
            plan: None,
        }])
        .unwrap();
    store
        .rebuild_attribution("s", "last_non_direct", 90)
        .unwrap();
    let pay = &store
        .payment_list("s", &p, PaymentFilter::All, 10, 0)
        .unwrap()
        .rows[0];
    assert!(pay.touch.is_none(), "imported traffic is never a touch");

    // Days once tracking began are left to tracked events.
    store
        .insert_events(&[Event {
            site_id: "s".into(),
            ts: datetime!(2024-01-02 09:00 UTC),
            visitor_id: "v2".into(),
            session_id: "s2".into(),
            kind: "pageview".into(),
            name: None,
            path: "/".into(),
            referrer_host: None,
            utm_source: None,
            utm_medium: None,
            utm_campaign: None,
            utm_content: None,
            utm_term: None,
            channel: "Direct".into(),
            country: None,
            device: "Desktop".into(),
            browser: "Safari".into(),
            os: "macOS".into(),
            region: None,
            city: None,
            host: None,
            language: None,
            direct: None,
        }])
        .unwrap();
    store.replace_imported("s", &rows).unwrap();
    let o = store.overview("s", &p).unwrap();
    assert_eq!(o.current.visitors, 10 + 1);
}
