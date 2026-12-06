//! Seeds the demo site: AI answers, visits and payments.

use super::*;

/// Buyer questions the demo asks the assistants.
const QUESTIONS: &[&str] = &[
    "What is the best invoicing app for freelancers?",
    "Which invoicing tool sends automatic payment reminders?",
    "How do I get clients to pay invoices on time?",
    "Best Stripe invoicing tool for a small agency?",
    "What is a cheap alternative to FreshBooks?",
    "Which invoicing software handles net 30 terms well?",
    "What app do freelancers use to chase late payments?",
    "Best recurring invoice software for consultants?",
];
/// Other products the demo answers name, with a short reason.
const RIVALS: &[(&str, &str)] = &[
    (
        "FreshBooks",
        "the most complete option, with time tracking and expenses",
    ),
    (
        "Wave",
        "free invoicing and bookkeeping for very small businesses",
    ),
    ("Bonsai", "contracts, proposals and invoices in one place"),
    ("Zoho Invoice", "free for up to 1,000 invoices a year"),
    ("Invoice Ninja", "open source and can be self-hosted"),
    (
        "HoneyBook",
        "client portals and payments for creative businesses",
    ),
];
/// Pages of the demo site the answers cite.
const CITED: &[&str] = &[
    "/pricing",
    "/compare",
    "/blog/net-30-explained",
    "/features/payment-reminders",
    "/",
];

/// Weekly answers to the demo questions from each assistant over the last 60 days, read like a real run.
pub(super) async fn seed_answers(
    db: &sqlx::SqlitePool,
    site: &str,
    now: OffsetDateTime,
    vault: &crypto::Vault,
) -> anyhow::Result<()> {
    use crate::answers::{self, Assistant, Reply};
    let questions: Vec<String> = QUESTIONS.iter().map(|q| q.to_string()).collect();
    answers::save_settings(db, site, &questions, "Tallybird").await?;
    // A run day far ahead keeps a served demo from ever calling a provider.
    sqlx::query("UPDATE ai_settings SET last_run_at = ?, run_day = 1000000, manual_runs = 99 WHERE site_id = ?")
        .bind((now - Duration::hours(3)).unix_timestamp())
        .bind(site)
        .execute(db)
        .await?;
    for (a, key) in [
        (Assistant::ChatGpt, "sk-proj-demo00000000000000004f2a"),
        (Assistant::Claude, "sk-ant-demo0000000000000000c81e"),
        (Assistant::Perplexity, "pplx-demo000000000000000000977b"),
        (Assistant::Gemini, "AIzaDemo00000000000000000000e05d"),
    ] {
        let (ciphertext, nonce) = vault.encrypt(key)?;
        sqlx::query("INSERT INTO ai_keys (site_id, provider, key_ciphertext, key_nonce, created_at) VALUES (?, ?, ?, ?, ?)")
            .bind(site)
            .bind(a.as_str())
            .bind(ciphertext)
            .bind(nonce)
            .bind((now - Duration::days(60)).unix_timestamp())
            .execute(db)
            .await?;
    }
    let names = answers::names("Tallybird", DOMAIN);
    let today = now.unix_timestamp().div_euclid(86400);
    let mut rng = Rng(0x5eed_a15e_0340);
    let mut tx = db.begin().await?;
    for back in (0..60).step_by(7) {
        for (a, base) in [
            (Assistant::ChatGpt, 0.32),
            (Assistant::Claude, 0.5),
            (Assistant::Perplexity, 0.22),
            (Assistant::Gemini, 0.3),
        ] {
            // Mentions grow over the period, as if the site's content is being picked up.
            let p = base + 0.2 * (1.0 - back as f64 / 60.0);
            for q in QUESTIONS {
                let mut rivals: Vec<(&str, &str)> = Vec::new();
                while rivals.len() < 4 {
                    let r = RIVALS[rng.below(RIVALS.len())];
                    if !rivals.contains(&r) {
                        rivals.push(r);
                    }
                }
                let ours = rng.f() < p;
                if ours {
                    let at = rng.pick(&[(0, 0.35), (1, 0.3), (2, 0.2), (3, 0.15)]);
                    rivals.insert(
                        at,
                        (
                            "Tallybird",
                            "built around getting paid on time, with automatic reminders and Stripe payouts",
                        ),
                    );
                }
                let mut text = "Here are good options for this:\n\n".to_string();
                for (i, (name, why)) in rivals.iter().enumerate() {
                    text.push_str(&format!("{}. **{name}**: {why}.\n", i + 1));
                }
                text.push_str(&format!(
                    "\nIf you mostly want faster payments, start with {}.",
                    if ours { "Tallybird" } else { rivals[0].0 }
                ));
                let mut urls = Vec::new();
                if ours && rng.f() < 0.6 {
                    urls.push(match a {
                        Assistant::Gemini => DOMAIN.to_string(),
                        _ => format!("https://{DOMAIN}{}", CITED[rng.below(CITED.len())]),
                    });
                }
                let reply = Reply {
                    text,
                    urls,
                    cost: None,
                };
                let found = answers::analyze(&reply, &names, DOMAIN);
                answers::save(&mut tx, site, today - back, a, q, &found, &reply.text).await?;
            }
        }
    }
    tx.commit().await?;
    Ok(())
}

