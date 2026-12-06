//! Saving settings and keys, and reading tallies and the latest answers.

use super::*;

/// Stores one answer, replacing an earlier one for the same day, assistant and question.
pub async fn save(
    db: &mut sqlx::SqliteConnection,
    site_id: &str,
    day: i64,
    a: Assistant,
    question: &str,
    found: &Found,
    text: &str,
) -> sqlx::Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query(
        "INSERT OR REPLACE INTO ai_answers (site_id, day, provider, question, ts, mentioned, position, named, cited, answer)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(site_id)
    .bind(day)
    .bind(a.as_str())
    .bind(question)
    .bind(OffsetDateTime::now_utc().unix_timestamp())
    .bind(found.mentioned)
    .bind(found.position)
    .bind(found.named)
    .bind(serde_json::to_string(&found.cited).unwrap_or_default())
    .bind(text.chars().take(KEEP_CHARS).collect::<String>())
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "DELETE FROM ai_cited WHERE site_id = ? AND day = ? AND provider = ? AND question = ?",
    )
    .bind(site_id)
    .bind(day)
    .bind(a.as_str())
    .bind(question)
    .execute(&mut *tx)
    .await?;
    for page in &found.cited {
        sqlx::query(
            "INSERT INTO ai_cited (site_id, day, provider, question, page) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(site_id)
        .bind(day)
        .bind(a.as_str())
        .bind(question)
        .bind(page)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

/// Encrypts and stores an assistant key, replacing an older one and its error.
pub async fn save_key(
    state: &AppState,
    site_id: &str,
    provider: &str,
    key: &str,
) -> anyhow::Result<()> {
    let (ciphertext, nonce) = state.vault.encrypt(key)?;
    sqlx::query(
        "INSERT INTO ai_keys (site_id, provider, key_ciphertext, key_nonce, created_at) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (site_id, provider) DO UPDATE SET key_ciphertext = excluded.key_ciphertext,
           key_nonce = excluded.key_nonce, last_error = NULL",
    )
    .bind(site_id)
    .bind(provider)
    .bind(ciphertext)
    .bind(nonce)
    .bind(OffsetDateTime::now_utc().unix_timestamp())
    .execute(&state.db)
    .await?;
    Ok(())
}

/// Saves the questions and names to look for.
pub async fn save_settings(
    db: &SqlitePool,
    site_id: &str,
    questions: &[String],
    names: &str,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO ai_settings (site_id, questions, names) VALUES (?, ?, ?)
         ON CONFLICT (site_id) DO UPDATE SET questions = excluded.questions, names = excluded.names",
    )
    .bind(site_id)
    .bind(questions.join("\n"))
    .bind(names.trim())
    .execute(db)
    .await?;
    Ok(())
}

/// Saves how many days apart scheduled runs are; anything not offered falls back to weekly.
pub async fn save_every(db: &SqlitePool, site_id: &str, every_days: i64) -> sqlx::Result<()> {
    let every = FREQUENCIES
        .iter()
        .find(|f| f.0 == every_days)
        .map_or(EVERY_DAYS, |f| f.0);
    sqlx::query("UPDATE ai_settings SET every_days = ? WHERE site_id = ?")
        .bind(every)
        .bind(site_id)
        .execute(db)
        .await?;
    Ok(())
}

/// Answers and mentions per assistant between two UTC days, inclusive.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct Tally {
    pub answers: i64,
    pub mentioned: i64,
}

pub async fn tallies(
    db: &SqlitePool,
    site_id: &str,
    from_day: i64,
    to_day: i64,
) -> sqlx::Result<Vec<(String, Tally)>> {
    let rows: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT provider, COUNT(*), SUM(mentioned) FROM ai_answers
         WHERE site_id = ? AND day BETWEEN ? AND ? GROUP BY provider",
    )
    .bind(site_id)
    .bind(from_day)
    .bind(to_day)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(p, answers, mentioned)| (p, Tally { answers, mentioned }))
        .collect())
}

/// Each assistant's cited pages of the site with how many answers cited them, most first.
pub async fn cited(
    db: &SqlitePool,
    site_id: &str,
    from_day: i64,
    to_day: i64,
) -> sqlx::Result<Vec<(String, String, i64)>> {
    sqlx::query_as(
        "SELECT provider, page, COUNT(*) FROM ai_cited WHERE site_id = ? AND day BETWEEN ? AND ?
         GROUP BY provider, page ORDER BY 3 DESC, page",
    )
    .bind(site_id)
    .bind(from_day)
    .bind(to_day)
    .fetch_all(db)
    .await
}

/// One question's latest answer in a range, with how often it named the site.
#[derive(Debug, sqlx::FromRow, serde::Serialize)]
pub struct Latest {
    pub question: String,
    /// Answers in the range and how many named the site.
    pub answers: i64,
    pub mentioned: i64,
    /// UTC day of the latest answer, days since 1970.
    #[serde(skip)]
    pub day: i64,
    pub latest_mentioned: bool,
    pub position: Option<i64>,
    pub named: i64,
    #[serde(skip)]
    pub cited: String,
    pub answer: String,
}

pub async fn latest(
    db: &SqlitePool,
    site_id: &str,
    a: Assistant,
    from_day: i64,
    to_day: i64,
) -> sqlx::Result<Vec<Latest>> {
    sqlx::query_as(
        "SELECT x.question, x.answers, x.mentioned, x.day, a.mentioned AS latest_mentioned, a.position, a.named, a.cited, a.answer
         FROM (SELECT question, COUNT(*) AS answers, SUM(mentioned) AS mentioned, MAX(day) AS day FROM ai_answers
               WHERE site_id = ?1 AND provider = ?2 AND day BETWEEN ?3 AND ?4 GROUP BY question) x
         JOIN ai_answers a ON a.site_id = ?1 AND a.day = x.day AND a.provider = ?2 AND a.question = x.question
         ORDER BY x.mentioned DESC, x.question",
    )
    .bind(site_id)
    .bind(a.as_str())
    .bind(from_day)
    .bind(to_day)
    .fetch_all(db)
    .await
}

impl Latest {
    pub fn cited_pages(&self) -> Vec<String> {
        serde_json::from_str(&self.cited).unwrap_or_default()
    }
}

/// `text` split into (piece, is a mention) for highlighting; markdown bold and heading marks dropped.
pub fn highlight(text: &str, names: &[String]) -> Vec<(String, bool)> {
    let plain: String = text
        .replace("**", "")
        .lines()
        .map(|l| l.trim_start_matches('#').trim_start())
        .collect::<Vec<_>>()
        .join("\n");
    let lower = plain.to_lowercase();
    let mut hits: Vec<(usize, usize)> = Vec::new();
    for n in names.iter().map(|n| n.to_lowercase()) {
        let mut from = 0;
        while let Some(at) = find_word(&lower[from..], &n).map(|i| from + i) {
            hits.push((at, at + n.len()));
            from = at + n.len();
        }
    }
    hits.sort_by_key(|h| (h.0, std::cmp::Reverse(h.1)));
    let mut out = Vec::new();
    let mut at = 0;
    for (s, e) in hits {
        // Lowercasing can change byte lengths; skip any match that no longer lines up.
        if s < at || !plain.is_char_boundary(s) || !plain.is_char_boundary(e) || e > plain.len() {
            continue;
        }
        if s > at {
            out.push((plain[at..s].to_string(), false));
        }
        out.push((plain[s..e].to_string(), true));
        at = e;
    }
    if at < plain.len() {
        out.push((plain[at..].to_string(), false));
    }
    out
}
