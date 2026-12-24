//! How long and how far visitors read each page, and whether those who paid read differently.

use std::collections::HashMap;

use duckdb::{Connection, named_params};
use serde::Serialize;

/// Pages listed on the card.
const SHOWN: usize = 6;
/// Scrolled at least this far counts as reading to the end.
const END: u8 = 90;

mod kept;
pub use kept::Kept;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Depth {
    pub views: u64,
    /// Average seconds the page was visible.
    pub secs: f64,
    /// Average furthest scroll in percent.
    pub scroll: f64,
    /// Share of views that reached the end, in percent.
    pub ended: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReadRow {
    pub path: String,
    pub all: Depth,
    /// Visitors who paid and everyone else; None when that group has no views of the page.
    pub buyers: Option<Depth>,
    pub others: Option<Depth>,
}

/// Views, seconds, scroll and reads to the end, summed.
pub(crate) type Sum = (u64, f64, f64, u64);

/// Per page: sums of buyers and of everyone else.
pub(crate) type Sums = HashMap<String, [Sum; 2]>;

/// Sums of reads in [lo, hi) per page and buyer.
pub(crate) fn sums(conn: &Connection, site_id: &str, (lo, hi): (i64, i64)) -> anyhow::Result<Sums> {
    let mut stmt = conn.prepare_cached(&format!(
        "WITH payers AS (
            SELECT DISTINCT hash(visitor_id) AS vh FROM payments
            WHERE site_id = $site AND visitor_id IS NOT NULL AND status <> 'failed'
        )
        SELECT path, vh IN (SELECT vh FROM payers), count(*), sum(secs)::DOUBLE,
            sum(scroll)::DOUBLE, count(*) FILTER (WHERE scroll >= {END})
        FROM reads
        WHERE site_id = $site AND ts >= to_timestamp(CAST($lo AS DOUBLE) / 1e6)
            AND ts < to_timestamp(CAST($hi AS DOUBLE) / 1e6)
        GROUP BY ALL"
    ))?;
    let mut pages = Sums::new();
    let rows = stmt.query_map(named_params! { "site": site_id, "lo": lo, "hi": hi }, |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, bool>(1)?,
            r.get::<_, i64>(2)? as u64,
            r.get::<_, f64>(3)?,
            r.get::<_, f64>(4)?,
            r.get::<_, i64>(5)? as u64,
        ))
    })?;
    for row in rows {
        let (path, buyer, views, secs, scroll, ended) = row?;
        add(&mut pages, path, buyer, (views, secs, scroll, ended));
    }
    Ok(pages)
}

/// Adds `sum` to the page's buyers or others.
pub(crate) fn add(pages: &mut Sums, path: String, buyer: bool, sum: Sum) {
    let s = &mut pages.entry(path).or_default()[usize::from(!buyer)];
    s.0 += sum.0;
    s.1 += sum.1;
    s.2 += sum.2;
    s.3 += sum.3;
}

/// The most read pages, with everyone, buyers and others.
pub(crate) fn rows(pages: &Sums) -> Vec<ReadRow> {
    let depth = |(views, secs, scroll, ended): Sum| {
        (views > 0).then_some(Depth {
            views,
            secs: secs / views as f64,
            scroll: scroll / views as f64,
            ended: ended as f64 / views as f64 * 100.0,
        })
    };
    let views = |s: &[Sum; 2]| s[0].0 + s[1].0;
    let mut top: Vec<(&String, &[Sum; 2])> = pages.iter().collect();
    top.sort_by(|a, b| views(b.1).cmp(&views(a.1)).then_with(|| a.0.cmp(b.0)));
    top.into_iter()
        .take(SHOWN)
        .map(|(path, &[b, o])| ReadRow {
            path: path.clone(),
            all: depth((b.0 + o.0, b.1 + o.1, b.2 + o.2, b.3 + o.3)).unwrap_or_default(),
            buyers: depth(b),
            others: depth(o),
        })
        .collect()
}

pub struct ReadCard {
    pub rows: Vec<ReadView>,
    /// The Buyers tab, shown once some paying visitor read a listed page.
    pub buyers: bool,
    pub on_buyers: bool,
    /// Links to the two tabs.
    pub tabs: (String, String),
}

pub struct ReadView {
    pub path: String,
    pub views: String,
    pub time: String,
    pub scroll: String,
    pub ended: String,
    pub buyers: (String, String),
    pub others: (String, String),
    /// Scroll, to end, buyers scroll and others scroll against each column's top, in percent.
    pub w: [f64; 4],
}

