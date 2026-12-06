//! AI answers: asks the site's buyer questions to assistants with web search every day, week or month, weekly by default.

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Value, json};
use sqlx::{Connection, SqlitePool};
use time::OffsetDateTime;
use url::Url;

use crate::app::AppState;
use crate::ingest::host_belongs;
use crate::stats::{Dimension, Period};

mod analyze;
mod results;
mod runs;

#[cfg(test)]
use analyze::brand;
use analyze::find_word;
pub(crate) use analyze::today;
pub use analyze::{
    Found, analyze, auto_names, clean_questions, names, run_cost, runs_per_month, suggest,
};
pub use results::{
    Tally, cited, highlight, latest, save, save_every, save_key, save_settings, tallies,
};
pub(crate) use runs::add_spend;
#[cfg(test)]
use runs::{CREDITS, credits_alert, keys_for, reason};
pub use runs::{ServerKeys, claim, failures, last_failed, paid, run, run_site, spent, usable};

const EVERY: Duration = Duration::from_secs(3600);
/// Days between scheduled runs of a site, unless it picked another frequency.
pub const EVERY_DAYS: i64 = 7;
/// Frequencies a site can pick: days between runs and how the settings page says it.
pub const FREQUENCIES: [(i64, &str); 3] = [(1, "day"), (7, "week"), (30, "month")];
/// Runs a user may start by hand per site and UTC day.
pub const MANUAL_PER_DAY: i64 = 1;
pub const MIN_QUESTIONS: usize = 5;
/// Questions suggested for a new site.
pub const DEFAULT_QUESTIONS: usize = 8;
pub const MAX_QUESTIONS: usize = 20;
/// Characters of each answer kept for the drill-down.
const KEEP_CHARS: usize = 4000;
/// Provider of an OpenRouter key, which asks for every assistant without its own key.
pub const ROUTER: &str = "openrouter";
pub const ROUTER_BASE: &str = "https://openrouter.ai/api";

/// Sites with a run in progress; its lock unwraps fail only if a holder panicked.
static RUNNING: Mutex<Option<HashSet<String>>> = Mutex::new(None);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assistant {
    ChatGpt,
    Claude,
    Perplexity,
    Gemini,
}

impl Assistant {
    pub const ALL: [Assistant; 4] = [
        Assistant::ChatGpt,
        Assistant::Claude,
        Assistant::Perplexity,
        Assistant::Gemini,
    ];

