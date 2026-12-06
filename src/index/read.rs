use super::*;
use crate::stats::{
    BreakdownRow, DayPoint, Dimension, Overview, Period, Totals, breakdown_rows, ratio, sort_rows,
};
use crate::visitors::Facets;

pub fn key_of(d: Dimension) -> Option<usize> {
    Some(match d {
        Dimension::Channel => 0,
        Dimension::Referrer => 1,
        Dimension::Campaign => 2,
        Dimension::Keyword => 3,
        Dimension::LandingPage => 4,
        Dimension::Country => 5,
        Dimension::Device => 7,
        Dimension::Browser => 8,
        Dimension::Os => 9,
        Dimension::Language => 10,
        Dimension::DirectKind => 11,
        Dimension::ChannelSource => CHANNEL_SOURCE,
        Dimension::PageSource => PAGE_SOURCE,
        Dimension::CountryCity => COUNTRY_CITY,
        Dimension::DeviceOs => DEVICE_OS,
        Dimension::Page | Dimension::Weekday | Dimension::WeekdayHour => return None,
    })
}

pub fn totals(ix: &SiteIndex, lo: i64, hi: i64, scope: &Scope) -> Totals {
    (*ix.memo(format!("totals {lo} {hi} {}", scope.1), || {
        count_totals(ix, lo, hi, scope)
    }))
    .clone()
}

fn count_totals(ix: &SiteIndex, lo: i64, hi: i64, scope: &Scope) -> Totals {
    let (visitors, sessions, seen) = ix.tracked(lo, hi, scope);
    let (payments, customers, new_customers, revenue_usd, converted, matched, matched_usd) =
        ix.payment_totals(lo, hi, scope, &seen);
    let some = matched > 0;
    Totals {
        visitors,
        sessions,
        payments,
        customers,
        new_customers,
        revenue_usd,
        converted,
        matched_payments: matched,
        matched_revenue_usd: matched_usd,
        revenue_per_visitor: ratio(matched_usd, visitors).filter(|_| some),
        conversion: ratio(converted as f64, visitors).filter(|_| some),
        avg_visit_secs: ix.avg_visit_secs(lo, hi, scope),
    }
}

pub fn overview(
    ix: &SiteIndex,
    z: &Zones,
    conn: &Connection,
    period: &Period,
    f: &Filter,
) -> anyhow::Result<Option<Overview>> {
    let scope = ix.scope(f);
    let (lo, hi) = z.bounds(conn, period)?;
    let (plo, phi) = z.bounds(conn, &period.previous())?;
    Ok(Some(Overview {
        current: totals(ix, lo, hi, &scope),
        previous: totals(ix, plo, phi, &scope),
    }))
}

fn epoch_day(d: time::Date) -> i64 {
    (d - time::Date::from_calendar_date(1970, time::Month::January, 1).unwrap()).whole_days()
}

pub fn timeseries(
    ix: &SiteIndex,
    z: &Zones,
    conn: &Connection,
    period: &Period,
    f: &Filter,
) -> anyhow::Result<Option<Vec<DayPoint>>> {
    let scope = ix.scope(f);
    let (lo, hi) = z.bounds(conn, period)?;
    let Some(pieces) = z.pieces(conn, &period.tz, lo, hi, DAY_US)? else {
        return Ok(None);
    };
    let (visitors, mut pays) = ix.per_day(&pieces, &scope, &period.tz);
    let mut out = Vec::new();
    let mut d = period.from;
    while d <= period.to {
        let label = epoch_day(d);
        let v = visitors.get(&label).copied().unwrap_or(0);
        let (payments, customers, revenue_usd, converted, matched_usd, mut by_channel) =
            pays.remove(&label).unwrap_or_default();
        by_channel.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out.push(DayPoint {
            date: d,
            visitors: v,
            payments,
            customers,
            revenue_usd,
            converted,
            matched_revenue_usd: matched_usd,
            conversion: ratio(converted as f64, v),
            revenue_per_visitor: ratio(matched_usd, v),
            hour: None,
            by_channel,
        });
        d = d.next_day().unwrap();
    }
    Ok(Some(out))
}

