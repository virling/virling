//! Links that make long ranges cheap: each session and pageview knows its visitor's previous one with the same value.

use std::sync::atomic::{AtomicU32, Ordering};

use super::*;

/// Last page not computed yet.
const UNKNOWN: u32 = u32::MAX - 1;
/// Ranges whose counts are kept across appends.
pub(super) const RANGES_KEPT: usize = 32;

/// Drops the shortest of `max` or more kept ranges, the cheapest to count again, and returns its key.
pub(super) fn make_room<K: Clone + Eq + std::hash::Hash, V, S: std::hash::BuildHasher>(
    map: &mut HashMap<K, V, S>,
    max: usize,
    span: impl Fn(&K) -> i64,
) -> Option<K> {
    if map.len() < max {
        return None;
    }
    let k = map.keys().min_by_key(|k| span(k))?.clone();
    map.remove(&k);
    Some(k)
}

/// Span of a kept range's key.
pub(super) fn span(k: &(i64, i64)) -> i64 {
    k.1 - k.0
}

/// Payment rows of a breakdown per column, keyed by (unattributed, value).
pub(super) type ColumnPays = Vec<HashMap<(bool, u32), Agg>>;

/// Per channel id: summed microseconds and count of visits.
pub(super) type VisitSums = FastMap<u32, (i64, u64)>;

/// Counts of long ranges kept across appends, updated in place when an append only adds to them.
#[derive(Default)]
pub(super) struct Kept {
    /// Per (lo, hi): distinct visitors at `value * 16 + column` over first pageviews in range.
    counts: HashMap<(i64, i64), Vec<u32>>,
    /// Per (lo, hi): each visitor's first pageview time in range.
    pub(super) firsts: HashMap<(i64, i64), FastMap<u32, i64>>,
    /// Per (lo, hi): named goals in range by name, until a session with one changes channel.
    pub(super) goals: HashMap<(i64, i64), FastMap<u32, super::goals::GoalRows>>,
    /// Per (lo, hi): funnels of goal and paid steps, with each visitor's progress, while its firsts and goals are kept.
    pub(super) funnels: HashMap<(i64, i64), Vec<super::goals::KeptFunnel>>,
    /// Per (lo, hi): distinct visitors per path id.
    pages: HashMap<(i64, i64), Vec<i64>>,
    /// Per (lo, hi): distinct visitors per (channel, referrer) of first pageviews in range.
    sources: HashMap<(i64, i64), HashMap<(u32, u32), u64>>,
    /// Per (lo, hi): visitors and sessions with an event in range, and which visitors.
    tracked: HashMap<(i64, i64), (u64, u64, Vec<bool>)>,
    /// Per (lo, hi): visitors who almost paid, until the payments change.
    pub(super) almost: HashMap<(i64, i64), super::rows::Almost>,
    /// Per (lo, hi): visit time sums over every session.
    pub(super) visits: HashMap<(i64, i64), VisitSums>,
    /// Per (lo, hi): payment rows of every column, until a credited session or the payments change.
    pub(super) tpay: HashMap<(i64, i64), Arc<ColumnPays>>,
    /// Per (lo, hi): payment rows of money pages, until a payer's pageview or the payments change.
    money: HashMap<(i64, i64), Arc<MoneyRows>>,
    /// Per (lo, hi, zone): weekday and hour counts, until a credited session or the payments change.
    week: HashMap<(i64, i64, String), Week>,
}

/// Payment rows keyed by (unattributed, weekday or cell).
type WeekPays = HashMap<(bool, Option<usize>), Agg>;

/// Distinct visitors per weekday (0 Monday) and per weekday hour of visits' first pageviews, and their payments.
pub(super) struct Week {
    /// (start, UTC offset) of the zone's spans the times were read with.
    segs: Vec<(i64, i64)>,
    days: [i64; 7],
    cells: [i64; 168],
    pays: [WeekPays; 2],
}

impl Week {
    /// The weekday (0 Monday) and hour of a time in the zone.
    fn at(&self, ts: i64) -> (usize, usize) {
        let segs = &self.segs;
        let local = ts + segs[segs.partition_point(|s| s.0 <= ts).saturating_sub(1)].1;
        (
            (local.div_euclid(DAY_US) + 3).rem_euclid(7) as usize,
            local.div_euclid(HOUR_US).rem_euclid(24) as usize,
        )
    }

