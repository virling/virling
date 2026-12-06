//! Plain-text tables and lines for each query result.

use super::*;

/// Columns padded to their widest cell; columns after the first are right-aligned when `right` says so.
fn table(head: &[&str], right: &[bool], rows: &[Vec<String>]) -> String {
    let mut widths: Vec<usize> = head.iter().map(|h| h.chars().count()).collect();
    for row in rows {
        for (i, c) in row.iter().enumerate() {
            widths[i] = widths[i].max(c.chars().count());
        }
    }
    let line = |cells: Vec<&str>| {
        let parts: Vec<String> = cells
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if right.get(i).copied().unwrap_or(false) {
                    format!("{c:>w$}", w = widths[i])
                } else {
                    format!("{c:<w$}", w = widths[i])
                }
            })
            .collect();
        parts.join("  ").trim_end().to_string() + "\n"
    };
    let mut out = line(head.to_vec());
    for row in rows {
        out += &line(row.iter().map(String::as_str).collect());
    }
    out
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "-".into(),
        other => other.to_string(),
    }
}

fn count(v: &Value) -> String {
    v.as_u64().map_or_else(|| "-".into(), group)
}

fn dollars(v: &Value) -> String {
    v.as_f64().map_or_else(|| "-".into(), usd)
}

fn percent(v: &Value) -> String {
    v.as_f64()
        .map_or_else(|| "-".into(), |f| format!("{:.2}%", f * 100.0))
}

fn change(v: &Value) -> String {
    v.as_f64()
        .map_or_else(|| "-".into(), |f| format!("{:+.1}%", f * 100.0))
}

/// "2026-10-15 09:12" from an RFC 3339 UTC time.
fn minute(v: &Value) -> String {
    let s = text(v);
    s.get(..16).map_or(s.clone(), |m| m.replace('T', " "))
}

fn range_line(body: &Value) -> String {
    let r = &body["range"];
    format!(
        "{}  {} to {} ({})\n\n",
        text(&body["site"]),
        text(&r["from"]),
        text(&r["to"]),
        text(&r["timezone"])
    )
}

pub(super) fn sites_table(body: &Value) -> String {
    let rows: Vec<Vec<String>> = body["sites"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| vec![text(&s["domain"]), text(&s["timezone"])])
        .collect();
    if rows.is_empty() {
        return "No sites.\n".into();
    }
    table(&["Site", "Timezone"], &[], &rows)
}

pub(super) fn overview_table(body: &Value) -> String {
    let (c, p, d) = (&body["current"], &body["previous"], &body["change"]);
    type Fmt = fn(&Value) -> String;
    let metrics: [(&str, &str, Fmt); 5] = [
        ("Visitors", "visitors", count),
        ("Revenue", "revenue_usd", dollars),
        ("Payments", "payments", count),
        ("Conversion", "conversion", percent),
        ("Revenue per visitor", "revenue_per_visitor", dollars),
    ];
    let rows: Vec<Vec<String>> = metrics
        .iter()
        .map(|(label, key, f)| vec![label.to_string(), f(&c[key]), f(&p[key]), change(&d[key])])
        .collect();
    let pr = &body["previous_range"];
    let mut out = range_line(body);
    out += &table(
        &["Metric", "Value", "Previous", "Change"],
        &[false, true, true, true],
        &rows,
    );
    out += &format!(
        "\nPrevious period: {} to {}. {} of {} matched a tracked visitor.\n",
        text(&pr["from"]),
        text(&pr["to"]),
        count(&c["matched_payments"]),
        plural(c["payments"].as_u64().unwrap_or(0), "payment")
    );
    out
}

pub(super) fn breakdown_table(body: &Value) -> String {
    let rows: Vec<Vec<String>> = body["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            vec![
                text(&r["label"]),
                count(&r["visitors"]),
                count(&r["payments"]),
                dollars(&r["revenue_usd"]),
                dollars(&r["revenue_per_visitor"]),
            ]
        })
        .collect();
    let mut out = range_line(body);
    if rows.is_empty() {
        return out + "No data in this range.\n";
    }
    let name = text(&body["dimension"]).replace('_', " ");
    let mut head = name.clone();
    head[..1].make_ascii_uppercase();
    out += &table(
        &[&head, "Visitors", "Payments", "Revenue", "Per visitor"],
        &[false, true, true, true, true],
        &rows,
    );
    let total = body["total"].as_u64().unwrap_or(0);
    if total > rows.len() as u64 {
        out += &format!(
            "\nShowing {} of {total} rows. Use --limit for more.\n",
            rows.len()
        );
    }
    out
}

