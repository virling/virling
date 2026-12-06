use super::*;

async fn get(t: &T, path: &str) -> (StatusCode, String) {
    let res = crate::app::router(t.state.clone())
        .layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, 7], 5555))))
        .oneshot(
            Request::get(path)
                .header("cookie", &t.cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let to = res
        .headers()
        .get("location")
        .map(|l| l.to_str().unwrap().to_string());
    (res.status(), to.unwrap_or_default())
}

async fn trial_ends(t: &T, at: i64) {
    sqlx::query("UPDATE accounts SET trial_ends_at = ? WHERE id = ?")
        .bind(at)
        .bind(&t.account)
        .execute(&t.state.db)
        .await
        .unwrap();
}

const LOCKED: &str = "/app/agency.com/account#plan";

#[tokio::test]
async fn cardless_trial_runs_14_days_from_sign_up() {
    let t = setup().await;
    let ends: i64 = sqlx::query_scalar("SELECT trial_ends_at FROM accounts WHERE id = ?")
        .bind(&t.account)
        .fetch_one(&t.state.db)
        .await
        .unwrap();
    assert!((ends - now() - 14 * DAY).abs() < 60);
    assert!(!locked(&t.state.db, &t.account, now()).await.unwrap());
    for path in ["/app/agency.com", "/app/agency.com/settings"] {
        assert_ne!(get(&t, path).await.1, LOCKED, "{path}");
    }
    assert!(
        !page(&t, "/app/agency.com/settings")
            .await
            .contains("trial has ended")
    );
    assert!(locked(&t.state.db, &t.account, ends).await.unwrap());
}

#[tokio::test]
async fn expired_trial_locks_the_dashboard_but_keeps_tracking() {
    let t = setup().await;
    trial_ends(&t, now() - 1).await;
    for path in [
        "/app/agency.com",
        "/app/agency.com/payments",
        "/app/agency.com/visitors",
        "/app/agency.com/settings",
    ] {
        assert_eq!(
            get(&t, path).await,
            (StatusCode::SEE_OTHER, LOCKED.into()),
            "{path}"
        );
    }
    let res = post(&t, "/app/agency.com/settings/public", "").await;
    assert_eq!(res.headers()["location"], LOCKED);
    let account = page(&t, "/app/agency.com/account").await;
    assert!(account.contains("Your free trial has ended."), "{account}");
    assert!(account.contains("Your trial has ended"));
    assert!(account.contains("Add card"));

    let hit = Request::post("/api/event")
        .header(
            "user-agent",
            "Mozilla/5.0 (Macintosh) AppleWebKit/605 Version/17.0 Safari/605.1",
        )
        .body(Body::from(
            r#"{"n":"pageview","u":"https://agency.com/","s":"agency.com","w":1280}"#,
        ))
        .unwrap();
    let res = crate::app::router(t.state.clone())
        .layer(MockConnectInfo(SocketAddr::from(([203, 0, 113, 7], 5555))))
        .oneshot(hit)
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::ACCEPTED);
    assert_eq!(t.state.events.count_events(&site(&t).await).unwrap(), 1);

    post(&t, "/app/agency.com/account/billing", "plan=personal").await;
    let (_, uri, body) = t.calls.lock().unwrap()[0].clone();
    assert_eq!(uri, "/checkouts", "adding a card stays open");
    assert_eq!(body["subscription_data"]["trial_period_days"], 0);
    let active = hook(&t, "subscription.active", now(), |d| {
        d["product_id"] = json!("pdt_personal");
    });
    send(&t, "msg_1", active).await;
    assert_ne!(
        get(&t, "/app/agency.com").await.1,
        LOCKED,
        "a card opens it again"
    );
}