    /// Weekday rows (key 1 Monday to 7) and cell rows (key "weekday|hour", hour "00" to "23").
    pub(super) fn rows(&self) -> (Vec<RawRow>, Vec<RawRow>) {
        let day = |k: usize| Some((k + 1).to_string());
        let cell = |k: usize| Some(format!("{}|{:02}", k / 24 + 1, k % 24));
        let rows = |seen: &[i64], pays: &WeekPays, name: &dyn Fn(usize) -> Option<String>| {
            let mut rows: Vec<RawRow> = seen
                .iter()
                .enumerate()
                .filter(|(_, n)| **n > 0)
                .map(|(k, &n)| (false, name(k), n, 0, 0.0, 0, 0))
                .collect();
            rows.extend(pays.iter().map(|(&(u, k), (n, r, c, f))| {
                (u, k.and_then(name), 0, *n, *r, c.len() as i64, *f)
            }));
            rows
        };
        (
            rows(&self.days, &self.pays[0], &day),
            rows(&self.cells, &self.pays[1], &cell),
        )
    }
}

/// Per path: payments, revenue and customers who viewed it before paying.
pub(super) type MoneyRows = HashMap<u32, (u64, f64, u64)>;

/// Whole seconds plus one, so 0 means none; `same <= lo / 1e6` holds exactly when the earlier one is before `lo`.
fn secs(us: i64) -> u32 {
    (us.div_euclid(1_000_000) + 1).clamp(1, u32::MAX as i64) as u32
}

/// `lo` in whole seconds, when the links can answer for it.
fn whole(lo: i64) -> Option<u32> {
    (lo >= 0 && lo % 1_000_000 == 0 && lo / 1_000_000 < u32::MAX as i64)
        .then_some((lo / 1_000_000) as u32)
}

impl SiteIndex {
    /// Recomputes `same` of visitor `v`'s touched sessions; true when `s` is the latest, so no other one changed.
    pub(super) fn relink_sessions(&mut self, v: u32, s: u32) -> bool {
        let latest = s;
        let mut list: Vec<(i64, u32)> = Vec::new();
        let mut s = self.visitors[v as usize].last_session;
        while s != NONE {
            let sess = &self.sessions[s as usize];
            if sess.touch != i64::MAX {
                list.push((sess.touch, s));
            }
            s = sess.prev;
        }
        list.sort_unstable();
        let last = list.last().is_some_and(|l| l.1 == latest);
        for (i, &(_, s)) in list.iter().enumerate() {
            let cols = self.sessions[s as usize].cols;
            let mut same = [0u32; 16];
            for (c, slot) in same.iter_mut().enumerate() {
                if let Some(&(t, _)) = list[..i]
                    .iter()
                    .rev()
                    .find(|&&(_, o)| self.sessions[o as usize].cols[c] == cols[c])
                {
                    *slot = secs(t);
                }
            }
            self.sessions[s as usize].same = same;
        }
        last
    }

    fn visitor_pageviews(&self, v: u32, path: Option<u32>) -> Vec<(u32, i64, u32)> {
        let mut list = Vec::new();
        let mut s = self.visitors[v as usize].last_session;
        while s != NONE {
            let mut i = self.sessions[s as usize].pv;
            while i != NONE {
                let pv = &self.pageviews[i as usize];
                if path.is_none_or(|p| p == pv.path) {
                    list.push((pv.path, pv.ts, i));
                }
                i = pv.prev;
            }
            s = self.sessions[s as usize].prev;
        }
        list.sort_unstable();
        list
    }

    fn link_pages(&mut self, list: &[(u32, i64, u32)]) {
        for (i, &(path, _, p)) in list.iter().enumerate() {
            self.pageviews[p as usize].same = match i.checked_sub(1).map(|j| list[j]) {
                Some((q, t, _)) if q == path => secs(t),
                _ => 0,
            };
        }
    }

    pub(super) fn relink_all_pages(&mut self, v: u32) {
        let list = self.visitor_pageviews(v, None);
        self.link_pages(&list);
    }

