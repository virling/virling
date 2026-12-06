//! First and last touches per session and visitor, written in batches.

use super::*;

/// A stored utm_medium, utm_source or referrer host.
type Tag = Option<String>;

/// Moves stored visits from community sites into Communities, which used to be Social; returns rows changed.
pub(super) fn reclassify_channels(conn: &Connection) -> anyhow::Result<usize> {
    let mut stmt =
        conn.prepare("SELECT DISTINCT utm_medium, utm_source, referrer_host, channel FROM events")?;
    let rows: Vec<(Tag, Tag, Tag, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    let stale: Vec<_> = rows
        .into_iter()
        .filter_map(|(m, s, h, c)| {
            let now = crate::channel::classify(m.as_deref(), s.as_deref(), h.as_deref());
            (now == Channel::Communities && c != now.as_str()).then_some((m, s, h, now.as_str()))
        })
        .collect();
    let mut changed = 0;
    for table in ["events", "touches", "first_touches"] {
        for (m, s, h, channel) in &stale {
            changed += conn.execute(
                &format!(
                    "UPDATE {table} SET channel = ? WHERE utm_medium IS NOT DISTINCT FROM ?
                     AND utm_source IS NOT DISTINCT FROM ? AND referrer_host IS NOT DISTINCT FROM ?"
                ),
                params![channel, m, s, h],
            )?;
        }
    }
    Ok(changed)
}

/// Columns of `touches` and `first_touches`: an event's fields without kind and name.
pub(super) const TOUCH_COLUMNS: &str =
    "site_id, session_id, visitor_id, ts, path, referrer_host, utm_source, utm_medium,
    utm_campaign, utm_content, utm_term, channel, country, device, browser, os, region, city, host,
    language, direct";

pub(super) const TOUCH_TABLE: &str = "site_id VARCHAR NOT NULL, session_id VARCHAR NOT NULL,
    visitor_id VARCHAR NOT NULL, ts TIMESTAMPTZ NOT NULL, path VARCHAR NOT NULL, referrer_host VARCHAR,
    utm_source VARCHAR, utm_medium VARCHAR, utm_campaign VARCHAR, utm_content VARCHAR, utm_term VARCHAR,
    channel VARCHAR NOT NULL, country VARCHAR, device VARCHAR NOT NULL, browser VARCHAR NOT NULL,
    os VARCHAR, region VARCHAR, city VARCHAR, host VARCHAR, language VARCHAR, direct VARCHAR";

/// The touch tables and their keys.
pub(super) const TOUCH_TABLES: [(&str, &str); 2] =
    [("touches", "session_id"), ("first_touches", "visitor_id")];

/// Keeps the earlier (ts, path) pageview of a key in `touches` or `first_touches`.
pub(super) fn keep_earlier(table: &str, key: &str) -> String {
    let set = TOUCH_COLUMNS
        .split(',')
        .map(str::trim)
        .map(|c| format!("{c} = excluded.{c}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "ON CONFLICT (site_id, {key}) DO UPDATE SET {set}
        WHERE excluded.ts < {table}.ts OR (excluded.ts = {table}.ts AND excluded.path < {table}.path)"
    )
}

fn upsert_touches(table: &str, key: &str, rows: usize) -> String {
    let n = TOUCH_COLUMNS.split(',').count();
    let row = format!("({})", vec!["?"; n].join(", "));
    format!(
        "INSERT INTO {table} ({TOUCH_COLUMNS}) VALUES {} {}",
        vec![row; rows].join(", "),
        keep_earlier(table, key)
    )
}

pub(super) fn ts_value(ts: OffsetDateTime) -> Value {
    Value::Timestamp(
        TimeUnit::Microsecond,
        (ts.unix_timestamp_nanos() / 1000) as i64,
    )
}

/// The earliest pageview, by (ts, path), per key of `events`.
pub(super) fn earliest(events: &[Event], key: impl Fn(&Event) -> &str) -> Vec<&Event> {
    let mut first: std::collections::HashMap<(&str, &str), &Event> = Default::default();
    for e in events.iter().filter(|e| e.kind == "pageview") {
        first
            .entry((e.site_id.as_str(), key(e)))
            .and_modify(|f| {
                if (e.ts, &e.path) < (f.ts, &f.path) {
                    *f = e;
                }
            })
            .or_insert(e);
    }
    first.into_values().collect()
}

/// An event's values in TOUCH_COLUMNS order.
fn touch_values(e: &Event) -> [Value; 21] {
    let text = |v: &str| Value::Text(v.to_string());
    let opt = |v: &Option<String>| v.as_deref().map_or(Value::Null, text);
    [
        text(&e.site_id),
        text(&e.session_id),
        text(&e.visitor_id),
        ts_value(e.ts),
        text(&e.path),
        opt(&e.referrer_host),
        opt(&e.utm_source),
        opt(&e.utm_medium),
        opt(&e.utm_campaign),
        opt(&e.utm_content),
        opt(&e.utm_term),
        text(&e.channel),
        opt(&e.country),
        text(&e.device),
        text(&e.browser),
        text(&e.os),
        opt(&e.region),
        opt(&e.city),
        opt(&e.host),
        opt(&e.language),
        opt(&e.direct),
    ]
}

/// Upserts `rows` into `table`, a few hundred per statement.
fn write_touches(
    tx: &duckdb::Transaction,
    table: &str,
    key: &str,
    rows: &[&Event],
) -> anyhow::Result<()> {
    for chunk in rows.chunks(500) {
        let mut stmt = tx.prepare(&upsert_touches(table, key, chunk.len()))?;
        let values: Vec<Value> = chunk.iter().flat_map(|e| touch_values(e)).collect();
        stmt.execute(duckdb::params_from_iter(values))?;
    }
    Ok(())
}

/// First pageviews stored in `events` but not yet in `touches` and `first_touches`, per table: new keys, then earlier ones.
#[derive(Default, Clone)]
pub(super) struct Pending {
    pub(super) new: [Vec<Event>; 2],
    pub(super) earlier: [Vec<Event>; 2],
}

impl Pending {
    pub(super) fn len(&self) -> usize {
        self.new.iter().chain(&self.earlier).map(Vec::len).sum()
    }

    pub(super) fn extend(&mut self, other: Pending) {
        for (t, (new, earlier)) in other.new.into_iter().zip(other.earlier).enumerate() {
            self.new[t].extend(new);
            self.earlier[t].extend(earlier);
        }
    }

    /// Appends the new keys, then upserts the earliest of the earlier pageviews per key.
    pub(super) fn write(&self, tx: &duckdb::Transaction) -> anyhow::Result<()> {
        for (t, (table, key)) in TOUCH_TABLES.into_iter().enumerate() {
            if !self.new[t].is_empty() {
                let mut app = tx.appender(table)?;
                for e in &self.new[t] {
                    app.append_row(touch_values(e))?;
                }
                app.flush()?;
            }
            let earlier = if t == 0 {
                earliest(&self.earlier[t], |e| &e.session_id)
            } else {
                earliest(&self.earlier[t], |e| &e.visitor_id)
            };
            write_touches(tx, table, key, &earlier)?;
        }
        Ok(())
    }
}

/// Writes the pending first pageviews on `conn`, the store's touch connection, while events keep arriving.
pub(super) fn flush_touches(conn: &mut Connection, pending: &Mutex<Pending>) -> anyhow::Result<()> {
    let batch = std::mem::take(&mut *pending.lock().unwrap());
    if batch.len() == 0 {
        return Ok(());
    }
    let written = (|| {
        let tx = conn.transaction()?;
        batch.write(&tx)?;
        Ok(tx.commit()?)
    })();
    if written.is_err() {
        pending.lock().unwrap().extend(batch);
    }
    written
}

/// Live writes leave first pageviews pending this long, so a burst of events shares one write of them.
pub(super) const FLUSH_AFTER: std::time::Duration = std::time::Duration::from_secs(1);

/// Most first pageviews left pending before a write includes them.
pub(super) const MAX_PENDING: usize = 1000;
