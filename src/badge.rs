//! An embeddable badge with a public dashboard's top channels by revenue, linked from READMEs and footers.

use std::fmt::Write;

use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use time::{Duration, OffsetDateTime};

use crate::app::AppState;
use crate::chart::esc;
use crate::dashboard::{blocking, money};
use crate::stats::{BreakdownRow, Dimension, Period};

/// Channels drawn on the badge.
const SHOWN: usize = 3;

/// Labels longer than this are cut so the values keep their column.
const LABEL: usize = 16;

/// The top channels by revenue and the revenue of every channel together.
fn top(rows: &[BreakdownRow]) -> (Vec<(String, f64)>, f64) {
    let mut paid: Vec<(String, f64)> = rows
        .iter()
        .filter(|r| !r.unattributed && r.revenue_usd > 0.0)
        .map(|r| (r.label.clone(), r.revenue_usd))
        .collect();
    paid.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let total = paid.iter().map(|c| c.1).sum();
    paid.truncate(SHOWN);
    (paid, total)
}

/// A 320 pixel wide badge; with `hide` it shows shares only, never amounts.
fn draw(rows: &[(String, f64)], total: f64, hide: bool) -> String {
    let font = "font-family=\"-apple-system, 'Segoe UI', Helvetica, Arial, sans-serif\"";
    let height = 62 + 22 * rows.len().max(1);
    let mut s = String::new();
    let _ = write!(
        s,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="320" height="{height}" viewBox="0 0 320 {height}" {font} role="img" aria-label="Revenue by channel, last 30 days"><rect x="0.5" y="0.5" width="319" height="{h}" rx="8" fill="#ffffff" stroke="#e4e4df"/><text x="14" y="26" font-size="13" font-weight="700" fill="#0e1116">Revenue by channel</text><text x="306" y="26" font-size="11" fill="#6b717c" text-anchor="end">Last 30 days</text>"##,
        h = height - 1,
    );
    if rows.is_empty() {
        let _ = write!(
            s,
            r##"<text x="14" y="52" font-size="12" fill="#6b717c">No revenue in the last 30 days yet.</text>"##
        );
    }
    let max = rows.first().map_or(1.0, |r| r.1);
    for (i, (label, revenue)) in rows.iter().enumerate() {
        let y = 52 + 22 * i;
        let label: String = if label.chars().count() > LABEL {
            label.chars().take(LABEL - 1).collect::<String>() + "…"
        } else {
            label.clone()
        };
        let share = revenue / total * 100.0;
        let value = if hide {
            format!("{share:.0}%")
        } else {
            money(*revenue)
        };
        let width = (revenue / max * 90.0).max(3.0);
        let _ = write!(
            s,
            r##"<text x="14" y="{y}" font-size="12" fill="#0e1116">{label}</text><rect x="130" y="{ry}" width="90" height="8" rx="2" fill="#efefeb"/><rect x="130" y="{ry}" width="{width:.0}" height="8" rx="2" fill="#e8471c"/><text x="306" y="{y}" font-size="12" font-weight="600" fill="#0e1116" text-anchor="end">{value}</text>"##,
            ry = y - 8,
            label = esc(&label),
        );
    }
    let _ = write!(
        s,
        r##"<text x="306" y="{}" font-size="10" fill="#6b717c" text-anchor="end">Measured with Virling</text></svg>"##,
        height - 12
    );
    s
}

/// `/share/{domain}/badge.svg`: a 404 unless the owner turned the public dashboard on.
pub async fn image(State(state): State<AppState>, Path(domain): Path<String>) -> Response {
    let row: Result<Option<(String, String, bool)>, _> = sqlx::query_as(
        "SELECT id, timezone, public_hide_revenue FROM sites WHERE domain = ? AND public_dashboard = 1 AND sample_data = 0",
    )
    .bind(&domain)
    .fetch_optional(&state.db)
    .await;
    let (id, tz, hide) = match row {
        Ok(Some(r)) => r,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let store = state.events.clone();
    let rows = blocking(move || {
        let today = OffsetDateTime::now_utc()
            .to_offset(store.utc_offset(&tz)?)
            .date();
        let p = Period {
            from: today - Duration::days(29),
            to: today,
            tz,
        };
        store.breakdown(&id, &p, Dimension::Channel)
    })
    .await;
    let rows = match rows {
        Ok(r) => r,
        Err(code) => return code.into_response(),
    };
    let (shown, total) = top(&rows);
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; style-src 'unsafe-inline'; sandbox",
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        draw(&shown, total, hide),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(label: &str, revenue: f64) -> BreakdownRow {
        BreakdownRow {
            key: Some(label.to_lowercase()),
            label: label.into(),
            unattributed: false,
            visitors: 10,
            payments: 1,
            customers: 1,
            refunded: 0,
            revenue_usd: revenue,
            revenue_per_visitor: None,
            avg_visit_secs: None,
        }
    }

    #[test]
    fn keeps_the_top_three_and_shares_of_all_revenue() {
        let mut rows = vec![
            row("AI", 100.0),
            row("Organic search", 500.0),
            row("Referral", 200.0),
            row("Communities", 200.0),
            row("Free", 0.0),
        ];
        rows.push(BreakdownRow {
            unattributed: true,
            ..row("Unattributed", 900.0)
        });
        let (shown, total) = top(&rows);
        assert_eq!(total, 1000.0);
        let names: Vec<&str> = shown.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(names, ["Organic search", "Communities", "Referral"]);
        let open = draw(&shown, total, false);
        assert!(open.contains(">$500<") && !open.contains('%'));
        let hidden = draw(&shown, total, true);
        assert!(hidden.contains(">50%<") && hidden.contains(">20%<"));
        assert!(!hidden.contains('$'));
        assert!(draw(&[], 0.0, false).contains("No revenue"));
    }
}
