//! Opening the store, imported history, the write queue and readers.

use super::*;

impl DuckStore {
    /// Recomputes credit for all of a site's payments, or only for changed ones; false when nothing had changed.
    pub(super) fn attribute(
        &self,
        site_id: &str,
        model: &str,
        window_days: i64,
        only_dirty: bool,
    ) -> anyhow::Result<bool> {
        anyhow::ensure!(
            matches!(model, "last_non_direct" | "first_touch" | "last_touch"),
            "unknown attribution model {model}"
        );
        let mut conn = self.conn.lock().unwrap();
        if only_dirty {
            let dirty: i64 = conn.query_row(
                "SELECT count(*) FROM attribution_dirty WHERE site_id = ?",
                params![site_id],
                |r| r.get(0),
            )?;
            if dirty == 0 {
                return Ok(false);
            }
        }
        flush_touches(&mut self.touch_conn.lock().unwrap(), &self.pending)?;
        let tx = conn.transaction()?;
        tx.execute(
            CLEAR_ATTRIBUTION,
            named_params! { "site": site_id, "only_dirty": only_dirty },
        )?;
        tx.execute(
            REBUILD_ATTRIBUTION,
            named_params! { "site": site_id, "model": model, "window_days": window_days, "only_dirty": only_dirty },
        )?;
        tx.execute(
            "DELETE FROM attribution_dirty WHERE site_id = ?",
            params![site_id],
        )?;
        tx.commit()?;
        self.index.payments_changed(site_id);
        Ok(true)
    }

    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let conn = Connection::open(path)?;
        let derived: i64 = conn.query_row(
            "SELECT count(*) FROM duckdb_columns()
            WHERE table_name IN ('touches', 'first_touches') AND column_name = 'direct'",
            [],
            |r| r.get(0),
        )?;
        // Install and load ICU up front (autoloading it mid-query fails that query); keep naive timestamps in UTC.
        conn.execute_batch(
            "INSTALL icu;
            LOAD icu;
            SET TimeZone = 'UTC';
            CREATE TABLE IF NOT EXISTS events (
                site_id VARCHAR NOT NULL,
                ts TIMESTAMPTZ NOT NULL,
                visitor_id VARCHAR NOT NULL,
                session_id VARCHAR NOT NULL,
                kind VARCHAR NOT NULL,
                name VARCHAR,
                path VARCHAR NOT NULL,
                referrer_host VARCHAR,
                utm_source VARCHAR,
                utm_medium VARCHAR,
                utm_campaign VARCHAR,
                utm_content VARCHAR,
                utm_term VARCHAR,
                channel VARCHAR NOT NULL,
                country VARCHAR,
                device VARCHAR NOT NULL,
                browser VARCHAR NOT NULL,
                os VARCHAR,
                region VARCHAR,
                city VARCHAR,
                host VARCHAR,
                language VARCHAR,
                direct VARCHAR
            );
            ALTER TABLE events ADD COLUMN IF NOT EXISTS os VARCHAR;
            ALTER TABLE events ADD COLUMN IF NOT EXISTS region VARCHAR;
            ALTER TABLE events ADD COLUMN IF NOT EXISTS city VARCHAR;
            ALTER TABLE events ADD COLUMN IF NOT EXISTS host VARCHAR;
            ALTER TABLE events ADD COLUMN IF NOT EXISTS language VARCHAR;
            ALTER TABLE events ADD COLUMN IF NOT EXISTS direct VARCHAR;
            CREATE TABLE IF NOT EXISTS bot_events (
                site_id VARCHAR NOT NULL,
                ts TIMESTAMPTZ NOT NULL,
                visitor_id VARCHAR NOT NULL,
                kind VARCHAR NOT NULL,
                path VARCHAR NOT NULL,
                referrer_host VARCHAR,
                country VARCHAR,
                device VARCHAR NOT NULL,
                browser VARCHAR NOT NULL,
                os VARCHAR,
                language VARCHAR,
                reason VARCHAR NOT NULL
            );
            CREATE TABLE IF NOT EXISTS imported (
                site_id VARCHAR NOT NULL,
                day DATE NOT NULL,
                kind VARCHAR NOT NULL,
                label VARCHAR,
                visitors UBIGINT NOT NULL,
                pageviews UBIGINT NOT NULL,
                visits UBIGINT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS reads (
                site_id VARCHAR NOT NULL,
                ts TIMESTAMPTZ NOT NULL,
                vh UBIGINT NOT NULL,
                path VARCHAR NOT NULL,
                secs USMALLINT NOT NULL,
                scroll UTINYINT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS vitals (
                site_id VARCHAR NOT NULL,
                ts TIMESTAMPTZ NOT NULL,
                vh UBIGINT NOT NULL,
                path VARCHAR NOT NULL,
                lcp UINTEGER NOT NULL,
                inp UINTEGER NOT NULL,
                cls UINTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS js_errors (
                site_id VARCHAR NOT NULL,
                ts TIMESTAMPTZ NOT NULL,
                visitor_id VARCHAR NOT NULL,
                path VARCHAR NOT NULL,
                message VARCHAR NOT NULL,
                source VARCHAR NOT NULL,
                line UINTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS payments (
                site_id VARCHAR NOT NULL,
                provider VARCHAR NOT NULL,
                provider_payment_id VARCHAR NOT NULL,
                ts TIMESTAMPTZ NOT NULL,
                amount BIGINT NOT NULL,
                currency VARCHAR NOT NULL,
                amount_usd DOUBLE,
                refunded BIGINT NOT NULL,
                status VARCHAR NOT NULL,
                visitor_id VARCHAR,
                customer_id VARCHAR,
                is_renewal BOOLEAN NOT NULL,
                PRIMARY KEY (site_id, provider, provider_payment_id)
            );
            CREATE TABLE IF NOT EXISTS trials (
                site_id VARCHAR NOT NULL,
                provider VARCHAR NOT NULL,
                trial_id VARCHAR NOT NULL,
                ts TIMESTAMPTZ NOT NULL,
                visitor_id VARCHAR,
                customer_id VARCHAR,
                PRIMARY KEY (site_id, provider, trial_id)
            );
            CREATE TABLE IF NOT EXISTS attribution_dirty (
                site_id VARCHAR NOT NULL,
                provider VARCHAR NOT NULL,
                provider_payment_id VARCHAR NOT NULL,
                PRIMARY KEY (site_id, provider, provider_payment_id)
            );
            CREATE TABLE IF NOT EXISTS attribution (
                site_id VARCHAR NOT NULL,
                provider VARCHAR NOT NULL,
                provider_payment_id VARCHAR NOT NULL,
                model VARCHAR NOT NULL,
                session_id VARCHAR,
                channel VARCHAR,
                referrer_host VARCHAR,
                campaign VARCHAR,
                landing_page VARCHAR,
                country VARCHAR,
                device VARCHAR,
                touch_ts TIMESTAMPTZ,
                PRIMARY KEY (site_id, provider, provider_payment_id)
            );
            CREATE TABLE IF NOT EXISTS subscriptions (
                site_id VARCHAR NOT NULL,
                provider VARCHAR NOT NULL,
                subscription_id VARCHAR NOT NULL,
                customer_id VARCHAR NOT NULL,
                status VARCHAR NOT NULL,
                live BOOLEAN NOT NULL,
                ends_at TIMESTAMPTZ,
                PRIMARY KEY (site_id, provider, subscription_id)
            );
            ALTER TABLE subscriptions ADD COLUMN IF NOT EXISTS amount BIGINT;
            ALTER TABLE subscriptions ADD COLUMN IF NOT EXISTS currency VARCHAR;
            ALTER TABLE subscriptions ADD COLUMN IF NOT EXISTS billing_interval VARCHAR;
            ALTER TABLE subscriptions ADD COLUMN IF NOT EXISTS interval_count INTEGER;
            ALTER TABLE subscriptions ADD COLUMN IF NOT EXISTS mrr_usd DOUBLE;
            ALTER TABLE payments ADD COLUMN IF NOT EXISTS plan VARCHAR;",
        )?;
        if derived < 2 {
            // First pageview, by (ts, path), of each session and of each visitor; insert_events keeps them current.
            conn.execute_batch(&format!(
                "BEGIN;
                DROP TABLE IF EXISTS touches;
                DROP TABLE IF EXISTS first_touches;
                CREATE TABLE touches ({TOUCH_TABLE}, PRIMARY KEY (site_id, session_id));
                INSERT INTO touches SELECT {TOUCH_COLUMNS} FROM events WHERE kind = 'pageview'
                    QUALIFY row_number() OVER (PARTITION BY site_id, session_id ORDER BY ts, path) = 1;
                CREATE TABLE first_touches ({TOUCH_TABLE}, PRIMARY KEY (site_id, visitor_id));
                INSERT INTO first_touches SELECT {TOUCH_COLUMNS} FROM touches
                    QUALIFY row_number() OVER (PARTITION BY site_id, visitor_id ORDER BY ts, path) = 1;
                COMMIT;"
            ))?;
        }
        // Live writes leave their newest first pageviews pending in memory; fold the last two days back in.
        for (table, key) in TOUCH_TABLES {
            conn.execute_batch(&format!(
                "INSERT INTO {table} ({TOUCH_COLUMNS}) SELECT * FROM (
                    SELECT {TOUCH_COLUMNS} FROM events WHERE kind = 'pageview'
                        AND ts >= (SELECT max(ts) FROM events) - INTERVAL 2 DAY
                    QUALIFY row_number() OVER (PARTITION BY site_id, {key} ORDER BY ts, path) = 1
                ) {}",
                keep_earlier(table, key)
            ))?;
        }
        conn.execute(MARK_RENEWALS, params![None::<&str>])?;
        conn.execute(
            "UPDATE payments SET amount_usd = round(amount_usd, 2) WHERE amount_usd <> round(amount_usd, 2)",
            [],
        )?;
        let changed = reclassify_channels(&conn)?;
        if changed > 0 {
            tracing::info!(changed, "moved stored visits to their current channel");
        }
        let imported_sites = imported_spans(&conn, None)?;
        Ok(Self {
            imported_sites: Mutex::new(imported_sites),
            touch_conn: Arc::new(Mutex::new(conn.try_clone()?)),
            conn: Mutex::new(conn),
            pending: Arc::default(),
            flush_queued: Arc::default(),
            index: Arc::new(Indexes::new(index_cap())),
            zones: Zones::default(),
            readers: Mutex::default(),
            queue: Mutex::new(Queue {
                next: 1,
                ..Default::default()
            }),
            written: Condvar::new(),
        })
    }

    /// Replaces a site's imported history with `rows`, dropping days on or after its first tracked event.
    pub fn replace_imported(
        &self,
        site_id: &str,
        rows: &[crate::imported::Imported],
    ) -> anyhow::Result<usize> {
        let mut conn = self.conn.lock().unwrap();
        let first: Option<String> = conn.query_row(
            "SELECT min(ts)::DATE::VARCHAR FROM events WHERE site_id = ?",
            params![site_id],
            |r| r.get(0),
        )?;
        let first = first.as_deref().and_then(crate::imported::date);
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM imported WHERE site_id = ?", params![site_id])?;
        // Rows go through a text-dated staging table, since the appender takes no dates.
        tx.execute_batch(
            "CREATE TEMP TABLE imported_load (site_id VARCHAR, day VARCHAR, kind VARCHAR, label VARCHAR,
                visitors UBIGINT, pageviews UBIGINT, visits UBIGINT)",
        )?;
        let mut kept = 0;
        {
            let mut app = tx.appender("imported_load")?;
            for r in rows.iter().filter(|r| first.is_none_or(|f| r.day < f)) {
                app.append_row(params![
                    site_id,
                    r.day.to_string(),
                    r.kind,
                    r.label,
                    r.visitors,
                    r.pageviews,
                    r.visits
                ])?;
                kept += 1;
            }
        }
        tx.execute_batch(
            "INSERT INTO imported SELECT site_id, day::DATE, kind, label, visitors, pageviews, visits
                FROM imported_load;
            DROP TABLE imported_load;",
        )?;
        let span = imported_spans(&tx, Some(site_id))?.remove(site_id);
        tx.commit()?;
        let mut sites = self.imported_sites.lock().unwrap();
        match span {
            Some(span) => sites.insert(site_id.to_string(), span),
            None => sites.remove(site_id),
        };
        Ok(kept)
    }

    /// Whether imported history overlaps the days from `from` to `to` and no filter is set.
    fn has_imported(&self, site_id: &str, from: time::Date, to: time::Date, f: &Filter) -> bool {
        *f == Filter::default()
            && self
                .imported_sites
                .lock()
                .unwrap()
                .get(site_id)
                .is_some_and(|(first, last)| *first <= to && from <= *last)
    }

    /// Imported rows of the period and the one before: totals per day, then (kind, label) sums of the period.
    pub(super) fn imported(
        &self,
        site_id: &str,
        period: &Period,
        f: &Filter,
        kinds: &[&str],
    ) -> anyhow::Result<Option<crate::imported::Sums>> {
        let previous = period.previous();
        if !self.has_imported(site_id, previous.from, period.to, f) {
            return Ok(None);
        }
        let conn = self.reader()?;
        let mut stmt = conn.prepare_cached(
            "SELECT kind, label, CASE WHEN kind = 'total' THEN day::VARCHAR END, day >= ?::DATE,
                sum(visitors)::UBIGINT, sum(visits)::UBIGINT
            FROM imported
            WHERE site_id = ? AND day BETWEEN ?::DATE AND ?::DATE AND list_contains(?::VARCHAR[], kind)
            GROUP BY ALL",
        )?;
        let kinds = format!("[{}]", kinds.join(","));
        let rows = stmt.query_map(
            params![
                period.from.to_string(),
                site_id,
                previous.from.to_string(),
                period.to.to_string(),
                kinds
            ],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, bool>(3)?,
                    r.get::<_, u64>(4)?,
                    r.get::<_, u64>(5)?,
                ))
            },
        )?;
        let mut sums = crate::imported::Sums::default();
        for row in rows {
            sums.add(row?);
        }
        Ok(Some(sums))
    }

    /// Adds imported history to tracked totals, days and breakdowns.
    pub(super) fn with_imported(
        &self,
        site_id: &str,
        period: &Period,
        f: &Filter,
        mut r: Report,
    ) -> anyhow::Result<Report> {
        let kinds = ["total", "channel", "referrer", "country"];
        if let Some(sums) = self.imported(site_id, period, f, &kinds)? {
            sums.apply_totals(&mut r.overview);
            crate::imported::add_days(&mut r.days, &sums.days);
            crate::imported::add_days(&mut r.previous_days, &sums.days);
            sums.apply_rows("channel", &mut r.channels);
            sums.apply_rows("referrer", &mut r.referrers);
            sums.apply_rows("country", &mut r.countries);
        }
        Ok(r)
    }

    /// `read` over the site's session index, when it is loaded and fits the question.
    pub(super) fn indexed<T>(
        &self,
        site_id: &str,
        read: impl FnOnce(&SiteIndex, &Zones, &Connection) -> anyhow::Result<Option<T>>,
    ) -> anyhow::Result<Option<T>> {
        let Some(ix) = self.index.get(site_id, || self.snapshot_conn())? else {
            return Ok(None);
        };
        let conn = self.reader()?;
        let ix = ix.read().unwrap();
        read(&ix, &self.zones, &conn)
    }

    /// Reads the site's index now instead of in the background.
    #[cfg(test)]
    pub fn load_index(&self, site_id: &str) {
        let conn = self.snapshot_conn().unwrap();
        self.index.load(site_id, &conn).unwrap();
    }

    #[cfg(test)]
    pub fn index_for_test(&self, site_id: &str) -> Arc<std::sync::RwLock<SiteIndex>> {
        self.index
            .get(site_id, || self.snapshot_conn())
            .unwrap()
            .expect("index loaded")
    }

    #[cfg(test)]
    pub fn conn_for_test(&self) -> Reader<'_> {
        self.read().unwrap()
    }

    /// A connection for reading the index from, after pending first pageviews are written so its snapshot has them.
    pub(super) fn snapshot_conn(&self) -> anyhow::Result<Connection> {
        let conn = self.conn.lock().unwrap();
        flush_touches(&mut self.touch_conn.lock().unwrap(), &self.pending)?;
        Ok(conn.try_clone()?)
    }

    /// Writes the pending first pageviews soon, once a burst of events is likely over.
    pub(super) fn flush_later(&self) {
        if self.flush_queued.swap(true, Ordering::AcqRel) {
            return;
        }
        // Weak, so a dropped store closes its database; reopening it folds anything pending back in.
        let (conn, pending, queued) = (
            Arc::downgrade(&self.touch_conn),
            Arc::downgrade(&self.pending),
            self.flush_queued.clone(),
        );
        std::thread::spawn(move || {
            std::thread::sleep(FLUSH_AFTER);
            queued.store(false, Ordering::Release);
            let (Some(conn), Some(pending)) = (conn.upgrade(), pending.upgrade()) else {
                return;
            };
            if let Err(err) = flush_touches(&mut conn.lock().unwrap(), &pending) {
                tracing::error!(%err, "writing first pageviews failed");
            }
        });
    }

    /// Writes events in one transaction, then adds them to loaded indexes; returns whether their first pageviews were left pending.
    pub(super) fn write_events(&self, events: &[Event]) -> anyhow::Result<bool> {
        let _gate = self.index.gate();
        let mut conn = self.conn.lock().unwrap();
        // A loaded index knows every stored first pageview: append new keys, upsert only earlier ones.
        let mut ready: HashMap<&str, Option<Arc<std::sync::RwLock<SiteIndex>>>> = HashMap::new();
        let mut fresh = Pending::default();
        for (t, by_session) in [true, false].into_iter().enumerate() {
            let rows = if by_session {
                earliest(events, |e| &e.session_id)
            } else {
                earliest(events, |e| &e.visitor_id)
            };
            for e in rows {
                let ix = ready
                    .entry(&e.site_id)
                    .or_insert_with(|| self.index.ready(&e.site_id));
                let Some(ix) = ix else {
                    fresh.earlier[t].push(e.clone());
                    continue;
                };
                let ix = ix.read().unwrap();
                let id = if by_session {
                    &e.session_id
                } else {
                    &e.visitor_id
                };
                match ix.first_view(by_session, id) {
                    None => fresh.new[t].push(e.clone()),
                    Some((ts, path))
                        if (e.ts, e.path.as_str()) < (stats::from_micros(ts), path) =>
                    {
                        fresh.earlier[t].push(e.clone())
                    }
                    Some(_) => {}
                }
            }
        }
        // Live events leave their first pageviews pending unless an index is being read from a snapshot.
        let live = OffsetDateTime::now_utc() - Duration::hours(1);
        let defer = events.iter().all(|e| e.ts > live)
            && self.pending.lock().unwrap().len() + fresh.len() <= MAX_PENDING
            && !self.index.loading();
        // Writing touch rows here waits out a flush, so both never write the same key.
        let touches = (!defer).then(|| self.touch_conn.lock().unwrap());
        let tx = conn.transaction()?;
        {
            let mut app = tx.appender("events")?;
            for e in events {
                app.append_row(params![
                    e.site_id,
                    Value::Timestamp(
                        TimeUnit::Microsecond,
                        (e.ts.unix_timestamp_nanos() / 1000) as i64
                    ),
                    e.visitor_id,
                    e.session_id,
                    e.kind,
                    e.name,
                    e.path,
                    e.referrer_host,
                    e.utm_source,
                    e.utm_medium,
                    e.utm_campaign,
                    e.utm_content,
                    e.utm_term,
                    e.channel,
                    e.country,
                    e.device,
                    e.browser,
                    e.os,
                    e.region,
                    e.city,
                    e.host,
                    e.language,
                    e.direct,
                ])?;
            }
            app.flush()?;
        }
        let left = defer && fresh.len() > 0;
        if defer {
            tx.commit()?;
            self.pending.lock().unwrap().extend(fresh);
        } else {
            let mut pending = self.pending.lock().unwrap();
            let mut all = pending.clone();
            all.extend(fresh);
            all.write(&tx)?;
            tx.commit()?;
            *pending = Pending::default();
        }
        drop(touches);
        self.index.apply(events);
        drop(conn);
        Ok(left)
    }

    /// A reader that sees every first pageview written so far.
    pub(super) fn read(&self) -> anyhow::Result<Reader<'_>> {
        // Taking the lock also waits for a background flush that already took the pending rows.
        flush_touches(&mut self.touch_conn.lock().unwrap(), &self.pending)?;
        self.reader()
    }

    /// A reader for queries that do not read `touches` or `first_touches`.
    pub(super) fn reader(&self) -> anyhow::Result<Reader<'_>> {
        let pooled = self.readers.lock().unwrap().pop();
        let conn = match pooled {
            Some(conn) => conn,
            None => {
                let conn = self.conn.lock().unwrap().try_clone()?;
                conn.execute_batch("SET TimeZone = 'UTC'")?;
                conn
            }
        };
        Ok(Reader {
            store: self,
            conn: Some(conn),
        })
    }
}
