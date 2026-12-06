//! The billing page, founders, checkout, cancel, portal, plan changes and seats.

use super::*;

/// The Billing section of the Account page.
pub struct View {
    /// "none", "trial", "paid", "past_due" or "lifetime".
    pub state: &'static str,
    pub headline: String,
    pub detail: String,
    pub cancelling: bool,
    /// The label of the button that starts a plan, or of the one that cancels it.
    pub button: &'static str,
}

pub async fn view(db: &sqlx::SqlitePool, account_id: &str, now: i64) -> sqlx::Result<View> {
    if let Some(tier) = crate::appsumo::tier(db, account_id).await? {
        let kind: String = sqlx::query_scalar("SELECT account_type FROM accounts WHERE id = ?")
            .bind(account_id)
            .fetch_one(db)
            .await?;
        return Ok(View {
            state: "lifetime",
            headline: format!("Lifetime (AppSumo), tier {tier}"),
            detail: format!(
                "{} features and {} events a month, paid once.",
                crate::dashboard::plan_label(&kind),
                crate::dashboard::group(crate::usage::limit(&kind).0)
            ),
            cancelling: false,
            button: "Change tier on AppSumo",
        });
    }
    let b = load(db, account_id).await?;
    let (founder, prepaid, trial, comped): (Option<String>, Option<i64>, Option<i64>, bool) =
        sqlx::query_as(
            "SELECT founder, founder_until, trial_ends_at, plan = 'comped' FROM accounts WHERE id = ?",
        )
        .bind(account_id)
        .fetch_one(db)
        .await?;
    let Some(b) = b.filter(live) else {
        let (headline, detail, button) = match (&founder, prepaid.filter(|t| now < *t), trial) {
            (Some(f), until, _) => (
                format!("Founding {} spot", crate::dashboard::plan_label(f)),
                match until {
                    Some(until) => format!(
                        "Your first month is paid until {}. Add a card to keep {} a month for life after that.",
                        date(until),
                        crate::dashboard::money(price(f, 0, true) as f64 / 100.0)
                    ),
                    None => format!(
                        "Add a card to keep {} a month for life.",
                        crate::dashboard::money(price(f, 0, true) as f64 / 100.0)
                    ),
                },
                "Add card",
            ),
            _ if comped => (
                "Free access".to_string(),
                "Nothing to pay. Add a card only if you want to subscribe.".to_string(),
                "Subscribe",
            ),
            (_, _, Some(ends)) if now < ends => {
                let left = days_left(ends, now);
                (
                    format!(
                        "Free trial, {left} day{} left",
                        if left == 1 { "" } else { "s" }
                    ),
                    format!(
                        "No card needed until {}. Add one by then to keep your dashboard; nothing is charged before that day.",
                        date(ends)
                    ),
                    "Add card",
                )
            }
            _ => (
                "Your trial has ended".to_string(),
                "Add a card to open your dashboard again. Tracking kept running, and the first month is charged today.".to_string(),
                "Add card",
            ),
        };
        return Ok(View {
            state: "none",
            headline,
            detail,
            cancelling: false,
            button,
        });
    };
    let name = match b.founding {
        true => format!("Founding {}", crate::dashboard::plan_label(&b.product)),
        false => crate::dashboard::plan_label(&b.product).to_string(),
    };
    let amount =
        crate::dashboard::money(price(&b.product, b.extra_seats, b.founding) as f64 / 100.0);
    let (state, headline, detail, button) = match plan(&b.status, b.trial_ends_at, now) {
        "trialing" => {
            let ends = b.trial_ends_at.unwrap_or(now);
            let left = days_left(ends, now);
            (
                "trial",
                match b.founding {
                    true => format!("{name}, first month paid"),
                    false => format!(
                        "{name} trial, {left} day{} left",
                        if left == 1 { "" } else { "s" }
                    ),
                },
                if b.cancelling {
                    format!("Ends on {}. Nothing will be charged.", date(ends))
                } else {
                    format!(
                        "First charge {amount} on {}. Cancel anytime before then and nothing is charged.",
                        date(ends)
                    )
                },
                if b.founding {
                    "Cancel plan"
                } else {
                    "Cancel trial"
                },
            )
        }
        "paid" => {
            let on = b.renews_at.map(date).unwrap_or_default();
            (
                "paid",
                format!("{name}, {amount} a month"),
                if b.cancelling {
                    format!("Ends on {on}. Nothing more will be charged.")
                } else {
                    format!("Renews on {on}.")
                },
                "Cancel plan",
            )
        }
        _ => (
            "past_due",
            format!("{name}, payment failed"),
            "The last charge didn't go through. Update your card to keep your plan.".into(),
            "Cancel plan",
        ),
    };
    Ok(View {
        state,
        headline,
        detail,
        cancelling: b.cancelling,
        button,
    })
}