pub fn hourly(
    ix: &SiteIndex,
    z: &Zones,
    conn: &Connection,
    period: &Period,
    f: &Filter,
) -> anyhow::Result<Option<Vec<DayPoint>>> {
    let scope = ix.scope(f);
    let day = Period {
        from: period.from,
        to: period.from,
        tz: period.tz.clone(),
    };
    let (lo, hi) = z.bounds(conn, &day)?;
    let Some(pieces) = z.pieces(conn, &period.tz, lo, hi, HOUR_US)? else {
        return Ok(None);
    };
    let hour = |label: i64| label.rem_euclid(24);
    let mut visitors = [0u64; 24];
    let mut marks = Marks::new(ix.visitors.len());
    // Labels are hours since the epoch; a repeated local hour shares one label.
    for s in ix.overlapping_ids(lo, hi) {
        if !scope.has(s) {
            continue;
        }
        let sess = &ix.sessions[s as usize];
        let start = pieces.partition_point(|p| p.1 <= sess.first);
        for p in &pieces[start..] {
            if p.0 > sess.last {
                break;
            }
            if marks.first(sess.visitor, p.2) {
                visitors[hour(p.2) as usize] += 1;
            }
        }
    }
    let mut per: [HourAgg; 24] = std::array::from_fn(|_| Default::default());
    for p in ix.pays(lo, hi, &scope) {
        let i = pieces.partition_point(|x| x.1 <= p.ts);
        let e = &mut per[hour(pieces[i].2) as usize];
        e.0 += 1;
        e.1.insert(p.customer);
        e.2 += p.net.unwrap_or(0.0);
        let channel = if p.credited {
            ix.strings.name(p.channel).map(str::to_string)
        } else {
            None
        };
        match e.3.iter_mut().find(|c| c.0 == channel) {
            Some(c) => c.1 += p.net.unwrap_or(0.0),
            None => e.3.push((channel, p.net.unwrap_or(0.0))),
        }
    }
    Ok(Some(
        per.into_iter()
            .enumerate()
            .map(|(h, (n, c, r, mut by_channel))| {
                by_channel.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                DayPoint {
                    date: period.from,
                    visitors: visitors[h],
                    payments: n,
                    customers: c.len() as u64,
                    revenue_usd: r,
                    converted: 0,
                    matched_revenue_usd: 0.0,
                    conversion: None,
                    revenue_per_visitor: None,
                    hour: Some(h as u8),
                    by_channel,
                }
            })
            .collect(),
    ))
}

pub fn breakdown(
    ix: &SiteIndex,
    z: &Zones,
    conn: &Connection,
    period: &Period,
    d: Dimension,
    f: &Filter,
) -> anyhow::Result<Option<Vec<BreakdownRow>>> {
    let scope = ix.scope(f);
    let (lo, hi) = z.bounds(conn, period)?;
    if matches!(d, Dimension::Weekday | Dimension::WeekdayHour) {
        let t = timing_rows(ix, z, conn, &period.tz, (lo, hi), &scope)?;
        let rows = if d == Dimension::Weekday { &t.0 } else { &t.1 };
        return Ok(Some(breakdown_rows(d, rows.clone())));
    }
    let mut rows: Vec<RawRow> = Vec::new();
    match key_of(d) {
        Some(k) => {
            rows.extend(
                ix.touch_visitors(lo, hi, &scope, k)
                    .into_iter()
                    .map(|(key, n)| (false, key, n, 0, 0.0, 0, 0)),
            );
            rows.extend(ix.touch_payments(lo, hi, &scope, k));
        }
        None => {
            rows.extend(
                ix.page_visitors(lo, hi, &scope)
                    .iter()
                    .map(|(&path, &n)| (false, Some(ix.path_name(path)), n, 0, 0.0, 0, 0)),
            );
            rows.extend(ix.page_payments(lo, hi, &scope));
        }
    }
    let mut out = breakdown_rows(d, rows);
    if d == Dimension::Channel {
        for (key, secs) in ix.channel_visit_secs(lo, hi, &scope) {
            if let Some(r) = out.iter_mut().find(|r| !r.unattributed && r.key == key) {
                r.avg_visit_secs = Some(secs);
            }
        }
    }
    Ok(Some(out))
}

/// Weekday rows (key 1 Monday to 7) and cell rows (key "weekday|hour", hour "00" to "23") of visits' first pageviews.
type Timing = (Vec<RawRow>, Vec<RawRow>);

fn timing_rows(
    ix: &SiteIndex,
    z: &Zones,
    conn: &Connection,
    tz: &str,
    (lo, hi): (i64, i64),
    scope: &Scope,
) -> anyhow::Result<Arc<Timing>> {
    let year = |us: i64| {
        time::OffsetDateTime::from_unix_timestamp(us.div_euclid(1_000_000))
            .map_or(1970, |t| t.year())
    };
    let mut segs: Vec<(i64, i64)> = Vec::new();
    for y in year(ix.first_event().unwrap_or(lo).min(lo))..=year(hi) {
        for &(t, off) in z.year(conn, tz, y)?.iter() {
            if segs.last().is_none_or(|l| l.1 != off) {
                segs.push((t, off));
            }
        }
    }
    if scope.all() {
        return Ok(Arc::new(ix.kept_week(lo, hi, tz, segs)));
    }
    Ok(ix.memo(format!("timing {lo} {hi} {tz} {}", scope.1), || {
        ix.count_week(lo, hi, scope, segs).rows()
    }))
}

