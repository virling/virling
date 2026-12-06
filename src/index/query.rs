//! Scopes, totals, touches and visit times read from the index.

use super::*;

impl SiteIndex {
    pub fn plans(&self) -> Vec<(String, f64)> {
        self.plan_list.clone()
    }

    pub fn scope(&self, f: &Filter) -> Arc<Scope> {
        if f.is_empty() {
            return Arc::new(Scope(None, String::new()));
        }
        let key = format!("{f:?}");
        self.memo(format!("scope {key}"), || self.scope_of(f, key.clone()))
    }

    fn scope_of(&self, f: &Filter, key: String) -> Scope {
        let mut conds: Vec<(usize, Vec<u32>)> = Vec::new();
        let mut never = false;
        for (c, vals) in &f.first {
            let Some(i) = col(c) else {
                never = true;
                continue;
            };
            let ids: Vec<u32> = vals
                .iter()
                .filter_map(|v| match v {
                    Some(v) => self.strings.get(v),
                    None => Some(NULL),
                })
                .collect();
            conds.push((i, ids));
        }
        let mut keep: Vec<bool> = self
            .sessions
            .iter()
            .map(|s| {
                !never
                    && s.touch != i64::MAX
                    && conds.iter().all(|(i, ids)| ids.contains(&s.cols[*i]))
            })
            .collect();
        if let Some(path) = &f.viewed {
            let mut viewed = vec![false; self.sessions.len()];
            if let Some(id) = self.strings.get(path) {
                for p in &self.pageviews {
                    if p.path == id {
                        viewed[p.session as usize] = true;
                    }
                }
            }
            for (k, v) in keep.iter_mut().zip(viewed) {
                *k &= v;
            }
        }
        for (c, vals) in &f.except {
            let Some(i) = col(c) else { continue };
            let ids: Vec<u32> = vals
                .iter()
                .filter_map(|v| match v {
                    Some(v) => self.strings.get(v),
                    None => Some(NULL),
                })
                .collect();
            for (k, s) in keep.iter_mut().zip(&self.sessions) {
                *k &= !ids.contains(&s.cols[i]);
            }
        }
        if let Some(back) = f.returning {
            for (k, s) in keep.iter_mut().zip(&self.sessions) {
                *k &= (s.prev != NONE) == back;
            }
        }
        if let Some((over, under)) = f.spent {
            let mut paid = vec![false; self.visitors.len()];
            for (v, &usd) in &self.spent {
                if usd > over
                    && under.is_none_or(|u| usd < u)
                    && let Some(&i) = self.visitor_ids.get(v)
                {
                    paid[i as usize] = true;
                }
            }
            for (k, s) in keep.iter_mut().zip(&self.sessions) {
                *k &= paid[s.visitor as usize];
            }
        }
        if let Some(plan) = &f.plan {
            let mut bought = vec![false; self.visitors.len()];
            for v in self.plans.get(plan.as_str()).into_iter().flatten() {
                if let Some(&i) = self.visitor_ids.get(v) {
                    bought[i as usize] = true;
                }
            }
            for (k, s) in keep.iter_mut().zip(&self.sessions) {
                *k &= bought[s.visitor as usize];
            }
        }
        Scope(Some(keep), key)
    }

