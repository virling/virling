//! Per-site in-memory session index, so dashboard aggregates read compact arrays instead of scanning events.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use duckdb::{Connection, params};

use crate::channel::source_name;
use crate::events::Event;
use crate::stats::{CUSTOMER, Filter, NET_USD, Period};

mod days;
pub mod goals;
mod ranges;
use ranges::VisitSums;
mod indexes;
mod load;
mod pages;
mod query;
pub mod retention;
pub mod rows;
pub use indexes::{Indexes, top_sources};

/// No session, visitor or pageview.
const NONE: u32 = u32::MAX;
/// String id of NULL.
const NULL: u32 = 0;
/// Idle gap that ends a visit at ingest; sessions with a longer gap are not indexed.
const IDLE_US: i64 = 30 * 60 * 1_000_000;
pub const DAY_US: i64 = 86_400 * 1_000_000;
pub const HOUR_US: i64 = 3_600 * 1_000_000;

/// First-pageview columns kept per session, in this order.
pub const COLS: [&str; 12] = [
    "channel",
    "referrer_host",
    "utm_campaign",
    "utm_term",
    "path",
    "country",
    "city",
    "device",
    "browser",
    "os",
    "language",
    "direct",
];
pub const CHANNEL: usize = 0;
pub const REFERRER: usize = 1;
pub const PATH: usize = 4;

fn col(name: &str) -> Option<usize> {
    COLS.iter().position(|c| *c == name)
}

/// 64-bit hash of an ID string, so maps hold no copies of IDs.
fn key(s: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

/// Multiply-rotate hashing for internal IDs and `key`s, which no visitor controls.
#[derive(Default)]
pub(crate) struct FastHasher(u64);

impl Hasher for FastHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(b.into());
        }
    }

    fn write_u32(&mut self, n: u32) {
        self.write_u64(n.into());
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

pub(crate) type FastMap<K, V> = HashMap<K, V, std::hash::BuildHasherDefault<FastHasher>>;
pub(crate) type FastSet<K> = HashSet<K, std::hash::BuildHasherDefault<FastHasher>>;
/// Map by `key`.
type Keyed<V> = FastMap<u64, V>;

/// A session or visitor ID: a lowercase UUID packed in 16 bytes, a short ID inline, or a longer one on the heap.
#[derive(Clone)]
enum Id {
    Uuid([u8; 16]),
    Short(u8, [u8; 22]),
    Long(Box<str>),
}

impl From<&str> for Id {
    fn from(s: &str) -> Self {
        if let Some(u) = pack_uuid(s) {
            return Id::Uuid(u);
        }
        if s.len() <= 22 {
            let mut b = [0; 22];
            b[..s.len()].copy_from_slice(s.as_bytes());
            return Id::Short(s.len() as u8, b);
        }
        Id::Long(s.into())
    }
}

/// The 16 bytes of a lowercase, hyphenated UUID, or None for any other string.
fn pack_uuid(s: &str) -> Option<[u8; 16]> {
    let b = s.as_bytes();
    if b.len() != 36 {
        return None;
    }
    let (mut out, mut n) = ([0u8; 16], 0);
    for (i, &c) in b.iter().enumerate() {
        if matches!(i, 8 | 13 | 18 | 23) {
            if c != b'-' {
                return None;
            }
            continue;
        }
        let v = match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            _ => return None,
        };
        out[n / 2] |= if n % 2 == 0 { v << 4 } else { v };
        n += 1;
    }
    Some(out)
}

impl Id {
    /// `f` of the ID as the string it was made from.
    fn with<T>(&self, f: impl FnOnce(&str) -> T) -> T {
        match self {
            Id::Long(s) => f(s),
            Id::Short(n, b) => f(std::str::from_utf8(&b[..*n as usize]).unwrap_or_default()),
            Id::Uuid(u) => {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                let (mut buf, mut j) = ([0u8; 36], 0);
                for (i, byte) in u.iter().enumerate() {
                    if matches!(i, 4 | 6 | 8 | 10) {
                        buf[j] = b'-';
                        j += 1;
                    }
                    buf[j] = HEX[(byte >> 4) as usize];
                    buf[j + 1] = HEX[(byte & 15) as usize];
                    j += 2;
                }
                f(std::str::from_utf8(&buf).unwrap_or_default())
            }
        }
    }

    fn key(&self) -> u64 {
        self.with(key)
    }
}

impl std::fmt::Display for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.with(|s| f.write_str(s))
    }
}

