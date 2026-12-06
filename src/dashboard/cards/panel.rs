//! Card panels and the fields of the filter popup.

use super::*;

#[allow(clippy::too_many_arguments)]
fn panel(
    key: &str,
    tab: Tab,
    rows: &[BreakdownRow],
    kids: &[BreakdownRow],
    base: &Base,
    on: bool,
    filter_href: &FilterHref,
    empty: (&'static str, &'static str),
) -> Panel {
    if tab == Tab::Hour {
        let (visitors, revenue) = cells_of(rows);
        let any = visitors.iter().flatten().any(|n| *n > 0);
        return Panel {
            on,
            timed: false,
            head: tab.head(),
            rows: Vec::new(),
            refunds: false,
            revenue: false,
            openable: false,
            foot: tab.foot().into(),
            new_link: String::new(),
            share: String::new(),
            note: String::new(),
            empty,
            grid: any.then(|| heat(&visitors, &revenue, base)),
        };
    }
    let mut items: Vec<Item> = rows
        .iter()
        .filter(|r| {
            !r.unattributed && (r.key.is_some() || matches!(tab, Tab::Campaign | Tab::Keyword))
        })
        .filter(|r| r.visitors > 0 || r.revenue_usd > 0.0)
        .map(|r| item(tab, r))
        .collect();
    let total = items.len();
    if tab == Tab::Weekday {
        items = whole_week(items);
    } else {
        // The "none" row of campaigns and keywords goes last.
        items.sort_by_key(|i| i.row.key.is_none());
        items.truncate(LISTED);
    }
    let refunds = !base.hide
        && matches!(
            tab,
            Tab::Channel | Tab::Source | Tab::Campaign | Tab::Keyword
        )
        && items.iter().any(|i| i.row.payments > 0);
    let nested: Vec<Vec<Item>> = items
        .iter()
        .map(|i| {
            if tab.kids().is_some() {
                kid_items(tab, i, kids)
            } else {
                Vec::new()
            }
        })
        .collect();
    let mut rows: Vec<BarRow> = items
        .iter()
        .zip(nested)
        .enumerate()
        .map(|(n, (i, ks))| {
            let mut row = bar(i, base, false, filter_href(&i.filter), format!("{key}-{n}"));
            row.more = n >= SHOWN;
            if refunds {
                row.refund = refund_rate(&i.row);
            }
            if matches!(tab, Tab::Channel | Tab::Landing | Tab::Before | Tab::Money) {
                row.icon.clear();
            }
            if matches!(tab, Tab::Channel | Tab::Landing) {
                row.logos = ks
                    .iter()
                    .filter_map(|k| icons::logo(&k.name, 16))
                    .take(3)
                    .collect();
                if !row.logos.is_empty() {
                    row.others = ks.len() - row.logos.len();
                }
            }
            if row.sub.is_empty() && !ks.is_empty() {
                row.sub = match tab {
                    Tab::Country if ks.len() > 1 => format!("{} cities", ks.len()),
                    _ => ks
                        .iter()
                        .take(3)
                        .map(|k| match tab {
                            Tab::Channel | Tab::Landing => source_name(&k.name),
                            _ => k.name.clone(),
                        })
                        .collect::<Vec<_>>()
                        .join(", "),
                };
            }
            if ks.len() > 1 || (ks.len() == 1 && ks[0].name != i.name) {
                row.kids = ks
                    .iter()
                    .map(|k| {
                        let mut kid = bar(k, base, true, filter_href(&k.filter), String::new());
                        if refunds {
                            kid.refund = refund_rate(&k.row);
                        }
                        kid
                    })
                    .collect();
            }
            row
        })
        .collect();
    let top = rows.iter().map(|r| r.share).fold(0.0, f64::max);
    if top > 0.0 {
        for r in &mut rows {
            r.share = r.share / top * 100.0;
            for k in &mut r.kids {
                k.share = (k.share / top * 100.0).min(100.0);
            }
        }
    }
    let foot = match tab {
        Tab::Source | Tab::City | Tab::Language if total > LISTED => {
            format!("Top {LISTED} of {total}. {}", tab.foot())
        }
        _ if rows.is_empty() => String::new(),
        _ if base.visitors < 100 => "Early numbers. They settle after about 100 visitors.".into(),
        _ => tab.foot().into(),
    };
    Panel {
        on,
        timed: tab == Tab::Channel,
        head: tab.head(),
        openable: rows.iter().any(|r| !r.kids.is_empty()),
        refunds,
        revenue: items.iter().any(|i| i.row.revenue_usd > 0.0),
        rows,
        foot,
        new_link: String::new(),
        share: String::new(),
        note: String::new(),
        empty,
        grid: None,
    }
}

