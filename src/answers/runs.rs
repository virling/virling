//! Server keys, spend, and running the questions on schedule.

use super::*;

/// Server-wide assistant keys and OpenRouter key from the environment; Debug only says which are set.
#[derive(Clone, Default)]
pub struct ServerKeys(pub [Option<String>; 4], pub Option<String>);

impl ServerKeys {
    pub fn get(&self, a: Assistant) -> Option<&str> {
        let i = Assistant::ALL.iter().position(|x| *x == a)?;
        self.0[i].as_deref().filter(|k| !k.is_empty())
    }

    pub fn router(&self) -> Option<&str> {
        self.1.as_deref().filter(|k| !k.is_empty())
    }
}

impl std::fmt::Debug for ServerKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut set: Vec<&str> = Assistant::ALL
            .iter()
            .filter(|a| self.get(**a).is_some())
            .map(|a| a.as_str())
            .collect();
        if self.router().is_some() {
            set.push(ROUTER);
        }
        write!(f, "ServerKeys([{}])", set.join(", "))
    }
}

type KeyRow = (String, Vec<u8>, Vec<u8>);

/// The key each assistant asks with: the server's, else the site's own on a self-hosted server, else an OpenRouter key, flagged true.
pub(super) async fn keys_for(
    state: &AppState,
    site_id: &str,
) -> anyhow::Result<Vec<(Assistant, String, bool)>> {
    let rows: Vec<KeyRow> = if state.config.hosted {
        Vec::new()
    } else {
        sqlx::query_as("SELECT provider, key_ciphertext, key_nonce FROM ai_keys WHERE site_id = ?")
            .bind(site_id)
            .fetch_all(&state.db)
            .await?
    };
    let router = match state.config.ai_keys.router() {
        Some(k) => Some(k.to_string()),
        None => rows
            .iter()
            .find(|r| r.0 == ROUTER)
            .map(|r| state.vault.decrypt(&r.1, &r.2))
            .transpose()?,
    };
    let mut out = Vec::new();
    for a in Assistant::ALL {
        if let Some(k) = state.config.ai_keys.get(a) {
            out.push((a, k.to_string(), false));
        } else if let Some(r) = rows.iter().find(|r| r.0 == a.as_str()) {
            out.push((a, state.vault.decrypt(&r.1, &r.2)?, false));
        } else if let Some(k) = &router {
            out.push((a, k.clone(), true));
        }
    }
    Ok(out)
}

/// Paid and founding accounts get hosted runs; every site runs on a self-hosted server.
pub async fn paid(state: &AppState, site_id: &str) -> sqlx::Result<bool> {
    if !state.config.hosted {
        return Ok(true);
    }
    let paid: Option<bool> = sqlx::query_scalar(
        "SELECT a.plan IN ('paid', 'founding', 'comped', 'lifetime') FROM sites s JOIN accounts a ON a.id = s.account_id WHERE s.id = ?",
    )
    .bind(site_id)
    .fetch_optional(&state.db)
    .await?;
    Ok(paid.unwrap_or(false))
}

/// Assistants a site's questions go to.
pub async fn usable(state: &AppState, site_id: &str) -> sqlx::Result<Vec<Assistant>> {
    if !paid(state, site_id).await? {
        return Ok(Vec::new());
    }
    let own: Vec<String> = if state.config.hosted {
        Vec::new()
    } else {
        sqlx::query_scalar("SELECT provider FROM ai_keys WHERE site_id = ?")
            .bind(site_id)
            .fetch_all(&state.db)
            .await?
    };
    Ok(Assistant::ALL
        .into_iter()
        .filter(|a| {
            state.config.ai_keys.get(*a).is_some()
                || state.config.ai_keys.router().is_some()
                || own.iter().any(|o| o == a.as_str() || o == ROUTER)
        })
        .collect())
}

/// Suggests questions for new sites with visits and asks every due site's questions on its schedule, forever.
pub async fn run(state: AppState) {
    loop {
        if let Err(err) = prepare(&state).await {
            tracing::error!(%err, "suggesting AI answer questions failed");
        }
        if let Err(err) = run_due(&state).await {
            tracing::error!(%err, "AI answers round failed");
        }
        tokio::time::sleep(EVERY).await;
    }
}

