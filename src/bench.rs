//! Times every app page, API endpoint, MCP tool and ingest on a seeded data dir.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration as Elapsed, Instant};

use anyhow::Context;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::macros::date;

use crate::app::{self, AppState, Config};
use crate::cache::Cached;
use crate::events::{DuckStore, EventStore};
use crate::stats::{Dimension, PaymentFilter, Period};
use crate::{api, auth, crypto, demo, mail, sync};

mod runner;
pub use runner::*;

const EMAIL: &str = "bench@virling.local";

#[derive(clap::Args)]
pub struct BenchArgs {
    /// Copies of the demo data when seeding, each with its own visitors and shifted up to a year back
    #[arg(long, default_value_t = 1)]
    scale: u32,
    /// Timed requests per route after the first
    #[arg(long, default_value_t = 20)]
    runs: usize,
    /// File of "route p95_ms" lines; the run fails when a route's p95 is over its budget
    #[arg(long)]
    budgets: Option<PathBuf>,
    /// Read every request from the store, without the result cache
    #[arg(long)]
    no_cache: bool,
    /// Only routes whose name contains this
    #[arg(long)]
    only: Option<String>,
    /// Seconds to read the main dashboard routes while events keep arriving, after the other routes
    #[arg(long, default_value_t = 0)]
    live: u64,
    /// Milliseconds between events during --live
    #[arg(long, default_value_t = 1000)]
    every_ms: u64,
}

/// Routes read during --live, as an open dashboard and its API would.
const LIVE: [&str; 7] = [
    "page.dashboard",
    "page.dashboard.7d",
    "page.dashboard.90d",
    "api.overview.30d",
    "api.breakdown.channel",
    "api.breakdown.page",
    "api.breakdown.country",
];

/// How a route authenticates.
#[derive(Clone, Copy)]
enum Auth {
    Session,
    Key,
    Token,
    None,
}

#[derive(Clone)]
struct Route {
    name: String,
    path: String,
    body: Option<Value>,
    auth: Auth,
    drawer: bool,
    /// Sends a new pageview before each timed request, so every read misses the cache.
    fresh: bool,
    /// Sends this many pageviews at once per run, each from a new visitor, timing every one.
    visitors: usize,
}

fn get(name: &str, path: String, auth: Auth) -> Route {
    Route {
        name: name.into(),
        path,
        body: None,
        auth,
        drawer: false,
        fresh: false,
        visitors: 0,
    }
}

struct Timing {
    name: String,
    cold: f64,
    p50: f64,
    p95: f64,
    max: f64,
}

fn ms(d: Elapsed) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Seeds `dir` with the demo when it is empty, scaled `scale` times.
async fn prepare(dir: &Path, scale: u32) -> anyhow::Result<bool> {
    if dir.join("virling.sqlite").exists() {
        return Ok(false);
    }
    let started = Instant::now();
    demo::data(dir, EMAIL).await?;
    if scale > 1 {
        let conn = duckdb::Connection::open(dir.join("events.duckdb"))?;
        conn.execute_batch(&format!(
            "LOAD icu;
            SET TimeZone = 'UTC';
            CREATE TEMP TABLE e0 AS SELECT * FROM events;
            CREATE TEMP TABLE p0 AS SELECT * FROM payments;
            CREATE TEMP TABLE s0 AS SELECT * FROM subscriptions;
            INSERT INTO events SELECT e0.* REPLACE (
                e0.ts - to_days(CAST(k * 37 % 365 AS INTEGER)) AS ts,
                e0.visitor_id || '-' || k AS visitor_id,
                e0.session_id || '-' || k AS session_id
            ) FROM e0, range(1, {scale}) t(k);
            INSERT INTO payments SELECT p0.* REPLACE (
                p0.ts - to_days(CAST(k * 37 % 365 AS INTEGER)) AS ts,
                p0.provider_payment_id || '-' || k AS provider_payment_id,
                p0.visitor_id || '-' || k AS visitor_id,
                p0.customer_id || '-' || k AS customer_id
            ) FROM p0, range(1, {scale}) t(k);
            INSERT INTO subscriptions SELECT s0.* REPLACE (
                s0.subscription_id || '-' || k AS subscription_id,
                s0.customer_id || '-' || k AS customer_id
            ) FROM s0, range(1, {scale}) t(k);
            CREATE OR REPLACE TABLE events AS SELECT * FROM events ORDER BY ts;
            DROP TABLE touches;
            DROP TABLE first_touches;
            CHECKPOINT;"
        ))?;
    }
    eprintln!(
        "seeded {} at {scale}x in {:.1}s",
        dir.display(),
        started.elapsed().as_secs_f64()
    );
    Ok(true)
}

/// Prints the cache hit rate since `before` and the store reads by kind, slowest total first.
fn report_reads(cached: &Cached<DuckStore>, before: (u64, u64)) {
    let (hits, misses) = cached.counts();
    let (hits, misses) = (hits - before.0, misses - before.1);
    println!(
        "cache: {hits} hits, {misses} misses, {:.1}% hit rate",
        100.0 * hits as f64 / (hits + misses).max(1) as f64
    );
    let mut reads = cached.timings();
    reads.sort_by(|a, b| b.1.iter().sum::<f64>().total_cmp(&a.1.iter().sum()));
    println!(
        "{:<36} {:>9} {:>9} {:>9} {:>9}",
        "store read", "calls", "p50 ms", "p95 ms", "total ms"
    );
    for (kind, mut t) in reads {
        t.sort_by(f64::total_cmp);
        let at = |q: f64| t[((t.len() as f64 * q).ceil() as usize).clamp(1, t.len()) - 1];
        println!(
            "{:<36} {:>9} {:>9.2} {:>9.2} {:>9.1}",
            kind,
            t.len(),
            at(0.5),
            at(0.95),
            t.iter().sum::<f64>()
        );
    }
}

/// "route ms" per line; a trailing * matches a prefix and "*" alone any route; # starts a comment.
fn parse_budgets(text: &str) -> anyhow::Result<Vec<(String, f64)>> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .map(|l| {
            let (name, ms) = l
                .split_once(char::is_whitespace)
                .with_context(|| format!("budget line {l:?} needs a route and milliseconds"))?;
            Ok((name.to_string(), ms.trim().parse()?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn budgets_match_exact_names_before_prefixes() {
        let b = super::parse_budgets("# local\n* 50\napi.* 10\napi.retention 20\n").unwrap();
        assert_eq!(b.len(), 3);
        assert_eq!(b[1], ("api.*".to_string(), 10.0));
    }
}
