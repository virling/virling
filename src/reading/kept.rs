//! Reading sums of each site's recent ranges, updated by new reads and dropped when its payments change.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use duckdb::{Connection, params};

use super::{END, ReadRow, Sums, add, rows, sums};
use crate::events::Read;

/// Ranges kept per site.
const RANGES: usize = 16;

#[derive(Default)]
pub struct Kept {
    sites: Mutex<HashMap<String, Site>>,
}

#[derive(Default)]
struct Site {
    /// Bumped by every change, so sums read while one landed are not kept.
    changes: u64,
    /// Reads being written.
    writing: u32,
    /// Visitor IDs of the payments that did not fail, read with the kept ranges.
    payers: Option<HashSet<String>>,
    ranges: HashMap<(i64, i64), Sums>,
}

impl Kept {
    /// The reading rows of [lo, hi) in UTC micros.
    pub fn read(
        &self,
        conn: &Connection,
        site_id: &str,
        (lo, hi): (i64, i64),
    ) -> anyhow::Result<Vec<ReadRow>> {
        let (changes, known) = match self.sites.lock().unwrap().get(site_id) {
            Some(s) => match s.ranges.get(&(lo, hi)) {
                Some(sums) => return Ok(rows(sums)),
                None if s.writing > 0 => (None, s.payers.is_some()),
                None => (Some(s.changes), s.payers.is_some()),
            },
            None => (Some(0), false),
        };
        let payers = match known {
            true => None,
            false => Some(payers(conn, site_id)?),
        };
        let fresh = sums(conn, site_id, (lo, hi))?;
        let out = rows(&fresh);
        let mut sites = self.sites.lock().unwrap();
        let site = sites.entry(site_id.to_string()).or_default();
        if Some(site.changes) == changes && (payers.is_some() || site.payers.is_some()) {
            if let Some(p) = payers {
                site.payers = Some(p);
            }
            if site.ranges.len() >= RANGES
                && let Some(&k) = site.ranges.keys().min_by_key(|k| k.1 - k.0)
            {
                site.ranges.remove(&k);
            }
            site.ranges.insert((lo, hi), fresh);
        }
        Ok(out)
    }

    /// Runs `write`, which stores `reads`, then adds them to the kept ranges they fall in.
    pub fn write(
        &self,
        reads: &[Read],
        write: impl FnOnce() -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.each_site(reads, |s| {
            s.changes += 1;
            s.writing += 1;
        });
        let result = write();
        let mut sites = self.sites.lock().unwrap();
        for r in reads.iter().filter(|_| result.is_ok()) {
            let site = sites.get_mut(&r.site_id).unwrap();
            let Some(payers) = &site.payers else {
                continue;
            };
            let buyer = payers.contains(&r.visitor_id);
            let ts = (r.ts.unix_timestamp_nanos() / 1000) as i64;
            let sum = (
                1,
                f64::from(r.secs),
                f64::from(r.scroll),
                u64::from(r.scroll >= END),
            );
            for (&(lo, hi), sums) in site.ranges.iter_mut() {
                if ts >= lo && ts < hi {
                    add(sums, r.path.clone(), buyer, sum);
                }
            }
        }
        drop(sites);
        self.each_site(reads, |s| {
            s.changes += 1;
            s.writing -= 1;
        });
        result
    }

    /// Calls `f` once per site of `reads`.
    fn each_site(&self, reads: &[Read], f: impl Fn(&mut Site)) {
        let mut sites = self.sites.lock().unwrap();
        let mut done: Vec<&str> = Vec::new();
        for r in reads {
            if done.contains(&r.site_id.as_str()) {
                continue;
            }
            done.push(&r.site_id);
            f(sites.entry(r.site_id.clone()).or_default());
        }
    }

    /// Drops the site's kept ranges, after its payments or reads changed otherwise.
    pub fn forget(&self, site_id: &str) {
        let mut sites = self.sites.lock().unwrap();
        let site = sites.entry(site_id.to_string()).or_default();
        site.changes += 1;
        site.payers = None;
        site.ranges.clear();
    }
}

fn payers(conn: &Connection, site_id: &str) -> anyhow::Result<HashSet<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT visitor_id FROM payments
         WHERE site_id = ? AND visitor_id IS NOT NULL AND status <> 'failed'",
    )?;
    let ids = stmt.query_map(params![site_id], |r| r.get::<_, String>(0))?;
    Ok(ids.collect::<Result<_, _>>()?)
}
