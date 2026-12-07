//! The per-site index cache and its time zone bounds.

use super::*;

/// Top source names per channel, as the report shows them.
pub fn top_sources(mut rows: Vec<(String, String, u64)>) -> Vec<(String, Vec<String>)> {
    rows.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(b.2.cmp(&a.2))
            .then_with(|| a.1.cmp(&b.1))
    });
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for (channel, host, _) in rows {
        if out.last().is_none_or(|(c, _)| *c != channel) {
            out.push((channel, Vec::new()));
        }
        let names = &mut out.last_mut().unwrap().1;
        let name = source_name(&host);
        if names.len() < 3 && !names.contains(&name) {
            names.push(name);
        }
    }
    out
}

enum Slot {
    /// Events written while the index is read, applied once it is ready.
    Loading(Vec<Event>),
    Ready(Arc<RwLock<SiteIndex>>, usize),
    /// The site's data does not fit the index; reads use SQL.
    Unfit,
}

/// Site indexes kept in memory under a byte budget, least recently used dropped first.
pub struct Indexes {
    slots: Mutex<HashMap<String, (Slot, Instant)>>,
    cap: usize,
    /// Sites whose payments changed since the index read them.
    stale_payments: Mutex<HashSet<String>>,
    /// Sites whose index must be dropped once it finishes loading, because rows were removed meanwhile.
    discard: Mutex<HashSet<String>>,
    /// Held by writers from commit until their events are applied, and by a load while its snapshot starts.
    gate: Mutex<()>,
    /// Background loads still running, joined before the store closes.
    loads: Mutex<Vec<std::thread::JoinHandle<()>>>,
    /// Reading card sums, dropped with the index's payments.
    pub reading: crate::reading::Kept,
}

impl Indexes {
    pub fn new(cap: usize) -> Self {
        Indexes {
            slots: Mutex::default(),
            cap,
            stale_payments: Mutex::default(),
            discard: Mutex::default(),
            gate: Mutex::default(),
            loads: Mutex::default(),
            reading: Default::default(),
        }
    }

    /// Waits for background loads, so no query runs while the process exits.
    pub fn join_loads(&self) {
        for load in std::mem::take(&mut *self.loads.lock().unwrap()) {
            let _ = load.join();
        }
    }

    /// The site's index when loaded; otherwise starts loading it in the background and returns None.
    pub fn get(
        self: &Arc<Self>,
        site_id: &str,
        conn: impl FnOnce() -> anyhow::Result<Connection>,
    ) -> anyhow::Result<Option<Arc<RwLock<SiteIndex>>>> {
        if self.cap == 0 {
            return Ok(None);
        }
        let mut slots = self.slots.lock().unwrap();
        match slots.get_mut(site_id) {
            Some((Slot::Ready(ix, _), used)) => {
                *used = Instant::now();
                let ix = ix.clone();
                drop(slots);
                self.fresh(site_id, ix, conn)
            }
            Some(_) => Ok(None),
            None => {
                slots.insert(
                    site_id.to_string(),
                    (Slot::Loading(Vec::new()), Instant::now()),
                );
                drop(slots);
                let (this, site, conn) = (self.clone(), site_id.to_string(), conn()?);
                let load = std::thread::spawn(move || {
                    if let Err(err) = this.load(&site, &conn) {
                        tracing::error!(%err, site_id = site, "loading the session index failed");
                        this.slots.lock().unwrap().remove(&site);
                    }
                });
                let mut loads = self.loads.lock().unwrap();
                loads.retain(|l| !l.is_finished());
                loads.push(load);
                Ok(None)
            }
        }
    }

    /// Reads the site into memory now, replacing any slot it has.
    pub fn load(&self, site_id: &str, conn: &Connection) -> anyhow::Result<()> {
        let started = Instant::now();
        self.slots
            .lock()
            .unwrap()
            .entry(site_id.to_string())
            .or_insert((Slot::Loading(Vec::new()), Instant::now()));
        self.stale_payments.lock().unwrap().remove(site_id);
        // The snapshot starts while no write commits, so pending holds exactly the events it misses.
        let loaded = SiteIndex::load(conn, site_id, || {
            let _gate = self.gate.lock().unwrap();
            conn.execute_batch("BEGIN TRANSACTION")?;
            conn.query_row("SELECT count(*) FROM events WHERE false", [], |r| {
                r.get::<_, i64>(0)
            })?;
            if let Some((Slot::Loading(pending), _)) = self.slots.lock().unwrap().get_mut(site_id) {
                pending.clear();
            }
            Ok(())
        })?;
        let mut slots = self.slots.lock().unwrap();
        let pending = match slots.remove(site_id) {
            Some((Slot::Loading(p), _)) => p,
            _ => Vec::new(),
        };
        if self.discard.lock().unwrap().remove(site_id) {
            return Ok(());
        }
        let fit = loaded.map(|mut ix| {
            ix.apply(&pending);
            ix
        });
        let Some(ix) = fit.filter(|ix| !ix.broken && ix.bytes() <= self.cap) else {
            tracing::warn!(
                site_id,
                "site data does not fit the session index; reading from SQL"
            );
            slots.insert(site_id.to_string(), (Slot::Unfit, Instant::now()));
            return Ok(());
        };
        let bytes = ix.bytes();
        if bytes > self.cap / 5 * 4 {
            tracing::warn!(
                site_id,
                mb = bytes / 1_000_000,
                budget_mb = self.cap / 1_000_000,
                "site index is over 80% of VIRLING_INDEX_MB; past it, reads fall back to SQL"
            );
        }
        let mut used: usize = slots
            .values()
            .map(|(s, _)| if let Slot::Ready(_, b) = s { *b } else { 0 })
            .sum();
        while used + bytes > self.cap {
            let Some(oldest) = slots
                .iter()
                .filter(|(_, (s, _))| matches!(s, Slot::Ready(..)))
                .min_by_key(|(_, (_, t))| *t)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some((Slot::Ready(_, b), _)) = slots.remove(&oldest) {
                used -= b;
                tracing::info!(site_id = oldest, "evicted session index");
            }
        }
        tracing::info!(
            site_id,
            mb = bytes / 1_000_000,
            ms = started.elapsed().as_millis() as u64,
            "loaded session index"
        );
        slots.insert(
            site_id.to_string(),
            (
                Slot::Ready(Arc::new(RwLock::new(ix)), bytes),
                Instant::now(),
            ),
        );
        Ok(())
    }