    /// Key of the provider the API key is for.
    pub fn as_str(self) -> &'static str {
        match self {
            Assistant::ChatGpt => "openai",
            Assistant::Claude => "anthropic",
            Assistant::Perplexity => "perplexity",
            Assistant::Gemini => "gemini",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.as_str() == s)
    }

    pub fn name(self) -> &'static str {
        match self {
            Assistant::ChatGpt => "ChatGPT",
            Assistant::Claude => "Claude",
            Assistant::Perplexity => "Perplexity",
            Assistant::Gemini => "Gemini",
        }
    }

    pub fn provider_name(self) -> &'static str {
        match self {
            Assistant::ChatGpt => "OpenAI",
            Assistant::Claude => "Anthropic",
            Assistant::Perplexity => "Perplexity",
            Assistant::Gemini => "Google Gemini",
        }
    }

    /// The company crawlers and referrers are grouped under on the AI card.
    pub fn company(self) -> &'static str {
        match self {
            Assistant::ChatGpt => "OpenAI",
            Assistant::Claude => "Anthropic",
            Assistant::Perplexity => "Perplexity",
            Assistant::Gemini => "Google",
        }
    }

    /// Name `icons::source` knows the logo by.
    pub fn logo(self) -> &'static str {
        match self {
            Assistant::ChatGpt => "chatgpt",
            Assistant::Claude => "claude",
            Assistant::Perplexity => "perplexity",
            Assistant::Gemini => "gemini",
        }
    }

    pub fn model(self) -> &'static str {
        match self {
            Assistant::ChatGpt => "gpt-6-luna",
            Assistant::Claude => "claude-haiku-5-5",
            Assistant::Perplexity => "fast preset",
            Assistant::Gemini => "gemini-2.5-flash-lite",
        }
    }

    /// Estimated USD per question with one web search, from the providers' list prices.
    pub fn cost(self) -> f64 {
        match self {
            Assistant::ChatGpt | Assistant::Claude => 0.011,
            Assistant::Perplexity => 0.002,
            Assistant::Gemini => 0.0002,
        }
    }

    /// OpenRouter's id for the model, or the nearest one that has the provider's own web search there.
    pub fn router_model(self) -> &'static str {
        match self {
            Assistant::ChatGpt => "openai/gpt-6-luna",
            Assistant::Claude => "anthropic/claude-haiku-5.5",
            Assistant::Perplexity => "perplexity/sonar",
            Assistant::Gemini => "google/gemini-3.1-flash-lite",
        }
    }

    /// Estimated USD per question through OpenRouter, used only to check the budget before asking.
    pub fn router_cost(self) -> f64 {
        match self {
            Assistant::ChatGpt | Assistant::Claude => 0.012,
            Assistant::Perplexity => 0.008,
            Assistant::Gemini => 0.016,
        }
    }

    /// An OpenRouter chat completion with the provider's own web search, served only by that provider.
    fn router_body(self, question: &str) -> Value {
        let (provider, reasoning) = match self {
            Assistant::ChatGpt => ("openai", json!({ "effort": "none" })),
            Assistant::Claude => ("anthropic", json!({ "enabled": false })),
            Assistant::Perplexity => ("perplexity", Value::Null),
            Assistant::Gemini => ("google-ai-studio", Value::Null),
        };
        let mut body = json!({
            "model": self.router_model(),
            "max_tokens": MAX_TOKENS,
            "messages": [{ "role": "user", "content": question }],
            "provider": { "only": [provider] },
        });
        if !reasoning.is_null() {
            body["reasoning"] = reasoning;
        }
        // Perplexity models always search; the tool would add a second search that is not theirs.
        if self == Assistant::Perplexity {
            body["web_search_options"] = json!({ "search_context_size": "low" });
        } else {
            body["tools"] = json!([{
                "type": "openrouter:web_search",
                "parameters": { "engine": "native", "max_uses": 1 },
            }]);
        }
        body
    }

    pub fn placeholder(self) -> &'static str {
        match self {
            Assistant::ChatGpt => "sk-proj-...",
            Assistant::Claude => "sk-ant-...",
            Assistant::Perplexity => "pplx-...",
            Assistant::Gemini => "AIza...",
        }
    }

    pub fn help_url(self) -> &'static str {
        match self {
            Assistant::ChatGpt => "https://platform.openai.com/api-keys",
            Assistant::Claude => "https://platform.claude.com/settings/keys",
            Assistant::Perplexity => "https://www.perplexity.ai/account/api/keys",
            Assistant::Gemini => "https://aistudio.google.com/apikey",
        }
    }

    pub fn base(self) -> &'static str {
        match self {
            Assistant::ChatGpt => "https://api.openai.com",
            Assistant::Claude => "https://api.anthropic.com",
            Assistant::Perplexity => "https://api.perplexity.ai",
            Assistant::Gemini => "https://generativelanguage.googleapis.com",
        }
    }

    /// Asks one question with web search on. Err carries the provider's message, never the key.
    pub async fn ask(
        self,
        http: &reqwest::Client,
        base: &str,
        key: &str,
        question: &str,
        router: bool,
    ) -> anyhow::Result<Reply> {
        let req = match self {
            _ if router => http
                .post(format!("{base}/v1/chat/completions"))
                .bearer_auth(key)
                .header("HTTP-Referer", "https://virling.com")
                .header("X-Title", "Virling")
                .json(&self.router_body(question)),
            Assistant::ChatGpt => http
                .post(format!("{base}/v1/responses"))
                .bearer_auth(key)
                .json(&json!({
                    "model": self.model(),
                    "reasoning": { "effort": "none" },
                    "tools": [{ "type": "web_search", "search_context_size": "low" }],
                    "tool_choice": "required",
                    "max_output_tokens": MAX_TOKENS,
                    "input": question,
                })),
            Assistant::Claude => http
                .post(format!("{base}/v1/messages"))
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01")
                .json(&json!({
                    "model": self.model(),
                    "max_tokens": MAX_TOKENS,
                    "thinking": { "type": "disabled" },
                    "messages": [{ "role": "user", "content": question }],
                    "tools": [{ "type": "web_search_20250305", "name": "web_search", "max_uses": 1 }],
                })),
            Assistant::Perplexity => http
                .post(format!("{base}/v1/agent"))
                .bearer_auth(key)
                .json(&json!({ "preset": "fast", "input": question })),
            Assistant::Gemini => http
                .post(format!(
                    "{base}/v1beta/models/{}:generateContent",
                    self.model()
                ))
                .header("x-goog-api-key", key)
                .json(&json!({
                    "contents": [{ "parts": [{ "text": question }] }],
                    "tools": [{ "google_search": {} }],
                    "generationConfig": { "maxOutputTokens": MAX_TOKENS },
                })),
        };
        let res = req.timeout(Duration::from_secs(120)).send().await?;
        let status = res.status();
        let body: Value = res.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            let msg = body["error"]["message"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| {
                    let name = if router {
                        "OpenRouter"
                    } else {
                        self.provider_name()
                    };
                    format!("{name} answered HTTP {status}")
                });
            anyhow::bail!(msg.replace(key, "[key]"));
        }
        Ok(if router {
            Reply::router(&body)
        } else {
            self.reply(&body)
        })
    }

    /// The answer text and every URL or site the provider says it used.
    pub fn reply(self, v: &Value) -> Reply {
        let mut r = Reply::default();
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        match self {
            Assistant::ChatGpt | Assistant::Perplexity => {
                for item in list(&v["output"]) {
                    if item["type"] == "message" {
                        for c in list(&item["content"]) {
                            if c["type"] == "output_text" {
                                r.text.push_str(c["text"].as_str().unwrap_or_default());
                                for a in list(&c["annotations"]) {
                                    r.push(&a["url"]);
                                }
                            }
                        }
                    } else if item["type"] == "search_results" {
                        for s in list(&item["results"]) {
                            r.push(&s["url"]);
                        }
                    }
                }
            }
            Assistant::Claude => {
                for c in list(&v["content"])
                    .into_iter()
                    .filter(|c| c["type"] == "text")
                {
                    r.text.push_str(c["text"].as_str().unwrap_or_default());
                    for cite in list(&c["citations"]) {
                        r.push(&cite["url"]);
                    }
                }
            }
            Assistant::Gemini => {
                let cand = &v["candidates"][0];
                for p in list(&cand["content"]["parts"]) {
                    r.text.push_str(p["text"].as_str().unwrap_or_default());
                }
                // Grounding URIs are redirects; the title is the cited site.
                for chunk in list(&cand["groundingMetadata"]["groundingChunks"]) {
                    r.push(&chunk["web"]["title"]);
                }
            }
        }
        r
    }
}