    /// True when the newest pageview is the visitor's latest of `path`, so no other link changed.
    pub(super) fn relink_pages(&mut self, v: u32, path: u32) -> bool {
        let list = self.visitor_pageviews(v, Some(path));
        self.link_pages(&list);
        list.last()
            .is_some_and(|l| l.2 as usize + 1 == self.pageviews.len())
    }

    /// Adds touched session `s` to kept counts, or drops them when `add` is false.
    pub(super) fn kept_touch(&mut self, s: u32, add: bool) {
        let others: Vec<i64> = match self.kept.get_mut().unwrap().week.is_empty() || !add {
            true => Vec::new(),
            false => self
                .sessions_of(self.sessions[s as usize].visitor)
                .filter(|&o| o != s)
                .map(|o| self.sessions[o as usize].touch)
                .collect(),
        };
        let kept = self.kept.get_mut().unwrap();
        if self
            .pays_by_session
            .contains_key(&self.sessions[s as usize].id.key())
        {
            kept.tpay.clear();
            kept.week.clear();
        }
        if !add {
            kept.counts.clear();
            kept.sources.clear();
            kept.week.clear();
            return;
        }
        let sess = &self.sessions[s as usize];
        for ((lo, hi, _), w) in kept.week.iter_mut() {
            if sess.touch < *lo || sess.touch >= *hi {
                continue;
            }
            let (d, h) = w.at(sess.touch);
            let (mut day, mut cell) = (true, true);
            for &t in others.iter().filter(|&&t| t >= *lo && t < *hi) {
                let (od, oh) = w.at(t);
                day &= od != d;
                cell &= (od, oh) != (d, h);
            }
            w.days[d] += day as i64;
            w.cells[d * 24 + h] += cell as i64;
        }
        let n = self.strings.names.len() * 16;
        for (&(lo, hi), counts) in kept.counts.iter_mut() {
            if sess.touch < lo || sess.touch >= hi {
                continue;
            }
            let lo_s = (lo / 1_000_000) as u32;
            counts.resize(n, 0);
            for c in 0..16 {
                if sess.same[c] <= lo_s {
                    counts[sess.cols[c] as usize * 16 + c] += 1;
                }
            }
        }
        for (&(lo, hi), counts) in kept.sources.iter_mut() {
            if sess.touch >= lo
                && sess.touch < hi
                && sess.cols[REFERRER] != NULL
                && sess.same[CHANNEL_SOURCE] <= (lo / 1_000_000) as u32
            {
                *counts
                    .entry((sess.cols[CHANNEL], sess.cols[REFERRER]))
                    .or_default() += 1;
            }
        }
    }

    /// Follows session `s` into kept tracked counts; `before` is its span before the event, None when new.
    pub(super) fn kept_span(&mut self, s: u32, before: Option<(i64, i64)>) {
        let kept = self.kept.get_mut().unwrap();
        let sess = &self.sessions[s as usize];
        let n = self.visitors.len();
        for (&(lo, hi), (visitors, sessions, seen)) in kept.tracked.iter_mut() {
            let overlaps = |(f, l): (i64, i64)| f < hi && l >= lo;
            if !overlaps((sess.first, sess.last)) || before.is_some_and(overlaps) {
                continue;
            }
            *sessions += 1;
            seen.resize(n, false);
            if !seen[sess.visitor as usize] {
                seen[sess.visitor as usize] = true;
                *visitors += 1;
            }
        }
    }

    /// `tracked` over every session, kept across appends.
    pub(super) fn kept_tracked(&self, lo: i64, hi: i64) -> (u64, u64, Vec<bool>) {
        if let Some(t) = self.kept.lock().unwrap().tracked.get(&(lo, hi)) {
            let mut t = t.clone();
            t.2.resize(self.visitors.len(), false);
            return t;
        }
        let t = self.count_tracked(lo, hi, &Scope(None, String::new()));
        let mut kept = self.kept.lock().unwrap();
        make_room(&mut kept.tracked, RANGES_KEPT, span);
        kept.tracked.insert((lo, hi), t.clone());
        t
    }

