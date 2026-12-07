//! Visitor lists, visitors who almost paid, and visitor timelines read from the index.

use super::*;

impl SiteIndex {
    /// A visitor's row over events in [lo, hi), and whether they clicked out.
    fn visitor_row(&self, v: u32, lo: i64, hi: i64, last_seen: i64) -> VisitorRow {
        let visitor = &self.visitors[v as usize];
        let (mut visits, mut pageviews) = (0, 0);
        let mut last_pv: Option<&Pageview> = None;
        let mut first_pv: Option<&Pageview> = None;
        let (mut pricing, mut checkout) = (false, false);
        let mut goals: Vec<&str> = Vec::new();
        let mut exits: Vec<(i64, u32)> = Vec::new();
        for s in self.sessions_of(v) {
            let sess = &self.sessions[s as usize];
            if sess.first >= hi || sess.last < lo {
                continue;
            }
            let mut any = false;
            for pv in self.pageviews_of(s).filter(|pv| pv.ts >= lo && pv.ts < hi) {
                any = true;
                pageviews += 1;
                let later = |b: &Pageview| {
                    (pv.ts, self.strings.name(pv.path)) > (b.ts, self.strings.name(b.path))
                };
                if last_pv.is_none_or(later) {
                    last_pv = Some(pv);
                }
                let earlier = |b: &Pageview| {
                    (pv.ts, self.strings.name(pv.path)) < (b.ts, self.strings.name(b.path))
                };
                if first_pv.is_none_or(earlier) {
                    first_pv = Some(pv);
                }
                pricing |= self
                    .strings
                    .name(pv.path)
                    .is_some_and(|p| p.starts_with("/pricing"));
            }
            for m in self.marks_of(s).filter(|m| m.ts >= lo && m.ts < hi) {
                any = true;
                match m.kind {
                    GOAL => goals.push(self.strings.name(m.name).unwrap_or("")),
                    EXIT => {
                        checkout |= self
                            .strings
                            .name(m.name)
                            .is_some_and(crate::visitors::checkout_link);
                        exits.push((m.ts, m.name));
                    }
                    _ => {}
                }
            }
            visits += any as u64;
        }
        goals.sort_unstable();
        goals.dedup();
        let exit_link = exits
            .into_iter()
            .filter(|(t, n)| *n != NULL && last_pv.is_none_or(|pv| *t >= pv.ts))
            .max_by_key(|(t, _)| *t)
            .map(|(_, n)| self.path_name(n));
        let first = (visitor.first_touch != NONE)
            .then(|| &self.sessions[visitor.first_touch as usize].cols);
        let channel = first.map_or_else(|| "Direct".into(), |c| self.path_name(c[CHANNEL]));
        let referrer_host = first.and_then(|c| self.name_of(c[REFERRER]));
        let owned = self.owned.get(&visitor.id.key());
        let pays = owned.map_or(&[][..], |o| &o[..]);
        let payer = pays.first().map(|&i| {
            let p = &self.payments[i as usize];
            self.customers.name(p.customer).unwrap_or("").to_string()
        });
        VisitorRow {
            visitor_id: visitor.id.to_string(),
            source: source(referrer_host.as_deref(), &channel),
            channel,
            referrer_host,
            visits,
            pageviews,
            last_seen: from_micros(last_seen),
            landing_page: first_pv.map(|pv| self.path_name(pv.path)),
            exit_page: last_pv.map(|pv| self.path_name(pv.path)),
            exit_link,
            goals: goals.into_iter().map(str::to_string).collect(),
            pricing,
            checkout,
            payments: pays.len() as u64,
            revenue_usd: pays
                .iter()
                .map(|&i| self.payments[i as usize].net.unwrap_or(0.0))
                .sum(),
            who: payer.unwrap_or_else(|| format!("v:{}", visitor.id)),
        }
    }

