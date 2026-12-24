//! The visitors list page.

use super::*;

pub async fn list(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Query(q): Query<VisitorsQuery>,
) -> Response {
    let args = RangeArgs {
        range: q.range.clone(),
        from: q.from.clone(),
        to: q.to.clone(),
        compare: q.compare.clone(),
    };
    let (ctx, picked) = match load_ranged(&state, &account, &domain, "visitors", args).await {
        Ok(r) => r,
        Err(code) => return code.into_response(),
    };
    let p = picked.period(&ctx.site.timezone);
    let page = q.page.unwrap_or(1).max(1);
    let nonempty = |v: &Option<String>| v.clone().filter(|s| !s.is_empty());
    let channel = nonempty(&q.channel);
    let source = nonempty(&q.source).filter(|_| channel.is_none());
    let goal = nonempty(&q.goal);
    let exit = q.exit.as_deref().filter(|e| matches!(*e, "link" | "page"));
    let paid = q.paid.as_deref().filter(|e| matches!(*e, "yes" | "no"));
    let search = q.q.as_deref().map(str::trim).unwrap_or("").to_string();
    let sort = q
        .sort
        .as_deref()
        .filter(|s| matches!(*s, "visits" | "pages" | "revenue"));

    let store = state.events.clone();
    let id = ctx.site.id.clone();
    let (want_source, want_channel, want_goal) = (source.clone(), channel.clone(), goal.clone());
    let (clicked_out, want_paid) = (exit.map(|e| e == "link"), paid.map(|e| e == "yes"));
    let want_search = Some(search.to_lowercase()).filter(|s| !s.is_empty());
    let want_sort = sort.map(str::to_string);
    let tz = ctx.site.timezone.clone();
    let result = blocking(move || {
        let totals = store.overview(&id, &p)?;
        let facets = store.visitor_facets(&id, &p)?;
        let hosts = want_source.map(|s| {
            let mut hosts: Vec<String> = facets
                .sources
                .iter()
                .filter_map(|(_, h, _)| h.clone())
                .filter(|h| source_domain(h) == s)
                .collect();
            hosts.dedup();
            if hosts.is_empty() {
                hosts.push(s);
            }
            hosts
        });
        let filter = VisitorFilter {
            channel: want_channel,
            hosts,
            goal: want_goal,
            clicked_out,
            paid: want_paid,
            search: want_search,
            sort: want_sort,
        };
        let list = store.visitor_list(&id, &p, &filter, PER_PAGE, (page - 1) * PER_PAGE)?;
        let who: Vec<Who> = list
            .rows
            .iter()
            .map(|r| Who {
                visitor_id: Some(r.visitor_id.clone()),
                session_id: None,
                ts: r.last_seen,
            })
            .collect();
        let activity = store.activity(&id, &tz, &who)?;
        Ok((totals, facets, list, activity))
    })
    .await;
    let (totals, facets, list, activity) = match result {
        Ok(r) => r,
        Err(code) => return code.into_response(),
    };

    let base = sites::app_path(&ctx.site.domain, "visitors");
    let enc_opt = |v: &Option<String>| v.as_deref().map(enc).unwrap_or_default();
    let (channel_q, source_q, goal_q) = (enc_opt(&channel), enc_opt(&source), enc_opt(&goal));
    let rq = picked.params();
    let rp: Vec<(&str, &str)> = rq.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let mut params = rp.clone();
    params.extend([
        ("channel", channel_q.as_str()),
        ("source", &source_q),
        ("goal", &goal_q),
        ("exit", exit.unwrap_or("")),
        ("paid", paid.unwrap_or("")),
    ]);
    let search_q = enc(&search);
    let mut params_all = params.clone();
    params_all.extend([("q", search_q.as_str()), ("sort", sort.unwrap_or(""))]);
    let keep: Vec<(String, String)> = rq
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .chain(
            [
                ("channel", channel.clone()),
                ("source", source.clone()),
                ("goal", goal.clone()),
                ("exit", exit.map(str::to_string)),
                ("paid", paid.map(str::to_string)),
                ("sort", sort.map(str::to_string)),
            ]
            .into_iter()
            .filter_map(|(k, v)| Some((k.to_string(), v?))),
        )
        .filter(|(_, v)| !v.is_empty())
        .collect();
    let params = params_all;

    let mut channels: Vec<(String, u64)> = Vec::new();
    let mut sources: Vec<(String, String, u64)> = Vec::new();
    for (ch, host, n) in &facets.sources {
        match channels.iter_mut().find(|(c, _)| c == ch) {
            Some(c) => c.1 += n,
            None => channels.push((ch.clone(), *n)),
        }
        if let Some(h) = host {
            let d = source_domain(h);
            match sources.iter_mut().find(|(k, _, _)| *k == d) {
                Some(s) => s.2 += n,
                None => sources.push((d, source_name(h), *n)),
            }
        }
    }
    channels.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    sources.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.cmp(&b.1)));
    let source_label = match (&channel, &source) {
        (Some(c), _) => c.clone(),
        (_, Some(s)) => sources
            .iter()
            .find(|(d, _, _)| d == s)
            .map(|(_, name, _)| name.clone())
            .unwrap_or_else(|| s.clone()),
        _ => "All sources".into(),
    };
    let all_sources = MenuOpt {
        label: "All sources".into(),
        icon: String::new(),
        href: link(&base, &params, &[("channel", ""), ("source", "")]),
        on: channel.is_none() && source.is_none(),
        count: String::new(),
    };
    let channel_opts = channels
        .iter()
        .map(|(c, n)| MenuOpt {
            label: c.clone(),
            icon: icons::source(c, 16),
            href: link(&base, &params, &[("channel", &enc(c)), ("source", "")]),
            on: channel.as_deref() == Some(c.as_str()),
            count: group(*n),
        })
        .collect();
    let source_opts = sources
        .iter()
        .take(20)
        .map(|(d, name, n)| MenuOpt {
            label: name.clone(),
            icon: icons::source(name, 16),
            href: link(&base, &params, &[("source", &enc(d)), ("channel", "")]),
            on: source.as_deref() == Some(d.as_str()),
            count: group(*n),
        })
        .collect();
    let mut goal_opts = Vec::new();
    if !facets.goals.is_empty() || goal.is_some() {
        goal_opts.push(MenuOpt {
            label: "Any goal".into(),
            icon: String::new(),
            href: link(&base, &params, &[("goal", "")]),
            on: goal.is_none(),
            count: String::new(),
        });
        goal_opts.extend(facets.goals.iter().map(|(g, n)| MenuOpt {
            label: g.clone(),
            icon: String::new(),
            href: link(&base, &params, &[("goal", &enc(g))]),
            on: goal.as_deref() == Some(g.as_str()),
            count: group(*n),
        }));
    }
    let seg = |key: &str, current: Option<&str>, opts: &[(&str, &str)]| -> Vec<Opt> {
        opts.iter()
            .map(|(v, l)| Opt {
                label: l.to_string(),
                href: link(&base, &params, &[(key, v)]),
                on: current.unwrap_or("") == *v,
                count: String::new(),
            })
            .collect()
    };
    let exits = seg(
        "exit",
        exit,
        &[
            ("", "Any"),
            ("link", "Left through a link"),
            ("page", "Left without a link"),
        ],
    );
    let paid_opts = seg(
        "paid",
        paid,
        &[("", "Everyone"), ("yes", "Paid"), ("no", "Not paid")],
    );
    let filters_on = usize::from(exit.is_some()) + usize::from(paid.is_some());

    let page_href = |n: u32| {
        let n = n.to_string();
        link(&base, &params, &[("page", if n == "1" { "" } else { &n })])
    };
    let shown = list.rows.len() as u64;
    let first = (page as u64 - 1) * PER_PAGE as u64;
    let now = OffsetDateTime::now_utc();
    let names = match Names::load(
        &state.db,
        &ctx.site.id,
        list.rows.iter().map(|v| v.who.clone()).collect(),
    )
    .await
    {
        Ok(n) => n,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let rows: Vec<VisitorView> = list
        .rows
        .iter()
        .zip(&activity)
        .map(|(v, a)| visitor_view(v, a, &names, &ctx.site.domain, ctx.offset, now))
        .collect();
    let events = rows
        .iter()
        .any(|r| !r.goals.is_empty() || !r.exit_link.is_empty() || !r.intent.is_empty());
    let revenue = rows.iter().any(|r| r.paid);
    let heads = [
        ("Visits", "visits"),
        ("Pages", "pages"),
        ("Revenue", "revenue"),
        ("Last seen", ""),
    ]
    .into_iter()
    .filter(|(_, k)| revenue || *k != "revenue")
    .map(|(label, k)| SortHead {
        label,
        href: link(&base, &params, &[("sort", k), ("page", "")]),
        on: sort.unwrap_or("") == k,
    })
    .collect();
    let (cur, prev) = (&totals.current, &totals.previous);
    let mut stats = vec![
        (
            "Visitors",
            group(cur.visitors),
            count_delta(cur.visitors, prev.visitors),
        ),
        (
            "Visit time",
            cur.avg_visit_secs.map_or_else(|| "–".into(), visit_time),
            delta(cur.avg_visit_secs, prev.avg_visit_secs),
        ),
    ];
    if !picked.compare {
        for s in &mut stats {
            s.2 = ("", String::new());
        }
    }
    let stats = stats
        .into_iter()
        .map(|(label, value, (tone, change))| (label, value, tone, change))
        .collect();
    let mut shell = ctx.shell;
    shell.usage = String::new();
    render(VisitorsPage {
        title: "Visitors",
        range: picked.menu(
            ctx.today,
            ctx.first_day,
            &base,
            &[
                ("channel", channel.clone().unwrap_or_default()),
                ("source", source.clone().unwrap_or_default()),
                ("goal", goal.clone().unwrap_or_default()),
                ("exit", exit.unwrap_or("").to_string()),
                ("paid", paid.unwrap_or("").to_string()),
                ("q", search.clone()),
                ("sort", sort.unwrap_or("").to_string()),
            ],
        ),
        source_label,
        all_sources,
        sources: source_opts,
        channels: channel_opts,
        goal_label: goal.clone().unwrap_or_else(|| "Any goal".into()),
        goals: goal_opts,
        exits,
        paid: paid_opts,
        filters_on,
        search,
        keep,
        heads,
        events,
        revenue,
        stats,
        rows,
        live_rows: page == 1 && sort.is_none(),
        filtered: channel.is_some()
            || source.is_some()
            || goal.is_some()
            || exit.is_some()
            || paid.is_some()
            || q.q.as_deref().is_some_and(|s| !s.trim().is_empty()),
        clear_href: href(&base, &rp),
        showing: if shown > 0 {
            format!(
                "Showing {} to {} of {}",
                group(first + 1),
                group(first + shown),
                plural(list.total, "visitor")
            )
        } else {
            String::new()
        },
        prev: if page > 1 {
            page_href(page - 1)
        } else {
            String::new()
        },
        next: if first + shown < list.total {
            page_href(page + 1)
        } else {
            String::new()
        },
        shell,
    })
}
