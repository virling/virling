//! The header of every view: matched payments, the range, filter chips, quick views and segments.

use super::data::Loaded;
use super::filters::{chip_view, field_name};
use super::matching::matching;
use super::*;

/// The page with its header filled in and every view still empty.
pub(super) fn page(
    h: &Here<'_>,
    loaded: &Loaded,
    saved_segments: &[super::super::segments::Segment],
    mut shell: Shell,
) -> DashboardPage {
    let &Here {
        site,
        today,
        first_day,
        picked,
        view,
        public,
        window_days,
        providers,
        syncing,
        filters,
        base,
        raw,
        ..
    } = h;
    let (split, cur) = (&loaded.split, &loaded.overview.current);
    let href = |set: &[(&str, &str)]| h.href(set);
    let filter_href = |set: &[(&'static str, String)]| h.filter_href(set);
    let site_url = |page: &str| sites::app_path(&site.domain, page);
    let chips: Vec<FilterChip> = filters
        .iter()
        .map(|(k, v)| FilterChip {
            field: field_name(k),
            label: match *k {
                "page" | "viewed" if !v.starts_with('!') => v.clone(),
                _ => chip_view(k, v).1,
            },
            href: href(&[(k, "")]),
        })
        .collect();
    let cleared: Vec<(&'static str, String)> =
        FILTERS.iter().map(|(k, _)| (*k, String::new())).collect();
    let quick: Vec<Opt> = [
        ("Everyone", None),
        ("Paying customers", Some(("spent_over", "0"))),
        ("New visitors", Some(("visit", "new"))),
        ("AI visitors", Some(("channel", "AI"))),
    ]
    .into_iter()
    .map(|(label, f)| {
        let mut set = cleared.clone();
        set.extend(f.map(|(k, v)| (k, v.to_string())));
        Opt {
            label: label.into(),
            href: filter_href(&set),
            on: match f {
                None => filters.is_empty(),
                Some((k, v)) => matches!(filters, [(a, b)] if *a == k && b == v),
            },
            count: String::new(),
        }
    })
    .collect();
    let clear_href = if filters.is_empty() {
        String::new()
    } else {
        filter_href(&cleared)
    };
    let segments: Vec<Opt> = saved_segments
        .iter()
        .map(|sg| {
            let mut set = cleared.clone();
            set.extend(sg.filters.iter().cloned());
            Opt {
                label: sg.name.clone(),
                href: filter_href(&set),
                on: sg.filters == filters,
                count: String::new(),
            }
        })
        .collect();
    let segment_id = saved_segments
        .iter()
        .find(|sg| sg.filters == filters)
        .map(|sg| sg.id.clone())
        .unwrap_or_default();
    let mut segment_fields = picked.params();
    if !view.is_empty() {
        segment_fields.push(("view", view.into()));
    }
    let range_fields = segment_fields.clone();
    segment_fields.extend(filters.iter().cloned());
    let rules = filters
        .iter()
        .zip(&chips)
        .map(|((k, v), c)| (*k, c.field, v.clone(), c.label.clone()))
        .collect();
    let visitors_href = match filters {
        [(k @ ("channel" | "source"), v)] => {
            let mut set: Vec<(&str, String)> = picked
                .params()
                .into_iter()
                .map(|(k, v)| (k, encode(&v)))
                .collect();
            set.push((k, encode(v)));
            let set: Vec<(&str, &str)> = set.iter().map(|(k, v)| (*k, v.as_str())).collect();
            super::super::href(&site_url("visitors"), &set)
        }
        _ => String::new(),
    };
    shell.usage = picked.usage(cur.visitors);
    shell.keep = picked.query();
    if view == "goals" {
        shell.nav = "goals";
    }
    let mut page = DashboardPage {
        title: "Dashboard",
        view,
        live_href: href(&[("view", "visitors"), ("vtab", "")]),
        matching: matching(
            split,
            (!providers.is_empty()).then_some(syncing),
            &site.domain,
            window_days,
        ),
        show_match: false,
        range: RangeMenu {
            vs_form: view.is_empty() && public.is_none(),
            ..picked.menu(today, first_day, base, raw)
        },
        quick,
        chips,
        clear_href,
        fields: Vec::new(),
        segments,
        segment_id,
        segment_fields,
        rules,
        range_fields,
        visitors_href,
        privacy: site.cookieless,
        waiting: None,
        setup: None,
        insight: None,
        worth: Vec::new(),
        kpis: Vec::new(),
        earlier: String::new(),
        unmatched: String::new(),
        trend: Vec::new(),
        trend_on: false,
        charts: Vec::new(),
        chart_tabs: Vec::new(),
        cards: Vec::new(),
        ai: None,
        profit: None,
        topay: None,
        reading: None,
        speed: None,
        almost: None,
        verdicts: Vec::new(),
        why: None,
        goals: None,
        goal_card: None,
        customers: None,
        visitors: None,
        payments: None,
        retention: None,
        shell,
    };
    page.show_match = page.matching.connected || page.shell.revenue;
    if !site.track_revenue && !page.matching.connected {
        page.quick.retain(|o| o.label != "Paying customers");
    }
    page
}
