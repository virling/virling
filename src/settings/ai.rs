//! The AI visibility settings: keys, questions and runs.

use super::*;

/// Questions and names as typed, shown again when they do not save.
pub(super) type Typed = (Vec<String>, String);

pub(super) async fn ai_settings(
    state: &AppState,
    site_id: &str,
    domain: &str,
    q: &SavedQuery,
    typed: Option<&Typed>,
) -> sqlx::Result<AiSettings> {
    let hosted = state.config.hosted;
    let keys: Vec<AiKeyRow> = if hosted {
        Vec::new()
    } else {
        sqlx::query_as(
            "SELECT provider, key_ciphertext, key_nonce, last_error FROM ai_keys WHERE site_id = ?",
        )
        .bind(site_id)
        .fetch_all(&state.db)
        .await?
    };
    let saved: Option<AiSettingsRow> = sqlx::query_as(
        "SELECT questions, names, last_run_at, run_day, manual_runs, every_days, run_errors, run_failed FROM ai_settings WHERE site_id = ?",
    )
    .bind(site_id)
    .fetch_optional(&state.db)
    .await?;
    let title: Option<String> =
        sqlx::query_scalar("SELECT title FROM site_icons WHERE site_id = ?")
            .bind(site_id)
            .fetch_optional(&state.db)
            .await?
            .flatten();
    let (questions, names, last_run, run_day, manual, every, errors, failed) = saved.unwrap_or((
        String::new(),
        String::new(),
        None,
        0,
        0,
        answers::EVERY_DAYS,
        String::new(),
        false,
    ));
    let often = answers::FREQUENCIES
        .iter()
        .find(|f| f.0 == every)
        .map_or("week", |f| f.1);
    let suggested = questions.is_empty();
    let (questions, names) = match typed {
        Some((q, n)) => (q.clone(), n.clone()),
        None if suggested => (
            answers::suggest(domain, title.as_deref(), &[], &[]),
            answers::auto_names(domain, title.as_deref()),
        ),
        None => (answers::clean_questions(&questions), names),
    };
    let server = &state.config.ai_keys;
    let replace = q.replace.as_deref().and_then(Assistant::parse);
    let mut views: Vec<AiKeyView> = Assistant::ALL
        .into_iter()
        .filter(|_| !hosted)
        .map(|a| {
            let row = keys.iter().find(|k| k.0 == a.as_str());
            AiKeyView {
                key: a.as_str(),
                name: a.provider_name(),
                icon: crate::icons::source(a.logo(), 20),
                about: format!("{}, about {} a question", a.model(), cents(a.cost())),
                placeholder: a.placeholder(),
                help_url: a.help_url(),
                hint: row
                    .and_then(|k| state.vault.decrypt(&k.1, &k.2).ok())
                    .map(|k| crate::onboarding::key_hint(&k))
                    .unwrap_or_default(),
                error: row.and_then(|k| k.3.clone()).unwrap_or_default(),
                server: server.get(a).is_some(),
                connected: row.is_some(),
                replacing: row.is_some() && replace == Some(a),
            }
        })
        .collect();
    let row = keys.iter().find(|k| k.0 == answers::ROUTER);
    if !hosted {
        views.push(AiKeyView {
            key: answers::ROUTER,
            name: "OpenRouter",
            icon: crate::icons::source("openrouter", 20),
            about: "Asks for every assistant above without its own key".into(),
            placeholder: "sk-or-...",
            help_url: "https://openrouter.ai/settings/keys",
            hint: row
                .and_then(|k| state.vault.decrypt(&k.1, &k.2).ok())
                .map(|k| crate::onboarding::key_hint(&k))
                .unwrap_or_default(),
            error: row.and_then(|k| k.3.clone()).unwrap_or_default(),
            server: server.router().is_some(),
            connected: row.is_some(),
            replacing: row.is_some() && q.replace.as_deref() == Some(answers::ROUTER),
        });
    }
    let paid = answers::paid(state, site_id).await?;
    let routed = server.router().is_some() || row.is_some();
    // Cost per question of each assistant that runs, through OpenRouter when it has no own key.
    let usable: Vec<f64> = Assistant::ALL
        .into_iter()
        .filter(|_| paid)
        .filter_map(|a| {
            if server.get(a).is_some() || keys.iter().any(|k| k.0 == a.as_str()) {
                Some(a.cost())
            } else {
                routed.then(|| a.router_cost())
            }
        })
        .collect();
    let n = questions.len();
    let cost = if hosted {
        String::new()
    } else if usable.is_empty() {
        "Each question costs about $0.011 on ChatGPT and Claude, $0.002 on Perplexity and $0.0002 on Gemini.".to_string()
    } else {
        let run = answers::run_cost(n, &usable);
        format!(
            "About {} a run, {} a month, for {} on {}, billed by each provider to its key.",
            cents(run),
            cents(run * answers::runs_per_month(every)),
            plural(n as u64, "question"),
            plural(usable.len() as u64, "assistant"),
        )
    };
    let today = OffsetDateTime::now_utc().unix_timestamp().div_euclid(86400);
    let left = if run_day >= today {
        (answers::MANUAL_PER_DAY - manual).max(0)
    } else {
        answers::MANUAL_PER_DAY
    };
    let now = OffsetDateTime::now_utc();
    let next = (run_day + every - today).max(0);
    let errors = answers::failures(&errors);
    let run = match last_run.and_then(|t| OffsetDateTime::from_unix_timestamp(t).ok()) {
        _ if !paid => "Mentions are included on paid plans.".into(),
        _ if usable.is_empty() && hosted => "AI answers are not set up on this server.".into(),
        _ if usable.is_empty() => format!("Add a key to start. Questions run every {often}."),
        Some(t) if failed => format!(
            "Runs every {often}. Last run failed {}: {errors}.",
            ago(t, now)
        ),
        Some(t) if next > 0 && next <= every => format!(
            "Runs every {often}. Last run {}; the next in {}.",
            ago(t, now),
            plural(next as u64, "day")
        ),
        Some(t) => format!("Runs every {often}. Last run {}.", ago(t, now)),
        None => format!("Runs every {often}. The first run starts once the site has visits."),
    };
    let run = if errors.is_empty() || failed {
        run
    } else {
        format!("{run} Failed: {errors}.")
    };
    Ok(AiSettings {
        keys: views,
        count: format!("{n} of {}", answers::MAX_QUESTIONS),
        questions,
        names,
        placeholder: answers::auto_names(domain, title.as_deref()),
        suggested,
        cost,
        run,
        every,
        frequencies: &answers::FREQUENCIES,
        can_run: !usable.is_empty() && left > 0,
        note: match q.saved.as_deref() {
            Some("ai") => "Saved. The next run asks these questions.",
            Some("ai-key") => "Key saved. It is stored encrypted and only sent to its provider.",
            Some("ai-run") => "Running now. Answers show on the dashboard in a few minutes.",
            _ => "",
        },
        error: match (typed, q.error.as_deref()) {
            (Some((q, _)), _) => {
                if q.len() < answers::MIN_QUESTIONS {
                    "Add at least 5 questions."
                } else {
                    ""
                }
            }
            (_, Some("ai-key")) => "Paste a key first.",
            (_, Some("ai-limit")) => {
                "Run now works once a day. The next weekly run starts on its own."
            }
            _ => "",
        },
    })
}