    /// `money_rows` over every payment, kept across appends.
    pub(super) fn kept_money(&self, lo: i64, hi: i64) -> Arc<MoneyRows> {
        if let Some(m) = self.kept.lock().unwrap().money.get(&(lo, hi)) {
            return m.clone();
        }
        let m = Arc::new(self.money_rows(lo, hi, &Scope(None, String::new())));
        let mut kept = self.kept.lock().unwrap();
        make_room(&mut kept.money, RANGES_KEPT, span);
        kept.money.insert((lo, hi), m.clone());
        m
    }

    /// `count_week` over every session, kept across appends while the zone's spans stay the same.
    pub(super) fn kept_week(
        &self,
        lo: i64,
        hi: i64,
        tz: &str,
        segs: Vec<(i64, i64)>,
    ) -> (Vec<RawRow>, Vec<RawRow>) {
        let key = (lo, hi, tz.to_string());
        if let Some(w) = self
            .kept
            .lock()
            .unwrap()
            .week
            .get(&key)
            .filter(|w| w.segs == segs)
        {
            return w.rows();
        }
        let w = self.count_week(lo, hi, &Scope(None, String::new()), segs);
        let rows = w.rows();
        let mut kept = self.kept.lock().unwrap();
        if !kept.week.contains_key(&key) {
            make_room(&mut kept.week, RANGES_KEPT, |k| k.1 - k.0);
        }
        kept.week.insert(key, w);
        rows
    }

    /// Weekday and hour counts of sessions in scope whose first pageview is in [lo, hi), read with `segs`.
    pub(super) fn count_week(
        &self,
        lo: i64,
        hi: i64,
        scope: &Scope,
        segs: Vec<(i64, i64)>,
    ) -> Week {
        let mut w = Week {
            segs,
            days: [0; 7],
            cells: [0; 168],
            pays: Default::default(),
        };
        // Sessions come ordered by visitor, so a key's last visitor tells whether it counted already.
        let (mut last_day, mut last_cell) = ([NONE; 7], [NONE; 168]);
        for &s in self.touched(lo, hi, scope).iter() {
            let sess = &self.sessions[s as usize];
            let (d, h) = w.at(sess.touch);
            if last_day[d] != sess.visitor {
                last_day[d] = sess.visitor;
                w.days[d] += 1;
            }
            if last_cell[d * 24 + h] != sess.visitor {
                last_cell[d * 24 + h] = sess.visitor;
                w.cells[d * 24 + h] += 1;
            }
        }
        for p in self.pays(lo, hi, scope) {
            let touch = self
                .pay_session(p)
                .map(|s| self.sessions[s as usize].touch)
                .filter(|&t| t != i64::MAX)
                .map(|t| w.at(t));
            let keys = [touch.map(|(d, _)| d), touch.map(|(d, h)| d * 24 + h)];
            for (pays, k) in w.pays.iter_mut().zip(keys) {
                let e = pays.entry((!p.credited, k)).or_default();
                e.0 += 1;
                e.1 += p.net.unwrap_or(0.0);
                e.2.insert(p.customer);
                e.3 += i64::from(p.row.refunded > 0);
            }
        }
        w
    }

    /// Moves a session's visit from `old` to `new` in kept visit sums.
    pub(super) fn kept_visit(
        &mut self,
        old: Option<(i64, u32, i64)>,
        new: Option<(i64, u32, i64)>,
    ) {
        if old == new {
            return;
        }
        for (&(lo, hi), sums) in self.kept.get_mut().unwrap().visits.iter_mut() {
            for (visit, sign) in [(old, -1), (new, 1)] {
                if let Some((_, c, us)) = visit.filter(|v| v.0 >= lo && v.0 < hi) {
                    let e = sums.entry(c).or_default();
                    e.0 += sign * us;
                    e.1 = e.1.wrapping_add_signed(sign);
                }
            }
        }
    }

    /// Adds the newest pageview to kept page counts, or drops them when `add` is false.
    pub(super) fn kept_page(&mut self, add: bool) {
        let kept = self.kept.get_mut().unwrap();
        if !add {
            kept.pages.clear();
            return;
        }
        let pv = self.pageviews[self.pageviews.len() - 1];
        let n = self.strings.names.len();
        for (&(lo, hi), counts) in kept.pages.iter_mut() {
            if pv.ts >= lo && pv.ts < hi && pv.same <= (lo / 1_000_000) as u32 {
                counts.resize(n, 0);
                counts[pv.path as usize] += 1;
            }
        }
    }