    /// The visits, pages or revenue `visitor_row` gives `v`, to sort `visitor_list` by.
    fn sort_key(&self, v: u32, lo: i64, hi: i64, sort: Option<&str>) -> i64 {
        match sort {
            Some("visits" | "pages") => {
                let (mut visits, mut pages) = (0, 0);
                for s in self.sessions_of(v) {
                    let sess = &self.sessions[s as usize];
                    if sess.first >= hi || sess.last < lo {
                        continue;
                    }
                    let n = self
                        .pageviews_of(s)
                        .filter(|pv| pv.ts >= lo && pv.ts < hi)
                        .count() as i64;
                    pages += n;
                    visits += (n > 0 || self.marks_of(s).any(|m| m.ts >= lo && m.ts < hi)) as i64;
                }
                if sort == Some("visits") {
                    visits
                } else {
                    pages
                }
            }
            Some("revenue") => {
                let owned = self.owned.get(&self.visitors[v as usize].id.key());
                let revenue: f64 = owned
                    .map_or(&[][..], |o| &o[..])
                    .iter()
                    .map(|&i| self.payments[i as usize].net.unwrap_or(0.0))
                    .sum();
                (revenue * 100.0).round() as i64
            }
            _ => 0,
        }
    }

    pub fn visitor_list(
        &self,
        lo: i64,
        hi: i64,
        filter: &VisitorFilter,
        limit: u32,
        offset: u32,
    ) -> VisitorPage {
        let mut last: FastMap<u32, i64> = FastMap::default();
        for s in self.overlapping_ids(lo, hi) {
            if let Some(t) = self.last_before(s, hi).filter(|&t| t >= lo) {
                let e = last.entry(self.sessions[s as usize].visitor).or_insert(t);
                *e = (*e).max(t);
            }
        }
        let channel = filter.channel.as_deref().map(|c| self.strings.get(c));
        let hosts: Option<Vec<u32>> = filter
            .hosts
            .as_ref()
            .map(|h| h.iter().filter_map(|h| self.strings.get(h)).collect());
        let detailed =
            filter.goal.is_some() || filter.clicked_out.is_some() || filter.search.is_some();
        let sort = filter.sort.as_deref();
        let mut list: Vec<(i64, i64, u32, Option<Box<VisitorRow>>)> = Vec::new();
        for (v, t) in last {
            let ft = self.visitors[v as usize].first_touch;
            let cols = (ft != NONE).then(|| &self.sessions[ft as usize].cols);
            if let Some(c) = channel
                && cols.is_none_or(|cols| Some(cols[CHANNEL]) != c)
            {
                continue;
            }
            if let Some(h) = &hosts
                && cols.is_none_or(|cols| cols[REFERRER] == NULL || !h.contains(&cols[REFERRER]))
            {
                continue;
            }
            if let Some(paid) = filter.paid {
                let n = self
                    .owned
                    .get(&self.visitors[v as usize].id.key())
                    .map_or(0, Vec::len);
                if (n > 0) != paid {
                    continue;
                }
            }
            let row = detailed.then(|| Box::new(self.visitor_row(v, lo, hi, t)));
            if let Some(r) = &row {
                if filter.goal.as_ref().is_some_and(|g| !r.goals.contains(g)) {
                    continue;
                }
                if filter
                    .clicked_out
                    .is_some_and(|out| r.exit_link.is_some() != out)
                {
                    continue;
                }
                if let Some(q) = &filter.search {
                    let has = |s: Option<&str>| s.is_some_and(|s| s.to_lowercase().contains(q));
                    if !(has(r.landing_page.as_deref())
                        || has(r.exit_page.as_deref())
                        || has(r.referrer_host.as_deref())
                        || has(Some(&r.channel)))
                    {
                        continue;
                    }
                }
            }
            list.push((self.sort_key(v, lo, hi, sort), t, v, row));
        }
        let order = |a: &(i64, i64, u32, Option<Box<VisitorRow>>),
                     b: &(i64, i64, u32, Option<Box<VisitorRow>>)| {
            b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then_with(|| {
                self.visitors[a.2 as usize]
                    .id
                    .cmp(&self.visitors[b.2 as usize].id)
            })
        };
        let total = list.len() as u64;
        // Only the rows up to the end of the page need their order.
        let end = (offset as usize).saturating_add(limit as usize);
        if end < list.len() {
            list.select_nth_unstable_by(end, order);
            list.truncate(end);
        }
        list.sort_by(order);
        let rows = list
            .into_iter()
            .skip(offset as usize)
            .take(limit as usize)
            .map(|(_, t, v, row)| row.map_or_else(|| self.visitor_row(v, lo, hi, t), |r| *r))
            .collect();
        VisitorPage { total, rows }
    }

