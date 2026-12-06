//! Founding spots: the Dodo webhook and founder lookup.

use super::*;

#[derive(Serialize, Deserialize)]
struct FounderRecord {
    number: u64,
    email: String,
    name: Option<String>,
    created_at: String,
    emailed: bool,
}

pub(super) async fn dodo_webhook(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let body = req.text().await?;
    let header = |name: &str| req.headers().get(name).map(Option::unwrap_or_default);
    let (id, timestamp, signature) = (
        header("webhook-id")?,
        header("webhook-timestamp")?,
        header("webhook-signature")?,
    );
    let secret = ctx.secret("DODO_WEBHOOK_SECRET")?.to_string();
    let now = (Date::now().as_millis() / 1000) as i64;
    if let Err(err) = preorder::verify_signature(&secret, &id, &timestamp, &body, &signature, now) {
        console_error!("dodo webhook rejected: {err:?}");
        return json_status(json!({ "error": "invalid signature" }), 401);
    }
    let Some(founder) = preorder::founder_from_event(&body) else {
        return json_status(json!({ "received": true }), 200);
    };
    record_conversion(
        &ctx,
        founder.plan.conversion(),
        visitor(founder.visitor_id.clone()).as_deref(),
        founder.amount_cents,
        Some(&founder.payment_id),
    )
    .await;
    let kv = ctx.kv("WAITLIST")?;
    let key = founder.plan.founder_key(&founder.payment_id);
    let mut record = match kv.get(&key).json::<FounderRecord>().await? {
        Some(record) => record,
        None => {
            console_error!(
                "founding closed: refund pre-order payment {}",
                founder.payment_id
            );
            return json_status(json!({ "received": true }), 200);
        }
    };
    if !record.emailed {
        let render = |e: askama::Error| Error::RustError(e.to_string());
        let from = ctx.var("WAITLIST_FROM")?.to_string();
        let number = record.number;
        let (subject, html, text) = match founder.plan {
            preorder::Plan::Agency => (
                format!("You\u{2019}re founding agency #{number}"),
                FoundingHtml { number }.render().map_err(render)?,
                FoundingText { number }.render().map_err(render)?,
            ),
            preorder::Plan::Personal => (
                format!("You\u{2019}re founding customer #{number}"),
                FoundingPersonalHtml { number }.render().map_err(render)?,
                FoundingPersonalText { number }.render().map_err(render)?,
            ),
        };
        let email = json!({
            "from": from,
            "reply_to": from,
            "to": [record.email],
            "subject": subject,
            "html": html,
            "text": text,
        });
        send_email(&ctx.secret("RESEND_API_KEY")?.to_string(), &email).await?;
        record.emailed = true;
        kv.put(&key, serde_json::to_string(&record)?)?
            .execute()
            .await?;
    }
    json_status(json!({ "received": true }), 200)
}

/// Founding spots bought with an email, for the hosted app to link them at sign-up.
pub(super) async fn founder_lookup(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let given = req.headers().get("Authorization")?.unwrap_or_default();
    let expected = ctx
        .secret("FOUNDERS_TOKEN")
        .map(|s| s.to_string())
        .unwrap_or_default();
    if !analytics::token_matches(given.trim_start_matches("Bearer "), &expected) {
        return json_status(json!({ "error": "unauthorized" }), 401);
    }
    let email = req
        .url()?
        .query_pairs()
        .find(|(k, _)| k == "email")
        .map(|(_, v)| v.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let kv = ctx.kv("WAITLIST")?;
    let mut founders = Vec::new();
    for key in kv.list().prefix("founder:".into()).execute().await?.keys {
        let Some(plan) = preorder::plan_of_key(&key.name) else {
            continue;
        };
        if let Some(record) = kv.get(&key.name).json::<FounderRecord>().await?
            && !email.is_empty()
            && record.email.eq_ignore_ascii_case(&email)
        {
            founders.push(json!({ "plan": plan, "number": record.number }));
        }
    }
    private(Response::from_json(&json!({ "founders": founders }))?)
}