    /// Forgets the last page of payments a new pageview of visitor `v` in session `s` may change.
    pub(super) fn page_viewed(&mut self, v: u32, s: u32) {
        let keys = [
            self.pays_by_visitor
                .get(&self.visitors[v as usize].id.key()),
            self.pays_by_session
                .get(&self.sessions[s as usize].id.key()),
        ];
        for i in keys.into_iter().flatten().flatten() {
            self.last_page_of[*i as usize].store(UNKNOWN, Ordering::Relaxed);
            self.kept.get_mut().unwrap().money.clear();
        }
    }

    pub(super) fn index_payments(&mut self) {
        self.kept.get_mut().unwrap().funnels.clear();
        self.kept.get_mut().unwrap().tpay.clear();
        self.kept.get_mut().unwrap().almost.clear();
        self.last_page_of = (0..self.payments.len())
            .map(|_| AtomicU32::new(UNKNOWN))
            .collect();
        self.pays_by_visitor.clear();
        self.pays_by_session.clear();
        for (i, p) in self.payments.iter().enumerate() {
            if let Some(v) = p.visitor {
                self.pays_by_visitor.entry(v).or_default().push(i as u32);
            }
            if let Some(s) = p.session {
                self.pays_by_session.entry(s).or_default().push(i as u32);
            }
        }
        self.kept.get_mut().unwrap().money.clear();
        self.kept.get_mut().unwrap().week.clear();
    }

    /// `last_page` of payment `i`, kept until a pageview may change it.
    pub(super) fn cached_last_page(&self, i: usize) -> Option<u32> {
        let slot = &self.last_page_of[i];
        let known = slot.load(Ordering::Relaxed);
        if known != UNKNOWN {
            return (known != NONE).then_some(known);
        }
        let page = self.last_page(&self.payments[i]);
        slot.store(page.unwrap_or(NONE), Ordering::Relaxed);
        page
    }

    /// `touch_counts` from the links: a session counts for a value when the visitor's previous one with it is before `lo`.
    pub(super) fn linked_counts(
        &self,
        lo: i64,
        hi: i64,
        scope: &Scope,
    ) -> Option<Vec<Vec<(u32, i64)>>> {
        let lo_s = whole(lo).filter(|_| scope.all())?;
        let mut kept = self.kept.lock().unwrap();
        if !kept.counts.contains_key(&(lo, hi)) {
            drop(kept);
            let mut counts = vec![0u32; self.strings.names.len() * 16];
            let from = self
                .by_touch
                .partition_point(|&s| self.sessions[s as usize].touch < lo);
            let to = self
                .by_touch
                .partition_point(|&s| self.sessions[s as usize].touch < hi);
            for &s in &self.by_touch[from..to] {
                let sess = &self.sessions[s as usize];
                for c in 0..16 {
                    if sess.same[c] <= lo_s {
                        counts[sess.cols[c] as usize * 16 + c] += 1;
                    }
                }
            }
            kept = self.kept.lock().unwrap();
            make_room(&mut kept.counts, RANGES_KEPT, span);
            kept.counts.insert((lo, hi), counts);
        }
        let counts = &kept.counts[&(lo, hi)];
        let mut out: Vec<Vec<(u32, i64)>> = vec![Vec::new(); 16];
        for (i, &k) in counts.iter().enumerate() {
            if k > 0 {
                out[i % 16].push(((i / 16) as u32, k as i64));
            }
        }
        Some(out)
    }

    /// `count_pages` from the links.
    pub(super) fn linked_pages(
        &self,
        lo: i64,
        hi: i64,
        scope: &Scope,
    ) -> Option<HashMap<u32, i64>> {
        let lo_s = whole(lo).filter(|_| scope.all())?;
        let mut kept = self.kept.lock().unwrap();
        if !kept.pages.contains_key(&(lo, hi)) {
            drop(kept);
            let mut counts = vec![0i64; self.strings.names.len()];
            let from = self
                .pv_by_ts
                .partition_point(|&p| self.pageviews[p as usize].ts < lo);
            let to = self
                .pv_by_ts
                .partition_point(|&p| self.pageviews[p as usize].ts < hi);
            for &p in &self.pv_by_ts[from..to] {
                let pv = &self.pageviews[p as usize];
                if pv.same <= lo_s {
                    counts[pv.path as usize] += 1;
                }
            }
            kept = self.kept.lock().unwrap();
            make_room(&mut kept.pages, RANGES_KEPT, span);
            kept.pages.insert((lo, hi), counts);
        }
        Some(
            kept.pages[&(lo, hi)]
                .iter()
                .copied()
                .enumerate()
                .filter(|(_, n)| *n > 0)
                .map(|(id, n)| (id as u32, n))
                .collect(),
        )
    }