    /// Visitors who viewed a /pricing page or clicked out to a checkout in [lo, hi).
    pub fn almost_paid(&self, lo: i64, hi: i64) -> AlmostPaid {
        let mut kept = self.kept.lock().unwrap();
        if !kept.almost.contains_key(&(lo, hi)) {
            drop(kept);
            let a = self.count_almost(lo, hi);
            kept = self.kept.lock().unwrap();
            super::ranges::make_room(
                &mut kept.almost,
                super::ranges::RANGES_KEPT,
                super::ranges::span,
            );
            kept.almost.insert((lo, hi), a);
        }
        let a = &kept.almost[&(lo, hi)];
        let mut channels: BTreeMap<String, (u64, u64)> = BTreeMap::new();
        for (&c, &(n, paid)) in a.channels.iter().filter(|c| c.1.0 > 0) {
            let name = if c == NONE {
                "Direct".into()
            } else {
                self.path_name(c)
            };
            let e = channels.entry(name).or_default();
            e.0 += n as u64;
            e.1 += paid as u64;
        }
        let mut pages: BTreeMap<String, u64> = BTreeMap::new();
        for (&path, &n) in a.pages.iter().filter(|p| *p.1 > 0) {
            *pages.entry(self.path_name(path)).or_default() += n as u64;
        }
        AlmostPaid::sorted(channels, pages)
    }

    fn count_almost(&self, lo: i64, hi: i64) -> Almost {
        let pricing: Vec<bool> = self
            .strings
            .names
            .iter()
            .map(|n| n.starts_with("/pricing"))
            .collect();
        let mut checkout: FastMap<u32, bool> = FastMap::default();
        // Per visitor: reached, and the last pageview by time then path.
        let mut seen: FastMap<u32, (bool, u32)> = FastMap::default();
        for s in self.overlapping_ids(lo, hi) {
            let e = seen
                .entry(self.sessions[s as usize].visitor)
                .or_insert((false, NONE));
            let mut i = self.sessions[s as usize].pv;
            while i != NONE {
                let pv = &self.pageviews[i as usize];
                if pv.ts >= lo && pv.ts < hi {
                    e.0 |= pricing[pv.path as usize];
                    if self.later(i, e.1) {
                        e.1 = i;
                    }
                }
                i = pv.prev;
            }
            for m in self
                .marks_of(s)
                .filter(|m| m.kind == EXIT && m.ts >= lo && m.ts < hi)
            {
                e.0 |= *checkout.entry(m.name).or_insert_with(|| {
                    self.strings
                        .name(m.name)
                        .is_some_and(crate::visitors::checkout_link)
                });
            }
        }
        let mut a = Almost::default();
        for (v, (_, last)) in seen.into_iter().filter(|e| e.1.0) {
            a.last.insert(v, last);
            self.almost_count(&mut a, v, last, 1);
        }
        a
    }

    /// Whether pageview `p` comes after pageview `than` by time then path; any does after NONE.
    fn later(&self, p: u32, than: u32) -> bool {
        let (a, b) = (
            &self.pageviews[p as usize],
            self.pageviews.get(than as usize),
        );
        b.is_none_or(|b| (a.ts, self.strings.name(a.path)) > (b.ts, self.strings.name(b.path)))
    }

    /// Visitor `v`'s last pageview in [lo, hi), or NONE.
    fn last_in(&self, v: u32, lo: i64, hi: i64) -> u32 {
        let mut last = NONE;
        for s in self.sessions_of(v) {
            let mut i = self.sessions[s as usize].pv;
            while i != NONE {
                let pv = &self.pageviews[i as usize];
                if pv.ts >= lo && pv.ts < hi && self.later(i, last) {
                    last = i;
                }
                i = pv.prev;
            }
        }
        last
    }

    /// Adds (`sign` 1) or takes away (-1) reached visitor `v` with last pageview `last`.
    fn almost_count(&self, a: &mut Almost, v: u32, last: u32, sign: i64) {
        let visitor = &self.visitors[v as usize];
        let channel = match visitor.first_touch {
            NONE => NONE,
            s => self.sessions[s as usize].cols[CHANNEL],
        };
        let paid = self
            .owned
            .get(&visitor.id.key())
            .is_some_and(|o| !o.is_empty());
        let c = a.channels.entry(channel).or_default();
        c.0 += sign;
        c.1 += sign * paid as i64;
        if !paid && last != NONE {
            *a.pages
                .entry(self.pageviews[last as usize].path)
                .or_default() += sign;
        }
    }