/// Links a founding pre-order bought on virling.com with the same email: plan 'founding' and a paid first month.
pub async fn link_founder(state: AppState, account_id: String) {
    let linked = async {
        let Some(dodo) = &state.config.billing else {
            return anyhow::Ok(());
        };
        let (email, founder): (String, Option<String>) =
            sqlx::query_as("SELECT email, founder FROM accounts WHERE id = ?")
                .bind(&account_id)
                .fetch_one(&state.db)
                .await?;
        if founder.is_some() || load(&state.db, &account_id).await?.is_some() {
            return Ok(());
        }
        let resp = state
            .http
            .get(&dodo.founders_url)
            .query(&[("email", &email)])
            .bearer_auth(&dodo.founders_token)
            .send()
            .await?
            .error_for_status()?;
        #[derive(Deserialize)]
        struct Found {
            founders: Vec<Spot>,
        }
        #[derive(Deserialize)]
        struct Spot {
            plan: String,
        }
        let found: Found = resp.json().await?;
        let Some(plan) = found
            .founders
            .iter()
            .map(|s| s.plan.as_str())
            .find(|p| *p == "agency")
            .or_else(|| found.founders.first().map(|s| s.plan.as_str()))
            .filter(|p| matches!(*p, "agency" | "personal"))
        else {
            return Ok(());
        };
        sqlx::query(
            "UPDATE accounts SET founder = ?, founder_until = ?, plan = 'founding', account_type = ?
             WHERE id = ? AND founder IS NULL",
        )
        .bind(plan)
        .bind(now() + FOUNDER_MONTH.whole_seconds())
        .bind(plan)
        .bind(&account_id)
        .execute(&state.db)
        .await?;
        Ok(())
    }
    .await;
    if let Err(err) = linked {
        tracing::error!(%err, account = %account_id, "looking up a founding spot failed");
    }
}

/// Ends the founding plan of founders whose paid month ran out without a card on file.
pub async fn expire_founders(db: &sqlx::SqlitePool, now: i64) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE accounts SET plan = 'cancelled' WHERE plan = 'founding' AND founder_until <= ?
           AND id NOT IN (SELECT account_id FROM billing
                          WHERE status IN ('active', 'past_due', 'on_hold', 'paused'))",
    )
    .bind(now)
    .execute(db)
    .await?;
    Ok(())
}

#[derive(Deserialize)]
pub struct StartInput {
    plan: String,
}

/// Sends the owner to Dodo checkout to add a card; nothing is charged before the trial ends.
pub async fn start(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    headers: HeaderMap,
    Form(input): Form<StartInput>,
) -> Response {
    let page = match owner_page(&state, &account, &domain).await {
        Ok(p) => p,
        Err(code) => return code.into_response(),
    };
    if !matches!(input.plan.as_str(), "personal" | "agency") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let session = async {
        let old = load(&state.db, &account.id).await?;
        if old.as_ref().is_some_and(live)
            || crate::appsumo::lifetime(&state.db, &account.id).await?
        {
            return Ok(None);
        }
        let (email, founder, prepaid, trial, vid): (
            String,
            Option<String>,
            Option<i64>,
            Option<i64>,
            Option<String>,
        ) = sqlx::query_as(
            "SELECT email, founder, founder_until, trial_ends_at, vid FROM accounts WHERE id = ?",
        )
        .bind(&account.id)
        .fetch_one(&state.db)
        .await?;
        let vid = match vid {
            Some(vid) => Some(vid),
            None => {
                let vid = crate::auth::cookie(&headers, "virling_vid")
                    .filter(|v| crate::ingest::valid_visitor_id(v));
                if let Some(vid) = &vid {
                    sqlx::query("UPDATE accounts SET vid = ? WHERE id = ? AND vid IS NULL")
                        .bind(vid)
                        .bind(&account.id)
                        .execute(&state.db)
                        .await?;
                }
                vid
            }
        };
        let dodo = state
            .config
            .billing
            .as_ref()
            .expect("checked in owner_page");
        let extra = extra_seats(&state.db, &account.id).await?;
        let founder = founder.as_deref() == Some(input.plan.as_str())
            || old
                .as_ref()
                .is_some_and(|b| b.founding && b.product == input.plan);
        // The rest of the prepaid month or cardless trial runs as Dodo's trial, so the first charge comes when it ends.
        let days = days_left(if founder { prepaid } else { trial }.unwrap_or(0), now());
        let mut metadata = json!({ "account_id": account.id });
        if let Some(vid) = vid {
            metadata["virling_vid"] = vid.into();
        }
        let body = json!({
            "product_cart": [cart(dodo, &input.plan, extra, founder)],
            "customer": { "email": email },
            "subscription_data": { "trial_period_days": days },
            "return_url": format!("{}{page}?billing=started#plan", state.config.base_url),
            "metadata": metadata,
        });
        let session = call(&state, Method::POST, "/checkouts", body).await?;
        anyhow::Ok(session["checkout_url"].as_str().map(str::to_string))
    }
    .await;
    match session {
        Ok(Some(url)) => Redirect::to(&url).into_response(),
        Ok(None) => Redirect::to(&format!("{page}#plan")).into_response(),
        Err(err) => {
            tracing::error!(%err, "starting a Dodo checkout failed");
            Redirect::to(&format!("{page}?billing=error#plan")).into_response()
        }
    }
}