/// About 180 days of visits for a small invoicing SaaS, with Stripe payments, renewals and refunds.
pub(crate) fn seed(
    site: &str,
    now: OffsetDateTime,
) -> (Vec<Event>, Vec<Payment>, Vec<Subscription>) {
    let mut rng = Rng(0x5EED_DE30_0000_0001);
    let mut events = Vec::new();
    let mut payments = Vec::new();
    let mut subscriptions = Vec::new();
    let start = now.date() - Duration::days(DAYS);
    for d in 0..=DAYS {
        let day = (start + Duration::days(d)).midnight().assume_utc();
        let progress = d as f64 / DAYS as f64;
        let weekend = matches!(
            day.weekday(),
            time::Weekday::Saturday | time::Weekday::Sunday
        );
        let base = (40.0 + 80.0 * progress) * if weekend { 0.68 } else { 1.0 };
        let weights: Vec<(usize, f64)> = SOURCES
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let mut w = s.weight * (1.0 + (s.growth - 1.0) * progress);
                if s.utm.is_some() && day.weekday() == time::Weekday::Tuesday {
                    w *= 4.0;
                }
                if s.host == Some("news.ycombinator.com") && (DAYS - d == 41 || DAYS - d == 40) {
                    w *= if DAYS - d == 41 { 40.0 } else { 12.0 };
                }
                (i, w)
            })
            .collect();
        let count = (base * (0.85 + 0.3 * rng.f())) as usize;
        for _ in 0..count {
            let src = &SOURCES[rng.pick(&weights)];
            let hour = 7.0 + rng.f() * 16.0;
            let ts = day + Duration::seconds((hour * 3600.0) as i64);
            if ts > now {
                continue;
            }
            let v = visitor(&mut rng);
            session(&mut rng, site, &v, src, ts, &mut events);
            let mut last = ts;
            let direct = SOURCES.len() - 1;
            let returns = rng.pick(&[
                (0, 58.0),
                (1, 20.0),
                (2, 11.0),
                (3, 6.0),
                (4, 3.0),
                (5, 2.0),
            ]);
            for _ in 0..returns {
                let back = &SOURCES
                    [rng.pick(&[(direct, 45.0), (0, 20.0), (6, 15.0), (1, 12.0), (4, 8.0)])];
                let again = last + Duration::hours(4 + rng.below(24 * 8) as i64);
                if again >= now {
                    break;
                }
                session(&mut rng, site, &v, back, again, &mut events);
                last = again;
            }
            if rng.f() >= src.convert * 1.4 {
                if rng.f() < 0.07 + 0.04 * returns as f64 {
                    goal(&mut events, &v.id, "signup", Duration::seconds(50));
                    if rng.f() < 0.55 {
                        goal(&mut events, &v.id, "trial", Duration::seconds(110));
                    }
                }
                continue;
            }
            if returns == 0 && rng.f() < 0.6 {
                let back = &SOURCES[rng.pick(&[(0, 35.0), (6, 25.0), (1, 20.0), (direct, 20.0)])];
                let again = last + Duration::hours(3 + rng.below(24 * 6) as i64);
                if again < now {
                    session(&mut rng, site, &v, back, again, &mut events);
                }
            }
            goal(&mut events, &v.id, "signup", Duration::seconds(50));
            goal(
                &mut events,
                &v.id,
                "checkout_started",
                Duration::seconds(80),
            );
            let trial = goal(&mut events, &v.id, "trial", Duration::seconds(110));
            let paid = trial + Duration::minutes(3 + rng.below(12) as i64);
            if paid > now {
                continue;
            }
            let (plan, plan_name) = rng.pick(PLANS);
            let (currency, rate) = rng.pick(CURRENCIES);
            let customer = rng.id("cus_");
            let refunded = rng.f() < 0.04;
            let tracked = rng.f() < 0.9;
            let mut at = paid;
            let mut renewal = false;
            while at <= now {
                if renewal && tracked && rng.f() < 0.93 {
                    let back = at - Duration::minutes(10 + rng.below(6 * 60) as i64);
                    session(&mut rng, site, &v, &RETURNING, back, &mut events);
                }
                payments.push(Payment {
                    site_id: site.into(),
                    provider: "stripe".into(),
                    provider_payment_id: rng.id("pi_"),
                    ts: at,
                    amount: plan,
                    currency: currency.into(),
                    amount_usd: Some((plan as f64 * rate).round() / 100.0),
                    refunded: if refunded { plan } else { 0 },
                    status: if refunded { "refunded" } else { "paid" }.into(),
                    visitor_id: tracked.then(|| v.id.clone()),
                    customer_id: Some(customer.clone()),
                    is_renewal: renewal,
                    plan: Some(plan_name.into()),
                });
                if refunded || rng.f() < 0.06 {
                    break;
                }
                at += Duration::days(30);
                renewal = true;
            }
            let live = at > now;
            subscriptions.push(Subscription {
                subscription_id: rng.id("sub_"),
                customer_id: customer,
                status: if live { "active" } else { "canceled" }.into(),
                live,
                ends_at: None,
                amount: Some(plan),
                currency: Some(currency.into()),
                interval: Some("month".into()),
                interval_count: 1,
                mrr_usd: Some((plan as f64 * rate).round() / 100.0),
            });
        }
    }
    for n in 0..4 {
        let v = visitor(&mut rng);
        let ts = now - Duration::seconds(30 + n * 50);
        session(&mut rng, site, &v, &SOURCES[n as usize], ts, &mut events);
    }
    events.retain(|e| e.ts <= now);
    (events, payments, subscriptions)
}

/// The demo data tagged as sample: visitor and session IDs prefixed, payments and subscriptions under the sample provider.
pub(crate) fn sample(
    site: &str,
    now: OffsetDateTime,
) -> (Vec<Event>, Vec<Payment>, Vec<Subscription>) {
    let tag = format!("{}-", crate::events::SAMPLE);
    let (mut events, mut payments, subscriptions) = seed(site, now);
    for e in &mut events {
        e.visitor_id.insert_str(0, &tag);
        e.session_id.insert_str(0, &tag);
    }
    for p in &mut payments {
        p.provider = crate::events::SAMPLE.into();
        if let Some(v) = &mut p.visitor_id {
            v.insert_str(0, &tag);
        }
    }
    (events, payments, subscriptions)
}
