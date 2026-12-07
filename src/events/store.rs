//! The EventStore implementation over DuckDB.

use super::*;

impl EventStore for DuckStore {
    fn insert_events(&self, events: &[Event]) -> anyhow::Result<()> {
        let mut q = self.queue.lock().unwrap();
        q.events.extend_from_slice(events);
        let mine = q.next;
        loop {
            if q.done >= mine {
                return match q.failed.get(&mine) {
                    Some(err) => Err(anyhow::anyhow!("{err}")),
                    None => Ok(()),
                };
            }
            if !q.writing {
                let batch = std::mem::take(&mut q.events);
                q.writing = true;
                q.next += 1;
                drop(q);
                let result = self.write_events(&batch);
                if matches!(result, Ok(true)) {
                    self.flush_later();
                }
                let result = result.map(|_| ());
                q = self.queue.lock().unwrap();
                q.writing = false;
                q.done = mine;
                if let Err(err) = &result {
                    q.failed.insert(mine, format!("{err:#}"));
                    q.failed.retain(|b, _| *b + 1000 > mine);
                }
                self.written.notify_all();
                return result;
            }
            q = self.written.wait(q).unwrap();
        }
    }

    fn replace_subscriptions(
        &self,
        site_id: &str,
        provider: &str,
        subscriptions: &[Subscription],
    ) -> anyhow::Result<()> {
        self.write_subscriptions(site_id, provider, subscriptions)
    }

    fn mrr(
        &self,
        site_id: &str,
        period: &Period,
        now: OffsetDateTime,
    ) -> anyhow::Result<Option<Mrr>> {
        if let Some(m) = self.indexed(site_id, |ix, z, c| {
            index::retention::read::mrr(ix, z, c, period, now)
        })? {
            return Ok(m);
        }
        retention::mrr(&*self.read()?, site_id, period, now)
    }

    fn retention(
        &self,
        site_id: &str,
        period: &Period,
        now: OffsetDateTime,
    ) -> anyhow::Result<Retention> {
        if let Some(r) = self.indexed(site_id, |ix, z, c| {
            index::retention::read::retention(ix, z, c, period, now)
        })? {
            return Ok(r);
        }
        retention::retention(&*self.read()?, site_id, period, now)
    }

    fn payback(
        &self,
        site_id: &str,
        period: &Period,
        now: OffsetDateTime,
    ) -> anyhow::Result<Vec<crate::payback::PaybackRow>> {
        if let Some(r) = self.indexed(site_id, |ix, z, c| {
            index::retention::read::payback(ix, z, c, period, now)
        })? {
            return Ok(r);
        }
        crate::payback::payback(&*self.read()?, site_id, period, now)
    }

    #[cfg(test)]
    fn count_events(&self, site_id: &str) -> anyhow::Result<u64> {
        let conn = self.read()?;
        let n: i64 = conn.query_row(
            "SELECT count(*) FROM events WHERE site_id = ?",
            params![site_id],
            |r| r.get(0),
        )?;
        Ok(n as u64)
    }

    fn usage_since(&self, site_id: &str, since: OffsetDateTime) -> anyhow::Result<(u64, u64)> {
        let conn = self.read()?;
        let (all, views): (i64, i64) = conn.query_row(
            "SELECT count(*), count(*) FILTER (WHERE kind = 'pageview') FROM events WHERE site_id = ? AND ts >= ?",
            params![site_id, ts_value(since)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok((all as u64, views as u64))
    }

    fn upsert_payments(&self, payments: &[Payment]) -> anyhow::Result<()> {
        self.write_payments(payments)
    }

    fn remove_sample(&self, site_id: &str) -> anyhow::Result<()> {
        let _gate = self.index.gate();
        let mut conn = self.conn.lock().unwrap();
        flush_touches(&mut self.touch_conn.lock().unwrap(), &self.pending)?;
        let tx = conn.transaction()?;
        let tag = format!("{SAMPLE}-");
        for sql in [
            "DELETE FROM events WHERE site_id = $1 AND starts_with(visitor_id, $2)",
            "DELETE FROM touches WHERE site_id = $1 AND starts_with(session_id, $2)",
            "DELETE FROM first_touches WHERE site_id = $1 AND starts_with(visitor_id, $2)",
        ] {
            tx.execute(sql, params![site_id, tag])?;
        }
        for table in [
            "payments",
            "trials",
            "attribution",
            "attribution_dirty",
            "subscriptions",
        ] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE site_id = $1 AND provider = $2"),
                params![site_id, SAMPLE],
            )?;
        }
        tx.commit()?;
        self.index.forget(site_id);
        Ok(())
    }