    /// Follows a new pageview `pv` (NONE for an exit) of visitor `v` at `ts` into kept almost-paid counts.
    pub(crate) fn kept_almost(&mut self, v: u32, ts: i64, pv: u32, reach: impl Fn(&Self) -> bool) {
        let mut all = std::mem::take(&mut self.kept.get_mut().unwrap().almost);
        for (&(lo, hi), a) in all.iter_mut().filter(|(r, _)| ts >= r.0 && ts < r.1) {
            match a.last.get(&v).copied() {
                Some(last) if pv != NONE && self.later(pv, last) => {
                    self.almost_count(a, v, last, -1);
                    a.last.insert(v, pv);
                    self.almost_count(a, v, pv, 1);
                }
                None if reach(self) => {
                    let last = self.last_in(v, lo, hi);
                    a.last.insert(v, last);
                    self.almost_count(a, v, last, 1);
                }
                _ => {}
            }
        }
        self.kept.get_mut().unwrap().almost = all;
    }

    /// Adds (`sign` 1) or takes away (-1) visitor `v` in kept almost-paid counts, around a change of its first touch.
    pub(crate) fn almost_visitor(&mut self, v: u32, sign: i64) {
        let mut all = std::mem::take(&mut self.kept.get_mut().unwrap().almost);
        for a in all.values_mut() {
            if let Some(&last) = a.last.get(&v) {
                self.almost_count(a, v, last, sign);
            }
        }
        self.kept.get_mut().unwrap().almost = all;
    }

    pub fn timeline(&self, visitor_id: &str) -> Option<Timeline> {
        let v = self.visitor_of(Some(visitor_id));
        let mut events: Vec<(i64, u8, &str, Ev)> = Vec::new();
        let mut last: Option<&Pageview> = None;
        let ev =
            |s: u32, ts: i64, kind: &str, name: u32, path: u32, channel: u32, referrer, attrs| Ev {
                ts: from_micros(ts),
                session: self.sessions[s as usize].id.to_string(),
                kind: kind.to_string(),
                name: self.name_of(name),
                path: self.path_name(path),
                channel: self.path_name(channel),
                referrer_host: self.name_of(referrer),
                campaign: self.attr(attrs, CAMPAIGN),
            };
        for s in v.into_iter().flat_map(|v| self.sessions_of(v)) {
            for pv in self.pageviews_of(s) {
                if last.is_none_or(|b| {
                    (pv.ts, self.strings.name(pv.path)) > (b.ts, self.strings.name(b.path))
                }) {
                    last = Some(pv);
                }
                let path = self.strings.name(pv.path).unwrap_or("");
                let e = ev(
                    s,
                    pv.ts,
                    "pageview",
                    NULL,
                    pv.path,
                    pv.channel,
                    pv.referrer,
                    pv.attrs,
                );
                events.push((pv.ts, 0, path, e));
            }
            for m in self.marks_of(s) {
                let kind = ["", "goal", "exit", "leave", "back"][m.kind as usize];
                let path = self.strings.name(m.path).unwrap_or("");
                let e = ev(
                    s, m.ts, kind, m.name, m.path, m.channel, m.referrer, m.attrs,
                );
                events.push((m.ts, m.kind.min(3), path, e));
            }
        }
        events.sort_by(|a, b| (a.0, a.1, a.2).cmp(&(b.0, b.1, b.2)));
        let payments = self.owned.get(&key(visitor_id)).map_or(Vec::new(), |o| {
            o.iter()
                .map(|&i| self.row(&self.payments[i as usize]))
                .collect()
        });
        let last = last.map(|pv| {
            (
                self.attr(pv.attrs, COUNTRY),
                self.attr(pv.attrs, BROWSER),
                self.attr(pv.attrs, DEVICE),
                self.attr(pv.attrs, OS),
            )
        });
        visitors::assemble(
            visitor_id,
            events.into_iter().map(|e| e.3).collect(),
            payments,
            last,
        )
    }
}