    fn fresh(
        &self,
        site_id: &str,
        ix: Arc<RwLock<SiteIndex>>,
        conn: impl FnOnce() -> anyhow::Result<Connection>,
    ) -> anyhow::Result<Option<Arc<RwLock<SiteIndex>>>> {
        if ix.read().unwrap().broken {
            self.slots.lock().unwrap().remove(site_id);
            return Ok(None);
        }
        if self.stale_payments.lock().unwrap().remove(site_id) {
            let conn = conn()?;
            ix.write().unwrap().load_payments(&conn, site_id)?;
        }
        Ok(Some(ix))
    }

    /// Adds stored events to loaded or loading indexes.
    pub fn apply(&self, events: &[Event]) {
        let mut by_site: HashMap<&str, Vec<Event>> = HashMap::new();
        for e in events {
            by_site.entry(&e.site_id).or_default().push(e.clone());
        }
        let mut ready = Vec::new();
        {
            let mut slots = self.slots.lock().unwrap();
            for (site, list) in by_site {
                match slots.get_mut(site) {
                    Some((Slot::Loading(pending), _)) => pending.extend(list),
                    Some((Slot::Ready(ix, _), _)) => ready.push((ix.clone(), list)),
                    _ => {}
                }
            }
        }
        for (ix, list) in ready {
            ix.write().unwrap().apply(&list);
        }
    }

    /// The site's index when loaded and whole, without starting a load.
    pub fn ready(&self, site_id: &str) -> Option<Arc<RwLock<SiteIndex>>> {
        match self.slots.lock().unwrap().get(site_id) {
            Some((Slot::Ready(ix, _), _)) if !ix.read().unwrap().broken => Some(ix.clone()),
            _ => None,
        }
    }

    /// Drops the site's index after rows were removed; one still loading is dropped when it finishes.
    pub fn forget(&self, site_id: &str) {
        self.reading.forget(site_id);
        self.stale_payments.lock().unwrap().remove(site_id);
        let mut slots = self.slots.lock().unwrap();
        if matches!(slots.get(site_id), Some((Slot::Loading(_), _))) {
            self.discard.lock().unwrap().insert(site_id.to_string());
        } else {
            slots.remove(site_id);
        }
    }

    /// Whether any site's index is being read from a snapshot.
    pub fn loading(&self) -> bool {
        self.slots
            .lock()
            .unwrap()
            .values()
            .any(|(s, _)| matches!(s, Slot::Loading(_)))
    }

    pub fn unfit(&self, site_id: &str) -> bool {
        self.cap == 0
            || matches!(
                self.slots.lock().unwrap().get(site_id),
                Some((Slot::Unfit, _))
            )
    }

    pub fn gate(&self) -> std::sync::MutexGuard<'_, ()> {
        self.gate.lock().unwrap()
    }

    pub fn payments_changed(&self, site_id: &str) {
        self.reading.forget(site_id);
        self.stale_payments
            .lock()
            .unwrap()
            .insert(site_id.to_string());
    }
}

impl Zones {
    /// UTC micros of [lo, hi) for a period, as BOUNDS computes them.
    pub fn bounds(&self, conn: &Connection, p: &Period) -> anyhow::Result<(i64, i64)> {
        let key = (p.tz.clone(), p.from, p.to);
        if let Some(b) = self.bounds.lock().unwrap().get(&key) {
            return Ok(*b);
        }
        let b: (i64, i64) = conn.query_row(
            "SELECT epoch_us(timezone(?, CAST(? AS DATE)::TIMESTAMP)),
                epoch_us(timezone(?, (CAST(? AS DATE) + 1)::TIMESTAMP))",
            params![p.tz, p.from.to_string(), p.tz, p.to.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        self.bounds.lock().unwrap().insert(key, b);
        Ok(b)
    }
}
