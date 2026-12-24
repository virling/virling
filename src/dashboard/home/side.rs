//! The Overview's cards below the charts: breakdowns, links, AI, profit, customers and the rest.

use super::data::{Board, Early, Loaded, Own};
use super::*;

/// Fills the cards, waiting on the ones that read their own tables.
pub(super) async fn cards(
    h: &Here<'_>,
    page: &mut DashboardPage,
    loaded: &Loaded,
    board: &Board,
    young: bool,
    show_prev: bool,
    early: Option<Early>,
) -> Result<(), StatusCode> {
    let &Here {
        state,
        site,
        offset,
        q,
        from,
        to,
        public,
        hide,
        now,
        filters,
        base,
        params,
        picks,
        ..
    } = h;
    let (report, tabs, avg, sources) = (&board.report, &board.tabs, board.avg, &board.sources);
    let (overview, plans) = (&loaded.overview, &loaded.plans);
    let cur = &overview.current;
    let href = |set: &[(&str, &str)]| h.href(set);
    let filter_href = |set: &[(&'static str, String)]| h.filter_href(set);
    let site_url = |page: &str| h.site_url(page);
    let base_numbers = cards::Base {
        visitors: cur.visitors,
        revenue: cur.revenue_usd,
        avg,
        warn_small: !young,
        hide,
    };
    let mut left = tabs.as_slice();
    page.cards = picks
        .iter()
        .zip(cards::SPECS.iter())
        .map(|(pick, spec)| {
            let (mine, rest) = left.split_at(spec.tabs.len());
            left = rest;
            cards::card(pick, mine, &base_numbers, base, params, &filter_href)
        })
        .collect();
    if public.is_none() {
        page.fields = cards::filter_fields(tabs, filters, &filter_href);
        if let Some(plan) = cards::plan_field(plans, filters, &filter_href) {
            if plan.on {
                page.fields.iter_mut().for_each(|f| f.on = false);
            }
            page.fields.push(plan);
        }
    }
    let Some(Early { links, bots, own }) = early else {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    };
    let links = joined(links.await)?;
    cards::with_links(
        &mut page.cards,
        &links,
        &state.config.base_url,
        &match public {
            Some(_) => String::new(),
            None => crate::sites::app_path(&site.domain, "links"),
        },
        q.rest.get("new_link").map(String::as_str),
        q.rest.get("link_error").map(String::as_str),
    );
    if public.is_none() {
        let share = format!(
            "{}{}",
            crate::sites::app_path(&site.domain, "share-card"),
            page.shell.keep
        );
        if let Some(p) = page
            .cards
            .iter_mut()
            .find(|c| c.key == "channels")
            .and_then(|c| c.panels.first_mut())
        {
            p.share = share;
        }
    }
    let at = |d: Date| d.midnight().assume_offset(offset).unix_timestamp();
    let bots = joined(bots.await)?;
    let mut ai = cards::ai_card(
        sources,
        &tabs[0].0,
        &bots,
        &base_numbers,
        &report.days,
        (show_prev).then_some(report.previous_days.as_slice()),
        &filter_href,
        now,
    );
    if public.is_none() {
        let range = (at(from), at(to + Duration::days(1)) - 1);
        let inputs = answers::Inputs::load(state, &site.id, (from, to), range)
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let drawer = |a: crate::answers::Assistant| {
            format!(
                "{}?from={from}&to={to}",
                site_url(&format!("answers/{}", a.as_str()))
            )
        };
        ai.answers = Some(answers::tab(
            &inputs,
            &bots,
            sources,
            drawer,
            format!("{}#ai-answers", site_url("settings")),
            state.config.hosted,
        ));
    }
    if let Some(Own {
        spend,
        pays,
        goals,
        read,
        speed,
        almost,
        earlier,
    }) = own
    {
        let spend = joined(spend.await)?;
        page.profit = crate::spend::profit_card(
            &report.channels,
            &crate::spend::parse(&spend),
            crate::spend::fees(&spend),
            (to - from).whole_days() + 1,
        );
        let (pays, seen) = joined(pays.await)?;
        page.topay = crate::topay::pay_card(&pays.rows);
        let names = Names::load(&state.db, &site.id, customers::keys(&pays.rows))
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        page.customers = (page.matching.connected || !pays.rows.is_empty()).then(|| {
            let keep = &page.shell.keep;
            customers::card(
                &pays,
                &seen,
                &names,
                &site.domain,
                cur.visitors,
                offset,
                keep,
            )
        });
        let goals = joined(goals.await)?;
        page.goal_card = Some(goal_card::card(
            &goals,
            q.rest.get("goals").is_some_and(|v| v == "list"),
            cur.visitors,
            |v| href(&[("goals", v)]),
        ));
        let read = joined(read.await)?;
        page.speed = crate::speed::card(&joined(speed.await)?);
        page.reading = crate::reading::card(
            &read,
            q.rest.get("rd").is_some_and(|v| v == "buyers"),
            (
                format!("{}#reading", href(&[("rd", "")])),
                format!("{}#reading", href(&[("rd", "buyers")])),
            ),
        );
        let almost = joined(almost.await)?;
        page.almost = crate::almost::card(
            &almost,
            &report.channels,
            q.rest.get("ap").is_some_and(|v| v == "pages"),
            (
                format!("{}#almost", href(&[("ap", "")])),
                format!("{}#almost", href(&[("ap", "pages")])),
            ),
        );
        if let Some(earlier) = earlier {
            let earlier = joined(earlier.await)?;
            page.why = crate::why::revenue_change(
                cur.revenue_usd,
                overview.previous.revenue_usd,
                &report.channels,
                &earlier,
            );
            page.verdicts = crate::verdict::verdicts(&report.channels, &earlier);
        }
    }
    cards::ai_tabs(&mut ai, q.rest.get("ai").map(String::as_str), |v| {
        href(&[("ai", v)])
    });
    page.ai = Some(ai);
    Ok(())
}