pub fn last_pages(
    ix: &SiteIndex,
    z: &Zones,
    conn: &Connection,
    period: &Period,
    f: &Filter,
) -> anyhow::Result<Option<Vec<BreakdownRow>>> {
    pages_before(ix, z, conn, period, f, false)
}

pub fn money_pages(
    ix: &SiteIndex,
    z: &Zones,
    conn: &Connection,
    period: &Period,
    f: &Filter,
) -> anyhow::Result<Option<Vec<BreakdownRow>>> {
    pages_before(ix, z, conn, period, f, true)
}

fn pages_before(
    ix: &SiteIndex,
    z: &Zones,
    conn: &Connection,
    period: &Period,
    f: &Filter,
    every: bool,
) -> anyhow::Result<Option<Vec<BreakdownRow>>> {
    let scope = ix.scope(f);
    let (lo, hi) = z.bounds(conn, period)?;
    let rows = if every {
        ix.money_pages(lo, hi, &scope)
    } else {
        ix.last_pages(lo, hi, &scope)
    };
    let mut out: Vec<BreakdownRow> = rows
        .into_iter()
        .map(
            |(path, visitors, payments, revenue_usd, customers)| BreakdownRow {
                key: Some(path.clone()),
                label: path,
                unattributed: false,
                visitors,
                payments,
                customers,
                refunded: 0,
                revenue_usd,
                revenue_per_visitor: ratio(revenue_usd, visitors),
                avg_visit_secs: None,
            },
        )
        .collect();
    sort_rows(&mut out);
    Ok(Some(out))
}

pub fn channel_sources(
    ix: &SiteIndex,
    z: &Zones,
    conn: &Connection,
    period: &Period,
    f: &Filter,
) -> anyhow::Result<Option<ChannelSources>> {
    let scope = ix.scope(f);
    let (lo, hi) = z.bounds(conn, period)?;
    Ok(Some(top_sources(ix.channel_sources(lo, hi, &scope))))
}

pub fn setup(ix: &SiteIndex) -> crate::stats::Setup {
    crate::stats::Setup {
        first_event: ix.first_event().map(crate::stats::from_micros),
        has_goals: ix.has_goals(),
        payments: ix.payments.len() as u64,
        first_match: ix.first_match(),
    }
}

pub fn payment_split(
    ix: &SiteIndex,
    z: &Zones,
    conn: &Connection,
    period: &Period,
) -> anyhow::Result<Option<Vec<crate::stats::ProviderSplit>>> {
    let (lo, hi) = z.bounds(conn, period)?;
    let all = Scope(None, String::new());
    let mut out: Vec<crate::stats::ProviderSplit> = Vec::new();
    let mut ids: Vec<u32> = Vec::new();
    for p in ix.pays(lo, hi, &all) {
        let i = match ids.iter().position(|&x| x == p.provider) {
            Some(i) => i,
            None => {
                ids.push(p.provider);
                out.push(crate::stats::ProviderSplit {
                    provider: ix.path_name(p.provider),
                    first_payments: 0,
                    first_usd: 0.0,
                    renewals: 0,
                    renewal_usd: 0.0,
                    no_visitor: 0,
                    unseen: 0,
                    earlier_usd: 0.0,
                });
                out.len() - 1
            }
        };
        let x = &mut out[i];
        let net = p.net.unwrap_or(0.0);
        if p.renewal {
            x.renewals += 1;
            x.renewal_usd += net;
        } else {
            x.first_payments += 1;
            x.first_usd += net;
        }
        if !p.credited {
            if p.visitor.is_none() {
                x.no_visitor += 1;
            } else {
                x.unseen += 1;
            }
        }
        if p.touch_ts.is_some_and(|t| t < lo) {
            x.earlier_usd += net;
        }
    }
    out.sort_by(|a, b| a.provider.cmp(&b.provider));
    Ok(Some(out))
}

pub fn facets(
    ix: &SiteIndex,
    z: &Zones,
    conn: &Connection,
    period: &Period,
) -> anyhow::Result<Option<Facets>> {
    let (lo, hi) = z.bounds(conn, period)?;
    let (sources, goals) = ix.facets(lo, hi);
    Ok(Some(Facets { sources, goals }))
}
