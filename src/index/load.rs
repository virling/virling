//! Loading a site's index from the database and applying new events to it.

use super::*;

impl SiteIndex {
    /// Reads a site from one snapshot; None when its data breaks an index invariant.
    pub fn load(
        conn: &Connection,
        site_id: &str,
        begin: impl FnOnce() -> anyhow::Result<()>,
    ) -> anyhow::Result<Option<SiteIndex>> {
        begin()?;
        let result = Self::read(conn, site_id);
        conn.execute_batch("COMMIT")?;
        result
    }

    fn read(conn: &Connection, site_id: &str) -> anyhow::Result<Option<SiteIndex>> {
        let mut ix = SiteIndex {
            strings: Strings::new(),
            session_ids: Keyed::default(),
            visitor_ids: Keyed::default(),
            sessions: Vec::new(),
            visitors: Vec::new(),
            pageviews: Vec::new(),
            marks: Vec::new(),
            attrs: Vec::new(),
            attr_ids: HashMap::new(),
            by_first: Vec::new(),
            by_touch: Vec::new(),
            pv_by_ts: Vec::new(),
            goal_by_ts: Vec::new(),
            customers: Strings::new(),
            payments: Vec::new(),
            longest: 0,
            broken: false,
            memo: Mutex::default(),
            pay_ids: HashMap::new(),
            owned: Keyed::default(),
            spent: HashMap::new(),
            first_pay: HashMap::new(),
            plans: HashMap::new(),
            plan_list: Vec::new(),
            paid_at: HashMap::new(),
            subs: Vec::new(),
            status_sources: Vec::new(),
            cohorts: Default::default(),
            mrr_keys: Default::default(),
            last_page_of: Vec::new(),
            pays_by_visitor: HashMap::new(),
            pays_by_session: HashMap::new(),
            days: Mutex::default(),
            kept: Mutex::default(),
        };
        let mut stmt = conn.prepare(
            "SELECT session_id, min(visitor_id), max(visitor_id), min(us), max(us), max(gap)
            FROM (
                SELECT session_id, visitor_id, epoch_us(ts) AS us,
                    epoch_us(ts) - epoch_us(lag(ts) OVER (PARTITION BY session_id ORDER BY ts)) AS gap
                FROM events WHERE site_id = ?
            )
            GROUP BY session_id ORDER BY min(us), session_id",
        )?;
        let mut rows = stmt.query(params![site_id])?;
        while let Some(r) = rows.next()? {
            let (sid, v1, v2): (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
            let gap: Option<i64> = r.get(5)?;
            if v1 != v2 || gap.is_some_and(|g| g >= IDLE_US) {
                tracing::warn!(session = sid, "session breaks the index invariants");
                return Ok(None);
            }
            let v = ix.visitor(&v1);
            let s = ix.sessions.len() as u32;
            let (first, last): (i64, i64) = (r.get(3)?, r.get(4)?);
            ix.sessions.push(Session {
                visitor: v,
                first,
                last,
                prev: ix.visitors[v as usize].last_session,
                touch: i64::MAX,
                cols: [NULL; 16],
                pv: NONE,
                mark: NONE,
                id: sid.as_str().into(),
                same: [0; 16],
            });
            ix.visitors[v as usize].last_session = s;
            ix.session_ids.insert(key(&sid), s);
            ix.by_first.push(s);
            ix.longest = ix.longest.max(last - first);
        }
        let mut stmt = conn.prepare(&format!(
            "SELECT session_id, epoch_us(ts), {} FROM touches WHERE site_id = ? ORDER BY ts, path",
            COLS.join(", ")
        ))?;
        let mut rows = stmt.query(params![site_id])?;
        while let Some(r) = rows.next()? {
            let sid: String = r.get(0)?;
            let Some(&s) = ix.session_ids.get(&key(&sid)) else {
                tracing::warn!(session = sid, "touch without events");
                return Ok(None);
            };
            let mut cols = [NULL; 16];
            for (i, c) in cols.iter_mut().take(COLS.len()).enumerate() {
                *c = ix.strings.id(r.get::<_, Option<String>>(i + 2)?.as_deref());
            }
            ix.combine(&mut cols);
            let sess = &mut ix.sessions[s as usize];
            sess.touch = r.get(1)?;
            sess.cols = cols;
            ix.by_touch.push(s);
            let v = sess.visitor as usize;
            if ix.visitors[v].first_touch == NONE {
                ix.visitors[v].first_touch = s;
            }
        }
        let mut stmt = conn.prepare(
            "SELECT session_id, epoch_us(ts), kind, name, path, channel, referrer_host,
                utm_campaign, country, device, os, browser
            FROM events WHERE site_id = ? ORDER BY ts",
        )?;
        let mut rows = stmt.query(params![site_id])?;
        while let Some(r) = rows.next()? {
            let sid: String = r.get(0)?;
            let s = ix.session_ids[&key(&sid)];
            let ts: i64 = r.get(1)?;
            let kind: String = r.get(2)?;
            let text = |i: usize| r.get::<_, Option<String>>(i);
            let attrs = ix.attrs_id([text(7)?, text(8)?, text(9)?, text(10)?, text(11)?]);
            let path = ix.strings.id(Some(&r.get::<_, String>(4)?));
            let channel = ix.strings.id(Some(&r.get::<_, String>(5)?));
            let referrer = ix.strings.id(text(6)?.as_deref());
            if kind == "pageview" {
                let p = ix.pageviews.len() as u32;
                ix.pageviews.push(Pageview {
                    ts,
                    session: s,
                    path,
                    channel,
                    referrer,
                    prev: ix.sessions[s as usize].pv,
                    attrs,
                    same: 0,
                });
                ix.sessions[s as usize].pv = p;
                ix.pv_by_ts.push(p);
                continue;
            }
            let Some(kind) = mark_kind(&kind) else {
                tracing::warn!(kind, "event kind the index does not know");
                return Ok(None);
            };
            let m = ix.marks.len() as u32;
            if kind == GOAL {
                ix.goal_by_ts.push(m);
            }
            ix.marks.push(Mark {
                ts,
                session: s,
                kind,
                name: ix.strings.id(text(3)?.as_deref()),
                path,
                channel,
                referrer,
                attrs,
                prev: ix.sessions[s as usize].mark,
            });
            ix.sessions[s as usize].mark = m;
        }
        for v in 0..ix.visitors.len() as u32 {
            ix.relink_sessions(v, NONE);
            ix.relink_all_pages(v);
        }
        ix.load_payments(conn, site_id)?;
        ix.shrink();
        Ok(Some(ix))
    }

    fn visitor(&mut self, id: &str) -> u32 {
        let next = self.visitors.len() as u32;
        let v = *self.visitor_ids.entry(key(id)).or_insert(next);
        if v == next {
            self.visitors.push(Visitor {
                id: id.into(),
                last_session: NONE,
                first_touch: NONE,
            });
        }
        v
    }

    /// Replaces the payments and their credited sessions.
    pub fn load_payments(&mut self, conn: &Connection, site_id: &str) -> anyhow::Result<()> {
        use crate::stats::{ATTRIBUTION_JOIN, FIRST_TOUCH_JOIN, PAYMENT_COLUMNS, payment_row};
        let mut stmt = conn.prepare(&format!(
            "SELECT {PAYMENT_COLUMNS}, {NET_USD}, {CUSTOMER}, cv.visitor_id
            FROM payments p {ATTRIBUTION_JOIN} {FIRST_TOUCH_JOIN}
            WHERE p.site_id = ? AND p.status <> 'failed'
            ORDER BY p.ts, p.provider, p.provider_payment_id"
        ))?;
        let mut rows = stmt.query(params![site_id])?;
        let mut customers = Strings::new();
        let mut payments = Vec::new();
        let mut pay_ids = HashMap::new();
        while let Some(r) = rows.next()? {
            let mut row = payment_row(r)?;
            row.visitor = None;
            row.first_touch = None;
            let touch = row.touch.as_ref();
            pay_ids.insert(
                key(&format!("{}:{}", row.provider, row.provider_payment_id)),
                payments.len() as u32,
            );
            payments.push(Pay {
                ts: crate::stats::micros_of(row.ts),
                net: r.get(23)?,
                customer: customers.id(Some(&r.get::<_, String>(24)?)),
                renewal: row.is_renewal,
                visitor: row.visitor_id.as_deref().map(key),
                credited: touch.is_some(),
                session: touch.map(|t| key(&t.session_id)),
                channel: self.strings.id(touch.map(|t| t.channel.as_str())),
                provider: self.strings.id(Some(&row.provider)),
                touch_ts: touch.map(|t| crate::stats::micros_of(t.ts)),
                customer_visitor: r.get::<_, Option<String>>(25)?.map(Into::into),
                row: Box::new(row),
            });
        }
        let mut owned: Keyed<Vec<u32>> = Keyed::default();
        let mut stmt = conn.prepare(&format!(
            "WITH {} SELECT visitor_id, provider || ':' || provider_payment_id FROM owned",
            crate::visitors::OWNED
        ))?;
        let mut rows = stmt.query(duckdb::named_params! { "site": site_id })?;
        while let Some(r) = rows.next()? {
            let (v, id): (String, String) = (r.get(0)?, r.get(1)?);
            if let Some(&i) = pay_ids.get(&key(&id)) {
                owned.entry(key(&v)).or_default().push(i);
            }
        }
        for list in owned.values_mut() {
            list.sort_unstable();
        }
        let mut stmt = conn.prepare(&format!(
            "SELECT p.visitor_id, coalesce(sum({NET_USD}), 0) FROM payments p
            WHERE p.site_id = ? AND p.status <> 'failed' AND p.visitor_id IS NOT NULL GROUP BY 1"
        ))?;
        let mut rows = stmt.query(params![site_id])?;
        let mut spent = HashMap::new();
        while let Some(r) = rows.next()? {
            spent.insert(key(&r.get::<_, String>(0)?), r.get(1)?);
        }
        let mut stmt = conn.prepare(
            "SELECT p.visitor_id, arg_min(p.provider || ':' || p.customer_id, p.ts) FROM payments p
            WHERE p.site_id = ? AND p.customer_id IS NOT NULL AND p.visitor_id IS NOT NULL GROUP BY 1",
        )?;
        let mut rows = stmt.query(params![site_id])?;
        let mut first_pay = HashMap::new();
        while let Some(r) = rows.next()? {
            first_pay.insert(key(&r.get::<_, String>(0)?), r.get::<_, String>(1)?.into());
        }
        self.customers = customers;
        self.payments = payments;
        self.pay_ids = pay_ids;
        self.owned = owned;
        let mut stmt = conn.prepare(
            "SELECT DISTINCT p.plan, p.visitor_id FROM payments p WHERE p.site_id = ? AND p.status <> 'failed'
            AND p.plan IS NOT NULL AND p.visitor_id IS NOT NULL",
        )?;
        let mut rows = stmt.query(params![site_id])?;
        let mut plans: HashMap<Box<str>, Vec<u64>> = HashMap::new();
        while let Some(r) = rows.next()? {
            let (plan, v): (String, String) = (r.get(0)?, r.get(1)?);
            plans.entry(plan.into()).or_default().push(key(&v));
        }
        self.spent = spent;
        self.first_pay = first_pay;
        self.plans = plans;
        self.plan_list = crate::stats::plans(conn, site_id)?;
        self.load_subscriptions(conn, site_id)?;
        self.cohorts = Default::default();
        self.mrr_keys = Default::default();
        self.index_payments();
        self.paid_at.clear();
        for p in &self.payments {
            if let Some(v) = p.visitor {
                self.paid_at.entry(v).or_default().push(p.ts);
            }
        }
        self.memo.get_mut().unwrap().clear();
        self.days.get_mut().unwrap().clear();
        Ok(())
    }

    fn attrs_id(&mut self, values: [Option<String>; 5]) -> u32 {
        let ids = values.map(|v| self.strings.id(v.as_deref()));
        let next = self.attrs.len() as u32;
        let id = *self.attr_ids.entry(ids).or_insert(next);
        if id == next {
            self.attrs.push(ids);
        }
        id
    }

    /// Adds newly stored events; idempotent, so events already read from the snapshot may be applied again.
    pub fn apply(&mut self, events: &[Event]) {
        self.memo.get_mut().unwrap().clear();
        let mut spans = Vec::with_capacity(events.len());
        for e in events {
            let ts = (e.ts.unix_timestamp_nanos() / 1000) as i64;
            let v = self.visitor(&e.visitor_id);
            let next = self.sessions.len() as u32;
            let s = *self.session_ids.entry(key(&e.session_id)).or_insert(next);
            let before = self.sessions.get(s as usize).map(|x| (x.first, x.last));
            let visit = (s != next).then(|| self.visit_of(s)).flatten();
            if s == next {
                self.sessions.push(Session {
                    visitor: v,
                    first: ts,
                    last: ts,
                    prev: self.visitors[v as usize].last_session,
                    touch: i64::MAX,
                    cols: [NULL; 16],
                    pv: NONE,
                    mark: NONE,
                    id: e.session_id.as_str().into(),
                    same: [0; 16],
                });
                self.visitors[v as usize].last_session = s;
                let sessions = &self.sessions;
                insert_sorted(&mut self.by_first, s, |i| sessions[i as usize].first);
            } else {
                let sess = &mut self.sessions[s as usize];
                if sess.visitor != v || sess.first - ts >= IDLE_US || ts - sess.last >= IDLE_US {
                    self.broken = true;
                    return;
                }
                sess.last = sess.last.max(ts);
                if ts < sess.first {
                    sess.first = ts;
                    let sessions = &self.sessions;
                    let at = self.by_first.iter().rposition(|&x| x == s).unwrap();
                    self.by_first.remove(at);
                    insert_sorted(&mut self.by_first, s, |i| sessions[i as usize].first);
                }
                let sess = &self.sessions[s as usize];
                self.longest = self.longest.max(sess.last - sess.first);
            }
            spans.push((
                self.sessions[s as usize].first,
                self.sessions[s as usize].last,
            ));
            self.kept_span(s, before);
            let attrs = self.attrs_id([
                e.utm_campaign.clone(),
                e.country.clone(),
                Some(e.device.clone()),
                Some(e.os.clone()),
                Some(e.browser.clone()),
            ]);
            match e.kind.as_str() {
                "pageview" => {
                    let path = self.strings.id(Some(&e.path));
                    let p = self.pageviews.len() as u32;
                    self.pageviews.push(Pageview {
                        ts,
                        session: s,
                        path,
                        channel: self.strings.id(Some(&e.channel)),
                        referrer: self.strings.id(e.referrer_host.as_deref()),
                        prev: self.sessions[s as usize].pv,
                        attrs,
                        same: 0,
                    });
                    self.sessions[s as usize].pv = p;
                    self.kept_almost(v, ts, p, |ix| {
                        ix.strings
                            .name(path)
                            .is_some_and(|n| n.starts_with("/pricing"))
                    });
                    let latest = self.relink_pages(v, path);
                    self.kept_page(latest);
                    self.page_viewed(v, s);
                    let pageviews = &self.pageviews;
                    insert_sorted(&mut self.pv_by_ts, p, |i| pageviews[i as usize].ts);
                    self.kept_first_view(v, ts);
                    let sess = &self.sessions[s as usize];
                    let earlier = sess.touch == i64::MAX
                        || (ts, &*e.path)
                            < (sess.touch, self.strings.name(sess.cols[PATH]).unwrap_or(""));
                    if earlier {
                        let had = sess.touch != i64::MAX;
                        self.almost_visitor(v, -1);
                        if had {
                            let at = self.by_touch.iter().rposition(|&x| x == s).unwrap();
                            self.by_touch.remove(at);
                        }
                        let values = [
                            Some(e.channel.as_str()),
                            e.referrer_host.as_deref(),
                            e.utm_campaign.as_deref(),
                            e.utm_term.as_deref(),
                            Some(e.path.as_str()),
                            e.country.as_deref(),
                            e.city.as_deref(),
                            Some(e.device.as_str()),
                            Some(e.browser.as_str()),
                            Some(e.os.as_str()),
                            e.language.as_deref(),
                            e.direct.as_deref(),
                        ];
                        let mut cols = [NULL; 16];
                        for (c, v) in cols.iter_mut().zip(values) {
                            *c = self.strings.id(v);
                        }
                        self.combine(&mut cols);
                        let sess = &mut self.sessions[s as usize];
                        sess.touch = ts;
                        sess.cols = cols;
                        let sessions = &self.sessions;
                        insert_sorted(&mut self.by_touch, s, |i| sessions[i as usize].touch);
                        let first = self.visitors[v as usize].first_touch;
                        let before = first == NONE || {
                            let f = &self.sessions[first as usize];
                            (ts, &*e.path)
                                < (f.touch, self.strings.name(f.cols[PATH]).unwrap_or(""))
                        };
                        if before {
                            self.visitors[v as usize].first_touch = s;
                        }
                        let latest = self.relink_sessions(v, s);
                        self.kept_touch(s, latest && !had);
                        self.kept_goal_channel(s);
                        self.almost_visitor(v, 1);
                    }
                }
                kind => {
                    let Some(kind) = mark_kind(kind) else {
                        self.broken = true;
                        return;
                    };
                    let m = self.marks.len() as u32;
                    self.marks.push(Mark {
                        ts,
                        session: s,
                        kind,
                        name: self.strings.id(e.name.as_deref()),
                        path: self.strings.id(Some(&e.path)),
                        channel: self.strings.id(Some(&e.channel)),
                        referrer: self.strings.id(e.referrer_host.as_deref()),
                        attrs,
                        prev: self.sessions[s as usize].mark,
                    });
                    self.sessions[s as usize].mark = m;
                    if kind == EXIT {
                        let name = self.marks[m as usize].name;
                        self.kept_almost(v, ts, NONE, |ix| {
                            ix.strings
                                .name(name)
                                .is_some_and(crate::visitors::checkout_link)
                        });
                    }
                    if kind == GOAL {
                        let marks = &self.marks;
                        insert_sorted(&mut self.goal_by_ts, m, |i| marks[i as usize].ts);
                        self.kept_goal(m);
                    }
                }
            }
            let now = self.visit_of(s);
            self.kept_visit(visit, now);
        }
        self.days_changed(spans);
    }

    /// Rough heap size in bytes.
    pub fn bytes(&self) -> usize {
        self.sessions.capacity() * std::mem::size_of::<Session>()
            + self.pageviews.capacity() * std::mem::size_of::<Pageview>()
            + self.marks.capacity() * std::mem::size_of::<Mark>()
            + self.attrs.capacity() * 40
            + self.visitors.capacity() * std::mem::size_of::<Visitor>()
            + (self.by_first.capacity()
                + self.by_touch.capacity()
                + self.pv_by_ts.capacity()
                + self.goal_by_ts.capacity())
                * 4
            + (self.session_ids.capacity() + self.visitor_ids.capacity()) * 24
            + self.payments.capacity() * (std::mem::size_of::<Pay>() + 400)
            + (self
                .sessions
                .iter()
                .filter(|s| matches!(s.id, Id::Long(_)))
                .count()
                + self
                    .visitors
                    .iter()
                    .filter(|v| matches!(v.id, Id::Long(_)))
                    .count())
                * 48
            + self
                .strings
                .names
                .iter()
                .map(|n| n.len() * 2 + 48)
                .sum::<usize>()
    }

    /// `make()` once per key until the next append.
    pub(super) fn memo<T: Send + Sync + 'static>(
        &self,
        key: String,
        make: impl FnOnce() -> T,
    ) -> Arc<T> {
        {
            // A hit moves to the back, so the least recently used entry is dropped first.
            let mut memo = self.memo.lock().unwrap();
            if let Some(i) = memo.iter().position(|(k, _)| *k == key) {
                let hit = memo.remove(i);
                let v = hit.1.clone().downcast::<T>().ok();
                memo.push(hit);
                if let Some(v) = v {
                    return v;
                }
            }
        }
        let v = Arc::new(make());
        let mut memo = self.memo.lock().unwrap();
        if memo.len() >= 64 {
            memo.remove(0);
        }
        memo.push((key, v.clone()));
        v
    }

