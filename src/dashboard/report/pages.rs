//! Report pages, the public share page and the report settings forms.

use super::*;

#[derive(Deserialize, Default)]
pub struct WeekQuery {
    week: Option<String>,
    sent: Option<u32>,
    saved: Option<String>,
    error: Option<String>,
}

/// The schedule line and the fields of its popover.
pub struct SchedView {
    on: bool,
    day: &'static str,
    time: String,
    first: String,
    more: String,
    next: String,
    days: Vec<(u8, &'static str, bool)>,
    minute: u16,
    times: Vec<Opt>,
    recipients: String,
    tz: String,
    /// The Slack webhook the report is also posted to; empty when none.
    slack: String,
}

#[derive(Template)]
#[template(path = "report.html")]
struct ReportPage {
    domain: String,
    report: ReportView,
    weeks: Vec<Opt>,
    week: String,
    week_param: String,
    sched: SchedView,
    notice: String,
    alert: &'static str,
    branded: bool,
    agency: bool,
    /// "All visitors" then each saved segment, on for the one the report shows.
    segments: Vec<Opt>,
}

#[derive(Template)]
#[template(path = "report_shared.html")]
struct SharedPage {
    report: ReportView,
    weeks: Vec<Opt>,
    week: String,
    week_param: String,
}

fn sched_view(s: &Schedule, ctx: &Ctx, slack: Option<String>) -> SchedView {
    let now = OffsetDateTime::now_utc();
    SchedView {
        on: s.on && (!s.recipients.is_empty() || slack.is_some()),
        day: schedule::DAYS[usize::from(s.weekday)].1,
        time: schedule::clock(s.minute),
        first: s.recipients.first().cloned().unwrap_or_default(),
        more: match s.recipients.len() {
            0 | 1 => String::new(),
            2 => " and 1 more".into(),
            n => format!(" and {} more", n - 1),
        },
        next: super::super::day(schedule::next(now, ctx.offset, s)),
        days: schedule::DAYS
            .iter()
            .enumerate()
            .map(|(i, (short, _))| (i as u8, *short, i == usize::from(s.weekday)))
            .collect(),
        minute: s.minute,
        times: (0..48u16)
            .map(|i| Opt {
                label: schedule::clock(i * 30),
                href: (i * 30).to_string(),
                on: i * 30 == s.minute,
                count: String::new(),
            })
            .collect(),
        recipients: s.recipients.join("\n"),
        tz: ctx.site.timezone.clone(),
        slack: slack.unwrap_or_default(),
    }
}

pub async fn page(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Query(q): Query<WeekQuery>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "report").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let monday = pick_week(ctx.today, q.week.as_deref());
    let report = match view(&state, &ctx.site, monday, true).await {
        Ok(r) => r,
        Err(code) => return code.into_response(),
    };
    let Ok((sched, _)) = schedule::load(&state.db, &ctx.site.id).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let saved = match super::super::segments::list(&state.db, &ctx.site.id, &ctx.user).await {
        Ok(s) => s,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let mut segments: Vec<Opt> = Vec::new();
    if !saved.is_empty() {
        segments.push(Opt {
            label: "All visitors".into(),
            href: String::new(),
            on: report.segment.is_empty(),
            count: String::new(),
        });
    }
    let current = super::super::segments::of_report(&state.db, &ctx.site.id)
        .await
        .ok()
        .flatten()
        .map(|s| s.id);
    segments.extend(saved.into_iter().map(|s| Opt {
        on: current.as_deref() == Some(s.id.as_str()),
        label: s.name,
        href: s.id,
        count: String::new(),
    }));
    let base = sites::app_path(&ctx.site.domain, "report");
    let notice = match (q.sent, q.saved.as_deref()) {
        (Some(1), _) => "Sent the report to 1 person.".into(),
        (Some(n), _) => format!("Sent the report to {n} people."),
        (_, Some("note")) => "Saved your note.".into(),
        (_, Some("schedule")) => "Saved the schedule.".into(),
        (_, Some("segment")) => "The report now shows the picked segment.".into(),
        _ => String::new(),
    };
    render(ReportPage {
        alert: match q.error.as_deref() {
            Some("recipients") => "Add one or more valid email addresses, up to 10.",
            Some("slack") => {
                "Paste a Slack incoming webhook URL, starting with https://hooks.slack.com/."
            }
            Some("none") => "Add who gets the report first: open Change schedule.",
            Some("send") => "The email could not be sent. Check the mail settings and try again.",
            Some("limit") => "That is 5 sends in an hour. Try again later.",
            _ => "",
        },
        notice,
        branded: !report.agency.is_empty() || !report.logo.is_empty(),
        agency: ctx.shell.agency,
        segments,
        domain: ctx.site.domain.clone(),
        weeks: week_opts(ctx.today, monday, &base),
        week: week_short(monday),
        week_param: if monday == last_week(ctx.today) {
            String::new()
        } else {
            monday.to_string()
        },
        sched: sched_view(
            &sched,
            &ctx,
            schedule::slack_url(&state, &ctx.site.id).await,
        ),
        report,
    })
}

/// The report behind a read-only link, without sign-in or Virling branding.
pub async fn shared(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Query(q): Query<WeekQuery>,
) -> Response {
    let site: Result<Option<Site>, _> = sqlx::query_as(
        "SELECT s.id, s.domain, s.timezone, s.cookieless, s.same_visit, s.return_minutes, s.sample_data, s.ignore_ips, s.track_revenue FROM report_brands b JOIN sites s ON s.id = b.site_id WHERE b.share_token = ? AND s.sample_data = 0",
    )
    .bind(&token)
    .fetch_optional(&state.db)
    .await;
    let site = match site {
        Ok(Some(site)) => site,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let store = state.events.clone();
    let tz = site.timezone.clone();
    let offset = match blocking(move || store.utc_offset(&tz)).await {
        Ok(o) => o,
        Err(code) => return code.into_response(),
    };
    let today = OffsetDateTime::now_utc().to_offset(offset).date();
    let monday = pick_week(today, q.week.as_deref());
    let report = match view(&state, &site, monday, false).await {
        Ok(r) => r,
        Err(code) => return code.into_response(),
    };
    render(SharedPage {
        report,
        weeks: week_opts(today, monday, &format!("/r/{token}")),
        week: week_short(monday),
        week_param: String::new(),
    })
}

fn back(domain: &str, week: &str, flag: &str) -> Redirect {
    let base = sites::app_path(domain, "report");
    Redirect::to(&if week.is_empty() {
        format!("{base}?{flag}")
    } else {
        format!("{base}?week={week}&{flag}")
    })
}

/// A week param worth keeping in a redirect: a plain date.
fn week_param(week: Option<&str>) -> String {
    week.filter(|w| super::super::daterange::parse_day(w).is_some())
        .unwrap_or_default()
        .to_string()
}

#[derive(Deserialize)]
pub struct NoteInput {
    note: String,
    week: Option<String>,
}

pub async fn save_note(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<NoteInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "report").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let note: String = input.note.trim().chars().take(NOTE_MAX).collect();
    let note = note.replace("\r\n", "\n");
    if let Err(err) = sqlx::query(
        "INSERT INTO report_brands (site_id, note) VALUES (?, ?)
         ON CONFLICT(site_id) DO UPDATE SET note = excluded.note",
    )
    .bind(&ctx.site.id)
    .bind(&note)
    .execute(&state.db)
    .await
    {
        tracing::error!(%err, "saving the report note failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    back(
        &ctx.site.domain,
        &week_param(input.week.as_deref()),
        "saved=note",
    )
    .into_response()
}

#[derive(Deserialize)]
pub struct ScheduleInput {
    on: Option<String>,
    weekday: u8,
    minute: u16,
    recipients: String,
    #[serde(default)]
    slack: String,
    week: Option<String>,
}

pub async fn save_schedule(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<ScheduleInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "report").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let week = week_param(input.week.as_deref());
    let on = input.on.is_some();
    let slack = input.slack.trim();
    if !slack.is_empty() && !schedule::valid_slack(slack) {
        return back(&ctx.site.domain, &week, "error=slack").into_response();
    }
    let recipients = match schedule::recipients(&input.recipients) {
        _ if !ctx.shell.agency => vec![ctx.shell.email.clone()],
        Some(r) if !(on && r.is_empty() && slack.is_empty()) => r,
        _ => return back(&ctx.site.domain, &week, "error=recipients").into_response(),
    };
    let s = Schedule {
        on,
        weekday: input.weekday.min(6),
        minute: input.minute.min(24 * 60 - 1),
        recipients,
        from: OffsetDateTime::now_utc().unix_timestamp(),
    };
    if let Err(err) = schedule::save(&state.db, &ctx.site.id, &s).await {
        tracing::error!(%err, "saving the report schedule failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let slack = Some(slack).filter(|s| !s.is_empty());
    if let Err(err) = schedule::set_slack(&state, &ctx.site.id, slack).await {
        tracing::error!(%err, "saving the Slack webhook failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    back(&ctx.site.domain, &week, "saved=schedule").into_response()
}

#[derive(Deserialize)]
pub struct SegmentInput {
    segment: String,
    week: Option<String>,
}

/// Limits the report, the shared link and the weekly email to a saved segment, or none.
pub async fn save_segment(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<SegmentInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "report").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let week = week_param(input.week.as_deref());
    let res = sqlx::query(
        "INSERT INTO report_brands (site_id, segment_id)
         SELECT ?1, (SELECT id FROM segments WHERE id = ?2 AND site_id = ?1)
         ON CONFLICT(site_id) DO UPDATE SET segment_id = excluded.segment_id",
    )
    .bind(&ctx.site.id)
    .bind(&input.segment)
    .execute(&state.db)
    .await;
    if let Err(err) = res {
        tracing::error!(%err, "saving the report segment failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    back(&ctx.site.domain, &week, "saved=segment").into_response()
}

#[derive(Deserialize)]
pub struct SendInput {
    week: Option<String>,
}

/// Sends the shown week's report to the recipients now.
pub async fn send_now(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<SendInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "report").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let week = week_param(input.week.as_deref());
    if !state.limiter.allow_per(
        &format!("report-send:{}", ctx.site.id),
        SENDS_PER_HOUR,
        3600,
    ) {
        return back(&ctx.site.domain, &week, "error=limit").into_response();
    }
    let Ok((s, _)) = schedule::load(&state.db, &ctx.site.id).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let to = if ctx.shell.agency {
        s.recipients
    } else {
        vec![ctx.shell.email.clone()]
    };
    if to.is_empty() && schedule::slack_url(&state, &ctx.site.id).await.is_none() {
        return back(&ctx.site.domain, &week, "error=none").into_response();
    }
    let monday = pick_week(ctx.today, input.week.as_deref());
    match schedule::send(&state, &ctx.site, monday, &to).await {
        Ok(n) => {
            if monday == last_week(ctx.today)
                && let Err(err) = schedule::record(&state.db, &ctx.site.id, monday, n).await
            {
                tracing::error!(%err, "recording a report send failed");
            }
            back(&ctx.site.domain, &week, &format!("sent={n}")).into_response()
        }
        Err(err) => {
            tracing::error!(%err, "sending the report failed");
            back(&ctx.site.domain, &week, "error=send").into_response()
        }
    }
}
