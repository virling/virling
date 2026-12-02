-- Free "Which AI names you?" checks: one stored scorecard per check, limited per hashed IP and per day.
CREATE TABLE ai_checks (
    id TEXT PRIMARY KEY,
    day INTEGER NOT NULL,
    ip_hash TEXT NOT NULL,
    domain TEXT NOT NULL,
    questions TEXT NOT NULL,
    results TEXT,
    usd REAL NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX ai_checks_day ON ai_checks (day, ip_hash);
