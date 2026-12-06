//! The goal table and funnels read from the index.

use duckdb::Connection;

use super::ranges::{make_room, span};
use super::*;
use crate::stats::{GoalStat, Period, Step, StepCount};

/// Ranges whose first pageview times or goals are kept across appends, each holding one entry per visitor or goal.
const FIRSTS_KEPT: usize = 4;

/// One goal's completions in a range: each visitor's times in order, and visitors per channel.
#[derive(Default)]
pub(super) struct GoalRows {
    completions: u64,
    times: FastMap<u32, Vec<i64>>,
    channels: FastMap<u32, FastSet<u32>>,
}

/// A funnel of goal and paid steps over every session: per step after the first, each visitor reaching it,
/// with the time and the microseconds since the step before.
pub(super) struct KeptFunnel {
    steps: Vec<Step>,
    reach: Vec<FastMap<u32, (i64, i64)>>,
    counts: Option<Vec<StepCount>>,
}

/// Visitors who reached a step and the median of their times since the step before, from those times.
fn step_count(mut gaps: Vec<i64>) -> StepCount {
    gaps.sort_unstable();
    let n = gaps.len();
    let median = (n > 0).then(|| {
        let mid = if n % 2 == 1 {
            gaps[n / 2] as f64
        } else {
            (gaps[n / 2 - 1] as f64 + gaps[n / 2] as f64) / 2.0
        };
        mid / 1e6
    });
    StepCount {
        visitors: n as u64,
        median_secs: median,
    }
}

/// Adds goal `g` to `rows`, crediting its session's channel once the session has a pageview.
fn add_goal(sessions: &[Session], rows: &mut FastMap<u32, GoalRows>, g: &Mark) {
    let sess = &sessions[g.session as usize];
    let channel = if sess.touch != i64::MAX {
        sess.cols[CHANNEL]
    } else {
        g.channel
    };
    let r = rows.entry(g.name).or_default();
    r.completions += 1;
    let times = r.times.entry(sess.visitor).or_default();
    times.insert(times.partition_point(|&t| t <= g.ts), g.ts);
    r.channels.entry(channel).or_default().insert(sess.visitor);
}

impl SiteIndex {
    /// Named goals in [lo, hi) of sessions in scope, by name.
    fn goal_rows(&self, lo: i64, hi: i64, scope: &Scope) -> FastMap<u32, GoalRows> {
        let mut rows = FastMap::default();
        for g in self.goals_in(lo, hi) {
            if g.name != NULL && scope.has(g.session) {
                add_goal(&self.sessions, &mut rows, g);
            }
        }
        rows
    }

    /// Makes sure `kept` holds every goal in [lo, hi).
    fn keep_goals(&self, kept: &mut super::ranges::Kept, lo: i64, hi: i64) {
        if !kept.goals.contains_key(&(lo, hi)) {
            if let Some(k) = make_room(&mut kept.goals, FIRSTS_KEPT, span) {
                kept.funnels.remove(&k);
            }
            let all = Scope(None, String::new());
            kept.goals.insert((lo, hi), self.goal_rows(lo, hi, &all));
        }
    }

    /// Adds new goal `m` to kept goals.
    pub(super) fn kept_goal(&mut self, m: u32) {
        let g = self.marks[m as usize];
        if g.name == NULL {
            return;
        }
        for (&(lo, hi), rows) in self.kept.get_mut().unwrap().goals.iter_mut() {
            if g.ts >= lo && g.ts < hi {
                add_goal(&self.sessions, rows, &g);
            }
        }
        self.kept_progress(self.sessions[g.session as usize].visitor);
    }

    /// Updates visitor `v`'s progress through kept funnels.
    fn kept_progress(&mut self, v: u32) {
        let kept = self.kept.get_mut().unwrap();
        if kept.funnels.is_empty() {
            return;
        }
        let mut funnels = std::mem::take(&mut kept.funnels);
        let kept = self.kept.lock().unwrap();
        for ((lo, hi), list) in funnels.iter_mut() {
            let (Some(firsts), Some(goals)) =
                (kept.firsts.get(&(*lo, *hi)), kept.goals.get(&(*lo, *hi)))
            else {
                list.clear();
                continue;
            };
            for f in list.iter_mut() {
                if self.progress(goals, *hi, f, v, firsts.get(&v).copied()) {
                    f.counts = None;
                }
            }
        }
        drop(kept);
        self.kept.get_mut().unwrap().funnels = funnels;
    }

