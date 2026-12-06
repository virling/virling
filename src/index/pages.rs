//! Page, money page, channel source and facet reads from the index.

use super::*;

impl SiteIndex {
    pub fn path_name(&self, id: u32) -> String {
        self.strings.name(id).unwrap_or("").to_string()
    }

    /// Payment rows of the Page breakdown: one per distinct page of the credited session.
    pub fn page_payments(&self, lo: i64, hi: i64, scope: &Scope) -> Vec<RawRow> {
        let mut rows: HashMap<(bool, Option<u32>), Agg> = HashMap::new();
        for p in self.pays(lo, hi, scope) {
            let mut paths: Vec<u32> = Vec::new();
            if let Some(s) = self.pay_session(p) {
                let mut i = self.sessions[s as usize].pv;
                while i != NONE {
                    let pv = &self.pageviews[i as usize];
                    if !paths.contains(&pv.path) {
                        paths.push(pv.path);
                    }
                    i = pv.prev;
                }
            }
            let keys: Vec<Option<u32>> = if paths.is_empty() {
                vec![None]
            } else {
                paths.into_iter().map(Some).collect()
            };
            for key in keys {
                let e = rows.entry((!p.credited, key)).or_default();
                e.0 += 1;
                e.1 += p.net.unwrap_or(0.0);
                e.2.insert(p.customer);
                e.3 += i64::from(p.row.refunded > 0);
            }
        }
        rows.into_iter()
            .map(|((u, key), (n, r, c, f))| {
                (
                    u,
                    key.map(|k| self.path_name(k)),
                    0,
                    n,
                    r,
                    c.len() as i64,
                    f,
                )
            })
            .collect()
    }

    /// The last pageview, by time then path, at or before `ts` of the visitor or of the credited session.
    pub(super) fn last_page(&self, p: &Pay) -> Option<u32> {
        let mut best: Option<(i64, &str, u32)> = None;
        let mut consider = |pv: &Pageview| {
            if pv.ts > p.ts {
                return;
            }
            let path = self.strings.name(pv.path).unwrap_or("");
            if best.is_none_or(|b| (pv.ts, path) > (b.0, b.1)) {
                best = Some((pv.ts, path, pv.path));
            }
        };
        let walk = |s: u32, consider: &mut dyn FnMut(&Pageview)| {
            let mut i = self.sessions[s as usize].pv;
            while i != NONE {
                let pv = &self.pageviews[i as usize];
                consider(pv);
                i = pv.prev;
            }
        };
        let visitor = self.pay_visitor(p);
        if let Some(v) = visitor {
            let mut s = self.visitors[v as usize].last_session;
            while s != NONE {
                walk(s, &mut consider);
                s = self.sessions[s as usize].prev;
            }
        }
        if let Some(s) = self.pay_session(p)
            && visitor != Some(self.sessions[s as usize].visitor)
        {
            walk(s, &mut consider);
        }
        best.map(|b| b.2)
    }

    /// (path, visitors, payments, revenue, customers) of pages viewed last before paying.
    pub fn last_pages(&self, lo: i64, hi: i64, scope: &Scope) -> Vec<(String, u64, u64, f64, u64)> {
        let seen = self.page_visitors(lo, hi, scope);
        let mut rows: HashMap<u32, (u64, f64, u64)> = HashMap::new();
        let mut paid: Vec<(u32, u32)> = Vec::new();
        let from = self.payments.partition_point(|p| p.ts < lo);
        let to = self.payments.partition_point(|p| p.ts < hi);
        for i in from..to {
            let p = &self.payments[i];
            if !(scope.all() || self.pay_session(p).is_some_and(|s| scope.has(s))) {
                continue;
            }
            if let Some(path) = self.cached_last_page(i) {
                let e = rows.entry(path).or_default();
                e.0 += 1;
                e.1 += p.net.unwrap_or(0.0);
                paid.push((path, p.customer));
            }
        }
        paid.sort_unstable();
        paid.dedup();
        for (path, _) in paid {
            rows.get_mut(&path).unwrap().2 += 1;
        }
        rows.into_iter()
            .map(|(path, (n, r, c))| {
                (
                    self.path_name(path),
                    seen.get(&path).copied().unwrap_or(0) as u64,
                    n,
                    r,
                    c,
                )
            })
            .collect()
    }