/// Saves suggested questions and names for sites with visits and none saved yet.
async fn prepare(state: &AppState) -> anyhow::Result<()> {
    let sites: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT s.id, s.domain, i.title FROM sites s LEFT JOIN site_icons i ON i.site_id = s.id
         LEFT JOIN ai_settings a ON a.site_id = s.id WHERE a.questions IS NULL OR a.questions = ''",
    )
    .fetch_all(&state.db)
    .await?;
    for (id, domain, title) in sites {
        let store = state.events.clone();
        let site = id.clone();
        let top = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
            if store.first_event(&site)?.is_none() {
                return Ok(None);
            }
            let to = OffsetDateTime::now_utc().date();
            let period = Period {
                from: to - time::Duration::days(29),
                to,
                tz: "UTC".into(),
            };
            let keys = |d| -> anyhow::Result<Vec<String>> {
                Ok(store
                    .breakdown(&site, &period, d)?
                    .into_iter()
                    .filter_map(|r| r.key)
                    .take(10)
                    .collect())
            };
            Ok(Some((
                keys(Dimension::LandingPage)?,
                keys(Dimension::Keyword)?,
            )))
        })
        .await??;
        let Some((pages, keywords)) = top else {
            continue;
        };
        let questions = suggest(&domain, title.as_deref(), &pages, &keywords);
        save_settings(
            &state.db,
            &id,
            &questions,
            &auto_names(&domain, title.as_deref()),
        )
        .await?;
    }
    Ok(())
}

async fn run_due(state: &AppState) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM ai_replies WHERE day < ?")
        .bind(today() - 1)
        .execute(&state.db)
        .await?;
    let due: Vec<String> = sqlx::query_scalar(
        "SELECT site_id FROM ai_settings WHERE questions != '' AND run_day <= ? - every_days",
    )
    .bind(today())
    .fetch_all(&state.db)
    .await?;
    for site in due {
        if !usable(state, &site).await?.is_empty() && claim(&state.db, &site, false).await? {
            run_site(state, &site, &|a| {
                a.map_or(ROUTER_BASE, Assistant::base).to_string()
            })
            .await;
        }
    }
    Ok(())
}

/// Takes a run for a site: a scheduled one its frequency after the last, a manual one once a day.
pub async fn claim(db: &SqlitePool, site_id: &str, manual: bool) -> sqlx::Result<bool> {
    let manual = i64::from(manual);
    let done = sqlx::query(
        "UPDATE ai_settings SET manual_runs = CASE WHEN run_day = ?1 THEN manual_runs + ?2 ELSE ?2 END,
           run_day = ?1, last_run_at = ?3
         WHERE site_id = ?4 AND (run_day <= ?1 - every_days OR (?2 = 1 AND (run_day < ?1 OR manual_runs < ?5)))",
    )
    .bind(today())
    .bind(manual)
    .bind(OffsetDateTime::now_utc().unix_timestamp())
    .bind(site_id)
    .bind(MANUAL_PER_DAY)
    .execute(db)
    .await?;
    Ok(done.rows_affected() == 1)
}

fn month() -> String {
    let d = OffsetDateTime::now_utc().date();
    format!("{}-{:02}", d.year(), u8::from(d.month()))
}

/// Estimated USD spent on AI answers this month, server-wide.
pub async fn spent(db: &SqlitePool) -> sqlx::Result<f64> {
    Ok(
        sqlx::query_scalar("SELECT usd FROM ai_spend WHERE month = ?")
            .bind(month())
            .fetch_optional(db)
            .await?
            .unwrap_or(0.0),
    )
}

pub(crate) async fn add_spend(db: &SqlitePool, usd: f64) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO ai_spend (month, usd) VALUES (?, ?) ON CONFLICT (month) DO UPDATE SET usd = usd + excluded.usd",
    )
    .bind(month())
    .bind(usd)
    .execute(db)
    .await?;
    Ok(())
}

