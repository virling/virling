//! The main pass over the event store, and the Overview cards that read their own tables meanwhile.

use std::collections::HashSet;
use std::sync::Arc;

use tokio::task::JoinHandle;

use super::*;
use crate::events::EventStore;

/// What the Overview read in the main pass.
pub(super) struct Board {
    pub(super) report: crate::stats::Report,
    pub(super) tabs: Vec<(Vec<BreakdownRow>, Vec<BreakdownRow>)>,
    pub(super) hours: Option<(Vec<DayPoint>, Vec<DayPoint>)>,
    pub(super) avg: Option<f64>,
    pub(super) sources: Vec<BreakdownRow>,
}

pub(super) enum Data {
    Overview(Box<Board>),
    Goals(goals::GoalsData),
    Visitors(views::VisitorsData),
    Payments(views::PaymentsData),
    Retention(
        Box<crate::retention::Retention>,
        Option<crate::retention::Mrr>,
    ),
}

/// What every view reads besides its own data.
pub(super) struct Loaded {
    pub(super) split: Vec<ProviderSplit>,
    pub(super) overview: crate::stats::Overview,
    pub(super) all: Option<Totals>,
    pub(super) ret: Option<(crate::retention::Retention, Option<crate::retention::Mrr>)>,
    pub(super) plans: Vec<(String, f64)>,
}

