//! Payment rows, journeys, activity, goal lists, visitor lists and timelines read from the index.

use std::collections::{BTreeMap, HashMap, HashSet};

use duckdb::Connection;

use super::*;
use crate::almost::AlmostPaid;
use crate::stats::{
    ACTIVITY_DAYS, Activity, FirstTouch, GoalCount, GoalRow, Journey, JourneySession, PathPay,
    PaymentFilter, PaymentPage, PaymentRow, PaymentSummary, Period, Who, from_micros, micros_of,
    source,
};
use crate::visitors::{self, Ev, Timeline, VisitorFilter, VisitorPage, VisitorRow};

mod visitor_list;

/// Visitors who almost paid in one range, kept across appends.
#[derive(Default)]
pub(super) struct Almost {
    /// Each one's last pageview in the range, or NONE.
    last: FastMap<u32, u32>,
    /// Per first-touch channel, NONE without one: visitors, of them paid.
    channels: FastMap<u32, (i64, i64)>,
    /// Per last page of the visitors who did not pay: visitors.
    pages: FastMap<u32, i64>,
}

impl Zones {
    /// UTC offset in micros of `tz` at `us`.
    fn offset_at(&self, conn: &Connection, tz: &str, us: i64) -> anyhow::Result<i64> {
        let year = time::OffsetDateTime::from_unix_timestamp(us.div_euclid(1_000_000))
            .map(|t| t.year())
            .unwrap_or(1970);
        let segs = self.year(conn, tz, year)?;
        let i = segs.partition_point(|s| s.0 <= us);
        Ok(segs.get(i.saturating_sub(1)).map_or(0, |s| s.1))
    }
}

impl SiteIndex {
    fn name_of(&self, id: u32) -> Option<String> {
        self.strings.name(id).map(str::to_string)
    }

    fn attr(&self, attrs: u32, i: usize) -> Option<String> {
        self.name_of(self.attrs[attrs as usize][i])
    }