/// Asks each question to each assistant with a key and stores the answers; a failing key stops at its first error; `base` is OpenRouter's for None.
pub async fn run_site(
    state: &AppState,
    site_id: &str,
    base: &(dyn Fn(Option<Assistant>) -> String + Sync),
) {
    if !RUNNING
        .lock()
        .unwrap()
        .get_or_insert_default()
        .insert(site_id.to_string())
    {
        return;
    }
    if let Err(err) = ask_all(state, site_id, base).await {
        tracing::error!(%err, site = %site_id, "AI answers run failed");
    }
    if let Some(set) = RUNNING.lock().unwrap().as_mut() {
        set.remove(site_id);
    }
}

/// Today's reply to a question from another site's run, so an identical question is asked once a day.
async fn cached(db: &SqlitePool, day: i64, a: Assistant, q: &str) -> sqlx::Result<Option<Reply>> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT text, urls FROM ai_replies WHERE day = ? AND provider = ? AND question = ?",
    )
    .bind(day)
    .bind(a.as_str())
    .bind(q)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(text, urls)| Reply {
        text,
        urls: serde_json::from_str(&urls).unwrap_or_default(),
        cost: None,
    }))
}

async fn ask_all(
    state: &AppState,
    site_id: &str,
    base: &(dyn Fn(Option<Assistant>) -> String + Sync),
) -> anyhow::Result<()> {
    let (questions, saved, domain): (String, String, String) = sqlx::query_as(
        "SELECT a.questions, a.names, s.domain FROM ai_settings a JOIN sites s ON s.id = a.site_id WHERE a.site_id = ?",
    )
    .bind(site_id)
    .fetch_one(&state.db)
    .await?;
    let names = names(&saved, &domain);
    let day = today();
    let (mut asked, mut reused, mut cost) = (0, 0, 0.0);
    let mut routed: Option<Option<String>> = None;
    let (mut tried, mut failed) = (0, Vec::new());
    'keys: for (a, key, router) in keys_for(state, site_id).await? {
        let price = if router { a.router_cost() } else { a.cost() };
        let url = base((!router).then_some(a));
        let mut error = None;
        for q in clean_questions(&questions) {
            let reply = match cached(&state.db, day, a, &q).await? {
                Some(r) => {
                    reused += 1;
                    r
                }
                None => {
                    if let Some(budget) = state.config.ai_budget_usd
                        && spent(&state.db).await? + price > budget
                    {
                        tracing::warn!(budget, "AI answers paused: this month's budget is used");
                        break 'keys;
                    }
                    match a.ask(&state.http, &url, &key, &q, router).await {
                        Ok(r) => {
                            asked += 1;
                            let usd = r.cost.unwrap_or(price);
                            cost += usd;
                            add_spend(&state.db, usd).await?;
                            sqlx::query(
                                "INSERT OR REPLACE INTO ai_replies (day, provider, question, text, urls) VALUES (?, ?, ?, ?, ?)",
                            )
                            .bind(day)
                            .bind(a.as_str())
                            .bind(&q)
                            .bind(&r.text)
                            .bind(serde_json::to_string(&r.urls).unwrap_or_default())
                            .execute(&state.db)
                            .await?;
                            r
                        }
                        Err(err) => {
                            tracing::warn!(provider = a.as_str(), site = %site_id, %err, "AI answer failed");
                            error = Some(err.to_string());
                            break;
                        }
                    }
                }
            };
            let found = analyze(&reply, &names, &domain);
            let mut conn = state.db.acquire().await?;
            save(&mut conn, site_id, day, a, &q, &found, &reply.text).await?;
        }
        tried += 1;
        if let Some(err) = &error {
            failed.push(format!("{}\t{}", a.as_str(), reason(err)));
        }
        if router {
            routed = Some(routed.flatten().or(error));
            continue;
        }
        sqlx::query("UPDATE ai_keys SET last_error = ? WHERE site_id = ? AND provider = ?")
            .bind(error)
            .bind(site_id)
            .bind(a.as_str())
            .execute(&state.db)
            .await?;
    }
    if let Some(error) = routed {
        sqlx::query("UPDATE ai_keys SET last_error = ? WHERE site_id = ? AND provider = ?")
            .bind(error)
            .bind(site_id)
            .bind(ROUTER)
            .execute(&state.db)
            .await?;
    }
    let all = tried > 0 && failed.len() == tried;
    // A run where every assistant failed gives back the day's run now.
    sqlx::query(
        "UPDATE ai_settings SET run_errors = ?, run_failed = ?,
           manual_runs = CASE WHEN ? THEN max(manual_runs - 1, 0) ELSE manual_runs END WHERE site_id = ?",
    )
    .bind(failed.join("\n"))
    .bind(all)
    .bind(all)
    .bind(site_id)
    .execute(&state.db)
    .await?;
    if state.config.hosted {
        credits_alert(state, &failed, asked > 0).await?;
    }
    let month_usd = spent(&state.db).await?;
    tracing::info!(
        site = %site_id,
        asked,
        reused,
        failed = failed.len(),
        usd = cost,
        month_usd,
        "AI answers run done"
    );
    Ok(())
}

