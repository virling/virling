//! The Overview: setup, insight, KPI tiles, then the charts and cards.

use super::data::{Board, Early, Loaded, Notes};
use super::kpis::{kpi, kpis};
use super::matching::unmatched_line;
use super::*;

/// What the charts and cards reuse from the top of the Overview.
pub(super) struct Facts {
    pub(super) since: Option<Date>,
    pub(super) young: bool,
    /// "today", "yesterday" or "in this range".
    pub(super) when: &'static str,
}

pub(super) async fn fill(
    h: &Here<'_>,
    page: &mut DashboardPage,
    loaded: &Loaded,
    board: Box<Board>,
    notes: Option<Notes>,
    early: Option<Early>,
) -> Result<(), StatusCode> {
    let facts = top(h, page, loaded, &board);
    let show_prev = super::charts::charts(h, page, &board, &facts, notes).await?;
    super::side::cards(h, page, loaded, &board, facts.young, show_prev, early).await
}

/// The waiting and setup cards, insight, KPI tiles and the lines under them.
fn top(h: &Here<'_>, page: &mut DashboardPage, loaded: &Loaded, board: &Board) -> Facts {
    let &Here {
        state,
        site,
        offset,
        today,
        rkey,
        from,
        compare,
        public,
        hide,
        window_days,
        dismissed,
        providers,
        filters,
        filter_label,
        ..
    } = h;
    let (report, avg, sources) = (&board.report, board.avg, &board.sources);
    let (split, overview, all) = (&loaded.split, &loaded.overview, &loaded.all);
    let cur = &overview.current;
    let href = |set: &[(&str, &str)]| h.href(set);
    let filter_href = |set: &[(&'static str, String)]| h.filter_href(set);
    let site_url = |page: &str| h.site_url(page);
    let setup = &report.setup;
    let since = setup.first_event.map(|t| t.to_offset(offset).date());
    let age = since.map_or(0, |d| (today - d).whole_days());
    let young = since.is_none() || cur.visitors < 100 && age <= 30;
    let empty = setup.first_event.is_none() && setup.payments == 0;
    if empty && public.is_none() {
        page.waiting = Some(Waiting {
            domain: site.domain.clone(),
            snippet: format!(
                "<script defer src=\"{}/v.js\"\n  data-site=\"{}\"{}></script>",
                state.config.base_url,
                site.domain,
                if site.cookieless {
                    " data-cookieless"
                } else {
                    ""
                }
            ),
            install_href: site_url("setup/script"),
            sample_href: site_url("sample"),
        });
    }
    let paid_total: u64 = split.iter().map(|s| s.first_payments + s.renewals).sum();
    let unmatched: u64 = split.iter().map(|s| s.no_visitor + s.unseen).sum();
    let provider = providers.first().map(|p| provider_name(p));
    let step = |done: bool, label: &str, sub: String, act: &'static str, href: String| SetupStep {
        done,
        num: 0,
        label: label.into(),
        sub,
        act,
        href,
    };
    let fresh = empty || site.sample_data;
    let mut steps = if fresh {
        vec![
            step(true, "Site added", site.domain.clone(), "", String::new()),
            step(
                false,
                "Add the script",
                "Waiting for the first pageview".into(),
                "Install guide",
                site_url("setup/script"),
            ),
        ]
    } else {
        vec![step(
            true,
            "Script installed",
            since
                .map(|d| format!("First visit on {}", day(d)))
                .unwrap_or_else(|| "Payments arrived before any visit".into()),
            "",
            String::new(),
        )]
    };
    // Off with nothing connected: no payments or checkout steps.
    let revenue = site.track_revenue || provider.is_some();
    steps.extend(revenue.then(|| match provider {
        Some(name) => step(
            true,
            "Payments connected",
            format!("{name}, read-only key"),
            "",
            String::new(),
        ),
        None => step(
            false,
            "Connect payments",
            "Read-only key for Stripe, Dodo Payments, Polar, LemonSqueezy, Creem, RevenueCat, Paddle, WooCommerce or Shopify".into(),
            "Connect",
            site_url("setup/payments"),
        ),
    }));
    steps.extend(revenue.then(|| match &setup.first_match {
        Some(_) if paid_total > 0 => step(
            true,
            "Checkout linked to visitors",
            format!(
                "{} of {} matched",
                group(paid_total - unmatched),
                plural(paid_total, "payment")
            ),
            "",
            String::new(),
        ),
        Some(_) => step(
            true,
            "Checkout linked to visitors",
            "Payments match their visits".into(),
            "",
            String::new(),
        ),
        None => step(
            false,
            "Link checkout",
            "One line so every payment matches a visit".into(),
            "How it works",
            site_url("setup/checkout"),
        ),
    }));
    let linked = setup.first_match.is_some() || !revenue;
    let warning = match (linked, paid_total) {
        (true, _) => String::new(),
        (false, 0) => "Required: until checkout is linked, payments cannot be credited to the visit that brought them.".into(),
        (false, n) => format!(
            "Required: {} arrived and none matched a visit, so no channel gets credit. Pass the visitor ID at checkout.",
            plural(n, "payment")
        ),
    };
    if !fresh {
        steps.push(step(
            setup.has_goals,
            "Track a goal",
            "Signups or trials show which channels convert before anyone pays".into(),
            "Add a goal",
            href(&[("view", "goals")]),
        ));
    }
    for (i, s) in steps.iter_mut().enumerate() {
        s.num = i + 1;
    }
    let done = steps.iter().filter(|s| s.done).count();
    if public.is_none() && (fresh || !linked || (age <= 14 && !dismissed && done < steps.len())) {
        let next_href = steps
            .iter()
            .find(|s| !s.done && !s.href.is_empty())
            .map(|s| s.href.clone())
            .unwrap_or_default();
        page.setup = Some(SetupCard {
            title: if fresh {
                format!("Get {} tracking", site.domain)
            } else {
                "Finish setting up".into()
            },
            count: format!("{done} of {} done", steps.len()),
            steps,
            warning,
            dismiss: if fresh || !linked {
                String::new()
            } else {
                site_url("setup/dismiss")
            },
            next_href,
        });
    }

    if public.is_none() && filters.is_empty() && !empty {
        page.worth = insight::cards(
            cur,
            avg,
            &report.channels,
            &insight::ai_rows(sources),
            &report.landing_pages,
        )
        .into_iter()
        .map(|c| {
            let (subject, title) = match c.title.split_once(' ') {
                Some((path, rest)) if path.starts_with('/') => (path.to_string(), rest.to_string()),
                _ => (String::new(), c.title),
            };
            WorthCard {
                href: filter_href(&[(c.filter.0, c.filter.1)]),
                key: c.key,
                tone: c.tone,
                subject,
                title,
                text: c.text,
                link: c.link,
            }
        })
        .collect();
    }
    page.insight = if !filters.is_empty() {
        let pv = cur.revenue_per_visitor;
        Some((
            format!(
                "{filter_label} brought {} and {} in revenue.",
                plural(cur.visitors, "visitor"),
                money(cur.revenue_usd)
            ),
            match (pv, all.as_ref().and_then(|a| a.revenue_per_visitor)) {
                (Some(pv), Some(a)) => format!(
                    "That is {} per visitor, {:.1}x your site average. Remove the filter to see everything again.",
                    usd(pv),
                    pv / a
                ),
                _ => "Remove the filter to see everything again.".into(),
            },
        ))
    } else if empty || !page.worth.is_empty() {
        None
    } else {
        insight::summary(
            cur,
            avg,
            &report.channels,
            &insight::ai_rows(sources),
            &report.landing_pages,
        )
        .or_else(|| {
            let m = setup.first_match.as_ref().filter(|_| young)?;
            Some((
                format!(
                    "Your first sale came from {}: {}.",
                    source_of(m).0,
                    super::super::amount(m)
                ),
                "Too early for trends. The numbers start to mean something after about 100 visitors and 10 payments.".into(),
            ))
        })
    };
    page.kpis = kpis(
        cur,
        &overview.previous,
        all.as_ref(),
        filter_label,
        compare,
        young && filters.is_empty(),
        since,
        from,
        page.matching.connected.then_some(page.matching.syncing),
    );
    let (when, before) = match rkey {
        "today" => ("today", "today".to_string()),
        "yesterday" => ("yesterday", "yesterday".to_string()),
        _ => ("in this range", day(from)),
    };
    if !site.track_revenue && !page.matching.connected {
        page.kpis
            .retain(|k| matches!(k.label, "Visitors" | "Visit time"));
    }
    if page.kpis.first().is_some_and(|k| k.label == "Revenue") {
        page.kpis.sort_by_key(|k| match k.label {
            "Revenue" => 0,
            "Visitors" => 1,
            "Conversion" => 2,
            "Revenue per visitor" => 3,
            "New customers" => 4,
            _ => 5,
        });
    }
    page.kpis.push(Kpi {
        href: if public.is_none() {
            page.live_href.clone()
        } else {
            String::new()
        },
        ..kpi(
            "Online now",
            group(page.shell.live),
            String::new(),
            "",
            "Live".into(),
        )
    });
    if cur.visitors == 0 && cur.payments > 0 {
        for k in page
            .kpis
            .iter_mut()
            .filter(|k| k.label == "Revenue per visitor")
        {
            k.note = if when == "in this range" {
                "No visitors in this range".into()
            } else {
                format!("No visitors yet {when}")
            };
        }
    }
    let earlier: f64 = split.iter().map(|s| s.earlier_usd).sum();
    if earlier > 0.0 && filters.is_empty() && !hide {
        page.earlier = format!(
            "{} {when} came from visits before {before}. Revenue counts on the payment date.",
            money(earlier)
        );
    }
    if public.is_none() && filters.is_empty() {
        let unattributed: f64 = report
            .channels
            .iter()
            .filter(|r| r.unattributed)
            .map(|r| r.revenue_usd)
            .sum();
        page.unmatched = unmatched_line(cur, unattributed, split, window_days);
    }
    Facts { since, young, when }
}