    /// Sessions of visitor `v`, newest first.
    pub(super) fn sessions_of(&self, v: u32) -> impl Iterator<Item = u32> + '_ {
        let mut s = self.visitors[v as usize].last_session;
        std::iter::from_fn(move || {
            (s != NONE).then(|| {
                let at = s;
                s = self.sessions[s as usize].prev;
                at
            })
        })
    }

    pub(super) fn pageviews_of(&self, s: u32) -> impl Iterator<Item = &Pageview> + '_ {
        let mut i = self.sessions[s as usize].pv;
        std::iter::from_fn(move || {
            (i != NONE).then(|| {
                let pv = &self.pageviews[i as usize];
                i = pv.prev;
                pv
            })
        })
    }

    pub(super) fn marks_of(&self, s: u32) -> impl Iterator<Item = &Mark> + '_ {
        let mut i = self.sessions[s as usize].mark;
        std::iter::from_fn(move || {
            (i != NONE).then(|| {
                let m = &self.marks[i as usize];
                i = m.prev;
                m
            })
        })
    }

    fn visitor_of(&self, id: Option<&str>) -> Option<u32> {
        id.and_then(|v| self.visitor_ids.get(&key(v)).copied())
    }

    fn session_of(&self, id: Option<&str>) -> Option<u32> {
        id.and_then(|s| self.session_ids.get(&key(s)).copied())
    }

    /// The payment as stored, with its visitor and first touch as of now.
    fn row(&self, p: &Pay) -> PaymentRow {
        let mut row = (*p.row).clone();
        let sv = self
            .pay_session(p)
            .filter(|&s| self.sessions[s as usize].touch != i64::MAX)
            .map(|s| self.sessions[s as usize].visitor);
        row.visitor = row
            .visitor_id
            .clone()
            .or_else(|| sv.map(|v| self.visitors[v as usize].id.to_string()))
            .or_else(|| p.customer_visitor.as_deref().map(str::to_string));
        let payer = if row.visitor_id.is_some() {
            self.pay_visitor(p)
        } else {
            sv
        };
        row.first_touch = payer
            .map(|v| self.visitors[v as usize].first_touch)
            .filter(|&s| s != NONE && self.sessions[s as usize].touch <= p.ts)
            .map(|s| {
                let sess = &self.sessions[s as usize];
                let channel = self.path_name(sess.cols[CHANNEL]);
                let referrer_host = self.name_of(sess.cols[REFERRER]);
                FirstTouch {
                    ts: from_micros(sess.touch),
                    source: source(referrer_host.as_deref(), &channel),
                    channel,
                    referrer_host,
                }
            });
        row
    }

    pub fn first_match(&self) -> Option<PaymentRow> {
        self.payments
            .iter()
            .find(|p| p.credited)
            .map(|p| self.row(p))
    }

    pub fn payment_list(
        &self,
        lo: i64,
        hi: i64,
        scope: &Scope,
        filter: PaymentFilter,
        limit: u32,
        offset: u32,
    ) -> PaymentPage {
        let keep = |p: &Pay| match filter {
            PaymentFilter::All => true,
            PaymentFilter::Attributed => p.credited,
            PaymentFilter::Unattributed => !p.credited,
            PaymentFilter::Refunded => p.row.refunded > 0,
        };
        let list: Vec<&Pay> = self.pays(lo, hi, scope).filter(|p| keep(p)).collect();
        let (skip, want) = (offset as usize, offset as usize + limit as usize);
        let mut rows = Vec::new();
        let mut end = list.len();
        // Stored by time, provider and ID; shown newest first, ties by provider and ID.
        while end > 0 && rows.len() < want {
            let mut start = end - 1;
            while start > 0 && list[start - 1].ts == list[end - 1].ts {
                start -= 1;
            }
            rows.extend_from_slice(&list[start..end]);
            end = start;
        }
        PaymentPage {
            total: list.len() as u64,
            rows: rows
                .into_iter()
                .take(want)
                .skip(skip)
                .map(|p| self.row(p))
                .collect(),
        }
    }

    pub fn path_to_purchase(&self, lo: i64, hi: i64) -> Vec<PathPay> {
        let all = Scope(None, String::new());
        let mut out = Vec::new();
        for p in self.pays(lo, hi, &all).filter(|p| !p.renewal) {
            let Some(v) = self.pay_visitor(p).or_else(|| {
                self.pay_session(p)
                    .map(|s| self.sessions[s as usize].visitor)
            }) else {
                continue;
            };
            let first = self.visitors[v as usize].first_touch;
            if first == NONE || self.sessions[first as usize].touch > p.ts {
                continue;
            }
            let (mut visits, mut pages) = (0, 0);
            for s in self.sessions_of(v) {
                let sess = &self.sessions[s as usize];
                if sess.touch > p.ts {
                    continue;
                }
                visits += 1;
                pages += self.pageviews_of(s).filter(|pv| pv.ts <= p.ts).count() as u64;
            }
            let sess = &self.sessions[first as usize];
            out.push(PathPay {
                days: (p.ts - sess.touch) as f64 / DAY_US as f64,
                visits,
                pages,
                first_channel: self.path_name(sess.cols[CHANNEL]),
                credited_channel: self.name_of(p.channel),
            });
        }
        out
    }

    pub fn payment_summary(&self, lo: i64, hi: i64) -> PaymentSummary {
        let all = Scope(None, String::new());
        let mut s = PaymentSummary::default();
        let mut customers = HashSet::new();
        for p in self.pays(lo, hi, &all) {
            s.payments += 1;
            if p.credited {
                s.attributed += 1;
            } else {
                s.unattributed += 1;
            }
            if p.row.refunded > 0 {
                s.refunded += 1;
            }
            customers.insert(p.customer);
            s.net_usd += p.net.unwrap_or(0.0);
            if let (Some(usd), Some(net)) = (p.row.amount_usd, p.net) {
                s.refunded_usd += usd - net;
            }
        }
        s.customers = customers.len() as u64;
        s
    }

    /// The last pageview, by time then path, at or before `ts` of visitor `v` or session `s`.
    fn last_seen(&self, v: Option<u32>, s: Option<u32>, ts: i64) -> Option<&Pageview> {
        let mut best: Option<&Pageview> = None;
        let own = s.filter(|&s| Some(self.sessions[s as usize].visitor) != v);
        for s in v.into_iter().flat_map(|v| self.sessions_of(v)).chain(own) {
            if self.sessions[s as usize].first > ts {
                continue;
            }
            for pv in self.pageviews_of(s) {
                let later = |b: &Pageview| {
                    (pv.ts, self.strings.name(pv.path)) > (b.ts, self.strings.name(b.path))
                };
                if pv.ts <= ts && best.is_none_or(later) {
                    best = Some(pv);
                }
            }
        }
        best
    }

    /// None when the payment is not indexed, such as a failed one.
    pub fn journey(&self, provider: &str, id: &str, window_days: i64) -> Option<Journey> {
        let &i = self.pay_ids.get(&key(&format!("{provider}:{id}")))?;
        let p = &self.payments[i as usize];
        let payment = self.row(p);
        let credited = self.pay_session(p);
        let visitor = self.pay_visitor(p);
        let from = p.ts - window_days * DAY_US;
        let mut picked: Vec<u32> = visitor
            .into_iter()
            .flat_map(|v| self.sessions_of(v))
            .filter(|&s| {
                let t = self.sessions[s as usize].touch;
                t != i64::MAX && (t <= p.ts && t >= from || Some(s) == credited)
            })
            .collect();
        if let Some(c) = credited
            && !picked.contains(&c)
            && self.sessions[c as usize].touch != i64::MAX
        {
            picked.push(c);
        }
        picked.sort_by(|&a, &b| {
            let (a, b) = (&self.sessions[a as usize], &self.sessions[b as usize]);
            (a.touch, &a.id).cmp(&(b.touch, &b.id))
        });
        let sessions = picked
            .into_iter()
            .map(|s| {
                let sess = &self.sessions[s as usize];
                let mut paths: Vec<(i64, &str)> = self
                    .pageviews_of(s)
                    .map(|pv| (pv.ts, self.strings.name(pv.path).unwrap_or("")))
                    .collect();
                paths.sort_unstable();
                let mut goals: Vec<(i64, &str)> = self
                    .marks_of(s)
                    .filter(|m| m.kind == GOAL)
                    .map(|m| (m.ts, self.strings.name(m.name).unwrap_or("")))
                    .collect();
                goals.sort_unstable();
                let channel = self.path_name(sess.cols[CHANNEL]);
                let referrer_host = self.name_of(sess.cols[REFERRER]);
                JourneySession {
                    session_id: sess.id.to_string(),
                    ts: from_micros(sess.touch),
                    source: source(referrer_host.as_deref(), &channel),
                    channel,
                    referrer_host,
                    campaign: self.name_of(sess.cols[2]),
                    paths: paths.into_iter().map(|p| p.1.to_string()).collect(),
                    goals: goals.into_iter().map(|g| g.1.to_string()).collect(),
                    credited: Some(s) == credited,
                }
            })
            .collect();
        let seen = self.last_seen(visitor, credited, p.ts);
        Some(Journey {
            payment,
            sessions,
            country: seen.and_then(|pv| self.attr(pv.attrs, COUNTRY)),
            browser: seen.and_then(|pv| self.attr(pv.attrs, BROWSER)),
            device: seen.and_then(|pv| self.attr(pv.attrs, DEVICE)),
            last_page: seen.map(|pv| self.path_name(pv.path)),
        })
    }

    pub fn activity(
        &self,
        local_day: &mut dyn FnMut(i64) -> anyhow::Result<i64>,
        who: &[Who],
    ) -> anyhow::Result<Vec<Activity>> {
        let mut out = Vec::with_capacity(who.len());
        for w in who {
            let v = self.visitor_of(w.visitor_id.as_deref());
            let s = self.session_of(w.session_id.as_deref());
            let moment = micros_of(w.ts);
            let mut a = Activity {
                days: vec![0; ACTIVITY_DAYS],
                ..Default::default()
            };
            if let Some(pv) = self.last_seen(v, s, moment) {
                a.country = self.attr(pv.attrs, COUNTRY);
                a.device = self.attr(pv.attrs, DEVICE);
                a.os = self.attr(pv.attrs, OS);
                a.browser = self.attr(pv.attrs, BROWSER);
                a.last_page = Some(self.path_name(pv.path));
            }
            let today = local_day(moment)?;
            let since = moment - 15 * DAY_US;
            let own = s.filter(|&s| Some(self.sessions[s as usize].visitor) != v);
            let mut counted: HashSet<(u32, i64)> = HashSet::new();
            for s in v.into_iter().flat_map(|v| self.sessions_of(v)).chain(own) {
                let sess = &self.sessions[s as usize];
                if sess.first > moment || sess.last <= since {
                    continue;
                }
                for pv in self.pageviews_of(s) {
                    if pv.ts > moment || pv.ts <= since {
                        continue;
                    }
                    let ago = today - local_day(pv.ts)?;
                    if (0..ACTIVITY_DAYS as i64).contains(&ago) && counted.insert((s, ago)) {
                        a.days[ACTIVITY_DAYS - 1 - ago as usize] += 1;
                    }
                }
            }
            out.push(a);
        }
        Ok(out)
    }

    pub(super) fn goals_in(&self, lo: i64, hi: i64) -> impl Iterator<Item = &Mark> + '_ {
        let from = self
            .goal_by_ts
            .partition_point(|&g| self.marks[g as usize].ts < lo);
        let to = self
            .goal_by_ts
            .partition_point(|&g| self.marks[g as usize].ts < hi);
        self.goal_by_ts[from..to]
            .iter()
            .map(|&g| &self.marks[g as usize])
    }

    pub fn goal_counts(&self, lo: i64, hi: i64) -> Vec<GoalCount> {
        let mut counts: HashMap<u32, u64> = HashMap::new();
        for g in self.goals_in(lo, hi) {
            *counts.entry(g.name).or_default() += 1;
        }
        let mut out: Vec<GoalCount> = counts
            .into_iter()
            .map(|(name, completions)| GoalCount {
                name: self.path_name(name),
                completions,
            })
            .collect();
        out.sort_by(|a, b| {
            b.completions
                .cmp(&a.completions)
                .then_with(|| a.name.cmp(&b.name))
        });
        out
    }

    pub fn goal_list(
        &self,
        lo: i64,
        hi: i64,
        goal: &str,
        limit: u32,
        offset: u32,
    ) -> (u64, Vec<GoalRow>) {
        let Some(name) = self.strings.get(goal) else {
            return (0, Vec::new());
        };
        let mut done: Vec<&Mark> = self.goals_in(lo, hi).filter(|g| g.name == name).collect();
        done.sort_by(|a, b| {
            b.ts.cmp(&a.ts).then_with(|| {
                self.sessions[a.session as usize]
                    .id
                    .cmp(&self.sessions[b.session as usize].id)
            })
        });
        let rows = done
            .iter()
            .skip(offset as usize)
            .take(limit as usize)
            .map(|g| {
                let sess = &self.sessions[g.session as usize];
                let (channel, referrer) = if sess.touch != i64::MAX {
                    (sess.cols[CHANNEL], sess.cols[REFERRER])
                } else {
                    (g.channel, g.referrer)
                };
                let visitor = &self.visitors[sess.visitor as usize];
                let channel = self.path_name(channel);
                let referrer_host = self.name_of(referrer);
                let vk = visitor.id.key();
                GoalRow {
                    visitor_id: visitor.id.to_string(),
                    session_id: sess.id.to_string(),
                    ts: from_micros(g.ts),
                    source: source(referrer_host.as_deref(), &channel),
                    channel,
                    referrer_host,
                    first_ts: (visitor.first_touch != NONE)
                        .then(|| from_micros(self.sessions[visitor.first_touch as usize].touch)),
                    spent_usd: self.spent.get(&vk).copied().unwrap_or(0.0),
                    customer: self.first_pay.get(&vk).map(|c| c.to_string()),
                }
            })
            .collect();
        (done.len() as u64, rows)
    }

    /// Latest event of session `s` before `hi`.
    fn last_before(&self, s: u32, hi: i64) -> Option<i64> {
        let sess = &self.sessions[s as usize];
        if sess.last < hi {
            return Some(sess.last);
        }
        let pvs = self.pageviews_of(s).map(|pv| pv.ts);
        pvs.chain(self.marks_of(s).map(|m| m.ts))
            .filter(|&t| t < hi)
            .max()
    }
}