/// Output cap per answer; answers are read for names and links, not length.
const MAX_TOKENS: u32 = 600;

#[derive(Debug, Default, PartialEq)]
pub struct Reply {
    pub text: String,
    /// Cited URLs, or bare hosts when the provider gives no URL.
    pub urls: Vec<String>,
    /// USD the router billed for the answer, when it says.
    pub cost: Option<f64>,
}

impl Reply {
    /// An OpenRouter chat completion: the message, its url_citation annotations and Perplexity's citations.
    pub fn router(v: &Value) -> Self {
        let mut r = Reply::default();
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        let m = &v["choices"][0]["message"];
        r.text = m["content"].as_str().unwrap_or_default().to_string();
        for a in list(&m["annotations"]) {
            let c = &a["url_citation"];
            // Gemini cites through Google redirects; the title is the cited site.
            if c["url"]
                .as_str()
                .is_some_and(|u| u.contains("vertexaisearch.cloud.google.com"))
            {
                r.push(&c["title"]);
            } else {
                r.push(&c["url"]);
            }
        }
        for c in list(&v["citations"]) {
            r.push(&c);
        }
        r.cost = v["usage"]["cost"].as_f64();
        r
    }

    fn push(&mut self, v: &Value) {
        if let Some(u) = v.as_str().filter(|u| !u.is_empty())
            && !self.urls.iter().any(|x| x == u)
        {
            self.urls.push(u.to_string());
        }
    }
}

#[cfg(test)]
mod tests;