#[tokio::test]
async fn paid_and_founder_accounts_are_never_locked() {
    let t = setup().await;
    let ended = now() - DAY;
    trial_ends(&t, ended).await;
    assert!(locked(&t.state.db, &t.account, now()).await.unwrap());
    for (i, (status, open)) in [("active", true), ("on_hold", true), ("cancelled", false)]
        .into_iter()
        .enumerate()
    {
        let at = now() + i as i64;
        let sub = hook(&t, &format!("subscription.{status}"), at, |d| {
            d["status"] = json!(status);
            d["product_id"] = json!("pdt_personal");
        });
        send(&t, &format!("msg_{status}"), sub).await;
        assert_eq!(
            !locked(&t.state.db, &t.account, now()).await.unwrap(),
            open,
            "{status}"
        );
    }
    sqlx::query("UPDATE accounts SET founder = 'personal', founder_until = ? WHERE id = ?")
        .bind(ended)
        .bind(&t.account)
        .execute(&t.state.db)
        .await
        .unwrap();
    assert!(
        !locked(&t.state.db, &t.account, now()).await.unwrap(),
        "a founder without a card"
    );
    assert_ne!(get(&t, "/app/agency.com").await.1, LOCKED);
    let v = view(&t.state.db, &t.account, now()).await.unwrap();
    assert_eq!(v.detail, "Add a card to keep $9 a month for life.");
    for plan in ["comped", "lifetime"] {
        sqlx::query("UPDATE accounts SET founder = NULL, plan = ? WHERE id = ?")
            .bind(plan)
            .bind(&t.account)
            .execute(&t.state.db)
            .await
            .unwrap();
        assert!(
            !locked(&t.state.db, &t.account, now()).await.unwrap(),
            "{plan}"
        );
    }
    remind_trials(&t.state, ended - DAY).await.unwrap();
    assert!(mails(&t).is_empty(), "no trial email for lifetime plans");
}

#[tokio::test]
async fn cardless_reminder_fires_once_at_3_days_left() {
    let t = setup().await;
    let ends = NOV_1 + 14 * DAY;
    trial_ends(&t, ends).await;
    let member = sites::find_or_create_account(&t.state.db, "member@agency.com")
        .await
        .unwrap();
    sqlx::query("UPDATE accounts SET trial_ends_at = ? WHERE id = ?")
        .bind(ends)
        .bind(&member)
        .execute(&t.state.db)
        .await
        .unwrap();
    remind_trials(&t.state, NOV_1 + 10 * DAY).await.unwrap();
    assert!(mails(&t).is_empty());
    remind_trials(&t.state, NOV_1 + 11 * DAY).await.unwrap();
    remind_trials(&t.state, NOV_1 + 12 * DAY).await.unwrap();
    remind_trials(&t.state, NOV_1 + 13 * DAY).await.unwrap();
    let sent = mails(&t);
    assert_eq!(sent.len(), 1, "once, and not to a user without sites");
    let (to, subject, text) = &sent[0];
    assert_eq!(to, "owner@agency.com");
    assert_eq!(subject, "Your Virling trial ends on November 15, 2026");
    assert!(text.contains("Add a card before then"), "{text}");
    assert!(text.contains("https://app.virling.com/app/agency.com/account#plan"));
}

async fn founder_until(t: &T) -> Option<i64> {
    sqlx::query_scalar("SELECT founder_until FROM accounts WHERE id = ?")
        .bind(&t.account)
        .fetch_one(&t.state.db)
        .await
        .unwrap()
}

