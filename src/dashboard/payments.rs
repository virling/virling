//! The payments page and a payment's journey.

use super::*;

pub async fn payments(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Query(q): Query<ReportQuery>,
) -> Response {
    let args = RangeArgs {
        range: q.range.clone(),
        from: q.from.clone(),
        to: q.to.clone(),
        compare: q.compare.clone(),
    };
    let (ctx, picked) = match load_ranged(&state, &account, &domain, "payments", args).await {
        Ok(r) => r,
        Err(code) => return code.into_response(),
    };
    let p = picked.period(&ctx.site.timezone);
    let (fkey, flabel, filter) = FILTERS
        .into_iter()
        .find_map(|(k, label)| {
            (Some(k) == q.filter.as_deref()).then(|| Some((k, label, PaymentFilter::parse(k)?)))?
        })
        .unwrap_or(("all", "All", PaymentFilter::All));
    let page = q.page.unwrap_or(1).max(1);
    let providers: Vec<String> = match sqlx::query_scalar(
        "SELECT provider FROM integrations WHERE site_id = ? ORDER BY created_at",
    )
    .bind(&ctx.site.id)
    .fetch_all(&state.db)
    .await
    {
        Ok(p) => p,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let search =
        q.q.as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_lowercase();
    let wanted_goal = q.goal.clone().unwrap_or_default();
    let store = state.events.clone();
    let id = ctx.site.id.clone();
    let query = search.clone();
    let Ok(by_email) = crate::identify::matched(&state.db, &ctx.site.id).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let result = blocking(move || {
        let s = store.payment_summary(&id, &p)?;
        let path = store.path_to_purchase(&id, &p)?;
        let goals = store.goal_counts(&id, &p)?;
        let goal = goals
            .iter()
            .find(|g| g.name == wanted_goal)
            .map(|g| g.name.clone());
        let (limit, skip) = if query.is_empty() {
            (PER_PAGE, (page - 1) * PER_PAGE)
        } else {
            (SEARCH_LIMIT, 0)
        };
        let (total, customers): (u64, Vec<Found>) = match &goal {
            Some(g) => {
                let (total, rows) = store.goal_list(&id, &p, g, limit, skip)?;
                let who: Vec<Who> = rows
                    .iter()
                    .map(|r| Who {
                        visitor_id: Some(r.visitor_id.clone()),
                        session_id: Some(r.session_id.clone()),
                        ts: r.ts,
                    })
                    .collect();
                let activity = store.activity(&id, &p.tz, &who)?;
                let found = rows.into_iter().zip(activity).map(|(r, a)| {
                    let key = goal_key(&r);
                    let hay = hay(&r.source, &r.channel, &a);
                    let view: View =
                        Box::new(move |domain, offset| goal_customer(&r, &a, domain, offset));
                    (key, hay, view)
                });
                (total, found.collect())
            }
            None => {
                let list = store.payment_list(&id, &p, filter, limit, skip)?;
                let who: Vec<Who> = list.rows.iter().map(Who::of).collect();
                let activity = store.activity(&id, &p.tz, &who)?;
                let found = list.rows.into_iter().zip(activity).map(|(r, a)| {
                    let (source, channel) = source_of(&r);
                    let hay = hay(&source, &channel, &a);
                    let key = payer_key(&r);
                    let email =
                        by_email.contains(&(r.provider.clone(), r.provider_payment_id.clone()));
                    let view: View = Box::new(move |domain, offset| {
                        let mut v = payment_customer(&r, &a, domain, offset);
                        if email {
                            v.chips.push((
                                icons::glyph("email", 14, "var(--ink-3)"),
                                "Matched by email".into(),
                            ));
                        }
                        v
                    });
                    (key, hay, view)
                });
                (list.total, found.collect())
            }
        };
        let ever = if s.payments > 0 {
            s.payments
        } else {
            store
                .payment_list(
                    &id,
                    &Period {
                        from: time::macros::date!(2000 - 01 - 01),
                        to: p.to,
                        tz: p.tz.clone(),
                    },
                    PaymentFilter::All,
                    0,
                    0,
                )?
                .total
        };
        Ok((s, path, goals, goal, total, customers, ever))
    })
    .await;
    let (s, path, goals, goal, total, customers, ever) = match result {
        Ok(r) => r,
        Err(code) => return code.into_response(),
    };
    let names = match Names::load(
        &state.db,
        &ctx.site.id,
        customers.iter().map(|c| c.0.clone()).collect(),
    )
    .await
    {
        Ok(n) => n,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let (customers, total) = if search.is_empty() {
        (customers, total)
    } else {
        let hits: Vec<Found> = customers
            .into_iter()
            .filter(|(key, hay, _)| {
                hay.contains(&search) || names.name(key).to_lowercase().contains(&search)
            })
            .collect();
        let n = hits.len() as u64;
        let hits = hits
            .into_iter()
            .skip(((page - 1) * PER_PAGE) as usize)
            .take(PER_PAGE as usize)
            .collect();
        (hits, n)
    };
    let customers: Vec<CustomerView> = customers
        .into_iter()
        .map(|(key, _, view)| view(&ctx.site.domain, ctx.offset).named(names.get(&key)))
        .collect();
    let counts = [s.payments, s.attributed, s.unattributed, s.refunded];
    let base = sites::app_path(&ctx.site.domain, "payments");
    let rq = picked.params();
    let rp: Vec<(&str, &str)> = rq.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let with = |extra: &[(&str, &str)]| {
        let mut all = rp.clone();
        all.extend_from_slice(extra);
        href(&base, &all)
    };
    let filter_param = if fkey == "all" || goal.is_some() {
        ""
    } else {
        fkey
    };
    let goal_param = goal.as_deref().map(encode).unwrap_or_default();
    let q_param = encode(&search);
    let page_href = |n: u32| {
        let n = n.to_string();
        with(&[
            ("filter", filter_param),
            ("goal", &goal_param),
            ("q", &q_param),
            ("page", if n == "1" { "" } else { &n }),
        ])
    };
    let shown = customers.len() as u64;
    let first = (page as u64 - 1) * PER_PAGE as u64;
    let summary = vec![
        Summary {
            name: "Net revenue",
            value: money(s.net_usd),
            sub: if s.refunded_usd > 0.0 {
                format!("After {} in refunds", money(s.refunded_usd))
            } else {
                "No refunds".into()
            },
        },
        Summary {
            name: "Payments",
            value: group(s.payments),
            sub: format!("From {}", plural(s.customers, "customer")),
        },
        Summary {
            name: "Attributed",
            value: if s.payments > 0 {
                format!("{:.0}%", s.attributed as f64 / s.payments as f64 * 100.0)
            } else {
                "n/a".into()
            },
            sub: if s.payments > 0 {
                format!(
                    "{} of {} matched to a visit",
                    group(s.attributed),
                    group(s.payments)
                )
            } else {
                "Needs a first payment".into()
            },
        },
        Summary {
            name: "Average payment",
            value: if s.payments > 0 {
                usd(s.net_usd / s.payments as f64)
            } else {
                "n/a".into()
            },
            sub: "All shown in USD".into(),
        },
    ];
    render(PaymentsPage {
        title: "Payments",
        range: picked.menu(
            ctx.today,
            ctx.first_day,
            &base,
            &[
                ("filter", filter_param.to_string()),
                ("goal", goal.clone().unwrap_or_default()),
                ("q", search.clone()),
            ],
        ),
        goal_label: goal.clone().unwrap_or_else(|| "Payment".into()),
        goals: std::iter::once(Opt {
            label: "Payment".into(),
            href: with(&[]),
            on: goal.is_none(),
            count: group(s.payments),
        })
        .chain(goals.iter().map(|g| Opt {
            label: g.name.clone(),
            href: with(&[("goal", &encode(&g.name))]),
            on: goal.as_deref() == Some(g.name.as_str()),
            count: group(g.completions),
        }))
        .collect(),
        is_goal: goal.is_some(),
        hidden: rq
            .iter()
            .map(|(k, v)| (*k, v.as_str()))
            .chain([("filter", filter_param)])
            .chain(goal.as_deref().map(|g| ("goal", g)))
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| (k, v.to_string()))
            .collect(),
        search: search.clone(),
        summary,
        path: path::view(&path),
        filters: FILTERS
            .iter()
            .zip(&counts)
            .map(|((k, label), n)| Opt {
                label: label.to_string(),
                href: with(&[("filter", if *k == "all" { "" } else { k })]),
                on: *k == fkey,
                count: group(*n),
            })
            .collect(),
        customers,
        filter_label: flabel,
        prev: if page > 1 {
            page_href(page - 1)
        } else {
            String::new()
        },
        next: if first + shown < total {
            page_href(page + 1)
        } else {
            String::new()
        },
        showing: if shown > 0 {
            format!(
                "Showing {} to {} of {}",
                group(first + 1),
                group(first + shown),
                group(total)
            )
        } else {
            String::new()
        },
        total,
        offset: first,
        never_paid: ever == 0,
        connected: providers
            .first()
            .map(|p| provider_name(p).to_string())
            .unwrap_or_default(),
        providers: [
            "dodo",
            "stripe",
            "polar",
            "lemonsqueezy",
            "creem",
            "revenuecat",
            "paddle",
            "woocommerce",
            "shopify",
        ]
        .into_iter()
        .map(|pr| {
            (
                icons::provider(pr, 12),
                provider_name(pr),
                providers.iter().any(|c| c == pr),
            )
        })
        .collect(),
        shell: ctx.shell,
    })
}

pub struct SessionView {
    date: String,
    icon: String,
    source: String,
    channel: String,
    campaign: Option<String>,
    paths: Vec<String>,
    more: usize,
    goals: Vec<String>,
    credited: bool,
}

pub struct JourneyView {
    name: String,
    avatar: String,
    amount: String,
    charged: String,
    provider: &'static str,
    provider_icon: String,
    payment_id: String,
    customer_id: String,
    visitor_id: String,
    visitor_href: String,
    date: String,
    flag: String,
    country: String,
    browser: String,
    status: &'static str,
    status_class: &'static str,
    unattributed: bool,
    credited_icon: String,
    credited: String,
    credited_channel: String,
    first_icon: String,
    first_touch: String,
    first_date: String,
    time_to_pay: String,
    visits: String,
    sessions: Vec<SessionView>,
    checkout_href: String,
}

/// "2 days 18 h", "5 h", "12 minutes"
pub(crate) fn duration(d: Duration) -> String {
    let (days, hours) = (d.whole_days(), d.whole_hours() % 24);
    match days {
        0 if d.whole_hours() >= 1 => format!("{} h", d.whole_hours()),
        0 => plural(d.whole_minutes().max(1) as u64, "minute"),
        _ if hours > 0 => format!("{} {hours} h", plural(days as u64, "day")),
        _ => plural(days as u64, "day"),
    }
}

/// "45s", "2m 14s" or "1h 05m"
pub(crate) fn visit_time(secs: f64) -> String {
    let n = secs.round() as u64;
    match n {
        0..60 => format!("{n}s"),
        60..3600 => format!("{}m {:02}s", n / 60, n % 60),
        _ => format!("{}h {:02}m", n / 3600, n % 3600 / 60),
    }
}

fn journey_view(j: Journey, names: &Names, domain: &str, offset: UtcOffset) -> JourneyView {
    let p = &j.payment;
    let (status, status_class) = status(&p.status);
    let (credited, credited_channel) = source_of(p);
    let first_ts = p
        .first_touch
        .as_ref()
        .map(|f| f.ts)
        .or(j.sessions.first().map(|s| s.ts));
    let first_touch = p
        .first_touch
        .as_ref()
        .map(|f| f.source.clone())
        .or(j.sessions.first().map(|s| s.source.clone()))
        .unwrap_or_default();
    let alias = names.get(&payer_key(p));
    JourneyView {
        name: alias.name,
        avatar: alias.avatar,
        amount: amount(p),
        charged: match p.amount_usd {
            Some(u) if p.currency != "usd" => format!(
                "{} {}, shown as {}",
                p.currency.to_ascii_uppercase(),
                group_minor(p.amount, &p.currency),
                usd(u)
            ),
            _ => native(p.amount, &p.currency),
        },
        provider: provider_name(&p.provider),
        provider_icon: icons::provider(&p.provider, 14),
        payment_id: p.provider_payment_id.clone(),
        customer_id: p.customer_id.clone().unwrap_or_default(),
        visitor_id: p.visitor_id.clone().unwrap_or_default(),
        visitor_href: p
            .visitor
            .as_deref()
            .map(|v| visitor_pages::visitor_href(domain, v))
            .unwrap_or_default(),
        date: p
            .ts
            .to_offset(offset)
            .format(format_description!(
                "[month repr:short] [day padding:none], [year] at [hour]:[minute]"
            ))
            .unwrap_or_default(),
        flag: j.country.as_deref().map(icons::flag).unwrap_or_default(),
        country: j.country.as_deref().map(icons::country).unwrap_or_default(),
        browser: match (&j.browser, &j.device) {
            (Some(b), Some(d)) if d != "Unknown" => format!("{b} on {d}"),
            (Some(b), _) => b.clone(),
            _ => String::new(),
        },
        status,
        status_class,
        unattributed: p.touch.is_none(),
        credited_icon: icons::source(&credited, 14),
        credited_channel: if credited_channel == credited {
            String::new()
        } else {
            credited_channel
        },
        credited,
        first_icon: icons::source(&first_touch, 14),
        first_touch,
        first_date: first_ts
            .map(|t| day(t.to_offset(offset).date()))
            .unwrap_or_default(),
        time_to_pay: first_ts.map(|t| duration(p.ts - t)).unwrap_or_default(),
        visits: plural(j.sessions.len() as u64, "visit"),
        checkout_href: sites::app_path(domain, "setup/checkout"),
        sessions: j
            .sessions
            .iter()
            .map(|s| SessionView {
                date: local(s.ts, offset),
                icon: icons::source(&s.source, 14),
                channel: if s.channel == s.source {
                    String::new()
                } else {
                    s.channel.clone()
                },
                source: s.source.clone(),
                campaign: s.campaign.clone(),
                paths: s.paths.iter().take(8).cloned().collect(),
                more: s.paths.len().saturating_sub(8),
                goals: s.goals.clone(),
                credited: s.credited,
            })
            .collect(),
    }
}

/// "4,999.00" in the currency's minor units.
fn group_minor(minor: i64, currency: &str) -> String {
    let v = minor_to_major(minor, currency);
    let c = (v * 100.0).round() as u64;
    format!("{}.{:02}", group(c / 100), c % 100)
}

#[derive(Template)]
#[template(path = "_journey.html")]
struct JourneyFragment {
    j: JourneyView,
}

#[derive(Template)]
#[template(path = "payment.html")]
struct PaymentDetailPage {
    shell: Shell,
    title: &'static str,
    back: String,
    j: JourneyView,
}

pub async fn payment(
    State(state): State<AppState>,
    account: Account,
    Path((domain, provider, payment_id)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let ctx = match load(&state, &account, &domain, "payments").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let window_days: i64 = match sqlx::query_scalar("SELECT window_days FROM sites WHERE id = ?")
        .bind(&ctx.site.id)
        .fetch_one(&state.db)
        .await
    {
        Ok(w) => w,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let store = state.events.clone();
    let id = ctx.site.id.clone();
    let journey =
        match blocking(move || store.journey(&id, &provider, &payment_id, window_days)).await {
            Ok(Some(j)) => j,
            Ok(None) => return StatusCode::NOT_FOUND.into_response(),
            Err(code) => return code.into_response(),
        };
    let names = match Names::load(&state.db, &ctx.site.id, vec![payer_key(&journey.payment)]).await
    {
        Ok(n) => n,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let j = journey_view(journey, &names, &ctx.site.domain, ctx.offset);
    if headers.contains_key("x-drawer") {
        return render(JourneyFragment { j });
    }
    render(PaymentDetailPage {
        title: "Payment",
        back: sites::app_path(&ctx.site.domain, "payments"),
        j,
        shell: ctx.shell,
    })
}