impl PartialEq for Id {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Id {}

impl PartialOrd for Id {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Id {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        match (self, other) {
            // Packed bytes sort like the lowercase hex they came from.
            (Id::Uuid(a), Id::Uuid(b)) => a.cmp(b),
            (Id::Short(n, a), Id::Short(m, b)) => a[..*n as usize].cmp(&b[..*m as usize]),
            _ => self.with(|a| other.with(|b| a.cmp(b))),
        }
    }
}

#[derive(Default)]
struct Strings {
    ids: HashMap<Box<str>, u32>,
    names: Vec<Box<str>>,
}

impl Strings {
    fn new() -> Self {
        Strings {
            ids: HashMap::new(),
            names: vec!["".into()],
        }
    }

    fn id(&mut self, s: Option<&str>) -> u32 {
        let Some(s) = s else { return NULL };
        if let Some(id) = self.ids.get(s) {
            return *id;
        }
        let id = self.names.len() as u32;
        self.names.push(s.into());
        self.ids.insert(s.into(), id);
        id
    }

    fn get(&self, s: &str) -> Option<u32> {
        self.ids.get(s).copied()
    }

    /// IDs of page `p`; a trailing `*` matches every string starting with the rest.
    fn matching(&self, p: &str) -> Vec<u32> {
        match p.strip_suffix('*') {
            Some(prefix) => (1..self.names.len() as u32)
                .filter(|&i| self.names[i as usize].starts_with(prefix))
                .collect(),
            None => self.get(p).into_iter().collect(),
        }
    }