/// Reads with SQL's arguments; None leaves the question to SQL.
pub mod read {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    pub fn payment_list(
        ix: &SiteIndex,
        z: &Zones,
        conn: &Connection,
        period: &Period,
        filter: PaymentFilter,
        limit: u32,
        offset: u32,
        f: &Filter,
    ) -> anyhow::Result<Option<PaymentPage>> {
        let (lo, hi) = z.bounds(conn, period)?;
        let scope = ix.scope(f);
        Ok(Some(ix.payment_list(lo, hi, &scope, filter, limit, offset)))
    }

    pub fn path_to_purchase(
        ix: &SiteIndex,
        z: &Zones,
        conn: &Connection,
        period: &Period,
    ) -> anyhow::Result<Option<Vec<PathPay>>> {
        let (lo, hi) = z.bounds(conn, period)?;
        Ok(Some(ix.path_to_purchase(lo, hi)))
    }

    pub fn almost_paid(
        ix: &SiteIndex,
        z: &Zones,
        conn: &Connection,
        period: &Period,
    ) -> anyhow::Result<Option<AlmostPaid>> {
        let (lo, hi) = z.bounds(conn, period)?;
        Ok(Some(ix.almost_paid(lo, hi)))
    }

    pub fn payment_summary(
        ix: &SiteIndex,
        z: &Zones,
        conn: &Connection,
        period: &Period,
    ) -> anyhow::Result<Option<PaymentSummary>> {
        let (lo, hi) = z.bounds(conn, period)?;
        Ok(Some(ix.payment_summary(lo, hi)))
    }