/// Turns renewal off (cancel) or back on (resume); the plan runs to the end of the trial or month.
async fn renewal(state: &AppState, account: &Account, domain: &str, cancel: bool) -> Response {
    let page = match owner_page(state, account, domain).await {
        Ok(p) => p,
        Err(code) => return code.into_response(),
    };
    let done = async {
        let Some(b) = load(&state.db, &account.id).await?.filter(live) else {
            return anyhow::Ok(());
        };
        call(
            state,
            Method::PATCH,
            &format!("/subscriptions/{}", b.subscription_id),
            json!({ "cancel_at_next_billing_date": cancel }),
        )
        .await?;
        sqlx::query("UPDATE billing SET cancelling = ? WHERE account_id = ?")
            .bind(cancel)
            .bind(&account.id)
            .execute(&state.db)
            .await?;
        Ok(())
    }
    .await;
    match done {
        Ok(()) => Redirect::to(&format!("{page}#plan")).into_response(),
        Err(err) => {
            tracing::error!(%err, "changing a Dodo renewal failed");
            Redirect::to(&format!("{page}?billing=error#plan")).into_response()
        }
    }
}

pub async fn cancel(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
) -> Response {
    renewal(&state, &account, &domain, true).await
}

pub async fn resume(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
) -> Response {
    renewal(&state, &account, &domain, false).await
}

/// Opens Dodo's customer portal to update the card or see invoices.
pub async fn portal(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
) -> Response {
    let page = match owner_page(&state, &account, &domain).await {
        Ok(p) => p,
        Err(code) => return code.into_response(),
    };
    let link = async {
        let Some(b) = load(&state.db, &account.id).await? else {
            return anyhow::Ok(None);
        };
        let back: String = url::form_urlencoded::byte_serialize(
            format!("{}{page}", state.config.base_url).as_bytes(),
        )
        .collect();
        let session = call(
            &state,
            Method::POST,
            &format!(
                "/customers/{}/customer-portal/session?return_url={back}",
                b.customer_id
            ),
            json!({}),
        )
        .await?;
        Ok(session["link"].as_str().map(str::to_string))
    }
    .await;
    match link {
        Ok(Some(url)) => Redirect::to(&url).into_response(),
        Ok(None) => Redirect::to(&format!("{page}#plan")).into_response(),
        Err(err) => {
            tracing::error!(%err, "opening the Dodo portal failed");
            Redirect::to(&format!("{page}?billing=error#plan")).into_response()
        }
    }
}

/// Moves a running subscription to `product`, with the seats the account has now.
pub async fn change_plan(state: &AppState, account_id: &str, product: &str) -> anyhow::Result<()> {
    let (Some(dodo), Some(b)) = (
        state.config.billing.as_ref(),
        load(&state.db, account_id).await?.filter(live),
    ) else {
        return Ok(());
    };
    let extra = if product == "agency" {
        extra_seats(&state.db, account_id).await?
    } else {
        0
    };
    let item = cart(dodo, product, extra, b.founding && b.product == product);
    call(
        state,
        Method::POST,
        &format!("/subscriptions/{}/change-plan", b.subscription_id),
        json!({
            "product_id": item["product_id"],
            "quantity": 1,
            "proration_billing_mode": "prorated_immediately",
            "addons": item.get("addons").cloned().unwrap_or(json!([])),
        }),
    )
    .await?;
    Ok(())
}

/// Bills Agency seats past the included ones after the team changes.
pub async fn sync_seats(state: AppState, account_id: String) {
    let synced = async {
        let Some(b) = load(&state.db, &account_id).await? else {
            return anyhow::Ok(());
        };
        if b.status != "active"
            || b.product != "agency"
            || b.extra_seats == extra_seats(&state.db, &account_id).await?
        {
            return Ok(());
        }
        change_plan(&state, &account_id, "agency").await
    }
    .await;
    if let Err(err) = synced {
        tracing::error!(%err, account = %account_id, "syncing Agency seats to Dodo failed");
    }
}