    fn name(&self, id: u32) -> Option<&str> {
        (id != NULL).then(|| &*self.names[id as usize])
    }
}

#[derive(Clone)]
struct Session {
    visitor: u32,
    first: i64,
    last: i64,
    /// The visitor's session before this one, or NONE.
    prev: u32,
    /// Time of the first pageview, or i64::MAX without one.
    touch: i64,
    cols: [u32; 16],
    /// Latest added pageview of this session, or NONE.
    pv: u32,
    /// Latest added goal, exit or leave of this session, or NONE.
    mark: u32,
    id: Id,
    /// Per column, `secs` of the visitor's touched session before this one with the same value, or 0.
    same: [u32; 16],
}

#[derive(Clone, Copy)]
struct Pageview {
    ts: i64,
    session: u32,
    path: u32,
    channel: u32,
    referrer: u32,
    /// Previous pageview added for the same session, or NONE.
    prev: u32,
    attrs: u32,
    /// `secs` of the visitor's pageview of the same path before this one, or 0.
    same: u32,
}

pub(crate) const GOAL: u8 = 1;
pub(crate) const EXIT: u8 = 2;
pub(crate) const LEAVE: u8 = 3;
pub(crate) const BACK: u8 = 4;

fn mark_kind(kind: &str) -> Option<u8> {
    match kind {
        "goal" => Some(GOAL),
        "exit" => Some(EXIT),
        "leave" => Some(LEAVE),
        "back" => Some(BACK),
        _ => None,
    }
}

/// A goal, exit, leave or back event.
#[derive(Clone, Copy)]
struct Mark {
    ts: i64,
    session: u32,
    kind: u8,
    name: u32,
    path: u32,
    channel: u32,
    referrer: u32,
    attrs: u32,
    /// Previous mark added for the same session, or NONE.
    prev: u32,
}

/// Per-event columns kept as one interned tuple, in this order.
pub(crate) const CAMPAIGN: usize = 0;
pub(crate) const COUNTRY: usize = 1;
pub(crate) const DEVICE: usize = 2;
pub(crate) const OS: usize = 3;
pub(crate) const BROWSER: usize = 4;

#[derive(Clone)]
struct Visitor {
    id: Id,
    last_session: u32,
    /// Session holding the visitor's first pageview, or NONE.
    first_touch: u32,
}

#[derive(Clone)]
struct Pay {
    ts: i64,
    net: Option<f64>,
    customer: u32,
    renewal: bool,
    /// Key of the payment's own visitor_id and of its credited session.
    visitor: Option<u64>,
    session: Option<u64>,
    credited: bool,
    channel: u32,
    provider: u32,
    /// Start of the credited visit.
    touch_ts: Option<i64>,
    /// The row without its visitor and first touch, which follow new events.
    row: Box<crate::stats::PaymentRow>,
    /// The customer's earliest visitor ID.
    customer_visitor: Option<Box<str>>,
}

/// Index of one site's sessions, pageviews, goals and payments.
pub struct SiteIndex {
    strings: Strings,
    session_ids: Keyed<u32>,
    visitor_ids: Keyed<u32>,
    sessions: Vec<Session>,
    visitors: Vec<Visitor>,
    pageviews: Vec<Pageview>,
    marks: Vec<Mark>,
    attrs: Vec<[u32; 5]>,
    attr_ids: HashMap<[u32; 5], u32>,
    /// Sessions by first event, pageviews and goals by time, sessions with a pageview by first pageview.
    by_first: Vec<u32>,
    by_touch: Vec<u32>,
    pv_by_ts: Vec<u32>,
    goal_by_ts: Vec<u32>,
    customers: Strings,
    payments: Vec<Pay>,
    /// Longest session, to find sessions overlapping a range from their start.
    longest: i64,
    /// Set when an append breaks an invariant; the index is rebuilt before its next use.
    broken: bool,
    /// Intermediate results shared by the reads of one dashboard, cleared by every append.
    memo: Mutex<Vec<(String, Arc<dyn std::any::Any + Send + Sync>)>>,
    /// Payment by key of provider and payment ID.
    pay_ids: HashMap<u64, u32>,
    /// Payments shown with a visitor (their own and their customers'), by visitor key.
    owned: Keyed<Vec<u32>>,
    /// Net USD paid and first "provider:customer" per visitor key.
    spent: HashMap<u64, f64>,
    first_pay: HashMap<u64, Box<str>>,
    /// Keys of the visitors whose own payments include each plan.
    plans: HashMap<Box<str>, Vec<u64>>,
    /// Every plan with its net USD, most first.
    plan_list: Vec<(String, f64)>,
    /// Times of the payments carrying each visitor ID, by visitor key.
    paid_at: HashMap<u64, Vec<i64>>,
    subs: Vec<retention::Sub>,
    status_sources: Vec<crate::retention::StatusSource>,
    /// Retention's customers from all payments, built on first use.
    cohorts: std::sync::OnceLock<Vec<retention::Cohort>>,
    mrr_keys: std::sync::OnceLock<retention::MrrKeys>,
    /// Last page viewed before each payment, filled on first use; UNKNOWN until then.
    last_page_of: Vec<std::sync::atomic::AtomicU32>,
    /// Payments by key of their visitor ID and of their credited session.
    pays_by_visitor: HashMap<u64, Vec<u32>>,
    pays_by_session: HashMap<u64, Vec<u32>>,
    days: days::Days,
    kept: Mutex<ranges::Kept>,
}

/// Inserts `item` into `order`, kept sorted by `at`, searching from the end since items mostly arrive in order.
fn insert_sorted(order: &mut Vec<u32>, item: u32, at: impl Fn(u32) -> i64) {
    let t = at(item);
    let mut i = order.len();
    while i > 0 && at(order[i - 1]) > t {
        i -= 1;
    }
    order.insert(i, item);
}

/// Columns after COLS holding dimension keys built from them.
pub const CHANNEL_SOURCE: usize = 12;
pub const PAGE_SOURCE: usize = 13;
pub const COUNTRY_CITY: usize = 14;
pub const DEVICE_OS: usize = 15;

impl SiteIndex {
    /// Fills the combined keys as SQL builds them: `a || '|' || b` is NULL when a part is.
    fn combine(&mut self, cols: &mut [u32; 16]) {
        let name = |strings: &Strings, i: usize| strings.name(cols[i]).map(str::to_string);
        let s = &self.strings;
        let (ch, rf, pa, co, ci, de, os) = (
            name(s, 0),
            name(s, 1).unwrap_or_default(),
            name(s, 4),
            name(s, 5),
            name(s, 6),
            name(s, 7),
            name(s, 9),
        );
        let keys = [
            ch.as_ref().map(|c| format!("{c}|{rf}")),
            pa.as_ref()
                .zip(ch.as_ref())
                .map(|(p, c)| format!("{p}|{c}|{rf}")),
            co.zip(ci).map(|(a, b)| format!("{a}|{b}")),
            de.zip(os).map(|(a, b)| format!("{a}|{b}")),
        ];
        for (i, k) in keys.into_iter().enumerate() {
            cols[CHANNEL_SOURCE + i] = self.strings.id(k.as_deref());
        }
    }

    /// The payment's visitor, when it has events here.
    fn pay_visitor(&self, p: &Pay) -> Option<u32> {
        p.visitor.and_then(|v| self.visitor_ids.get(&v).copied())
    }

    /// The payment's credited session, when indexed.
    fn pay_session(&self, p: &Pay) -> Option<u32> {
        p.session.and_then(|s| self.session_ids.get(&s).copied())
    }
}

/// Sessions a filter keeps (None keeps every session), and the filter as a memo key.
pub struct Scope(Option<Vec<bool>>, String);

impl Scope {
    fn has(&self, s: u32) -> bool {
        self.0.as_ref().is_none_or(|m| m[s as usize])
    }