    /// Visitor `v`'s progress through `f`'s steps after its first pageview at `first`, before `hi`; true when it changed.
    fn progress(
        &self,
        goals: &FastMap<u32, GoalRows>,
        hi: i64,
        f: &mut KeptFunnel,
        v: u32,
        first: Option<i64>,
    ) -> bool {
        let mut changed = false;
        let mut from = first;
        for (step, reach) in f.steps.iter().skip(1).zip(&mut f.reach) {
            let at = from.and_then(|from| match step {
                Step::Goal(name) => {
                    let times = self
                        .strings
                        .get(name)
                        .and_then(|n| goals.get(&n))?
                        .times
                        .get(&v)?;
                    times
                        .get(times.partition_point(|&t| t < from))
                        .copied()
                        .filter(|&t| t < hi)
                }
                Step::Paid => self
                    .paid_at
                    .get(&self.visitors[v as usize].id.key())
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|&t| t >= from && t < hi)
                    .min(),
                Step::Visit | Step::Page(_) => None,
            });
            let was = match (from, at) {
                (Some(from), Some(t)) => reach.insert(v, (t, t - from)),
                _ => reach.remove(&v),
            };
            changed |= was != from.zip(at).map(|(from, t)| (t, t - from));
            from = at;
        }
        changed
    }

    /// Drops kept goals when session `s`, whose channel may have changed, has a goal.
    pub(super) fn kept_goal_channel(&mut self, s: u32) {
        let mut m = self.sessions[s as usize].mark;
        while m != NONE {
            if self.marks[m as usize].kind == GOAL {
                let kept = self.kept.get_mut().unwrap();
                kept.goals.clear();
                kept.funnels.clear();
                return;
            }
            m = self.marks[m as usize].prev;
        }
    }

    pub fn goal_table(&self, lo: i64, hi: i64, scope: &Scope, pages: &[String]) -> Vec<GoalStat> {
        // Path ID -> index in `pages`; earlier pages win.
        let mut page_of: FastMap<u32, u32> = FastMap::default();
        for (i, p) in pages.iter().enumerate() {
            for id in self.strings.matching(p) {
                page_of.entry(id).or_insert(i as u32);
            }
        }
        let stat = |key: String, completions: u64, visitors: usize, channels: Vec<(u32, usize)>| {
            let mut channels: Vec<(String, u64)> = channels
                .into_iter()
                .map(|(c, v)| (self.path_name(c), v as u64))
                .collect();
            channels.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            GoalStat {
                key,
                completions,
                visitors: visitors as u64,
                channels,
            }
        };
        let goals = |rows: &FastMap<u32, GoalRows>| -> Vec<GoalStat> {
            rows.iter()
                .map(|(&name, r)| {
                    stat(
                        format!("goal:{}", self.path_name(name)),
                        r.completions,
                        r.times.len(),
                        r.channels.iter().map(|(&c, v)| (c, v.len())).collect(),
                    )
                })
                .collect()
        };
        let mut out = if scope.all() {
            let mut kept = self.kept.lock().unwrap();
            self.keep_goals(&mut kept, lo, hi);
            goals(&kept.goals[&(lo, hi)])
        } else {
            goals(&self.goal_rows(lo, hi, scope))
        };
        // Index in `pages` -> (completions, visitors, visitors by channel)
        type Done = (u64, FastSet<u32>, FastMap<u32, FastSet<u32>>);
        let mut done: FastMap<u32, Done> = FastMap::default();
        if !page_of.is_empty() {
            let from = self
                .pv_by_ts
                .partition_point(|&p| self.pageviews[p as usize].ts < lo);
            let to = self
                .pv_by_ts
                .partition_point(|&p| self.pageviews[p as usize].ts < hi);
            for &p in &self.pv_by_ts[from..to] {
                let pv = &self.pageviews[p as usize];
                if let Some(&i) = page_of.get(&pv.path)
                    && scope.has(pv.session)
                {
                    let sess = &self.sessions[pv.session as usize];
                    let channel = if sess.touch != i64::MAX {
                        sess.cols[CHANNEL]
                    } else {
                        pv.channel
                    };
                    let e = done.entry(i).or_default();
                    e.0 += 1;
                    e.1.insert(sess.visitor);
                    e.2.entry(channel).or_default().insert(sess.visitor);
                }
            }
        }
        out.extend(
            done.into_iter()
                .map(|(i, (completions, visitors, channels))| {
                    stat(
                        format!("page:{}", pages[i as usize]),
                        completions,
                        visitors.len(),
                        channels.into_iter().map(|(c, v)| (c, v.len())).collect(),
                    )
                }),
        );
        out.sort_by(|a, b| b.visitors.cmp(&a.visitors).then_with(|| a.key.cmp(&b.key)));
        out
    }

    pub fn funnel(&self, lo: i64, hi: i64, scope: &Scope, steps: &[Step]) -> Vec<StepCount> {
        let mut kept = self.kept.lock().unwrap();
        self.keep_goals(&mut kept, lo, hi);
        if scope.all() {
            if !kept.firsts.contains_key(&(lo, hi)) {
                if let Some(k) = make_room(&mut kept.firsts, FIRSTS_KEPT, span) {
                    kept.funnels.remove(&k);
                }
                kept.firsts
                    .insert((lo, hi), self.first_views(lo, hi, scope));
            }
            if steps.len() > 1
                && steps[1..]
                    .iter()
                    .all(|s| matches!(s, Step::Goal(_) | Step::Paid))
            {
                return self.kept_funnel(&mut kept, lo, hi, steps);
            }
            let goals = &kept.goals[&(lo, hi)];
            return self.funnel_from(&kept.firsts[&(lo, hi)], goals, lo, hi, steps);
        }
        let first = self.first_views(lo, hi, scope);
        self.funnel_from(&first, &kept.goals[&(lo, hi)], lo, hi, steps)
    }

    /// A funnel of goal and paid steps over every session, kept until its firsts, goals or the payments change.
    fn kept_funnel(
        &self,
        kept: &mut super::ranges::Kept,
        lo: i64,
        hi: i64,
        steps: &[Step],
    ) -> Vec<StepCount> {
        let first = &kept.firsts[&(lo, hi)];
        let list = kept.funnels.entry((lo, hi)).or_default();
        let at = match list.iter().position(|f| f.steps == steps) {
            Some(at) => at,
            None => {
                if list.len() >= FIRSTS_KEPT {
                    list.clear();
                }
                let mut f = KeptFunnel {
                    steps: steps.to_vec(),
                    reach: vec![FastMap::default(); steps.len() - 1],
                    counts: None,
                };
                for (&v, &t) in first {
                    self.progress(&kept.goals[&(lo, hi)], hi, &mut f, v, Some(t));
                }
                list.push(f);
                list.len() - 1
            }
        };
        let f = &mut list[at];
        let reach = &f.reach;
        let mut counts = f
            .counts
            .get_or_insert_with(|| {
                std::iter::once(StepCount {
                    visitors: 0,
                    median_secs: None,
                })
                .chain(
                    reach
                        .iter()
                        .map(|r| step_count(r.values().map(|&(_, gap)| gap).collect())),
                )
                .collect()
            })
            .clone();
        // New visitors only move the first step.
        counts[0].visitors = first.len() as u64;
        counts
    }

    /// Each visitor's first pageview time in [lo, hi).
    fn first_views(&self, lo: i64, hi: i64, scope: &Scope) -> FastMap<u32, i64> {
        let mut at: FastMap<u32, i64> = FastMap::default();
        let from = self
            .pv_by_ts
            .partition_point(|&p| self.pageviews[p as usize].ts < lo);
        let to = self
            .pv_by_ts
            .partition_point(|&p| self.pageviews[p as usize].ts < hi);
        for &p in &self.pv_by_ts[from..to] {
            let pv = &self.pageviews[p as usize];
            if scope.has(pv.session) {
                at.entry(self.sessions[pv.session as usize].visitor)
                    .or_insert(pv.ts);
            }
        }
        at
    }

    /// Adds a pageview of visitor `v` at `ts` to kept first pageview times.
    pub(super) fn kept_first_view(&mut self, v: u32, ts: i64) {
        let mut moved = false;
        for (&(lo, hi), at) in self.kept.get_mut().unwrap().firsts.iter_mut() {
            if ts >= lo && ts < hi {
                let e = at.entry(v).or_insert(i64::MAX);
                moved |= ts < *e;
                *e = (*e).min(ts);
            }
        }
        if moved {
            self.kept_progress(v);
        }
    }

    fn funnel_from(
        &self,
        first: &FastMap<u32, i64>,
        goals: &FastMap<u32, GoalRows>,
        lo: i64,
        hi: i64,
        steps: &[Step],
    ) -> Vec<StepCount> {
        let from = self
            .pv_by_ts
            .partition_point(|&p| self.pageviews[p as usize].ts < lo);
        let to = self
            .pv_by_ts
            .partition_point(|&p| self.pageviews[p as usize].ts < hi);
        let mut out = vec![StepCount {
            visitors: first.len() as u64,
            median_secs: None,
        }];
        let mut before: Option<FastMap<u32, i64>> = None;
        for step in steps.iter().skip(1) {
            let at = before.as_ref().unwrap_or(first);
            // Earliest time in [time of the step before, hi) each visitor reached this step.
            let mut next: FastMap<u32, i64> = FastMap::default();
            let mut see = |v: u32, t: i64| {
                if t < hi && at.get(&v).is_some_and(|&from| t >= from) {
                    let e = next.entry(v).or_insert(t);
                    *e = (*e).min(t);
                }
            };
            match step {
                Step::Paid => {
                    for &v in at.keys() {
                        let paid = self.paid_at.get(&self.visitors[v as usize].id.key());
                        for &t in paid.into_iter().flatten() {
                            see(v, t);
                        }
                    }
                }
                Step::Goal(name) => {
                    let rows = self.strings.get(name).and_then(|n| goals.get(&n));
                    for (&v, times) in rows.into_iter().flat_map(|r| &r.times) {
                        if let Some(&from) = at.get(&v)
                            && let Some(&t) = times.get(times.partition_point(|&t| t < from))
                        {
                            see(v, t);
                        }
                    }
                }
                Step::Visit | Step::Page(_) => {
                    let paths = match step {
                        Step::Page(p) => Some(self.strings.matching(p)),
                        _ => None,
                    };
                    for &p in &self.pv_by_ts[from..to] {
                        let pv = &self.pageviews[p as usize];
                        if paths.as_ref().is_none_or(|ps| ps.contains(&pv.path)) {
                            see(self.sessions[pv.session as usize].visitor, pv.ts);
                        }
                    }
                }
            }
            out.push(step_count(next.iter().map(|(v, &r)| r - at[v]).collect()));
            before = Some(next);
        }
        out
    }
}