#[derive(Deserialize)]
pub struct AiKeyInput {
    provider: String,
    key: String,
}

/// Saves an assistant's API key on a self-hosted server, encrypted like payment keys.
pub async fn save_ai_key(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<AiKeyInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let server = match Assistant::parse(&input.provider) {
        Some(a) => state.config.ai_keys.get(a),
        None if input.provider == answers::ROUTER => state.config.ai_keys.router(),
        None => return StatusCode::BAD_REQUEST.into_response(),
    };
    if state.config.hosted || server.is_some() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let settings = app_path(&ctx.site.domain, "settings");
    let key = input.key.trim();
    if key.is_empty() {
        return Redirect::to(&format!("{settings}?error=ai-key#ai-answers")).into_response();
    }
    if let Err(err) = answers::save_key(&state, &ctx.site.id, &input.provider, key).await {
        tracing::error!(%err, "saving an AI key failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Redirect::to(&format!("{settings}?saved=ai-key#ai-answers")).into_response()
}

#[derive(Deserialize)]
pub struct AiRemoveInput {
    provider: String,
}

pub async fn remove_ai_key(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<AiRemoveInput>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    if let Err(err) = sqlx::query("DELETE FROM ai_keys WHERE site_id = ? AND provider = ?")
        .bind(&ctx.site.id)
        .bind(&input.provider)
        .execute(&state.db)
        .await
    {
        tracing::error!(%err, "removing an AI key failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Redirect::to(&format!(
        "{}#ai-answers",
        app_path(&ctx.site.domain, "settings")
    ))
    .into_response()
}

/// Saves 5 to 20 buyer questions, one per `q` field, and the names that count as a mention.
pub async fn save_ai(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<Vec<(String, String)>>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let field = |k: &str| -> Vec<String> {
        input
            .iter()
            .filter(|f| f.0 == k)
            .map(|f| f.1.replace(['\r', '\n'], " "))
            .collect()
    };
    let questions = answers::clean_questions(&field("q").join("\n"));
    let names: String = field("names").concat().chars().take(300).collect();
    if questions.len() < answers::MIN_QUESTIONS {
        return show(
            state,
            account,
            domain,
            SavedQuery::default(),
            Some((questions, names)),
        )
        .await;
    }
    let every = field("every")
        .concat()
        .parse()
        .unwrap_or(answers::EVERY_DAYS);
    let saved = match answers::save_settings(&state.db, &ctx.site.id, &questions, &names).await {
        Ok(()) => answers::save_every(&state.db, &ctx.site.id, every).await,
        Err(err) => Err(err),
    };
    if let Err(err) = saved {
        tracing::error!(%err, "saving AI questions failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Redirect::to(&format!(
        "{}?saved=ai#ai-answers",
        app_path(&ctx.site.domain, "settings")
    ))
    .into_response()
}

/// Starts a run now, once a day at most.
pub async fn run_ai(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "settings").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    let settings = app_path(&ctx.site.domain, "settings");
    let claimed = match answers::usable(&state, &ctx.site.id).await {
        Ok(k) if !k.is_empty() => answers::claim(&state.db, &ctx.site.id, true).await,
        Ok(_) => Ok(false),
        Err(err) => Err(err),
    };
    match claimed {
        Ok(true) => {
            let (bg, id) = (state.clone(), ctx.site.id.clone());
            tokio::spawn(async move {
                answers::run_site(&bg, &id, &|a| {
                    a.map_or(answers::ROUTER_BASE, Assistant::base).to_string()
                })
                .await
            });
            Redirect::to(&format!("{settings}?saved=ai-run#ai-answers")).into_response()
        }
        Ok(false) => Redirect::to(&format!("{settings}?error=ai-limit#ai-answers")).into_response(),
        Err(err) => {
            tracing::error!(%err, "starting an AI run failed");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}