/// The main pass's inputs, moved onto the blocking pool.
pub(super) struct Load {
    pub(super) store: Arc<dyn EventStore>,
    pub(super) id: String,
    pub(super) pq: Period,
    pub(super) wanted: Vec<(&'static str, String)>,
    pub(super) vs: Option<Period>,
    pub(super) hour_vs: Period,
    pub(super) view: &'static str,
    pub(super) rest: HashMap<String, String>,
    pub(super) tz: String,
    pub(super) now: OffsetDateTime,
    pub(super) online: HashSet<String>,
    pub(super) window_days: i64,
    pub(super) public: Option<bool>,
}

pub(super) fn load(l: Load) -> anyhow::Result<(Loaded, Data)> {
    let Load {
        store,
        id,
        pq,
        wanted,
        vs,
        hour_vs,
        view,
        rest,
        tz,
        now,
        online,
        window_days,
        public,
    } = l;
    let f = filter_of(&*store, &id, &pq, &wanted)?;
    let split = store.payment_split(&id, &pq)?;
    let mut overview = store.overview_in(&id, &pq, &f)?;
    if let Some(vs) = &vs {
        overview.previous = store.overview_in(&id, vs, &f)?.current;
    }
    let all = if f.is_empty() {
        None
    } else {
        Some(store.overview(&id, &pq)?.current)
    };
    let data = match view {
        "" => {
            let mut report = store.report_in(&id, &pq, &f)?;
            if let Some(vs) = &vs {
                report.previous_days = store.timeseries_in(&id, vs, &f)?;
            }
            let mut cache: Vec<(Option<Dimension>, Vec<BreakdownRow>)> = vec![
                (Some(Dimension::Channel), report.channels.clone()),
                (Some(Dimension::LandingPage), report.landing_pages.clone()),
                (Some(Dimension::Country), report.countries.clone()),
            ];
            let mut rows_of = |d: Option<Dimension>| -> anyhow::Result<Vec<BreakdownRow>> {
                if let Some(c) = cache.iter().find(|c| c.0 == d) {
                    return Ok(c.1.clone());
                }
                let rows = match d {
                    Some(d) => store.breakdown_in(&id, &pq, d, &f)?,
                    None => store.last_pages_in(&id, &pq, &f)?,
                };
                cache.push((d, rows.clone()));
                Ok(rows)
            };
            let mut tabs = Vec::new();
            for t in cards::all_tabs() {
                let rows = if t == cards::Tab::Money {
                    store.money_pages_in(&id, &pq, &f)?
                } else {
                    rows_of(t.dimension())?
                };
                let mut kids = match t.kids() {
                    Some(d) => rows_of(Some(d))?,
                    None => Vec::new(),
                };
                if t == cards::Tab::Channel {
                    let direct = rows_of(Some(Dimension::DirectKind))?;
                    kids.extend(direct.into_iter().filter(|r| !r.unattributed).filter_map(
                        |mut r| {
                            r.key = Some(format!("Direct|{}", r.key?));
                            Some(r)
                        },
                    ));
                }
                tabs.push((rows, kids));
            }
            let sources = rows_of(Some(Dimension::ChannelSource))?;
            let hours = if pq.from == pq.to {
                Some((
                    store.hourly(&id, &pq, &f)?,
                    store.hourly(&id, &hour_vs, &f)?,
                ))
            } else {
                None
            };
            let channels = if f.is_empty() {
                report.channels.clone()
            } else {
                store.breakdown(&id, &pq, Dimension::Channel)?
            };
            let visitors = all.as_ref().unwrap_or(&overview.current).visitors;
            let attributed: f64 = channels
                .iter()
                .filter(|r| !r.unattributed)
                .map(|r| r.revenue_usd)
                .sum();
            let avg = (visitors > 0 && attributed > 0.0).then_some(attributed / visitors as f64);
            Data::Overview(Box::new(Board {
                report,
                tabs,
                hours,
                avg,
                sources,
            }))
        }
        "goals" => Data::Goals(goals::load(&*store, &id, &pq, &f, &rest)?),
        "visitors" => Data::Visitors(views::load_visitors(&*store, &id, &pq, &tz, now, online)?),
        "payments" => Data::Payments(views::load_payments(
            &*store,
            &id,
            &pq,
            window_days,
            &f,
            now,
        )?),
        _ => Data::Retention(
            Box::new(store.retention(&id, &pq, now)?),
            store.mrr(&id, &pq, now)?,
        ),
    };
    let ret = match public {
        Some(_) => Some((store.retention(&id, &pq, now)?, store.mrr(&id, &pq, now)?)),
        None => None,
    };
    let plans = match public {
        Some(_) => Vec::new(),
        None => store.plans(&id)?,
    };
    Ok((
        Loaded {
            split,
            overview,
            all,
            ret,
            plans,
        },
        data,
    ))
}

pub(super) type Notes = JoinHandle<Result<Vec<(Date, String)>, sqlx::Error>>;

/// Launches and tracked links made in the range, for the chart.
pub(super) fn notes(state: &AppState, ctx: &Ctx, from: Date, to: Date) -> Notes {
    let (db, site, offset) = (state.db.clone(), ctx.site.id.clone(), ctx.offset);
    tokio::spawn(async move {
        let mut notes = crate::launches::between(&db, &site, from, to).await?;
        let lo = from.midnight().assume_offset(offset).unix_timestamp();
        let hi = (to + Duration::days(1))
            .midnight()
            .assume_offset(offset)
            .unix_timestamp();
        for (at, name) in crate::links::created_between(&db, &site, lo, hi).await? {
            if let Ok(t) = OffsetDateTime::from_unix_timestamp(at) {
                notes.push((t.to_offset(offset).date(), format!("Tracked link: {name}")));
            }
        }
        notes.sort_by_key(|n| n.0);
        Ok::<_, sqlx::Error>(notes)
    })
}

/// The Overview cards that read their own tables.
pub(super) struct Early {
    pub(super) links: JoinHandle<sqlx::Result<Vec<crate::links::SiteLink>>>,
    pub(super) bots: JoinHandle<sqlx::Result<Vec<crate::crawlers::BotHits>>>,
    /// Signed in only.
    pub(super) own: Option<Own>,
}

pub(super) struct Own {
    pub(super) spend: JoinHandle<sqlx::Result<String>>,
    pub(super) pays: JoinHandle<Result<Pays, StatusCode>>,
    pub(super) goals: JoinHandle<Result<goal_card::Data, StatusCode>>,
    pub(super) read: JoinHandle<Result<Vec<crate::reading::ReadRow>, StatusCode>>,
    pub(super) speed: JoinHandle<anyhow::Result<crate::speed::Speed>>,
    pub(super) almost: JoinHandle<Result<crate::almost::AlmostPaid, StatusCode>>,
    /// The channels of the period before, unfiltered only.
    pub(super) earlier: Option<JoinHandle<Result<Vec<BreakdownRow>, StatusCode>>>,
}

type Pays = (
    crate::stats::PaymentPage,
    Vec<Option<crate::stats::Journey>>,
);

/// Starts the Overview cards that read their own tables, so they run while the main pass builds the charts.
pub(super) fn early(
    state: &AppState,
    ctx: &Ctx,
    p: &Period,
    (from, to): (Date, Date),
    public: Option<bool>,
    filters: &[(&'static str, String)],
    window_days: i64,
) -> Early {
    let at = |d: Date| d.midnight().assume_offset(ctx.offset).unix_timestamp();
    let (db, site) = (state.db.clone(), ctx.site.id.clone());
    let (lo, hi) = (at(from), at(to + Duration::days(1)) - 1);
    let links = tokio::spawn({
        let (db, site) = (db.clone(), site.clone());
        async move { crate::links::site_links(&db, &site).await }
    });
    let bots = tokio::spawn({
        let (db, site) = (db.clone(), site.clone());
        async move { crate::crawlers::hits(&db, &site, lo, hi).await }
    });
    let own = public.is_none().then(|| {
        let spend = tokio::spawn({
            let (db, site) = (db.clone(), site.clone());
            async move { crate::spend::load(&db, &site).await }
        });
        let (store, sid, per) = (state.events.clone(), site.clone(), p.clone());
        let pays = tokio::spawn(blocking(move || {
            let page = store.payment_list(&sid, &per, crate::stats::PaymentFilter::All, 500, 0)?;
            let seen = customers::journeys(&*store, &sid, &page.rows, window_days)?;
            anyhow::Ok((page, seen))
        }));
        let (store, sid, per) = (state.events.clone(), site.clone(), p.clone());
        let goals = tokio::spawn(blocking(move || goal_card::load(&*store, &sid, &per)));
        let (store, sid, per) = (state.events.clone(), site.clone(), p.clone());
        let read = tokio::spawn(blocking(move || store.reading(&sid, &per)));
        let (db, sid) = (state.db.clone(), site.clone());
        let speed = tokio::spawn(async move { crate::speed::stored(&db, &sid).await });
        let (store, sid, per) = (state.events.clone(), site.clone(), p.clone());
        let almost = tokio::spawn(blocking(move || store.almost_paid(&sid, &per)));
        let earlier = filters.is_empty().then(|| {
            let days = (to - from).whole_days() + 1;
            let before = Period {
                from: from - Duration::days(days),
                to: from - Duration::days(1),
                tz: p.tz.clone(),
            };
            let (store, sid) = (state.events.clone(), site.clone());
            tokio::spawn(blocking(move || {
                store.breakdown(&sid, &before, Dimension::Channel)
            }))
        });
        Own {
            spend,
            pays,
            goals,
            read,
            speed,
            almost,
            earlier,
        }
    });
    Early { links, bots, own }
}