    fn forget_payments(
        &self,
        site_id: &str,
        provider: &str,
        since: OffsetDateTime,
    ) -> anyhow::Result<()> {
        self.drop_payments(site_id, provider, since)
    }

    fn latest_pageview(&self, site_id: &str) -> anyhow::Result<Option<LatestPageview>> {
        let conn = self.read()?;
        let mut stmt = conn.prepare(
            "SELECT path, country, device, referrer_host FROM first_touches WHERE site_id = ? ORDER BY ts DESC LIMIT 1",
        )?;
        let mut rows = stmt.query_map(params![site_id], |r| {
            Ok(LatestPageview {
                path: r.get(0)?,
                country: r.get(1)?,
                device: r.get(2)?,
                referrer_host: r.get(3)?,
            })
        })?;
        Ok(rows.next().transpose()?)
    }

    fn first_event(&self, site_id: &str) -> anyhow::Result<Option<OffsetDateTime>> {
        if let Some(t) = self.indexed(site_id, |ix, _, _| Ok(Some(ix.first_event())))? {
            return Ok(t.map(stats::from_micros));
        }
        let conn = self.reader()?;
        let us: Option<i64> = conn.query_row(
            "SELECT epoch_us(min(ts)) FROM events WHERE site_id = ?",
            params![site_id],
            |r| r.get(0),
        )?;
        Ok(us.map(stats::from_micros))
    }

