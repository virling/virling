//! Dashboard filter params: the store filter they build and how their chips read.

use super::*;

/// The Filter for dashboard filter params; a source name matches each of its referrer hosts.
pub(in crate::dashboard) fn filter_of(
    store: &dyn crate::events::EventStore,
    id: &str,
    pq: &Period,
    wanted: &[(&'static str, String)],
) -> anyhow::Result<Filter> {
    let mut f = Filter::default();
    for (k, v) in wanted {
        let col = FILTERS
            .iter()
            .find(|x| x.0 == *k)
            .map(|x| x.1)
            .unwrap_or("");
        match *k {
            "viewed" => f.viewed = Some(v.clone()),
            "visit" => f.returning = Some(v == "returning"),
            "plan" => f.plan = Some(v.clone()),
            "spent_over" | "spent_under" => {
                let Some(usd) = v.parse::<f64>().ok().filter(|x| x.is_finite() && *x >= 0.0) else {
                    continue;
                };
                let (over, under) = f.spent.unwrap_or((0.0, None));
                f.spent = Some(if *k == "spent_over" {
                    (usd, under)
                } else {
                    (over, Some(usd))
                });
            }
            _ => {}
        }
        if col.is_empty() {
            continue;
        }
        let (not, v) = match v.strip_prefix('!') {
            Some(rest) => (true, &rest.to_string()),
            None => (false, v),
        };
        let vals: Vec<Option<String>> = if *k == "source" {
            let mut hosts: Vec<Option<String>> = store
                .visitor_facets(id, pq)?
                .sources
                .into_iter()
                .filter_map(|(_, h, _)| h)
                .filter(|h| source_domain(h) == *v)
                .map(Some)
                .collect();
            hosts.dedup();
            if hosts.is_empty() {
                hosts.push(Some(v.clone()));
            }
            hosts
        } else if v == "(none)" {
            vec![None]
        } else {
            vec![Some(v.clone())]
        };
        if not {
            f.except.push((col, vals));
        } else {
            f.first.push((col, vals));
        }
    }
    Ok(f)
}

/// What a filter param is called on its chip.
pub(super) fn field_name(key: &str) -> &'static str {
    match key {
        "channel" => "Channel",
        "source" => "Source",
        "campaign" => "Campaign",
        "keyword" => "Search term",
        "page" => "Landing page",
        "viewed" => "Viewed",
        "country" => "Country",
        "city" => "City",
        "language" => "Language",
        "device" => "Device",
        "browser" => "Browser",
        "os" => "OS",
        "plan" => "Plan",
        "visit" => "Visit",
        "spent_over" | "spent_under" => "Spent",
        _ => "Direct",
    }
}

pub(super) fn chip_view(key: &str, value: &str) -> (String, String) {
    if let Some(rest) = value.strip_prefix('!') {
        let (icon, label) = chip_view(key, rest);
        return (icon, format!("not {label}"));
    }
    let none = value == "(none)";
    match key {
        "channel" | "source" => (icons::source(value, 16), value.to_string()),
        "campaign" if none => (
            icons::glyph("paid", 16, "var(--ink-2)"),
            "No campaign".into(),
        ),
        "campaign" => (icons::glyph("paid", 16, "var(--ink-2)"), value.to_string()),
        "keyword" if none => (
            icons::glyph("search", 16, "var(--ink-2)"),
            "No search term".into(),
        ),
        "keyword" => (
            icons::glyph("search", 16, "var(--ink-2)"),
            value.to_string(),
        ),
        "page" => (
            icons::glyph("page", 16, "var(--ink-2)"),
            format!("Landed on {value}"),
        ),
        "viewed" => (
            icons::glyph("page", 16, "var(--ink-2)"),
            format!("Viewed {value}"),
        ),
        "country" => (icons::flag(value), icons::country(value)),
        "city" => (icons::glyph("pin", 16, "var(--ink-2)"), value.to_string()),
        "language" => (cards::language_icon(value), cards::language_name(value)),
        "device" => (icons::device(value), value.to_string()),
        "direct" => (
            icons::glyph("direct", 16, "var(--ink-2)"),
            value.to_string(),
        ),
        "visit" => (
            icons::glyph("calendar", 16, "var(--ink-2)"),
            if value == "returning" {
                "Returning".into()
            } else {
                "First visit".into()
            },
        ),
        "spent_over" | "spent_under" => (
            icons::glyph("paid", 16, "var(--ink-2)"),
            format!(
                "{} {}",
                if key == "spent_over" { "over" } else { "under" },
                value
                    .parse()
                    .map(money)
                    .unwrap_or_else(|_| value.to_string())
            ),
        ),
        "plan" => (
            icons::glyph("paid", 16, "var(--ink-2)"),
            format!("Bought {value}"),
        ),
        _ => (icons::ua(value), value.to_string()),
    }
}