    /// (path, visitors, payments, revenue, customers) of pages viewed at any point before paying, then pages viewed in range with none.
    pub fn money_pages(
        &self,
        lo: i64,
        hi: i64,
        scope: &Scope,
    ) -> Vec<(String, u64, u64, f64, u64)> {
        let seen = self.page_visitors(lo, hi, scope);
        let mut rows = match scope.all() {
            true => (*self.kept_money(lo, hi)).clone(),
            false => self.money_rows(lo, hi, scope),
        };
        for &path in seen.keys() {
            rows.entry(path).or_default();
        }
        rows.into_iter()
            .map(|(path, (n, r, c))| {
                (
                    self.path_name(path),
                    seen.get(&path).copied().unwrap_or(0) as u64,
                    n,
                    r,
                    c,
                )
            })
            .collect()
    }

    /// Per path viewed at any point before paying: payments, revenue and customers.
    pub(super) fn money_rows(&self, lo: i64, hi: i64, scope: &Scope) -> ranges::MoneyRows {
        let mut rows = ranges::MoneyRows::new();
        let mut paid: Vec<(u32, u32)> = Vec::new();
        let mut paths: Vec<u32> = Vec::new();
        let from = self.payments.partition_point(|p| p.ts < lo);
        let to = self.payments.partition_point(|p| p.ts < hi);
        for p in &self.payments[from..to] {
            if !(scope.all() || self.pay_session(p).is_some_and(|s| scope.has(s))) {
                continue;
            }
            paths.clear();
            let mut walk = |s: u32| {
                let mut i = self.sessions[s as usize].pv;
                while i != NONE {
                    let pv = &self.pageviews[i as usize];
                    if pv.ts <= p.ts {
                        paths.push(pv.path);
                    }
                    i = pv.prev;
                }
            };
            let visitor = self.pay_visitor(p);
            if let Some(v) = visitor {
                let mut s = self.visitors[v as usize].last_session;
                while s != NONE {
                    walk(s);
                    s = self.sessions[s as usize].prev;
                }
            }
            if let Some(s) = self.pay_session(p)
                && visitor != Some(self.sessions[s as usize].visitor)
            {
                walk(s);
            }
            paths.sort_unstable();
            paths.dedup();
            for &path in &paths {
                let e = rows.entry(path).or_default();
                e.0 += 1;
                e.1 += p.net.unwrap_or(0.0);
                paid.push((path, p.customer));
            }
        }
        paid.sort_unstable();
        paid.dedup();
        for (path, _) in paid {
            rows.get_mut(&path).unwrap().2 += 1;
        }
        rows
    }