pub(super) fn retention_table(body: &Value, by: &str, limit: usize) -> String {
    let key = match by {
        "referrer" => "referrers",
        "campaign" => "campaigns",
        _ => "channels",
    };
    let all = body[key].as_array().map_or(&[][..], |v| v);
    let rows: Vec<Vec<String>> = all
        .iter()
        .take(limit)
        .map(|r| {
            vec![
                text(&r["label"]),
                count(&r["customers"]),
                count(&r["still_paying"]),
                dollars(&r["net_ltv_usd"]),
                dollars(&r["avg_ltv_usd"]),
                percent(&r["refund_rate"]),
                percent(&r["churn_30d"]),
            ]
        })
        .collect();
    let mut out = range_line(body);
    if let Some(h) = body["headline"].as_str() {
        out += &format!("{h}\n\n");
    }
    if rows.is_empty() {
        return out + "No customers acquired in this range.\n";
    }
    let mut head = by.to_string();
    head[..1].make_ascii_uppercase();
    out += &table(
        &[
            &head,
            "Customers",
            "Still paying",
            "Net LTV",
            "Avg LTV",
            "Refund rate",
            "30-day churn",
        ],
        &[false, true, true, true, true, true, true],
        &rows,
    );
    if all.len() > rows.len() {
        out += &format!(
            "\nShowing {} of {} rows. Use --limit for more.\n",
            rows.len(),
            all.len()
        );
    }
    if body["day_one"].as_bool() == Some(true) {
        out += &format!(
            "\nOnly {} of payments so far. LTV needs about {} days to mean much; refunds and churn count now.\n",
            plural(body["days_of_data"].as_u64().unwrap_or(0), "day"),
            crate::retention::LTV_DAYS
        );
    }
    out
}

fn payment_amount(p: &Value) -> String {
    match (p["amount"].as_i64(), p["currency"].as_str()) {
        (Some(a), Some(c)) => native(a, c),
        _ => "-".into(),
    }
}

pub(super) fn payments_table(body: &Value) -> String {
    let rows: Vec<Vec<String>> = body["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            let t = &p["touch"];
            vec![
                minute(&p["ts"]),
                payment_amount(p),
                dollars(&p["net_usd"]),
                if t.is_null() {
                    "Unattributed".into()
                } else {
                    text(&t["source"])
                },
                text(&t["campaign"]),
                text(&p["status"]),
                text(&p["visitor"]),
            ]
        })
        .collect();
    let mut out = range_line(body);
    if rows.is_empty() {
        return out + "No payments in this range.\n";
    }
    out += &table(
        &[
            "Time (UTC)",
            "Amount",
            "Net USD",
            "Source",
            "Campaign",
            "Status",
            "Visitor",
        ],
        &[false, true, true],
        &rows,
    );
    let (total, offset) = (
        body["total"].as_u64().unwrap_or(0),
        body["offset"].as_u64().unwrap_or(0),
    );
    let last = offset + rows.len() as u64;
    out += &format!("\nPayments {}-{last} of {total}.", offset + 1);
    if last < total {
        out += &format!(" Next page: --offset {last}");
    }
    out + "\n"
}

fn step_line(s: &Value) -> String {
    let at = text(&s["ts"]);
    let at = at.get(11..16).unwrap_or("");
    let what = match s["type"].as_str() {
        Some("page") => {
            let secs = s["secs"]
                .as_i64()
                .map(|n| format!(" ({}m {}s)", n / 60, n % 60))
                .unwrap_or_default();
            format!("page     {}{secs}", text(&s["path"]))
        }
        Some("goal") => format!("goal     {}", text(&s["name"])),
        Some("exit") => match s["link"].as_str() {
            Some(link) => format!("exit     {} -> {link}", text(&s["page"])),
            None => format!("exit     {}", text(&s["page"])),
        },
        Some("payment") => format!("payment  {}", payment_line(s)),
        _ => text(&s["type"]),
    };
    format!("  {at}  {what}\n")
}

fn payment_line(p: &Value) -> String {
    let renewal = if p["is_renewal"].as_bool() == Some(true) {
        ", renewal"
    } else {
        ""
    };
    format!(
        "{} ({}, {}{renewal})",
        payment_amount(p),
        text(&p["provider"]),
        text(&p["status"])
    )
}

pub(super) fn visitor_table(body: &Value) -> String {
    let mut out = format!(
        "Visitor {} on {} ({}, {}, {})\n\n",
        text(&body["visitor_id"]),
        text(&body["site"]),
        text(&body["country"]),
        text(&body["browser"]),
        text(&body["device"])
    );
    for e in body["entries"].as_array().into_iter().flatten() {
        match e["type"].as_str() {
            Some("visit") => {
                let channel = text(&e["channel"]);
                let source = text(&e["source"]);
                let from = if source == channel {
                    source
                } else {
                    format!("{source} ({channel})")
                };
                let campaign = e["campaign"]
                    .as_str()
                    .map(|c| format!(", campaign {c}"))
                    .unwrap_or_default();
                out += &format!(
                    "{} UTC  Visit from {from}{campaign}, {}\n",
                    minute(&e["start"]),
                    plural(e["pageviews"].as_u64().unwrap_or(0), "page")
                );
                for s in e["steps"].as_array().into_iter().flatten() {
                    out += &step_line(s);
                }
            }
            _ => {
                out += &format!("{} UTC  Payment {}\n", minute(&e["ts"]), payment_line(e));
            }
        }
    }
    let pays = body["payments"].as_array().map_or(&[][..], |v| v);
    let net: f64 = pays.iter().filter_map(|p| p["net_usd"].as_f64()).sum();
    out += &format!(
        "\nPaid {} in {}.\n",
        usd(net),
        plural(pays.len() as u64, "payment")
    );
    out
}