/// Builds one card with a panel per tab; `data` holds each tab's rows and nested rows, in tab order.
pub fn card(
    pick: &Pick,
    data: &[(Vec<BreakdownRow>, Vec<BreakdownRow>)],
    base: &Base,
    tabs_base: &str,
    params: &[(&str, &str)],
    filter_href: &FilterHref,
) -> TabCard {
    let spec = pick.spec;
    let mut card = TabCard {
        key: spec.key,
        title: spec.title,
        label: spec.label,
        tabs: spec
            .tabs
            .iter()
            .enumerate()
            .map(|(i, (k, name, _))| Opt {
                label: name.to_string(),
                href: format!(
                    "{}#{}",
                    link(
                        tabs_base,
                        params,
                        &[(spec.key, if i == 0 { "" } else { k })]
                    ),
                    spec.key
                ),
                on: i == pick.tab,
                count: String::new(),
            })
            .collect(),
        panels: spec
            .tabs
            .iter()
            .zip(data)
            .enumerate()
            .map(|(i, ((k, _, tab), (rows, kids)))| {
                let empty = match tab {
                    Tab::Country if base.visitors > 0 => (
                        "No countries for these visits",
                        "Countries come from your proxy's country header, such as cf-ipcountry from Cloudflare, or the browser's time zone.",
                    ),
                    Tab::City if base.visitors > 0 => (
                        "No cities for these visits",
                        "Cities come from your proxy's location headers. On Cloudflare, turn on the Add visitor location headers Managed Transform.",
                    ),
                    Tab::Before | Tab::Money => (
                        "No payments matched to visits yet",
                        "Pages people view before paying will show here.",
                    ),
                    _ => spec.empty,
                };
                panel(
                    &format!("{}-{k}", spec.key),
                    *tab,
                    rows,
                    kids,
                    base,
                    i == pick.tab,
                    filter_href,
                    empty,
                )
            })
            .collect(),
    };
    let hours = spec.tabs.iter().position(|t| t.2 == Tab::Hour);
    if let Some((rows, _)) = hours.and_then(|i| data.get(i)) {
        let best = best_hours(rows);
        if !best.is_empty() {
            for p in &mut card.panels {
                p.foot = format!("{best} (site time)");
            }
        }
    }
    card
}

/// Shows tracked links by name in the Campaign tab, adds the new-link form and notes a link just made.
pub fn with_links(
    cards: &mut [TabCard],
    links: &[crate::links::SiteLink],
    base_url: &str,
    action: &str,
    new_link: Option<&str>,
    error: Option<&str>,
) {
    let Some(card) = cards.iter_mut().find(|c| c.key == "channels") else {
        return;
    };
    let Some(panel) = SPECS[0]
        .tabs
        .iter()
        .position(|t| t.2 == Tab::Campaign)
        .and_then(|i| card.panels.get_mut(i))
    else {
        return;
    };
    let short = |slug: &str| format!("{base_url}/l/{slug}");
    for row in &mut panel.rows {
        if let Some(l) = links.iter().find(|l| l.slug == row.name) {
            row.icon = icons::source(&l.source, 16);
            let place = crate::links::PLACES
                .iter()
                .find(|p| p.2 == l.source)
                .map_or_else(|| source_name(&l.source), |p| p.1.to_string());
            row.sub = format!("{place} · {} clicks", group(l.clicks.max(0) as u64));
            row.name = l.name.clone();
            row.copy = short(&l.slug);
        }
    }
    panel.new_link = action.to_string();
    panel.note = match (new_link, error) {
        (_, Some("destination")) => {
            "That page is not on this site. Use a path like /pricing.".into()
        }
        (_, Some(_)) => "Pick where you will share the link.".into(),
        (Some(slug), _) if links.iter().any(|l| l.slug == slug) => {
            format!("Link ready: {}", short(slug))
        }
        _ => String::new(),
    };
}

/// Fields of the "+ Filter" popup: (group, param, label, search noun, tab).
const FIELDS: [(&str, &str, &str, &str, Tab); 6] = [
    (
        "Where they came from",
        "channel",
        "Channel",
        "channels",
        Tab::Channel,
    ),
    ("", "source", "Source", "sources", Tab::Source),
    ("", "campaign", "Campaign", "campaigns", Tab::Campaign),
    ("", "page", "Landing page", "pages", Tab::Landing),
    (
        "Who they are",
        "country",
        "Country",
        "countries",
        Tab::Country,
    ),
    ("", "device", "Device", "devices", Tab::Device),
];

/// Values listed per field.
const FIELD_VALUES: usize = 100;

pub struct FilterValue {
    pub(crate) icon: String,
    pub(crate) name: String,
    pub(crate) href: String,
    /// The filter param's value.
    pub(crate) value: String,
    pub(crate) amount: String,
    pub(crate) on: bool,
}