    /// (channel, referrer host) of each session's first pageview in [lo, hi), by distinct visitors.
    pub fn channel_sources(&self, lo: i64, hi: i64, scope: &Scope) -> Vec<(String, String, u64)> {
        if let Some(rows) = self.linked_sources(lo, hi, scope) {
            return rows;
        }
        // A session's first pageview in range is its first pageview, unless the session started before the range.
        let mut late: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        for s in self.overlapping_ids(lo, hi) {
            let sess = &self.sessions[s as usize];
            if sess.touch >= lo || !scope.has(s) {
                continue;
            }
            let mut first: Option<&Pageview> = None;
            let mut i = sess.pv;
            while i != NONE {
                let pv = &self.pageviews[i as usize];
                let name = |id| self.strings.name(id).unwrap_or("");
                if pv.ts >= lo
                    && pv.ts < hi
                    && first.is_none_or(|f| (pv.ts, name(pv.path)) < (f.ts, name(f.path)))
                {
                    first = Some(pv);
                }
                i = pv.prev;
            }
            if let Some(f) = first.filter(|f| f.referrer != NULL) {
                late.entry(sess.visitor)
                    .or_default()
                    .push((f.channel, f.referrer));
            }
        }
        let mut counts: HashMap<(u32, u32), u64> = HashMap::new();
        let mut run: Vec<(u32, u32)> = Vec::new();
        let mut visitor = NONE;
        let mut flush =
            |v: u32, run: &mut Vec<(u32, u32)>, late: &mut HashMap<u32, Vec<(u32, u32)>>| {
                if let Some(extra) = late.remove(&v) {
                    for pair in extra {
                        if !run.contains(&pair) {
                            run.push(pair);
                        }
                    }
                }
                for pair in run.drain(..) {
                    *counts.entry(pair).or_default() += 1;
                }
            };
        for &s in self.touched(lo, hi, scope).iter() {
            let sess = &self.sessions[s as usize];
            if sess.visitor != visitor {
                if visitor != NONE {
                    flush(visitor, &mut run, &mut late);
                }
                visitor = sess.visitor;
            }
            let pair = (sess.cols[CHANNEL], sess.cols[REFERRER]);
            if pair.1 != NULL && !run.contains(&pair) {
                run.push(pair);
            }
        }
        if visitor != NONE {
            flush(visitor, &mut run, &mut late);
        }
        let rest: Vec<u32> = late.keys().copied().collect();
        for v in rest {
            flush(v, &mut run, &mut late);
        }
        counts
            .into_iter()
            .map(|((c, r), n)| (self.path_name(c), self.path_name(r), n))
            .collect()
    }

    /// First visits of visitors seen in [lo, hi) by (channel, referrer), and goals by distinct visitors.
    #[allow(clippy::type_complexity)]
    pub fn facets(
        &self,
        lo: i64,
        hi: i64,
    ) -> (Vec<(String, Option<String>, u64)>, Vec<(String, u64)>) {
        let (_, _, seen) = self.tracked(lo, hi, &Scope(None, String::new()));
        let mut sources: HashMap<(u32, u32), u64> = HashMap::new();
        for (v, on) in seen.iter().enumerate() {
            if !on {
                continue;
            }
            let s = self.visitors[v].first_touch;
            if s != NONE {
                let c = &self.sessions[s as usize].cols;
                *sources.entry((c[CHANNEL], c[REFERRER])).or_default() += 1;
            }
        }
        let from = self
            .goal_by_ts
            .partition_point(|&g| self.marks[g as usize].ts < lo);
        let to = self
            .goal_by_ts
            .partition_point(|&g| self.marks[g as usize].ts < hi);
        let mut pairs: Vec<(u32, u32)> = self.goal_by_ts[from..to]
            .iter()
            .map(|&g| &self.marks[g as usize])
            .map(|g| (g.name, self.sessions[g.session as usize].visitor))
            .collect();
        pairs.sort_unstable();
        pairs.dedup();
        let mut goals: HashMap<u32, u64> = HashMap::new();
        for (name, _) in pairs {
            *goals.entry(name).or_default() += 1;
        }
        let mut sources: Vec<(String, Option<String>, u64)> = sources
            .into_iter()
            .map(|((c, r), n)| {
                (
                    self.path_name(c),
                    self.strings.name(r).map(str::to_string),
                    n,
                )
            })
            .collect();
        sources.sort_by(|a, b| {
            b.2.cmp(&a.2)
                .then_with(|| a.0.cmp(&b.0))
                .then_with(|| match (&a.1, &b.1) {
                    (Some(x), Some(y)) => x.cmp(y),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                })
        });
        let mut goals: Vec<(String, u64)> = goals
            .into_iter()
            .map(|(g, n)| (self.path_name(g), n))
            .collect();
        goals.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        (sources, goals)
    }
}
