-- Free "Which AI names you?" checks: stored results, daily and monthly counters, and a per-day salt for client IP hashes.
CREATE TABLE ai_checks (
  id TEXT PRIMARY KEY,
  domain TEXT NOT NULL,
  results TEXT NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE TABLE ai_check_days (
  day INTEGER PRIMARY KEY,
  checks INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE ai_check_ips (
  day INTEGER NOT NULL,
  ip_hash TEXT NOT NULL,
  PRIMARY KEY (day, ip_hash)
);
CREATE TABLE ai_check_salts (
  day INTEGER PRIMARY KEY,
  salt TEXT NOT NULL
);