pub mod read {
    use super::*;

    pub fn goal_table(
        ix: &SiteIndex,
        z: &Zones,
        conn: &Connection,
        period: &Period,
        pages: &[String],
        f: &Filter,
    ) -> anyhow::Result<Option<Vec<GoalStat>>> {
        let (lo, hi) = z.bounds(conn, period)?;
        Ok(Some(ix.goal_table(lo, hi, &ix.scope(f), pages)))
    }

    pub fn funnel(
        ix: &SiteIndex,
        z: &Zones,
        conn: &Connection,
        period: &Period,
        steps: &[Step],
        f: &Filter,
    ) -> anyhow::Result<Option<Vec<StepCount>>> {
        let (lo, hi) = z.bounds(conn, period)?;
        Ok(Some(ix.funnel(lo, hi, &ix.scope(f), steps)))
    }
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use super::*;
    use crate::index::tests::{SITE, check, filters, full_matrix, seeded};
    use crate::stats;

    #[test]
    fn goals_and_funnels_match_sql() {
        let (_dir, store, today) = seeded();
        let ix = store.index_for_test(SITE);
        let ix = ix.read().unwrap();
        let conn = store.conn_for_test();
        let z = Zones::default();
        let mut checked = 0;
        for tz in ["UTC", "America/New_York"]
            .into_iter()
            .filter(|tz| full_matrix() || *tz != "UTC")
        {
            for (from, to) in [
                (today, today),
                (today - Duration::days(6), today),
                (today - Duration::days(29), today),
                (today - Duration::days(400), today),
                (today - Duration::days(45), today - Duration::days(40)),
            ] {
                if !full_matrix() && (to - from).whole_days() > 100 {
                    continue;
                }
                let p = Period {
                    from,
                    to,
                    tz: tz.into(),
                };
                let at = format!("{tz} {from}..{to}");
                let names: Vec<String> = stats::goal_counts(&conn, SITE, &p)
                    .unwrap()
                    .into_iter()
                    .map(|g| g.name)
                    .collect();
                let pages = [
                    "/pricing*".to_string(),
                    "/pricing".to_string(),
                    "/".to_string(),
                    "/nope".to_string(),
                ];
                let mut funnels = vec![
                    vec![Step::Visit, Step::Paid],
                    vec![Step::Visit, Step::Visit],
                ];
                for g in names.iter().take(3) {
                    funnels.push(vec![
                        Step::Visit,
                        Step::Page("/pricing".into()),
                        Step::Goal(g.clone()),
                        Step::Paid,
                    ]);
                    funnels.push(vec![
                        Step::Visit,
                        Step::Goal(g.clone()),
                        Step::Page("/".into()),
                    ]);
                    funnels.push(vec![Step::Visit, Step::Page("/p*".into()), Step::Paid]);
                    funnels.push(vec![Step::Visit, Step::Goal(g.clone()), Step::Paid]);
                }
                funnels.push(vec![
                    Step::Visit,
                    Step::Goal("no such goal".into()),
                    Step::Paid,
                ]);
                for f in filters() {
                    for pages in [&pages[..1], &pages[..], &[]] {
                        let sql = stats::goal_table(&conn, SITE, &p, pages, &f).unwrap();
                        checked += sql.len();
                        check(
                            &format!("goal_table {at} {f:?} {pages:?}"),
                            read::goal_table(&ix, &z, &conn, &p, pages, &f).unwrap(),
                            sql,
                        );
                    }
                    for steps in &funnels {
                        check(
                            &format!("funnel {at} {f:?} {steps:?}"),
                            read::funnel(&ix, &z, &conn, &p, steps, &f).unwrap(),
                            stats::funnel(&conn, SITE, &p, steps, &f).unwrap(),
                        );
                    }
                }
            }
        }
        assert!(checked > 50, "{checked}");
    }
}