pub(super) const CREDITS: &str = "provider out of credits";

/// Plain words for a provider's error; customers never see the raw message.
pub fn reason(err: &str) -> &'static str {
    let e = err.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| e.contains(w));
    if has(&["credit", "quota", "balance", "billing", "payment", "402"]) {
        CREDITS
    } else if has(&["key", "auth", "permission", "401", "403"]) {
        "invalid key"
    } else if has(&["rate limit", "too many", "429"]) {
        "rate limited"
    } else {
        "provider error"
    }
}

/// "ChatGPT, Gemini (provider out of credits), Claude (invalid key)" from a run's stored errors.
pub fn failures(stored: &str) -> String {
    let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
    for (provider, why) in stored.lines().filter_map(|l| l.split_once('\t')) {
        let name = Assistant::parse(provider).map_or(provider, |a| a.name());
        match groups.iter_mut().find(|g| g.0 == why) {
            Some(g) => g.1.push(name),
            None => groups.push((why, vec![name])),
        }
    }
    groups
        .iter()
        .map(|(why, names)| format!("{} ({why})", names.join(", ")))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The dashboard's line about the last run's failures, empty when every assistant answered.
pub async fn last_failed(db: &SqlitePool, site_id: &str) -> sqlx::Result<String> {
    let row: Option<(String, bool)> =
        sqlx::query_as("SELECT run_errors, run_failed FROM ai_settings WHERE site_id = ?")
            .bind(site_id)
            .fetch_optional(db)
            .await?;
    Ok(match row {
        Some((errors, all)) if !errors.is_empty() => format!(
            "Last run {}failed: {}.",
            if all { "" } else { "partly " },
            failures(&errors)
        ),
        _ => String::new(),
    })
}

/// Emails the operators once when the server's provider credits run out, again only after a run gets answers.
pub(super) async fn credits_alert(
    state: &AppState,
    failed: &[String],
    answered: bool,
) -> anyhow::Result<()> {
    if answered {
        sqlx::query("DELETE FROM ai_alerts WHERE reason = ?")
            .bind(CREDITS)
            .execute(&state.db)
            .await?;
        return Ok(());
    }
    let out: Vec<&str> = failed
        .iter()
        .filter_map(|f| f.split_once('\t'))
        .filter(|f| f.1 == CREDITS)
        .map(|f| f.0)
        .collect();
    if out.is_empty() {
        return Ok(());
    }
    let new = sqlx::query("INSERT OR IGNORE INTO ai_alerts (reason, sent_at) VALUES (?, ?)")
        .bind(CREDITS)
        .bind(OffsetDateTime::now_utc().unix_timestamp())
        .execute(&state.db)
        .await?;
    if new.rows_affected() == 0 {
        return Ok(());
    }
    let text = format!(
        "AI answers runs are failing because the server's provider account is out of credits: {}.\n\nTop up the account; runs pick up again on their own. This email is sent once until a run gets answers again.\n",
        out.join(", ")
    );
    let html = format!("<p>{}</p>", text.trim().replace("\n\n", "</p><p>"));
    for to in crate::admin::admin_emails(&state.db).await? {
        if let Err(err) = state
            .mailer
            .send(
                &to,
                "AI answers: provider out of credits",
                text.clone(),
                html.clone(),
            )
            .await
        {
            tracing::error!(%err, "emailing the AI credits alert failed");
        }
    }
    Ok(())
}