    pub fn activity(
        ix: &SiteIndex,
        z: &Zones,
        conn: &Connection,
        tz: &str,
        who: &[Who],
    ) -> anyhow::Result<Option<Vec<Activity>>> {
        let mut day = |us: i64| -> anyhow::Result<i64> {
            Ok((us + z.offset_at(conn, tz, us)?).div_euclid(DAY_US))
        };
        Ok(Some(ix.activity(&mut day, who)?))
    }

    pub fn goal_counts(
        ix: &SiteIndex,
        z: &Zones,
        conn: &Connection,
        period: &Period,
    ) -> anyhow::Result<Option<Vec<GoalCount>>> {
        let (lo, hi) = z.bounds(conn, period)?;
        Ok(Some(ix.goal_counts(lo, hi)))
    }

    pub fn goal_list(
        ix: &SiteIndex,
        z: &Zones,
        conn: &Connection,
        period: &Period,
        goal: &str,
        limit: u32,
        offset: u32,
    ) -> anyhow::Result<Option<(u64, Vec<GoalRow>)>> {
        let (lo, hi) = z.bounds(conn, period)?;
        Ok(Some(ix.goal_list(lo, hi, goal, limit, offset)))
    }

    pub fn visitor_list(
        ix: &SiteIndex,
        z: &Zones,
        conn: &Connection,
        period: &Period,
        filter: &VisitorFilter,
        limit: u32,
        offset: u32,
    ) -> anyhow::Result<Option<VisitorPage>> {
        let (lo, hi) = z.bounds(conn, period)?;
        Ok(Some(ix.visitor_list(lo, hi, filter, limit, offset)))
    }
}

#[cfg(test)]
mod tests;
