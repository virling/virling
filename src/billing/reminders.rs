//! Trial reminders, repricing at renewal and the daily billing run.

use super::*;

#[derive(Template)]
#[template(path = "email/billing.html")]
pub struct Email<'a> {
    pub heading: &'a str,
    pub lines: &'a [String],
    pub link: &'a str,
    pub button: &'a str,
}

/// Account, email, product, extra seats, first charge, founding and the first site's domain.
type DueRow = (String, String, String, i64, i64, bool, Option<String>);

/// Emails each trial 3 days before its first charge, with the date and amount.
pub async fn remind(state: &AppState, now: i64) -> anyhow::Result<()> {
    let due: Vec<DueRow> = sqlx::query_as(
        "SELECT b.account_id, a.email, b.product, b.extra_seats, b.trial_ends_at, b.founding,
                (SELECT domain FROM sites WHERE account_id = a.id ORDER BY created_at LIMIT 1)
         FROM billing b JOIN accounts a ON a.id = b.account_id
         WHERE b.status = 'active' AND NOT b.cancelling AND NOT b.reminded
           AND b.trial_ends_at > ? AND b.trial_ends_at <= ?",
    )
    .bind(now)
    .bind(now + REMIND_BEFORE.whole_seconds())
    .fetch_all(&state.db)
    .await?;
    for (account, email, product, extra, ends, founding, domain) in due {
        let (day, amount) = (
            date(ends),
            crate::dashboard::money(price(&product, extra, founding) as f64 / 100.0),
        );
        let name = crate::dashboard::plan_label(&product);
        let link = match domain {
            Some(d) => format!("{}{}#plan", state.config.base_url, app_path(&d, "account")),
            None => format!("{}/app", state.config.base_url),
        };
        let lines = if founding {
            [
                format!(
                    "Your paid founding month of Virling {name} ends on {day}. That day your card is charged {amount}, your founding price, then {amount} each month."
                ),
                "To stop it, open Account settings and click Cancel plan before then. Nothing is charged if you cancel.".to_string(),
            ]
        } else {
            [
                format!(
                    "Your 14-day trial of Virling {name} ends on {day}. That day your card is charged {amount} for the first month, then {amount} each month."
                ),
                "To stop it, open Account settings and click Cancel trial before then. Nothing is charged if you cancel.".to_string(),
            ]
        };
        let html = Email {
            heading: if founding {
                "Your first charge is in 3 days"
            } else {
                "Your trial ends in 3 days"
            },
            lines: &lines,
            link: &link,
            button: "Open billing",
        }
        .render()?;
        let text = format!("{}\n\n{}\n\n{link}", lines[0], lines[1]);
        state
            .mailer
            .send(
                &email,
                &if founding {
                    format!("Your first Virling charge is on {day}")
                } else {
                    format!("Your Virling trial ends on {day}")
                },
                text,
                html,
            )
            .await?;
        sqlx::query("UPDATE billing SET reminded = 1 WHERE account_id = ?")
            .bind(&account)
            .execute(&state.db)
            .await?;
    }
    Ok(())
}

/// Emails each cardless trial once, 3 days before it ends.
pub async fn remind_trials(state: &AppState, now: i64) -> anyhow::Result<()> {
    let due: Vec<(String, String, i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT a.id, a.email, a.trial_ends_at,
                (SELECT domain FROM sites WHERE account_id = a.id ORDER BY created_at LIMIT 1)
         FROM accounts a
         WHERE NOT a.trial_reminded AND a.suspended_at IS NULL
           AND a.trial_ends_at > ? AND a.trial_ends_at <= ?
           AND EXISTS (SELECT 1 FROM sites WHERE account_id = a.id) AND {NO_CARD}"
    )))
    .bind(now)
    .bind(now + REMIND_BEFORE.whole_seconds())
    .fetch_all(&state.db)
    .await?;
    for (account, email, ends, domain) in due {
        let day = date(ends);
        let link = format!(
            "{}{}#plan",
            state.config.base_url,
            app_path(&domain, "account")
        );
        let lines = [
            format!(
                "Your 14-day trial of Virling ends on {day}. Add a card before then to keep your dashboard open. Nothing is charged until that day."
            ),
            "Without a card, tracking keeps running and nothing is lost. Your dashboard opens again as soon as you add one.".to_string(),
        ];
        let html = Email {
            heading: "Your trial ends in 3 days",
            lines: &lines,
            link: &link,
            button: "Add card",
        }
        .render()?;
        let text = format!("{}\n\n{}\n\n{link}", lines[0], lines[1]);
        state
            .mailer
            .send(
                &email,
                &format!("Your Virling trial ends on {day}"),
                text,
                html,
            )
            .await?;
        sqlx::query("UPDATE accounts SET trial_reminded = 1 WHERE id = ?")
            .bind(&account)
            .execute(&state.db)
            .await?;
    }
    Ok(())
}