    fn events_today(&self) -> anyhow::Result<Vec<(String, u64)>> {
        let conn = self.reader()?;
        let mut stmt = conn.prepare(
            "SELECT site_id, count(*) FROM events WHERE ts > now() - INTERVAL 1 DAY GROUP BY site_id",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn purge_site(&self, site_id: &str) -> anyhow::Result<()> {
        let _gate = self.index.gate();
        let conn = self.conn.lock().unwrap();
        flush_touches(&mut self.touch_conn.lock().unwrap(), &self.pending)?;
        self.index.forget(site_id);
        crate::purge::site(&conn, site_id)
    }

    fn insert_bots(&self, bots: &[(Event, &str)]) -> anyhow::Result<()> {
        if bots.is_empty() {
            return Ok(());
        }
        let conn = self.conn.lock().unwrap();
        let mut app = conn.appender("bot_events")?;
        for (e, reason) in bots {
            app.append_row(params![
                e.site_id,
                Value::Timestamp(
                    TimeUnit::Microsecond,
                    (e.ts.unix_timestamp_nanos() / 1000) as i64
                ),
                e.visitor_id,
                e.kind,
                e.path,
                e.referrer_host,
                e.country,
                e.device,
                e.browser,
                e.os,
                e.language,
                reason,
            ])?;
        }
        app.flush()?;
        Ok(())
    }

    fn insert_reads(&self, reads: &[Read]) -> anyhow::Result<()> {
        if reads.is_empty() {
            return Ok(());
        }
        let conn = self.conn.lock().unwrap();
        self.index.reading.write(reads, || {
            let tx = conn.unchecked_transaction()?;
            let mut stmt =
                tx.prepare("INSERT INTO reads VALUES (?, ?, hash(CAST(? AS VARCHAR)), ?, ?, ?)")?;
            let mut vit = tx.prepare(
                "INSERT INTO vitals VALUES (?, ?, hash(CAST(? AS VARCHAR)), ?, ?, ?, ?)",
            )?;
            for r in reads {
                stmt.execute(params![
                    r.site_id,
                    ts_value(r.ts),
                    r.visitor_id,
                    r.path,
                    r.secs,
                    r.scroll
                ])?;
                if let Some([lcp, inp, cls]) = r.vitals {
                    vit.execute(params![
                        r.site_id,
                        ts_value(r.ts),
                        r.visitor_id,
                        r.path,
                        lcp,
                        inp,
                        cls
                    ])?;
                }
            }
            drop((stmt, vit));
            tx.commit()?;
            Ok(())
        })
    }

    fn insert_errors(&self, errors: &[JsError]) -> anyhow::Result<()> {
        if errors.is_empty() {
            return Ok(());
        }
        let conn = self.conn.lock().unwrap();
        let tx = conn.unchecked_transaction()?;
        let mut stmt = tx.prepare("INSERT INTO js_errors VALUES (?, ?, ?, ?, ?, ?, ?)")?;
        for e in errors {
            stmt.execute(params![
                e.site_id,
                ts_value(e.ts),
                e.visitor_id,
                e.path,
                e.message,
                e.source,
                e.line
            ])?;
        }
        drop(stmt);
        tx.execute(
            "DELETE FROM js_errors WHERE ts < now() - to_days(CAST(? AS INTEGER))",
            params![ERROR_DAYS],
        )?;
        tx.commit()?;
        Ok(())
    }

    fn reading(&self, site_id: &str, period: &Period) -> anyhow::Result<Vec<ReadRow>> {
        let conn = self.reader()?;
        let bounds = self.zones.bounds(&conn, period)?;
        self.index.reading.read(&conn, site_id, bounds)
    }

    fn goals_since(
        &self,
        site_id: &str,
        after: i64,
        limit: u32,
    ) -> anyhow::Result<Vec<(i64, String, String, String)>> {
        let conn = self.reader()?;
        let mut stmt = conn.prepare(
            "SELECT epoch_us(ts), name, path, visitor_id FROM events
             WHERE site_id = ? AND kind = 'goal' AND ts > to_timestamp(CAST(? AS DOUBLE) / 1e6 - 1)
               AND epoch_us(ts) > ?
             ORDER BY ts LIMIT ?",
        )?;
        let rows = stmt.query_map(params![site_id, after, after, limit], |r| {
            Ok((
                r.get(0)?,
                r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                r.get(2)?,
                r.get(3)?,
            ))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn speed(&self, site_id: &str, period: &Period) -> anyhow::Result<crate::speed::Speed> {
        crate::speed::speed(&*self.read()?, site_id, period)
    }

    fn bots_filtered(&self, site_id: &str, days: i64) -> anyhow::Result<u64> {
        let conn = self.reader()?;
        let n: i64 = conn.query_row(
            "SELECT count(DISTINCT visitor_id) FROM bot_events WHERE site_id = ? AND ts > now() - to_days(CAST(? AS INTEGER))",
            params![site_id, days],
            |r| r.get(0),
        )?;
        Ok(n as u64)
    }

    fn payment_providers(&self, site_id: &str) -> anyhow::Result<Vec<String>> {
        let conn = self.reader()?;
        let mut stmt = conn.prepare("SELECT DISTINCT provider FROM payments WHERE site_id = ?")?;
        let rows = stmt.query_map(params![site_id], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn settled(&self, site_id: &str) -> bool {
        let get = self.index.get(site_id, || self.snapshot_conn());
        get.is_ok_and(|ix| ix.is_some()) || self.index.unfit(site_id)
    }

    fn utc_offset(&self, tz: &str) -> anyhow::Result<UtcOffset> {
        let now = OffsetDateTime::now_utc();
        let us = (now.unix_timestamp_nanos() / 1000) as i64;
        let year = self.zones.year(&*self.reader()?, tz, now.year())?;
        let off = year
            .iter()
            .take_while(|s| s.0 <= us)
            .last()
            .map_or(0, |s| s.1);
        Ok(UtcOffset::from_whole_seconds((off / 1_000_000) as i32)?)
    }

    fn rebuild_attribution(
        &self,
        site_id: &str,
        model: &str,
        window_days: i64,
    ) -> anyhow::Result<()> {
        self.attribute(site_id, model, window_days, false)
            .map(|_| ())
    }

    fn refresh_attribution(
        &self,
        site_id: &str,
        model: &str,
        window_days: i64,
    ) -> anyhow::Result<bool> {
        self.attribute(site_id, model, window_days, true)
    }

    fn overview_in(&self, site_id: &str, period: &Period, f: &Filter) -> anyhow::Result<Overview> {
        let mut o = match self.indexed(site_id, |ix, z, c| read::overview(ix, z, c, period, f))? {
            Some(o) => o,
            None => stats::overview(&*self.read()?, site_id, period, f)?,
        };
        if let Some(sums) = self.imported(site_id, period, f, &["total"])? {
            sums.apply_totals(&mut o);
        }
        Ok(o)
    }

    fn timeseries_in(
        &self,
        site_id: &str,
        period: &Period,
        f: &Filter,
    ) -> anyhow::Result<Vec<stats::DayPoint>> {
        if let Some(d) = self.indexed(site_id, |ix, z, c| read::timeseries(ix, z, c, period, f))? {
            return Ok(d);
        }
        stats::timeseries(&*self.read()?, site_id, period, f)
    }

    #[cfg(test)]
    fn timeseries(&self, site_id: &str, period: &Period) -> anyhow::Result<Vec<stats::DayPoint>> {
        stats::timeseries(&*self.read()?, site_id, period, &Filter::default())
    }

    fn breakdown_in(
        &self,
        site_id: &str,
        period: &Period,
        dimension: Dimension,
        f: &Filter,
    ) -> anyhow::Result<Vec<BreakdownRow>> {
        let mut rows = match self.indexed(site_id, |ix, z, c| {
            read::breakdown(ix, z, c, period, dimension, f)
        })? {
            Some(rows) => rows,
            None => stats::breakdown(&*self.read()?, site_id, period, dimension, f)?,
        };
        if let Some(kind) = crate::imported::kind(dimension)
            && let Some(sums) = self.imported(site_id, period, f, &[kind])?
        {
            sums.apply_rows(kind, &mut rows);
        }
        Ok(rows)
    }

    fn money_pages_in(
        &self,
        site_id: &str,
        period: &Period,
        f: &Filter,
    ) -> anyhow::Result<Vec<BreakdownRow>> {
        if let Some(rows) =
            self.indexed(site_id, |ix, z, c| read::money_pages(ix, z, c, period, f))?
        {
            return Ok(rows);
        }
        stats::money_pages(&*self.read()?, site_id, period, f)
    }

    fn last_pages_in(
        &self,
        site_id: &str,
        period: &Period,
        f: &Filter,
    ) -> anyhow::Result<Vec<BreakdownRow>> {
        if let Some(rows) =
            self.indexed(site_id, |ix, z, c| read::last_pages(ix, z, c, period, f))?
        {
            return Ok(rows);
        }
        stats::last_pages(&*self.read()?, site_id, period, f)
    }

    fn payment_list_in(
        &self,
        site_id: &str,
        period: &Period,
        filter: PaymentFilter,
        limit: u32,
        offset: u32,
        f: &Filter,
    ) -> anyhow::Result<PaymentPage> {
        if let Some(page) = self.indexed(site_id, |ix, z, c| {
            rows::read::payment_list(ix, z, c, period, filter, limit, offset, f)
        })? {
            return Ok(page);
        }
        stats::payment_list(&*self.read()?, site_id, period, filter, limit, offset, f)
    }

    fn journey(
        &self,
        site_id: &str,
        provider: &str,
        provider_payment_id: &str,
        window_days: i64,
    ) -> anyhow::Result<Option<Journey>> {
        if let Some(j) = self.indexed(site_id, |ix, _, _| {
            Ok(ix
                .journey(provider, provider_payment_id, window_days)
                .map(Some))
        })? {
            return Ok(j);
        }
        stats::journey(
            &*self.read()?,
            site_id,
            provider,
            provider_payment_id,
            window_days,
        )
    }

    fn report_in(&self, site_id: &str, period: &Period, f: &Filter) -> anyhow::Result<Report> {
        let indexed = self.indexed(site_id, |ix, z, c| {
            let dims = |d| read::breakdown(ix, z, c, period, d, f);
            let (Some(days), Some(previous_days)) = (
                read::timeseries(ix, z, c, period, f)?,
                read::timeseries(ix, z, c, &period.previous(), f)?,
            ) else {
                return Ok(None);
            };
            // The index reads of overview, breakdowns and channel_sources always return Some.
            Ok(Some(Report {
                overview: read::overview(ix, z, c, period, f)?.unwrap(),
                days,
                previous_days,
                channels: dims(Dimension::Channel)?.unwrap(),
                referrers: dims(Dimension::Referrer)?.unwrap(),
                landing_pages: dims(Dimension::LandingPage)?.unwrap(),
                countries: dims(Dimension::Country)?.unwrap(),
                channel_sources: read::channel_sources(ix, z, c, period, f)?.unwrap(),
                setup: read::setup(ix),
            }))
        })?;
        let r = match indexed {
            Some(r) => r,
            None => stats::report(&|| self.read(), site_id, period, f)?,
        };
        self.with_imported(site_id, period, f, r)
    }

    fn hourly(
        &self,
        site_id: &str,
        period: &Period,
        f: &Filter,
    ) -> anyhow::Result<Vec<stats::DayPoint>> {
        if let Some(h) = self.indexed(site_id, |ix, z, c| read::hourly(ix, z, c, period, f))? {
            return Ok(h);
        }
        stats::hourly(&*self.read()?, site_id, period, f)
    }

    fn payment_split(&self, site_id: &str, period: &Period) -> anyhow::Result<Vec<ProviderSplit>> {
        if let Some(s) = self.indexed(site_id, |ix, z, c| read::payment_split(ix, z, c, period))? {
            return Ok(s);
        }
        stats::payment_split(&*self.read()?, site_id, period)
    }

    fn funnel(
        &self,
        site_id: &str,
        period: &Period,
        steps: &[Step],
        f: &Filter,
    ) -> anyhow::Result<Vec<StepCount>> {
        if let Some(c) = self.indexed(site_id, |ix, z, c| {
            goals::read::funnel(ix, z, c, period, steps, f)
        })? {
            return Ok(c);
        }
        stats::funnel(&*self.read()?, site_id, period, steps, f)
    }

    fn goal_table(
        &self,
        site_id: &str,
        period: &Period,
        pages: &[String],
        f: &Filter,
    ) -> anyhow::Result<Vec<GoalStat>> {
        if let Some(t) = self.indexed(site_id, |ix, z, c| {
            goals::read::goal_table(ix, z, c, period, pages, f)
        })? {
            return Ok(t);
        }
        stats::goal_table(&*self.read()?, site_id, period, pages, f)
    }

    fn path_to_purchase(&self, site_id: &str, period: &Period) -> anyhow::Result<Vec<PathPay>> {
        if let Some(p) = self.indexed(site_id, |ix, z, c| {
            rows::read::path_to_purchase(ix, z, c, period)
        })? {
            return Ok(p);
        }
        stats::path_to_purchase(&*self.read()?, site_id, period)
    }

    fn almost_paid(&self, site_id: &str, period: &Period) -> anyhow::Result<AlmostPaid> {
        if let Some(a) = self.indexed(site_id, |ix, z, c| {
            rows::read::almost_paid(ix, z, c, period)
        })? {
            return Ok(a);
        }
        crate::almost::almost_paid(&*self.read()?, site_id, period)
    }

    fn payment_summary(&self, site_id: &str, period: &Period) -> anyhow::Result<PaymentSummary> {
        if let Some(s) = self.indexed(site_id, |ix, z, c| {
            rows::read::payment_summary(ix, z, c, period)
        })? {
            return Ok(s);
        }
        stats::payment_summary(&*self.read()?, site_id, period)
    }

    fn activity(&self, site_id: &str, tz: &str, who: &[Who]) -> anyhow::Result<Vec<Activity>> {
        if let Some(a) =
            self.indexed(site_id, |ix, z, c| rows::read::activity(ix, z, c, tz, who))?
        {
            return Ok(a);
        }
        stats::activity(&*self.read()?, site_id, tz, who)
    }

    fn goal_counts(&self, site_id: &str, period: &Period) -> anyhow::Result<Vec<GoalCount>> {
        if let Some(g) = self.indexed(site_id, |ix, z, c| {
            rows::read::goal_counts(ix, z, c, period)
        })? {
            return Ok(g);
        }
        stats::goal_counts(&*self.read()?, site_id, period)
    }

    fn goal_list(
        &self,
        site_id: &str,
        period: &Period,
        goal: &str,
        limit: u32,
        offset: u32,
    ) -> anyhow::Result<(u64, Vec<GoalRow>)> {
        if let Some(g) = self.indexed(site_id, |ix, z, c| {
            rows::read::goal_list(ix, z, c, period, goal, limit, offset)
        })? {
            return Ok(g);
        }
        stats::goal_list(&*self.read()?, site_id, period, goal, limit, offset)
    }

    fn visitor_list(
        &self,
        site_id: &str,
        period: &Period,
        filter: &VisitorFilter,
        limit: u32,
        offset: u32,
    ) -> anyhow::Result<VisitorPage> {
        if let Some(page) = self.indexed(site_id, |ix, z, c| {
            rows::read::visitor_list(ix, z, c, period, filter, limit, offset)
        })? {
            return Ok(page);
        }
        visitors::visitor_list(&*self.read()?, site_id, period, filter, limit, offset)
    }

    fn visitor_facets(&self, site_id: &str, period: &Period) -> anyhow::Result<Facets> {
        if let Some(f) = self.indexed(site_id, |ix, z, c| read::facets(ix, z, c, period))? {
            return Ok(f);
        }
        visitors::facets(&*self.read()?, site_id, period)
    }

    fn plans(&self, site_id: &str) -> anyhow::Result<Vec<(String, f64)>> {
        if let Some(p) = self.indexed(site_id, |ix, _, _| Ok(Some(ix.plans())))? {
            return Ok(p);
        }
        crate::stats::plans(&*self.read()?, site_id)
    }

    fn timeline(&self, site_id: &str, visitor_id: &str) -> anyhow::Result<Option<Timeline>> {
        if let Some(t) = self.indexed(site_id, |ix, _, _| Ok(Some(ix.timeline(visitor_id))))? {
            return Ok(t);
        }
        visitors::timeline(&*self.read()?, site_id, visitor_id)
    }
}
