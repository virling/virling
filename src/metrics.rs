//! Instance counters, served to admins at /metrics in the Prometheus text format.

use std::fmt::Write;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};

use crate::admin::Admin;
use crate::app::AppState;

#[derive(Default)]
pub struct Metrics {
    /// Responses per status class, 1xx to 5xx.
    responses: [AtomicU64; 5],
    /// Microseconds spent answering requests.
    busy_us: AtomicU64,
    pub events_stored: AtomicU64,
    pub ingest_failures: AtomicU64,
    pub ingest_busy: AtomicU64,
}

/// Counts each response and the time it took.
pub async fn count(
    State(state): State<AppState>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let started = Instant::now();
    let res = next.run(req).await;
    let m = &state.metrics;
    let class = (res.status().as_u16() / 100).clamp(1, 5) as usize - 1;
    m.responses[class].fetch_add(1, Relaxed);
    m.busy_us
        .fetch_add(started.elapsed().as_micros() as u64, Relaxed);
    res
}

fn write(out: &mut String, name: &str, kind: &str, help: &str, rows: &[(&str, String)]) {
    let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} {kind}");
    for (suffix, v) in rows {
        let _ = writeln!(out, "{name}{suffix} {v}");
    }
}

pub async fn serve(State(state): State<AppState>, _admin: Admin) -> Response {
    let m = &state.metrics;
    let n = |v: &AtomicU64| v.load(Relaxed).to_string();
    let mut out = String::new();
    let labels = ["1xx", "2xx", "3xx", "4xx", "5xx"].map(|c| format!("{{class=\"{c}\"}}"));
    let responses: Vec<(&str, String)> = labels
        .iter()
        .zip(&m.responses)
        .map(|(l, v)| (l.as_str(), n(v)))
        .collect();
    let total: u64 = m.responses.iter().map(|v| v.load(Relaxed)).sum();
    write(
        &mut out,
        "virling_http_responses_total",
        "counter",
        "HTTP responses by status class.",
        &responses,
    );
    write(
        &mut out,
        "virling_http_request_duration_seconds",
        "summary",
        "Time spent answering requests.",
        &[
            ("_sum", (m.busy_us.load(Relaxed) as f64 / 1e6).to_string()),
            ("_count", total.to_string()),
        ],
    );
    write(
        &mut out,
        "virling_ingest_events_total",
        "counter",
        "Events stored by ingest.",
        &[("", n(&m.events_stored))],
    );
    write(
        &mut out,
        "virling_ingest_failures_total",
        "counter",
        "Ingest requests whose events could not be stored.",
        &[("", n(&m.ingest_failures))],
    );
    write(
        &mut out,
        "virling_ingest_busy_total",
        "counter",
        "Ingest requests turned away with 503 because every write slot was taken.",
        &[("", n(&m.ingest_busy))],
    );
    if let Some((hits, misses)) = state.events.cache_counts() {
        write(
            &mut out,
            "virling_cache_hits_total",
            "counter",
            "Dashboard reads served from the result cache.",
            &[("", hits.to_string())],
        );
        write(
            &mut out,
            "virling_cache_misses_total",
            "counter",
            "Dashboard reads that went to the event store.",
            &[("", misses.to_string())],
        );
    }
    ([(header::CONTENT_TYPE, "text/plain; version=0.0.4")], out).into_response()
}