    /// `channel_sources` from the links; the combined key stands for the pair only while no referrer is empty.
    pub(super) fn linked_sources(
        &self,
        lo: i64,
        hi: i64,
        scope: &Scope,
    ) -> Option<Vec<(String, String, u64)>> {
        let lo_s = whole(lo).filter(|_| scope.all() && self.strings.get("").is_none())?;
        let mut kept = self.kept.lock().unwrap();
        if !kept.sources.contains_key(&(lo, hi)) {
            drop(kept);
            let mut counts: HashMap<(u32, u32), u64> = HashMap::new();
            let from = self
                .by_touch
                .partition_point(|&s| self.sessions[s as usize].touch < lo);
            let to = self
                .by_touch
                .partition_point(|&s| self.sessions[s as usize].touch < hi);
            for &s in &self.by_touch[from..to] {
                let sess = &self.sessions[s as usize];
                if sess.cols[REFERRER] != NULL && sess.same[CHANNEL_SOURCE] <= lo_s {
                    *counts
                        .entry((sess.cols[CHANNEL], sess.cols[REFERRER]))
                        .or_default() += 1;
                }
            }
            kept = self.kept.lock().unwrap();
            make_room(&mut kept.sources, RANGES_KEPT, span);
            kept.sources.insert((lo, hi), counts);
        }
        let mut counts = kept.sources[&(lo, hi)].clone();
        drop(kept);
        // Sessions begun before the range count by their first pageview in it, once per visitor and pair.
        let mut late: HashSet<(u32, u32, u32)> = HashSet::new();
        let start = self.by_first.partition_point(|&s| {
            self.sessions[s as usize].first < lo.saturating_sub(self.longest)
        });
        let end = self
            .by_first
            .partition_point(|&s| self.sessions[s as usize].first < lo);
        for &s in &self.by_first[start..end] {
            let sess = &self.sessions[s as usize];
            if sess.last < lo || sess.touch >= lo {
                continue;
            }
            let name = |id| self.strings.name(id).unwrap_or("");
            let mut first: Option<&Pageview> = None;
            let mut i = sess.pv;
            while i != NONE {
                let pv = &self.pageviews[i as usize];
                if pv.ts >= lo
                    && pv.ts < hi
                    && first.is_none_or(|f| (pv.ts, name(pv.path)) < (f.ts, name(f.path)))
                {
                    first = Some(pv);
                }
                i = pv.prev;
            }
            if let Some(f) = first.filter(|f| f.referrer != NULL) {
                late.insert((sess.visitor, f.channel, f.referrer));
            }
        }
        for (v, c, r) in late {
            let mut s = self.visitors[v as usize].last_session;
            let mut seen = false;
            while s != NONE && !seen {
                let o = &self.sessions[s as usize];
                seen =
                    o.touch >= lo && o.touch < hi && o.cols[CHANNEL] == c && o.cols[REFERRER] == r;
                s = o.prev;
            }
            if !seen {
                *counts.entry((c, r)).or_default() += 1;
            }
        }
        Some(
            counts
                .into_iter()
                .map(|((c, r), n)| (self.path_name(c), self.path_name(r), n))
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_full_cache_drops_only_its_shortest_range() {
        let mut map: std::collections::HashMap<(i64, i64), ()> =
            [((0, 365), ()), ((300, 330), ()), ((0, 1000), ())].into();
        assert_eq!(super::make_room(&mut map, 4, super::span), None);
        assert_eq!(super::make_room(&mut map, 3, super::span), Some((300, 330)));
        assert_eq!(map.len(), 2);
    }
}