    fn all(&self) -> bool {
        self.0.is_none()
    }
}

/// Local time buckets of a range: (UTC start, UTC end, label), in time order.
pub type Pieces = Vec<(i64, i64, i64)>;

type Offsets = Arc<Vec<(i64, i64)>>;
type PeriodKey = (String, time::Date, time::Date);
/// Payments, net USD, distinct customers and refunded payments of a row.
type Agg = (i64, f64, HashSet<u32>, i64);
/// Payments, distinct customers, net USD and revenue by channel of an hour.
type HourAgg = (u64, HashSet<u32>, f64, Vec<(Option<String>, f64)>);
/// Top source names per channel.
type ChannelSources = Vec<(String, Vec<String>)>;

/// Time zone offsets as (UTC start, offset) segments per zone and year, and period bounds, read from DuckDB once.
#[derive(Default)]
pub struct Zones {
    years: Mutex<HashMap<(String, i32), Offsets>>,
    bounds: Mutex<HashMap<PeriodKey, (i64, i64)>>,
}

impl Zones {
    pub(crate) fn year(
        &self,
        conn: &Connection,
        tz: &str,
        year: i32,
    ) -> anyhow::Result<Arc<Vec<(i64, i64)>>> {
        if let Some(z) = self.years.lock().unwrap().get(&(tz.to_string(), year)) {
            return Ok(z.clone());
        }
        let mut stmt = conn.prepare(
            "SELECT epoch_us(t), epoch_us(timezone(?, t)) - epoch_us(t)
            FROM generate_series(make_timestamptz(?, 1, 1, 0, 0, 0, 'UTC'),
                make_timestamptz(? + 1, 1, 1, 0, 0, 0, 'UTC') - INTERVAL 15 MINUTE, INTERVAL 15 MINUTE) s(t)
            ORDER BY 1",
        )?;
        let mut segs: Vec<(i64, i64)> = Vec::new();
        let mut rows = stmt.query(params![tz, year, year])?;
        while let Some(r) = rows.next()? {
            let (t, off): (i64, i64) = (r.get(0)?, r.get(1)?);
            if segs.last().is_none_or(|l| l.1 != off) {
                segs.push((t, off));
            }
        }
        let segs = Arc::new(segs);
        self.years
            .lock()
            .unwrap()
            .insert((tz.to_string(), year), segs.clone());
        Ok(segs)
    }

    /// Buckets of `unit` local time (a day or an hour) covering [lo, hi); labels are local unit numbers since the epoch.
    pub fn pieces(
        &self,
        conn: &Connection,
        tz: &str,
        lo: i64,
        hi: i64,
        unit: i64,
    ) -> anyhow::Result<Option<Pieces>> {
        let year = |us: i64| {
            time::OffsetDateTime::from_unix_timestamp(us.div_euclid(1_000_000))
                .map(|t| t.year())
                .unwrap_or(1970)
        };
        let mut segs: Vec<(i64, i64)> = Vec::new();
        for y in year(lo)..=year(hi) {
            for &(t, off) in self.year(conn, tz, y)?.iter() {
                if segs.last().is_none_or(|l| l.1 != off) {
                    segs.push((t, off));
                }
            }
        }
        let mut out: Pieces = Vec::new();
        for (i, &(start, off)) in segs.iter().enumerate() {
            let end = segs.get(i + 1).map_or(i64::MAX, |n| n.0);
            let (s, e) = (start.max(lo), end.min(hi));
            if s >= e {
                continue;
            }
            let mut t = s;
            while t < e {
                let label = (t + off).div_euclid(unit);
                let next = ((label + 1) * unit - off).min(e);
                if next - t < IDLE_US {
                    // A bucket shorter than the idle gap may sit inside a session; leave it to SQL.
                    return Ok(None);
                }
                out.push((t, next, label));
                t = next;
            }
        }
        Ok(Some(out))
    }
}

/// Counts per label of distinct values, fed in non-decreasing label order per value.
struct Marks {
    last: Vec<i64>,
}

impl Marks {
    fn new(n: usize) -> Self {
        Marks {
            last: vec![i64::MIN; n],
        }
    }

    /// True the first time `v` is seen with `label` or a later one.
    fn first(&mut self, v: u32, label: i64) -> bool {
        let l = &mut self.last[v as usize];
        if *l < label {
            *l = label;
            true
        } else {
            false
        }
    }
}

/// One payment-side row of a breakdown: (unattributed, key, visitors, payments, revenue, customers, refunded).
pub type RawRow = (bool, Option<String>, i64, i64, f64, i64, i64);

/// Reads the index in place of the SQL in stats.rs, with the same results.
pub mod read;

#[cfg(test)]
pub(crate) mod tests;
