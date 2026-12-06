//! Payment and subscription writes behind the EventStore methods of the same purpose.

use super::*;

impl DuckStore {
    pub(super) fn write_subscriptions(
        &self,
        site_id: &str,
        provider: &str,
        subscriptions: &[Subscription],
    ) -> anyhow::Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM subscriptions WHERE site_id = ? AND provider = ?",
            params![site_id, provider],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR REPLACE INTO subscriptions (site_id, provider, subscription_id, customer_id,
                    status, live, ends_at, amount, currency, billing_interval, interval_count, mrr_usd)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )?;
            for s in subscriptions {
                stmt.execute(params![
                    site_id,
                    provider,
                    s.subscription_id,
                    s.customer_id,
                    s.status,
                    s.live,
                    s.ends_at.map(|t| Value::Timestamp(
                        TimeUnit::Microsecond,
                        (t.unix_timestamp_nanos() / 1000) as i64
                    )),
                    s.amount,
                    s.currency.as_deref().map(str::to_ascii_lowercase),
                    s.interval,
                    s.interval_count,
                    s.mrr_usd,
                ])?;
            }
        }
        tx.commit()?;
        self.index.payments_changed(site_id);
        Ok(())
    }

    pub(super) fn write_payments(&self, payments: &[Payment]) -> anyhow::Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                // A sync without the visitor ID keeps the one a webhook stored.
                "INSERT INTO payments VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT (site_id, provider, provider_payment_id) DO UPDATE SET ts = excluded.ts,
                   amount = excluded.amount, currency = excluded.currency, amount_usd = coalesce(excluded.amount_usd, payments.amount_usd),
                   refunded = excluded.refunded, status = excluded.status,
                   visitor_id = coalesce(excluded.visitor_id, payments.visitor_id),
                   customer_id = excluded.customer_id, is_renewal = excluded.is_renewal,
                   plan = coalesce(excluded.plan, payments.plan)",
            )?;
            let mut trial =
                tx.prepare("INSERT OR REPLACE INTO trials VALUES (?, ?, ?, ?, ?, ?)")?;
            // Only what attribution reads makes a payment dirty, so re-reading an unchanged payment costs nothing.
            let mut dirty = tx.prepare(
                "INSERT OR IGNORE INTO attribution_dirty SELECT $1, $2, $3 WHERE NOT EXISTS (
                   SELECT 1 FROM payments WHERE site_id = $1 AND provider = $2 AND provider_payment_id = $3
                     AND ts = $4 AND status = $5 AND visitor_id IS NOT DISTINCT FROM $6
                     AND customer_id IS NOT DISTINCT FROM $7 AND is_renewal = $8)",
            )?;
            let mut dirty_customer = tx.prepare(
                "INSERT OR IGNORE INTO attribution_dirty SELECT site_id, provider, provider_payment_id
                 FROM payments WHERE site_id = ? AND provider = ? AND customer_id = ?",
            )?;
            for p in payments {
                let ts = Value::Timestamp(
                    TimeUnit::Microsecond,
                    (p.ts.unix_timestamp_nanos() / 1000) as i64,
                );
                if p.status == TRIAL {
                    trial.execute(params![
                        p.site_id,
                        p.provider,
                        p.provider_payment_id,
                        ts,
                        p.visitor_id,
                        p.customer_id,
                    ])?;
                    dirty_customer.execute(params![p.site_id, p.provider, p.customer_id])?;
                    continue;
                }
                dirty.execute(params![
                    p.site_id,
                    p.provider,
                    p.provider_payment_id,
                    ts.clone(),
                    p.status,
                    p.visitor_id,
                    p.customer_id,
                    p.is_renewal,
                ])?;
                stmt.execute(params![
                    p.site_id,
                    p.provider,
                    p.provider_payment_id,
                    ts,
                    p.amount,
                    p.currency,
                    p.amount_usd,
                    p.refunded,
                    p.status,
                    p.visitor_id,
                    p.customer_id,
                    p.is_renewal,
                    p.plan,
                ])?;
            }
            let sites: std::collections::BTreeSet<&str> =
                payments.iter().map(|p| p.site_id.as_str()).collect();
            for site in sites {
                tx.execute(MARK_RENEWALS, params![site])?;
            }
        }
        tx.commit()?;
        for p in payments {
            self.index.payments_changed(&p.site_id);
        }
        Ok(())
    }

    pub(super) fn drop_payments(
        &self,
        site_id: &str,
        provider: &str,
        since: OffsetDateTime,
    ) -> anyhow::Result<()> {
        let _gate = self.index.gate();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let since = Value::Timestamp(
            TimeUnit::Microsecond,
            (since.unix_timestamp_nanos() / 1000) as i64,
        );
        for table in ["attribution", "attribution_dirty"] {
            tx.execute(
                &format!(
                    "DELETE FROM {table} WHERE site_id = $1 AND provider = $2 AND provider_payment_id IN (
                       SELECT provider_payment_id FROM payments WHERE site_id = $1 AND provider = $2 AND ts >= $3)"
                ),
                params![site_id, provider, since.clone()],
            )?;
        }
        for table in ["payments", "trials"] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE site_id = $1 AND provider = $2 AND ts >= $3"),
                params![site_id, provider, since.clone()],
            )?;
        }
        tx.commit()?;
        self.index.forget(site_id);
        Ok(())
    }
}