    pub(super) fn overlapping_ids(&self, lo: i64, hi: i64) -> impl Iterator<Item = u32> + '_ {
        let from = self.by_first.partition_point(|&s| {
            self.sessions[s as usize].first < lo.saturating_sub(self.longest)
        });
        let to = self
            .by_first
            .partition_point(|&s| self.sessions[s as usize].first < hi);
        self.by_first[from..to]
            .iter()
            .copied()
            .filter(move |&s| self.sessions[s as usize].last >= lo)
    }

    /// Distinct visitors and sessions with an event in [lo, hi), plus which visitors those are.
    pub fn tracked(&self, lo: i64, hi: i64, scope: &Scope) -> (u64, u64, Vec<bool>) {
        if scope.all() {
            return self.kept_tracked(lo, hi);
        }
        self.count_tracked(lo, hi, scope)
    }

    pub(super) fn count_tracked(&self, lo: i64, hi: i64, scope: &Scope) -> (u64, u64, Vec<bool>) {
        let mut seen = vec![false; self.visitors.len()];
        let (mut visitors, mut sessions) = (0, 0);
        for s in self.overlapping_ids(lo, hi) {
            if !scope.has(s) {
                continue;
            }
            sessions += 1;
            let v = self.sessions[s as usize].visitor as usize;
            if !seen[v] {
                seen[v] = true;
                visitors += 1;
            }
        }
        (visitors, sessions, seen)
    }

    pub(super) fn pays<'a>(
        &'a self,
        lo: i64,
        hi: i64,
        scope: &'a Scope,
    ) -> impl Iterator<Item = &'a Pay> + 'a {
        let from = self.payments.partition_point(|p| p.ts < lo);
        let to = self.payments.partition_point(|p| p.ts < hi);
        self.payments[from..to]
            .iter()
            .filter(move |p| scope.all() || self.pay_session(p).is_some_and(|s| scope.has(s)))
    }

    /// (payments, customers, new customers, revenue, converted, matched payments, matched revenue).
    pub fn payment_totals(
        &self,
        lo: i64,
        hi: i64,
        scope: &Scope,
        tracked: &[bool],
    ) -> (u64, u64, u64, f64, u64, u64, f64) {
        // Per customer: 1 paid, 2 paid a first payment, 4 converted.
        let mut flags = vec![0u8; self.customers.names.len()];
        let (mut n, mut revenue, mut matched, mut matched_usd) = (0, 0.0, 0, 0.0);
        let mut counts = [0u64; 3];
        let mut mark = |c: u32, bit: usize| {
            let f = &mut flags[c as usize];
            if *f & (1 << bit) == 0 {
                *f |= 1 << bit;
                counts[bit] += 1;
            }
        };
        for p in self.pays(lo, hi, scope) {
            n += 1;
            mark(p.customer, 0);
            if !p.renewal {
                mark(p.customer, 1);
            }
            revenue += p.net.unwrap_or(0.0);
            if self.pay_visitor(p).is_some_and(|v| tracked[v as usize]) {
                mark(p.customer, 2);
                matched += 1;
                matched_usd += p.net.unwrap_or(0.0);
            }
        }
        let [seen, new, converted] = counts;
        (n, seen, new, revenue, converted, matched, matched_usd)
    }

    /// Distinct visitors per bucket label with an event in [lo, hi).
    pub fn visitors_per(&self, pieces: &Pieces, scope: &Scope) -> HashMap<i64, u64> {
        let mut out: HashMap<i64, u64> = HashMap::new();
        let (Some(lo), Some(hi)) = (pieces.first().map(|p| p.0), pieces.last().map(|p| p.1)) else {
            return out;
        };
        let base = pieces[0].2;
        let mut counts = vec![0u64; (pieces[pieces.len() - 1].2 - base + 1) as usize];
        let mut marks = Marks::new(self.visitors.len());
        for s in self.overlapping_ids(lo, hi) {
            if !scope.has(s) {
                continue;
            }
            let sess = &self.sessions[s as usize];
            let start = pieces.partition_point(|p| p.1 <= sess.first);
            for p in &pieces[start..] {
                if p.0 > sess.last {
                    break;
                }
                if marks.first(sess.visitor, p.2) {
                    counts[(p.2 - base) as usize] += 1;
                }
            }
        }
        for (i, n) in counts.into_iter().enumerate() {
            if n > 0 {
                out.insert(base + i as i64, n);
            }
        }
        out
    }

    /// Whether visitor `v` has an event in [lo, hi).
    fn active(&self, v: u32, lo: i64, hi: i64) -> bool {
        let mut s = self.visitors[v as usize].last_session;
        while s != NONE {
            let sess = &self.sessions[s as usize];
            if sess.first < hi && sess.last >= lo {
                return true;
            }
            s = sess.prev;
        }
        false
    }

    /// Per label: (payments, customers, revenue, converted, matched revenue, revenue by channel).
    #[allow(clippy::type_complexity)]
    pub fn payments_per(
        &self,
        pieces: &Pieces,
        scope: &Scope,
        matched: bool,
    ) -> HashMap<i64, (u64, u64, f64, u64, f64, Vec<(Option<String>, f64)>)> {
        let mut out: HashMap<
            i64,
            (
                u64,
                HashSet<u32>,
                f64,
                HashSet<u32>,
                f64,
                Vec<(Option<String>, f64)>,
            ),
        > = HashMap::new();
        let (Some(lo), Some(hi)) = (pieces.first().map(|p| p.0), pieces.last().map(|p| p.1)) else {
            return HashMap::new();
        };
        for p in self.pays(lo, hi, scope) {
            let i = pieces.partition_point(|x| x.1 <= p.ts);
            let label = pieces[i].2;
            let e = out.entry(label).or_default();
            e.0 += 1;
            e.1.insert(p.customer);
            e.2 += p.net.unwrap_or(0.0);
            if matched {
                // Any event of the visitor on the same local day, inside the range.
                let (mut a, mut b) = (i, i + 1);
                while a > 0 && pieces[a - 1].2 == label {
                    a -= 1;
                }
                while b < pieces.len() && pieces[b].2 == label {
                    b += 1;
                }
                let day: Vec<(i64, i64)> = pieces[a..b].iter().map(|x| (x.0, x.1)).collect();
                if self
                    .pay_visitor(p)
                    .is_some_and(|v| day.iter().any(|(a, b)| self.active(v, *a, *b)))
                {
                    e.3.insert(p.customer);
                    e.4 += p.net.unwrap_or(0.0);
                }
            }
            let channel = if p.credited {
                self.strings.name(p.channel).map(str::to_string)
            } else {
                None
            };
            match e.5.iter_mut().find(|c| c.0 == channel) {
                Some(c) => c.1 += p.net.unwrap_or(0.0),
                None => e.5.push((channel, p.net.unwrap_or(0.0))),
            }
        }
        out.into_iter()
            .map(|(k, (n, c, r, cv, mr, ch))| (k, (n, c.len() as u64, r, cv.len() as u64, mr, ch)))
            .collect()
    }

    /// Sessions in scope whose first pageview is in [lo, hi), ordered by visitor.
    pub(super) fn touched(&self, lo: i64, hi: i64, scope: &Scope) -> Arc<Vec<u32>> {
        self.memo(format!("touched {lo} {hi} {}", scope.1), || {
            let from = self
                .by_touch
                .partition_point(|&s| self.sessions[s as usize].touch < lo);
            let to = self
                .by_touch
                .partition_point(|&s| self.sessions[s as usize].touch < hi);
            let mut list: Vec<(u32, u32)> = self.by_touch[from..to]
                .iter()
                .filter(|&&s| scope.has(s))
                .map(|&s| (self.sessions[s as usize].visitor, s))
                .collect();
            list.sort_unstable();
            list.into_iter().map(|(_, s)| s).collect()
        })
    }

    /// Distinct visitors per value of every column, over sessions whose first pageview is in [lo, hi).
    fn touch_counts(&self, lo: i64, hi: i64, scope: &Scope) -> Arc<Vec<Vec<(u32, i64)>>> {
        self.memo(format!("counts {lo} {hi} {}", scope.1), || {
            if let Some(counts) = self.linked_counts(lo, hi, scope) {
                return counts;
            }
            let touched = self.touched(lo, hi, scope);
            let n = self.strings.names.len();
            let mut counts = vec![0u32; n * 16];
            let mut stamp = vec![NONE; n * 16];
            for &s in touched.iter() {
                let sess = &self.sessions[s as usize];
                for (c, &id) in sess.cols.iter().enumerate() {
                    let at = c * n + id as usize;
                    if stamp[at] != sess.visitor {
                        stamp[at] = sess.visitor;
                        counts[at] += 1;
                    }
                }
            }
            (0..16)
                .map(|c| {
                    counts[c * n..(c + 1) * n]
                        .iter()
                        .enumerate()
                        .filter(|(_, k)| **k > 0)
                        .map(|(id, k)| (id as u32, *k as i64))
                        .collect()
                })
                .collect()
        })
    }

    /// Distinct visitors per value of column `k` of sessions whose first pageview is in [lo, hi).
    pub fn touch_visitors(
        &self,
        lo: i64,
        hi: i64,
        scope: &Scope,
        k: usize,
    ) -> Vec<(Option<String>, i64)> {
        self.touch_counts(lo, hi, scope)[k]
            .iter()
            .map(|&(id, n)| (self.strings.name(id).map(str::to_string), n))
            .collect()
    }

    /// Payment rows of a breakdown keyed by column `k` of the credited session's first pageview.
    pub fn touch_payments(&self, lo: i64, hi: i64, scope: &Scope, k: usize) -> Vec<RawRow> {
        let make = || {
            let mut rows: Vec<HashMap<(bool, u32), Agg>> = vec![HashMap::new(); 16];
            for p in self.pays(lo, hi, scope) {
                let cols = self
                    .pay_session(p)
                    .map_or([NULL; 16], |s| self.sessions[s as usize].cols);
                for (k, rows) in rows.iter_mut().enumerate() {
                    let e = rows.entry((!p.credited, cols[k])).or_default();
                    e.0 += 1;
                    e.1 += p.net.unwrap_or(0.0);
                    e.2.insert(p.customer);
                    e.3 += i64::from(p.row.refunded > 0);
                }
            }
            rows
        };
        let all = if scope.all() {
            let kept = self.kept.lock().unwrap().tpay.get(&(lo, hi)).cloned();
            kept.unwrap_or_else(|| {
                let all = Arc::new(make());
                let mut kept = self.kept.lock().unwrap();
                super::ranges::make_room(
                    &mut kept.tpay,
                    super::ranges::RANGES_KEPT,
                    super::ranges::span,
                );
                kept.tpay.insert((lo, hi), all.clone());
                all
            })
        } else {
            self.memo(format!("tpay {lo} {hi} {}", scope.1), make)
        };
        all[k]
            .iter()
            .map(|(&(u, key), (n, r, c, f))| (u, key, *n, *r, c.len() as i64, *f))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|(u, key, n, r, c, f)| {
                (u, self.strings.name(key).map(str::to_string), 0, n, r, c, f)
            })
            .collect()
    }

    /// A visit with two or more events as (touch, channel id, microseconds), or None.
    pub(super) fn visit_of(&self, s: u32) -> Option<(i64, u32, i64)> {
        let sess = &self.sessions[s as usize];
        (sess.touch != i64::MAX && sess.last > sess.first)
            .then(|| (sess.touch, sess.cols[CHANNEL], sess.last - sess.first))
    }

    /// Per channel id: summed microseconds and count of visits with two or more events that began in [lo, hi).
    fn visit_times(&self, lo: i64, hi: i64, scope: &Scope) -> VisitSums {
        let count = || {
            let from = self
                .by_touch
                .partition_point(|&s| self.sessions[s as usize].touch < lo);
            let to = self
                .by_touch
                .partition_point(|&s| self.sessions[s as usize].touch < hi);
            let mut out = VisitSums::default();
            for &s in &self.by_touch[from..to] {
                if let Some((_, c, us)) = self.visit_of(s).filter(|_| scope.has(s)) {
                    let e = out.entry(c).or_default();
                    e.0 += us;
                    e.1 += 1;
                }
            }
            out
        };
        if !scope.all() {
            return (*self.memo(format!("visits {lo} {hi} {}", scope.1), count)).clone();
        }
        if let Some(v) = self.kept.lock().unwrap().visits.get(&(lo, hi)) {
            return v.clone();
        }
        let v = count();
        let mut kept = self.kept.lock().unwrap();
        super::ranges::make_room(
            &mut kept.visits,
            super::ranges::RANGES_KEPT,
            super::ranges::span,
        );
        kept.visits.insert((lo, hi), v.clone());
        v
    }

    /// Mean seconds of visits with two or more events that began in [lo, hi).
    pub fn avg_visit_secs(&self, lo: i64, hi: i64, scope: &Scope) -> Option<f64> {
        let visits = self.visit_times(lo, hi, scope);
        crate::stats::mean(visits.values().map(|&(us, n)| (us as f64 / 1e6, n)))
    }

    /// Mean seconds per channel, as `avg_visit_secs`.
    pub fn channel_visit_secs(
        &self,
        lo: i64,
        hi: i64,
        scope: &Scope,
    ) -> Vec<(Option<String>, f64)> {
        self.visit_times(lo, hi, scope)
            .iter()
            .filter(|(_, v)| v.1 > 0)
            .map(|(&c, &(us, n))| {
                let name = self.strings.name(c).map(str::to_string);
                (name, us as f64 / 1e6 / n as f64)
            })
            .collect()
    }

    /// Distinct visitors per path over pageviews in [lo, hi).
    pub fn page_visitors(&self, lo: i64, hi: i64, scope: &Scope) -> Arc<HashMap<u32, i64>> {
        self.memo(format!("pages {lo} {hi} {}", scope.1), || {
            self.count_pages(lo, hi, scope)
        })
    }

    /// Sessions in scope with an event in [lo, hi), ordered by visitor.
    fn overlapping_by_visitor(&self, lo: i64, hi: i64, scope: &Scope) -> Arc<Vec<u32>> {
        self.memo(format!("overlapping {lo} {hi} {}", scope.1), || {
            let mut list: Vec<(u32, u32)> = self
                .overlapping_ids(lo, hi)
                .filter(|&s| scope.has(s))
                .map(|s| (self.sessions[s as usize].visitor, s))
                .collect();
            list.sort_unstable();
            list.into_iter().map(|(_, s)| s).collect()
        })
    }

    fn count_pages(&self, lo: i64, hi: i64, scope: &Scope) -> HashMap<u32, i64> {
        if let Some(counts) = self.linked_pages(lo, hi, scope) {
            return counts;
        }
        let sessions = self.overlapping_by_visitor(lo, hi, scope);
        let mut stamp = vec![NONE; self.strings.names.len()];
        let mut counts = vec![0i64; self.strings.names.len()];
        let mut visitor = NONE;
        for &s in sessions.iter() {
            let sess = &self.sessions[s as usize];
            if sess.visitor != visitor {
                visitor = sess.visitor;
            }
            let mut i = sess.pv;
            while i != NONE {
                let pv = &self.pageviews[i as usize];
                if pv.ts >= lo && pv.ts < hi && stamp[pv.path as usize] != visitor {
                    stamp[pv.path as usize] = visitor;
                    counts[pv.path as usize] += 1;
                }
                i = pv.prev;
            }
        }
        counts
            .into_iter()
            .enumerate()
            .filter(|(_, n)| *n > 0)
            .map(|(id, n)| (id as u32, n))
            .collect()
    }
}
