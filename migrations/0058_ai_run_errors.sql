-- Why each assistant failed on a site's last AI answers run, and whether every one did; one operator email per credits outage.
ALTER TABLE ai_settings ADD COLUMN run_errors TEXT NOT NULL DEFAULT '';
ALTER TABLE ai_settings ADD COLUMN run_failed INTEGER NOT NULL DEFAULT 0;
CREATE TABLE ai_alerts (
  reason TEXT PRIMARY KEY,
  sent_at INTEGER NOT NULL
);