/// Account, email, subscription, product, extra seats, next charge and the first site's domain.
type OldRow = (String, String, String, String, i64, i64, Option<String>);

/// Moves subscriptions on the $19 and $79 products to the new prices from their next charge, and tells the owner.
pub async fn reprice(state: &AppState) -> anyhow::Result<()> {
    let Some(dodo) = &state.config.billing else {
        return Ok(());
    };
    let due: Vec<OldRow> = sqlx::query_as(
        "SELECT b.account_id, a.email, b.subscription_id, b.product, b.extra_seats, b.renews_at,
                (SELECT domain FROM sites WHERE account_id = a.id ORDER BY created_at LIMIT 1)
         FROM billing b JOIN accounts a ON a.id = b.account_id
         WHERE b.old_price AND b.status = 'active' AND NOT b.cancelling AND b.renews_at IS NOT NULL",
    )
    .fetch_all(&state.db)
    .await?;
    for (account, email, sub, product, extra, renews, domain) in due {
        let old = match product.as_str() {
            "agency" => &dodo.agency_old,
            _ => &dodo.personal_old,
        };
        if old.is_none() {
            continue;
        }
        let item = cart(dodo, &product, extra, false);
        call(
            state,
            Method::POST,
            &format!("/subscriptions/{sub}/change-plan"),
            json!({
                "product_id": item["product_id"],
                "quantity": 1,
                "proration_billing_mode": "do_not_bill",
                "addons": item.get("addons").cloned().unwrap_or(json!([])),
            }),
        )
        .await?;
        sqlx::query("UPDATE billing SET old_price = 0 WHERE account_id = ?")
            .bind(&account)
            .execute(&state.db)
            .await?;
        let cents = price(&product, extra, false);
        let was = cents + if product == "agency" { 4000 } else { 1000 };
        let usd = |c: i64| crate::dashboard::money(c as f64 / 100.0);
        let (name, amount, day) = (
            crate::dashboard::plan_label(&product),
            usd(cents),
            date(renews),
        );
        let link = match domain {
            Some(d) => format!("{}{}#plan", state.config.base_url, app_path(&d, "account")),
            None => format!("{}/app", state.config.base_url),
        };
        let lines = [
            format!(
                "Virling {name} now costs {amount} a month instead of {}.",
                usd(was)
            ),
            format!(
                "Your next charge, on {day}, is {amount}, then {amount} each month. You don't need to do anything."
            ),
        ];
        let html = Email {
            heading: "Your Virling price is going down",
            lines: &lines,
            link: &link,
            button: "Open billing",
        }
        .render()?;
        let text = format!("{}\n\n{}\n\n{link}", lines[0], lines[1]);
        state
            .mailer
            .send(
                &email,
                &format!("Virling {name} now costs {amount} a month"),
                text,
                html,
            )
            .await?;
    }
    Ok(())
}

pub async fn run(state: AppState) {
    loop {
        if let Err(err) = reprice(&state).await {
            tracing::error!(%err, "moving subscriptions to the new prices failed");
        }
        if let Err(err) = remind(&state, now()).await {
            tracing::error!(%err, "sending trial reminders failed");
        }
        if let Err(err) = remind_trials(&state, now()).await {
            tracing::error!(%err, "sending cardless trial reminders failed");
        }
        if let Err(err) = expire_founders(&state.db, now()).await {
            tracing::error!(%err, "ending founding months failed");
        }
        tokio::time::sleep(INTERVAL).await;
    }
}
