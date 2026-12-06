//! Admin pages: overview, accounts, sites, signups, beta applications and the audit log.

use super::*;

pub async fn overview(
    State(state): State<AppState>,
    admin: Admin,
    Query(v): Query<View>,
) -> Response {
    let started = Instant::now();
    let plans: sqlx::Result<Vec<(String, i64)>> =
        sqlx::query_as("SELECT plan, count(*) FROM accounts GROUP BY plan")
            .fetch_all(&state.db)
            .await;
    let counts: sqlx::Result<(i64, i64, i64, i64)> = sqlx::query_as(
        "SELECT (SELECT count(*) FROM sites), (SELECT count(*) FROM waitlist), (SELECT count(*) FROM accounts WHERE suspended_at IS NOT NULL), (SELECT count(*) FROM sessions WHERE impersonator IS NOT NULL AND expires_at > ?)",
    )
    .bind(now())
    .fetch_one(&state.db)
    .await;
    let (Ok(plans), Ok((sites, waitlist, suspended, support))) = (plans, counts) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let sqlite_ms = started.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    let mut today = state.events.events_today().unwrap_or_default();
    let events_ms = started.elapsed().as_secs_f64() * 1000.0;
    let total: u64 = today.iter().map(|(_, n)| n).sum();
    today.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let mut busiest = Vec::new();
    for (id, n) in today.into_iter().take(10) {
        let domain: Option<String> = sqlx::query_scalar("SELECT domain FROM sites WHERE id = ?")
            .bind(&id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
        busiest.push((domain.unwrap_or(id), n.to_string()));
    }
    let count = |plan: &str| plans.iter().find(|(p, _)| p == plan).map_or(0, |(_, n)| *n);
    let mut page = v.page(&state, &admin, "overview");
    page.stats = vec![
        (
            "Accounts".into(),
            plans.iter().map(|(_, n)| n).sum::<i64>().to_string(),
        ),
        ("Sites".into(), sites.to_string()),
        ("Paid".into(), count("paid").to_string()),
        ("Founding".into(), count("founding").to_string()),
        ("Free access".into(), count("comped").to_string()),
        ("Suspended".into(), suspended.to_string()),
        ("Signups".into(), waitlist.to_string()),
        ("Events, 24 hours".into(), total.to_string()),
    ];
    let on = |set: bool| if set { "Set" } else { "Not set" }.to_string();
    page.health = vec![
        ("Version".into(), env!("CARGO_PKG_VERSION").into()),
        (
            "Mode".into(),
            if state.config.hosted {
                "Hosted"
            } else {
                "Self-hosted"
            }
            .into(),
        ),
        ("Account database".into(), format!("{sqlite_ms:.1} ms")),
        ("Event database".into(), format!("{events_ms:.1} ms")),
        (
            "Sign-in email".into(),
            if matches!(*state.mailer, crate::mail::Mailer::Smtp { .. }) {
                "SMTP"
            } else {
                "Logged only"
            }
            .into(),
        ),
        (
            "Applications feed".into(),
            on(state.admin.applications.is_some()),
        ),
        ("Support sessions open".into(), support.to_string()),
    ];
    page.busiest = busiest;
    page.admins = admin_emails(&state.db).await.unwrap_or_default();
    render(page)
}

pub async fn accounts(
    State(state): State<AppState>,
    admin: Admin,
    Query(v): Query<View>,
) -> Response {
    let mut page = v.page(&state, &admin, "accounts");
    match account_rows(&state, &page.q, PAGE as i64 + 1, v.offset()).await {
        Ok(mut rows) => {
            let more = rows.len() > PAGE;
            rows.truncate(PAGE);
            (page.prev, page.next) = v.links("/admin/accounts", &page.q, more);
            page.accounts = rows;
            render(page)
        }
        Err(err) => unavailable(err, "listing accounts"),
    }
}

pub async fn account(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<String>,
    Query(v): Query<View>,
) -> Response {
    let found: sqlx::Result<Vec<AccountRow>> = async {
        let email: Option<String> = sqlx::query_scalar("SELECT email FROM accounts WHERE id = ?")
            .bind(&id)
            .fetch_optional(&state.db)
            .await?;
        match email {
            Some(email) => account_rows(&state, &email, 1, 0).await,
            None => Ok(Vec::new()),
        }
    }
    .await;
    let Ok(rows) = found else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some(row) = rows.into_iter().find(|r| r.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(sites) = site_rows(&state, "WHERE s.account_id = ?", &[&id], 100, 0).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let mut page = v.page(&state, &admin, "account");
    page.account = Some(row);
    page.sites = sites;
    render(page)
}

pub async fn sites(State(state): State<AppState>, admin: Admin, Query(v): Query<View>) -> Response {
    let mut page = v.page(&state, &admin, "sites");
    let (lo, hi) = prefix(&page.q);
    let rows = if page.q.is_empty() {
        site_rows(&state, "", &[], PAGE as i64 + 1, v.offset()).await
    } else {
        site_rows(
            &state,
            "WHERE s.domain >= ? AND s.domain < ?",
            &[&lo, &hi],
            PAGE as i64 + 1,
            v.offset(),
        )
        .await
    };
    match rows {
        Ok(mut rows) => {
            let more = rows.len() > PAGE;
            rows.truncate(PAGE);
            (page.prev, page.next) = v.links("/admin/sites", &page.q, more);
            page.sites = rows;
            render(page)
        }
        Err(err) => unavailable(err, "listing sites"),
    }
}

pub async fn signups(
    State(state): State<AppState>,
    admin: Admin,
    Query(v): Query<View>,
) -> Response {
    let rows: sqlx::Result<Vec<(String, String, Option<String>, String)>> = sqlx::query_as(
        "SELECT email, wedge, clients, created_at FROM waitlist ORDER BY rowid DESC LIMIT ? OFFSET ?",
    )
    .bind(PAGE as i64 + 1)
    .bind(v.offset())
    .fetch_all(&state.db)
    .await;
    match rows {
        Ok(mut rows) => {
            let more = rows.len() > PAGE;
            rows.truncate(PAGE);
            let mut page = v.page(&state, &admin, "signups");
            (page.prev, page.next) = v.links("/admin/signups", "", more);
            page.signups = rows
                .into_iter()
                .map(|(email, wedge, clients, created)| SignupRow {
                    email,
                    wedge,
                    clients: clients.unwrap_or_default(),
                    created: when(created.parse().unwrap_or_default()),
                })
                .collect();
            render(page)
        }
        Err(err) => unavailable(err, "listing signups"),
    }
}

pub(super) async fn fetch_applications(state: &AppState) {
    let fetched = async {
        let (url, token) = state.admin.applications.as_ref()?;
        let res = state
            .http
            .get(url)
            .bearer_auth(token)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        res.json::<Vec<Application>>().await.ok()
    }
    .await;
    let mut beta = state.admin.beta.lock().unwrap();
    beta.fetching = false;
    beta.fetched = Some(Instant::now());
    beta.failed = fetched.is_none();
    if let Some(rows) = fetched {
        beta.rows = rows;
    }
}

pub async fn beta(State(state): State<AppState>, admin: Admin, Query(v): Query<View>) -> Response {
    let (rows, failed) = {
        let mut beta = state.admin.beta.lock().unwrap();
        let stale = beta.fetched.is_none_or(|t| t.elapsed() > BETA_TTL);
        if stale && !beta.fetching && state.admin.applications.is_some() {
            beta.fetching = true;
            tokio::spawn({
                let state = state.clone();
                async move { fetch_applications(&state).await }
            });
        }
        (beta.rows.clone(), beta.failed)
    };
    let invited: sqlx::Result<Vec<String>> = sqlx::query_scalar("SELECT email FROM beta_invites")
        .fetch_all(&state.db)
        .await;
    let Ok(invited) = invited else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let mut page = v.page(&state, &admin, "applications");
    page.note = match (&state.admin.applications, failed, rows.is_empty()) {
        (None, ..) => "Applications live with the website. Set VIRLING_APPLICATIONS_URL and VIRLING_APPLICATIONS_TOKEN to list them here.",
        (_, true, _) => "The applications feed did not answer. Showing the last list; reload to retry.",
        (_, _, true) => "No applications yet, or still loading. Reload in a moment.",
        _ => "",
    }
    .into();
    page.applications = rows
        .into_iter()
        .map(|a| ApplicationRow {
            invited: invited.contains(&a.email.to_ascii_lowercase()),
            email: a.email,
            wedge: a.wedge,
            site: a.site.unwrap_or_default(),
            payments: a.payments.unwrap_or_default(),
            revenue: a.revenue.unwrap_or_default(),
            audience: a.audience.unwrap_or_default(),
            created: when(a.created_at / 1000),
        })
        .collect();
    render(page)
}

pub async fn audit_page(
    State(state): State<AppState>,
    admin: Admin,
    Query(v): Query<View>,
) -> Response {
    let rows: sqlx::Result<Vec<(String, String, String, String, i64)>> = sqlx::query_as(
        "SELECT admin, action, target, detail, created_at FROM audit_log ORDER BY id DESC LIMIT 100",
    )
    .fetch_all(&state.db)
    .await;
    match rows {
        Ok(rows) => {
            let mut page = v.page(&state, &admin, "audit");
            page.audit = rows
                .into_iter()
                .map(|(admin, action, target, detail, at)| AuditRow {
                    admin,
                    action,
                    target,
                    detail,
                    created: when(at),
                })
                .collect();
            render(page)
        }
        Err(err) => unavailable(err, "reading the audit log"),
    }
}