#[tokio::test]
async fn founders_link_by_email_and_keep_their_price() {
    let t = setup().await;
    link_founder(t.state.clone(), t.account.clone()).await;
    assert_eq!(plan_of(&t).await, ("founding".into(), "agency".into()));
    let until = founder_until(&t).await.unwrap();
    assert!(
        (until - now() - 30 * DAY).abs() < 60,
        "the prepaid month starts at sign-up"
    );
    link_founder(t.state.clone(), t.account.clone()).await;
    assert_eq!(t.calls.lock().unwrap().len(), 1, "looked up once");

    let v = view(&t.state.db, &t.account, now()).await.unwrap();
    assert_eq!((v.state, v.button), ("none", "Add card"));
    assert_eq!(v.headline, "Founding Agency spot");
    assert!(
        v.detail.contains("Add a card to keep $29 a month for life"),
        "{}",
        v.detail
    );

    post(&t, "/app/agency.com/account/billing", "plan=agency").await;
    let (_, uri, body) = t.calls.lock().unwrap()[1].clone();
    assert_eq!(uri, "/checkouts");
    assert_eq!(body["product_cart"][0]["product_id"], "pdt_agency_founding");
    assert_eq!(
        body["subscription_data"]["trial_period_days"], 30,
        "no charge for the paid month"
    );

    let start = until - 30 * DAY;
    let active = hook(&t, "subscription.active", start, |d| {
        d["product_id"] = json!("pdt_agency_founding");
        d["trial_period_days"] = json!(30);
        d["next_billing_date"] = json!(rfc(until));
    });
    send(&t, "msg_1", active).await;
    assert_eq!(plan_of(&t).await.0, "founding");
    let v = view(&t.state.db, &t.account, start + DAY).await.unwrap();
    assert_eq!(v.headline, "Founding Agency, first month paid");
    assert!(v.detail.starts_with("First charge $29 on"), "{}", v.detail);

    remind(&t.state, until - 3 * DAY).await.unwrap();
    let (_, subject, text) = mails(&t)[0].clone();
    assert!(
        subject.starts_with("Your first Virling charge is on"),
        "{subject}"
    );
    assert!(text.contains("charged $29, your founding price"), "{text}");

    let renewed = hook(&t, "subscription.renewed", until, |d| {
        d["product_id"] = json!("pdt_agency_founding");
        d["next_billing_date"] = json!(rfc(until + 30 * DAY));
    });
    send(&t, "msg_2", renewed).await;
    assert_eq!(plan_of(&t).await.0, "founding");
    assert!(
        crate::answers::paid(&t.state, &site(&t).await)
            .await
            .unwrap()
    );
}

async fn site(t: &T) -> String {
    sqlx::query_scalar("SELECT id FROM sites WHERE account_id = ?")
        .bind(&t.account)
        .fetch_one(&t.state.db)
        .await
        .unwrap()
}

#[tokio::test]
async fn other_emails_are_not_founders() {
    let t = setup().await;
    let other = sites::find_or_create_account(&t.state.db, "someone@else.com")
        .await
        .unwrap();
    link_founder(t.state.clone(), other.clone()).await;
    let plan: String = sqlx::query_scalar("SELECT plan FROM accounts WHERE id = ?")
        .bind(&other)
        .fetch_one(&t.state.db)
        .await
        .unwrap();
    assert_eq!(plan, "self_hosted");
    send(&t, "msg_1", hook(&t, "subscription.active", NOV_1, |_| {})).await;
    link_founder(t.state.clone(), t.account.clone()).await;
    assert_eq!(
        plan_of(&t).await.0,
        "trialing",
        "a subscribed account is not looked up"
    );
    assert_eq!(t.calls.lock().unwrap().len(), 1);
    assert!(
        !crate::answers::paid(&t.state, &site(&t).await)
            .await
            .unwrap(),
        "trials skip AI answers"
    );
}

#[tokio::test]
async fn founding_month_ends_without_a_card() {
    let t = setup().await;
    link_founder(t.state.clone(), t.account.clone()).await;
    let until = founder_until(&t).await.unwrap();
    expire_founders(&t.state.db, until - 1).await.unwrap();
    assert_eq!(plan_of(&t).await.0, "founding");
    let cancelled = hook(&t, "subscription.cancelled", until - 5 * DAY, |d| {
        d["product_id"] = json!("pdt_agency_founding");
        d["status"] = json!("cancelled");
    });
    send(&t, "msg_1", cancelled).await;
    assert_eq!(plan_of(&t).await.0, "founding", "the paid month still runs");
    expire_founders(&t.state.db, until).await.unwrap();
    assert_eq!(plan_of(&t).await.0, "cancelled");
}
