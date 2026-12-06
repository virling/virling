-- The cardless 14-day trial from sign-up; accounts that never had a trial get 14 days from this deploy.
ALTER TABLE accounts ADD COLUMN trial_ends_at INTEGER;
ALTER TABLE accounts ADD COLUMN trial_reminded INTEGER NOT NULL DEFAULT 0;
UPDATE accounts SET trial_ends_at = CAST(strftime('%s', 'now') AS INTEGER) + 14 * 86400
WHERE id NOT IN (SELECT account_id FROM billing);