fn seconds(s: f64) -> String {
    let s = s.round() as u64;
    if s >= 60 {
        format!("{}m {}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

fn pair(d: &Option<Depth>) -> (String, String) {
    d.as_ref().map_or_else(
        || ("-".into(), "-".into()),
        |d| (seconds(d.secs), format!("{:.0}%", d.scroll)),
    )
}

/// None until some page has been read.
pub fn card(rows: &[ReadRow], on_buyers: bool, tabs: (String, String)) -> Option<ReadCard> {
    if rows.is_empty() {
        return None;
    }
    let buyers = rows.iter().any(|r| r.buyers.is_some());
    let cols = |r: &ReadRow| {
        [
            r.all.scroll,
            r.all.ended,
            r.buyers.as_ref().map_or(0.0, |d| d.scroll),
            r.others.as_ref().map_or(0.0, |d| d.scroll),
        ]
    };
    let mut top = [0.0f64; 4];
    for r in rows {
        for (t, v) in top.iter_mut().zip(cols(r)) {
            *t = t.max(v);
        }
    }
    Some(ReadCard {
        rows: rows
            .iter()
            .map(|r| ReadView {
                path: r.path.clone(),
                views: crate::dashboard::group(r.all.views),
                time: seconds(r.all.secs),
                scroll: format!("{:.0}%", r.all.scroll),
                ended: format!("{:.0}%", r.all.ended),
                buyers: pair(&r.buyers),
                others: pair(&r.others),
                w: std::array::from_fn(|i| {
                    if top[i] > 0.0 {
                        cols(r)[i] / top[i] * 100.0
                    } else {
                        0.0
                    }
                }),
            })
            .collect(),
        buyers,
        on_buyers: on_buyers && buyers,
        tabs,
    })
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;

    use super::*;
    use crate::events::{DuckStore, EventStore, Payment, Read};
    use crate::stats::Period;

    fn read(visitor: &str, path: &str, secs: u16, scroll: u8) -> Read {
        Read {
            site_id: "s".into(),
            ts: OffsetDateTime::from_unix_timestamp(1_760_000_000).unwrap(),
            visitor_id: visitor.into(),
            path: path.into(),
            secs,
            scroll,
            vitals: None,
        }
    }

    fn period() -> Period {
        Period {
            from: time::macros::date!(2025 - 01 - 01),
            to: time::macros::date!(2026 - 12 - 31),
            tz: "UTC".into(),
        }
    }

    fn payment(visitor: &str) -> Payment {
        Payment {
            site_id: "s".into(),
            provider: "stripe".into(),
            provider_payment_id: "p1".into(),
            ts: OffsetDateTime::from_unix_timestamp(1_760_000_100).unwrap(),
            amount: 2900,
            currency: "usd".into(),
            amount_usd: Some(29.0),
            refunded: 0,
            status: "paid".into(),
            visitor_id: Some(visitor.into()),
            customer_id: None,
            is_renewal: false,
            plan: None,
        }
    }

    #[test]
    fn averages_per_page_and_splits_buyers_from_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
        assert!(store.reading("s", &period()).unwrap().is_empty());
        store
            .insert_reads(&[
                read("a", "/blog", 60, 100),
                read("b", "/blog", 20, 40),
                read("c", "/blog", 10, 10),
                read("a", "/docs", 30, 50),
            ])
            .unwrap();
        let none = store.reading("s", &period()).unwrap();
        assert_eq!(none[0].path, "/blog");
        assert_eq!(none[0].all.views, 3);
        assert_eq!(none[0].all.secs, 30.0);
        assert!((none[0].all.ended - 100.0 / 3.0).abs() < 1e-9);
        assert!(none[0].buyers.is_none());
        store.upsert_payments(&[payment("a")]).unwrap();
        let rows = store.reading("s", &period()).unwrap();
        let blog = &rows[0];
        assert_eq!(
            blog.buyers.as_ref().map(|d| (d.views, d.secs)),
            Some((1, 60.0))
        );
        assert_eq!(
            blog.others.as_ref().map(|d| (d.views, d.secs)),
            Some((2, 15.0))
        );
        let card = card(&rows, true, Default::default()).unwrap();
        assert!(card.buyers && card.on_buyers);
        assert_eq!(card.rows[0].time, "30s");
        assert_eq!(card.rows[1].others.0, "-");
    }

    #[test]
    fn kept_sums_follow_new_reads_and_payments() {
        let dir = tempfile::tempdir().unwrap();
        let store = DuckStore::open(&dir.path().join("e.duckdb")).unwrap();
        let (lo, hi) = (1_735_689_600_000_000, 1_798_761_600_000_000);
        let sql = |store: &DuckStore| rows(&sums(&store.conn_for_test(), "s", (lo, hi)).unwrap());
        store
            .insert_reads(&[read("a", "/blog", 60, 100), read("b", "/docs", 5, 95)])
            .unwrap();
        assert_eq!(store.reading("s", &period()).unwrap(), sql(&store));
        store
            .insert_reads(&[read("a", "/blog", 10, 20), read("c", "/new", 3, 91)])
            .unwrap();
        assert_eq!(store.reading("s", &period()).unwrap(), sql(&store));
        store.upsert_payments(&[payment("a")]).unwrap();
        assert_eq!(store.reading("s", &period()).unwrap(), sql(&store));
        store
            .insert_reads(&[read("a", "/new", 7, 50), read("d", "/blog", 1, 0)])
            .unwrap();
        let kept = store.reading("s", &period()).unwrap();
        assert_eq!(kept, sql(&store));
        assert_eq!(kept[0].buyers.as_ref().map(|d| d.views), Some(2));
    }

    #[test]
    fn an_empty_site_has_no_card() {
        assert!(card(&[], false, Default::default()).is_none());
        assert_eq!(seconds(95.0), "1m 35s");
    }
}