    fn shrink(&mut self) {
        self.sessions.shrink_to_fit();
        self.pageviews.shrink_to_fit();
        self.marks.shrink_to_fit();
        self.visitors.shrink_to_fit();
        self.by_first.shrink_to_fit();
        self.by_touch.shrink_to_fit();
        self.pv_by_ts.shrink_to_fit();
        self.goal_by_ts.shrink_to_fit();
        self.session_ids.shrink_to_fit();
        self.visitor_ids.shrink_to_fit();
    }

    /// (time, path) of the first pageview of a session, or of a visitor, as `touches` and `first_touches` keep it.
    pub fn first_view(&self, by_session: bool, id: &str) -> Option<(i64, &str)> {
        let s = if by_session {
            *self.session_ids.get(&key(id))?
        } else {
            let v = *self.visitor_ids.get(&key(id))?;
            self.visitors[v as usize].first_touch
        };
        let sess = self.sessions.get(s as usize)?;
        (sess.touch != i64::MAX)
            .then(|| (sess.touch, self.strings.name(sess.cols[PATH]).unwrap_or("")))
    }

    pub fn first_event(&self) -> Option<i64> {
        self.by_first
            .first()
            .map(|&s| self.sessions[s as usize].first)
    }

    pub fn has_goals(&self) -> bool {
        !self.goal_by_ts.is_empty()
    }
}