pub struct FilterField {
    pub(crate) group: &'static str,
    pub(crate) param: &'static str,
    pub(crate) label: &'static str,
    pub(crate) noun: &'static str,
    pub(crate) on: bool,
    pub(crate) values: Vec<FilterValue>,
}

/// The popup's fields from the loaded tab rows, in `all_tabs` order, each value with its revenue.
pub fn filter_fields(
    tabs: &[(Vec<BreakdownRow>, Vec<BreakdownRow>)],
    filters: &[(&'static str, String)],
    filter_href: &FilterHref,
) -> Vec<FilterField> {
    let order = all_tabs();
    let mut out: Vec<FilterField> = FIELDS
        .iter()
        .filter_map(|&(group, param, label, noun, tab)| {
            let rows = &tabs.get(order.iter().position(|t| *t == tab)?)?.0;
            let mut values: Vec<(Item, f64)> = Vec::new();
            for r in rows.iter().filter(|r| !r.unattributed) {
                let it = item(tab, r);
                let Some((_, v)) = it.filter.iter().find(|f| f.0 == param) else {
                    continue;
                };
                if v.is_empty() {
                    continue;
                }
                match values.iter_mut().find(|x| x.0.filter == it.filter) {
                    Some(x) => x.1 += r.revenue_usd,
                    None => values.push((it, r.revenue_usd)),
                }
            }
            values.sort_by(|a, b| b.1.total_cmp(&a.1));
            values.truncate(FIELD_VALUES);
            let values: Vec<FilterValue> = values
                .into_iter()
                .map(|(it, rev)| FilterValue {
                    on: filters.iter().any(|f| it.filter.contains(f)),
                    href: filter_href(&it.filter),
                    value: it
                        .filter
                        .iter()
                        .find(|f| f.0 == param)
                        .map(|f| f.1.clone())
                        .unwrap_or_default(),
                    amount: if rev > 0.0 {
                        money(rev)
                    } else {
                        crate::dashboard::plural(it.row.visitors, "visitor")
                    },
                    icon: it.icon,
                    name: it.name,
                })
                .collect();
            Some(FilterField {
                group,
                param,
                label,
                noun,
                on: false,
                values,
            })
        })
        .collect();
    let fixed = |param: &'static str, vals: &[(&str, String)]| -> Vec<FilterValue> {
        vals.iter()
            .map(|(v, name)| FilterValue {
                on: filters.iter().any(|f| f.0 == param && f.1 == *v),
                href: filter_href(&[(param, v.to_string())]),
                value: v.to_string(),
                amount: String::new(),
                icon: String::new(),
                name: name.clone(),
            })
            .collect()
    };
    let amounts: Vec<(&str, String)> = ["10", "25", "50", "100", "250", "500", "1000"]
        .iter()
        .map(|a| (*a, money(a.parse().unwrap_or(0.0))))
        .collect();
    out.push(FilterField {
        group: "",
        param: "visit",
        label: "First or returning",
        noun: "visits",
        on: false,
        values: fixed(
            "visit",
            &[
                ("new", "First visit".into()),
                ("returning", "Returning".into()),
            ],
        ),
    });
    out.push(FilterField {
        group: "What they did",
        param: "spent_over",
        label: "Spent more than",
        noun: "amounts",
        on: false,
        values: fixed("spent_over", &amounts),
    });
    out.push(FilterField {
        group: "",
        param: "spent_under",
        label: "Spent less than",
        noun: "amounts",
        on: false,
        values: fixed("spent_under", &amounts),
    });
    let pick = out
        .iter()
        .position(|f| filters.iter().any(|(k, _)| *k == f.param))
        .unwrap_or(0);
    if let Some(f) = out.get_mut(pick) {
        f.on = true;
    }
    out
}

/// The popup's plan field, each plan with the net USD of its payments; None without plans.
pub fn plan_field(
    plans: &[(String, f64)],
    filters: &[(&'static str, String)],
    filter_href: &FilterHref,
) -> Option<FilterField> {
    if plans.is_empty() {
        return None;
    }
    let values = plans
        .iter()
        .take(FIELD_VALUES)
        .map(|(plan, usd)| FilterValue {
            icon: icons::glyph("paid", 16, "var(--ink-2)"),
            name: plan.clone(),
            href: filter_href(&[("plan", plan.clone())]),
            value: plan.clone(),
            amount: money(*usd),
            on: filters.iter().any(|(k, v)| *k == "plan" && v == plan),
        })
        .collect();
    Some(FilterField {
        group: "What they bought",
        param: "plan",
        label: "Plan",
        noun: "plans",
        on: filters.iter().any(|(k, _)| *k == "plan"),
        values,
    })
}

/// Every tab of every card, for loading their rows.
pub fn all_tabs() -> Vec<Tab> {
    SPECS
        .iter()
        .flat_map(|s| s.tabs.iter().map(|t| t.2))
        .collect()
}
