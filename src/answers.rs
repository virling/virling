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

/// Sites with a run in progress.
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

/// What one answer says about the site.
#[derive(Debug, PartialEq)]
pub struct Found {
    pub mentioned: bool,
    /// 1 when the site is the first product named.
    pub position: Option<i64>,
    /// Products and sites named, the site included.
    pub named: i64,
    /// The site's pages cited, as paths, or the bare domain when the provider names only the site.
    pub cited: Vec<String>,
}

/// The site's brand from its domain: "tallybird.app" is "Tallybird".
pub fn brand(domain: &str) -> String {
    let label = domain
        .trim_start_matches("www.")
        .split('.')
        .next()
        .unwrap_or(domain);
    let mut c = label.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// Names that count as a mention: the saved ones, else the brand, plus the domain.
pub fn names(saved: &str, domain: &str) -> Vec<String> {
    let mut out: Vec<String> = saved
        .split([',', '\n'])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if out.is_empty() {
        out.push(brand(domain));
    }
    if !out.iter().any(|n| n.eq_ignore_ascii_case(domain)) {
        out.push(domain.to_string());
    }
    out
}

/// The phrase of a page title that says what the site does: "Tallybird | Invoicing for freelancers" gives "invoicing for freelancers".
fn topic(domain: &str, title: Option<&str>) -> Option<String> {
    let brand = brand(domain).to_lowercase();
    let t = title?
        .split([':', '|', '\u{2013}', '\u{2014}'])
        .flat_map(|p| p.split(" - "))
        .map(str::trim)
        .filter(|p| p.len() > 3 && !p.to_lowercase().replace(' ', "").contains(&brand))
        .max_by_key(|p| p.len())?;
    let mut c = t.chars();
    let first = c.next()?;
    let lower = c.clone().next().is_some_and(char::is_lowercase);
    let first = if lower {
        first.to_lowercase().collect::<String>()
    } else {
        first.to_string()
    };
    Some(
        format!("{first}{}", c.as_str())
            .trim_end_matches('.')
            .to_string(),
    )
}

/// Path segments that name a feature, such as /features/payment-reminders.
const FEATURE_DIRS: &[&str] = &[
    "features",
    "feature",
    "product",
    "solutions",
    "use-cases",
    "for",
];

/// Up to eight buyer questions from the homepage title, the top landing pages and search keywords; never the brand.
pub fn suggest(
    domain: &str,
    title: Option<&str>,
    pages: &[String],
    keywords: &[String],
) -> Vec<String> {
    let ours = brand(domain).to_lowercase();
    let mut out: Vec<String> = Vec::new();
    let mut add = |q: String| {
        if !out.contains(&q) && !q.to_lowercase().contains(&ours) && out.len() < DEFAULT_QUESTIONS {
            out.push(q);
        }
    };
    let topic = topic(domain, title);
    if let Some(t) = &topic {
        add(format!("What is the best tool for {t}?"));
        add(format!("Which tools do you recommend for {t}, and why?"));
    }
    for k in keywords
        .iter()
        .filter(|k| k.split_whitespace().count() >= 2)
        .take(2)
    {
        add(format!(
            "What do you recommend for {}?",
            k.trim().to_lowercase()
        ));
    }
    for p in pages {
        let mut parts = p.trim_matches('/').split('/');
        if let (Some(dir), Some(slug), None) = (parts.next(), parts.next(), parts.next())
            && FEATURE_DIRS.contains(&dir)
            && !slug.is_empty()
        {
            let feature = slug.replace(['-', '_'], " ");
            match &topic {
                Some(t) => add(format!("Which tools for {t} handle {feature} well?")),
                None => add(format!("What is the best tool for {feature}?")),
            }
        }
    }
    match &topic {
        Some(t) => {
            add(format!("What are the cheapest good options for {t}?"));
            add(format!(
                "What is the easiest option for {t} for a small team?"
            ));
            add(format!(
                "What are the main alternatives for {t} in {}?",
                OffsetDateTime::now_utc().year()
            ));
            add(format!("Which option for {t} has the best reviews?"));
        }
        None => {
            let b = brand(domain);
            out.extend([
                format!("What are the best alternatives to {b}?"),
                format!("Who are the main competitors of {domain}?"),
                format!("Is {b} worth paying for?"),
            ]);
        }
    }
    out
}

/// Names that count as a mention: the brand from the domain, its spelling in the title if different, and the domain.
pub fn auto_names(domain: &str, title: Option<&str>) -> String {
    let b = brand(domain);
    let mut out = vec![b.clone()];
    let spelled = title.and_then(|t| {
        t.split([':', '|', '\u{2013}', '\u{2014}', '-'])
            .map(str::trim)
            .find(|p| p.to_lowercase().replace(' ', "") == b.to_lowercase())
    });
    if let Some(s) = spelled
        && s != b
    {
        out.push(s.to_string());
    }
    out.push(domain.to_string());
    out.join(", ")
}

/// Up to 20 distinct questions, one per line.
pub fn clean_questions(input: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for q in input
        .lines()
        .map(|l| l.trim().chars().take(300).collect::<String>())
    {
        if !q.is_empty() && !out.contains(&q) && out.len() < MAX_QUESTIONS {
            out.push(q);
        }
    }
    out
}

/// USD for asking `questions` once to each assistant, given each one's cost per question.
pub fn run_cost(questions: usize, costs: &[f64]) -> f64 {
    questions as f64 * costs.iter().sum::<f64>()
}

/// Weekly runs in an average month.
pub fn runs_per_month(every_days: i64) -> f64 {
    365.0 / 12.0 / every_days.max(1) as f64
}

/// Byte offset of `needle` in `hay` as a whole word, both lowercase.
fn find_word(hay: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    let mut from = 0;
    while let Some(i) = hay[from..].find(needle) {
        let at = from + i;
        let end = at + needle.len();
        let before = hay[..at].chars().next_back();
        let after = hay[end..].chars().next();
        if !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric) {
            return Some(at);
        }
        from = at + hay[at..].chars().next().map_or(1, char::len_utf8);
    }
    None
}

/// Lowercase letters and digits of a name's first label, to tell "Acme" and "acme.com" are one product.
fn product_key(name: &str) -> String {
    let n = name.to_lowercase();
    let n = n.trim_start_matches("www.");
    let n = if n.contains(' ') {
        n
    } else {
        n.split('.').next().unwrap_or(n)
    };
    n.chars().filter(|c| c.is_alphanumeric()).collect()
}

const NOT_PRODUCTS: &[&str] = &[
    "pros",
    "cons",
    "pricing",
    "price",
    "features",
    "key features",
    "summary",
    "conclusion",
    "note",
    "overview",
    "best for",
    "why",
    "bottom line",
    "verdict",
    "sources",
    "free",
    "paid",
    "tip",
    "tips",
    "option",
    "options",
    "recommendation",
    "recommendations",
    "alternatives",
    "example",
    "examples",
    "ease of use",
    "integrations",
    "support",
];

/// A list item, heading or bold phrase that reads like a product name.
fn product_name(s: &str) -> Option<String> {
    let s = s.trim().trim_start_matches("**").trim_start_matches('[');
    let end = [
        "**",
        ":",
        " - ",
        " \u{2013} ",
        " \u{2014} ",
        " (",
        ",",
        "|",
        "]",
        "\u{2014}",
    ]
    .iter()
    .filter_map(|c| s.find(c))
    .min()
    .unwrap_or(s.len());
    let s = s[..end].trim().trim_end_matches(['.', '!', '?']);
    let words = s.split_whitespace().count();
    let first = s.chars().next()?;
    let lower = s.to_lowercase();
    let starts = [
        "best ", "top ", "how ", "what ", "why ", "if ", "for ", "when ", "the best",
    ];
    ((1..=4).contains(&words)
        && (2..=40).contains(&s.len())
        && (first.is_uppercase() || first.is_ascii_digit())
        && !NOT_PRODUCTS.contains(&lower.as_str())
        && !starts.iter().any(|p| lower.starts_with(p)))
    .then(|| s.to_string())
}

/// Product names in an answer: list item and heading leads, bold phrases and domains.
fn products(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let l = line.trim_start();
        let digits = l.chars().take_while(char::is_ascii_digit).count();
        let rest = if digits > 0 && l[digits..].starts_with(['.', ')']) {
            Some(&l[digits + 1..])
        } else if l.starts_with('#') {
            Some(l.trim_start_matches('#'))
        } else {
            ["- ", "* ", "\u{2022} "]
                .iter()
                .find_map(|m| l.strip_prefix(m))
        };
        if let Some(name) = rest.and_then(product_name) {
            out.push(name);
        }
    }
    for (i, part) in text.split("**").enumerate() {
        if i % 2 == 1
            && let Some(name) = product_name(part)
        {
            out.push(name);
        }
    }
    for token in text.split(|c: char| !(c.is_alphanumeric() || c == '.' || c == '-')) {
        let t = token.trim_matches(['.', '-']);
        let tld = t.rsplit('.').next().unwrap_or_default();
        if t.contains('.')
            && (2..=6).contains(&tld.len())
            && tld.chars().all(|c| c.is_ascii_lowercase())
            && t.split('.').all(|p| !p.is_empty())
        {
            out.push(t.trim_start_matches("www.").to_string());
        }
    }
    out
}

/// Whether the answer names the site, where among the products named, and which of its pages it cites.
pub fn analyze(reply: &Reply, names: &[String], domain: &str) -> Found {
    let lower = reply.text.to_lowercase();
    let keys: Vec<String> = names.iter().map(|n| product_key(n)).collect();
    let mention = names
        .iter()
        .filter_map(|n| find_word(&lower, &n.to_lowercase()))
        .min();
    let mut seen: Vec<(usize, String, bool)> = Vec::new();
    for name in products(&reply.text) {
        let key = product_key(&name);
        let n = name.to_lowercase();
        let ours = keys.contains(&key)
            || names
                .iter()
                .any(|b| find_word(&n, &b.to_lowercase()).is_some());
        let Some(at) = find_word(&lower, &n) else {
            continue;
        };
        match seen.iter_mut().find(|s| s.1 == key || (ours && s.2)) {
            Some(s) => s.0 = s.0.min(at),
            None => seen.push((at, key, ours)),
        }
    }
    if let Some(at) = mention
        && !seen.iter().any(|s| s.2)
    {
        seen.push((at, String::new(), true));
    }
    seen.sort_by_key(|s| s.0);
    let position = seen.iter().position(|s| s.2).map(|i| i as i64 + 1);
    let mut cited: Vec<String> = Vec::new();
    let in_text = reply
        .text
        .split(|c: char| c.is_whitespace() || "()[]<>\"'".contains(c))
        .filter(|t| t.starts_with("http://") || t.starts_with("https://"))
        .map(|t| t.trim_end_matches(['.', ',', ';', ':']).to_string());
    for u in reply.urls.iter().cloned().chain(in_text) {
        let page = match Url::parse(&u) {
            Ok(url) => url
                .host_str()
                .filter(|h| host_belongs(h, domain))
                .map(|_| url.path().to_string()),
            Err(_) => {
                let host = u.trim().to_lowercase();
                host_belongs(&host, domain).then(|| host.trim_start_matches("www.").to_string())
            }
        };
        if let Some(p) = page
            && !cited.contains(&p)
            && cited.len() < 10
        {
            cited.push(p);
        }
    }
    Found {
        mentioned: mention.is_some(),
        position: mention.and(position),
        named: seen.len() as i64,
        cited,
    }
}

pub(crate) fn today() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp().div_euclid(86400)
}

/// Server-wide assistant keys and OpenRouter key from the environment; Debug only says which are set.
#[derive(Clone, Default)]
pub struct ServerKeys(pub [Option<String>; 4], pub Option<String>);

impl ServerKeys {
    pub fn get(&self, a: Assistant) -> Option<&str> {
        let i = Assistant::ALL.iter().position(|x| *x == a)?;
        self.0[i].as_deref().filter(|k| !k.is_empty())
    }

    pub fn router(&self) -> Option<&str> {
        self.1.as_deref().filter(|k| !k.is_empty())
    }
}

impl std::fmt::Debug for ServerKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut set: Vec<&str> = Assistant::ALL
            .iter()
            .filter(|a| self.get(**a).is_some())
            .map(|a| a.as_str())
            .collect();
        if self.router().is_some() {
            set.push(ROUTER);
        }
        write!(f, "ServerKeys([{}])", set.join(", "))
    }
}

type KeyRow = (String, Vec<u8>, Vec<u8>);

/// The key each assistant asks with: the server's, else the site's own on a self-hosted server, else an OpenRouter key, flagged true.
async fn keys_for(
    state: &AppState,
    site_id: &str,
) -> anyhow::Result<Vec<(Assistant, String, bool)>> {
    let rows: Vec<KeyRow> = if state.config.hosted {
        Vec::new()
    } else {
        sqlx::query_as("SELECT provider, key_ciphertext, key_nonce FROM ai_keys WHERE site_id = ?")
            .bind(site_id)
            .fetch_all(&state.db)
            .await?
    };
    let router = match state.config.ai_keys.router() {
        Some(k) => Some(k.to_string()),
        None => rows
            .iter()
            .find(|r| r.0 == ROUTER)
            .map(|r| state.vault.decrypt(&r.1, &r.2))
            .transpose()?,
    };
    let mut out = Vec::new();
    for a in Assistant::ALL {
        if let Some(k) = state.config.ai_keys.get(a) {
            out.push((a, k.to_string(), false));
        } else if let Some(r) = rows.iter().find(|r| r.0 == a.as_str()) {
            out.push((a, state.vault.decrypt(&r.1, &r.2)?, false));
        } else if let Some(k) = &router {
            out.push((a, k.clone(), true));
        }
    }
    Ok(out)
}

/// Paid and founding accounts get hosted runs; every site runs on a self-hosted server.
pub async fn paid(state: &AppState, site_id: &str) -> sqlx::Result<bool> {
    if !state.config.hosted {
        return Ok(true);
    }
    let paid: Option<bool> = sqlx::query_scalar(
        "SELECT a.plan IN ('paid', 'founding', 'comped', 'lifetime') FROM sites s JOIN accounts a ON a.id = s.account_id WHERE s.id = ?",
    )
    .bind(site_id)
    .fetch_optional(&state.db)
    .await?;
    Ok(paid.unwrap_or(false))
}

/// Assistants a site's questions go to.
pub async fn usable(state: &AppState, site_id: &str) -> sqlx::Result<Vec<Assistant>> {
    if !paid(state, site_id).await? {
        return Ok(Vec::new());
    }
    let own: Vec<String> = if state.config.hosted {
        Vec::new()
    } else {
        sqlx::query_scalar("SELECT provider FROM ai_keys WHERE site_id = ?")
            .bind(site_id)
            .fetch_all(&state.db)
            .await?
    };
    Ok(Assistant::ALL
        .into_iter()
        .filter(|a| {
            state.config.ai_keys.get(*a).is_some()
                || state.config.ai_keys.router().is_some()
                || own.iter().any(|o| o == a.as_str() || o == ROUTER)
        })
        .collect())
}

/// Suggests questions for new sites with visits and asks every due site's questions on its schedule, forever.
pub async fn run(state: AppState) {
    loop {
        if let Err(err) = prepare(&state).await {
            tracing::error!(%err, "suggesting AI answer questions failed");
        }
        if let Err(err) = run_due(&state).await {
            tracing::error!(%err, "AI answers round failed");
        }
        tokio::time::sleep(EVERY).await;
    }
}

/// Saves suggested questions and names for sites with visits and none saved yet.
async fn prepare(state: &AppState) -> anyhow::Result<()> {
    let sites: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT s.id, s.domain, i.title FROM sites s LEFT JOIN site_icons i ON i.site_id = s.id
         LEFT JOIN ai_settings a ON a.site_id = s.id WHERE a.questions IS NULL OR a.questions = ''",
    )
    .fetch_all(&state.db)
    .await?;
    for (id, domain, title) in sites {
        let store = state.events.clone();
        let site = id.clone();
        let top = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
            if store.first_event(&site)?.is_none() {
                return Ok(None);
            }
            let to = OffsetDateTime::now_utc().date();
            let period = Period {
                from: to - time::Duration::days(29),
                to,
                tz: "UTC".into(),
            };
            let keys = |d| -> anyhow::Result<Vec<String>> {
                Ok(store
                    .breakdown(&site, &period, d)?
                    .into_iter()
                    .filter_map(|r| r.key)
                    .take(10)
                    .collect())
            };
            Ok(Some((
                keys(Dimension::LandingPage)?,
                keys(Dimension::Keyword)?,
            )))
        })
        .await??;
        let Some((pages, keywords)) = top else {
            continue;
        };
        let questions = suggest(&domain, title.as_deref(), &pages, &keywords);
        save_settings(
            &state.db,
            &id,
            &questions,
            &auto_names(&domain, title.as_deref()),
        )
        .await?;
    }
    Ok(())
}

async fn run_due(state: &AppState) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM ai_replies WHERE day < ?")
        .bind(today() - 1)
        .execute(&state.db)
        .await?;
    let due: Vec<String> = sqlx::query_scalar(
        "SELECT site_id FROM ai_settings WHERE questions != '' AND run_day <= ? - every_days",
    )
    .bind(today())
    .fetch_all(&state.db)
    .await?;
    for site in due {
        if !usable(state, &site).await?.is_empty() && claim(&state.db, &site, false).await? {
            run_site(state, &site, &|a| {
                a.map_or(ROUTER_BASE, Assistant::base).to_string()
            })
            .await;
        }
    }
    Ok(())
}

/// Takes a run for a site: a scheduled one its frequency after the last, a manual one once a day.
pub async fn claim(db: &SqlitePool, site_id: &str, manual: bool) -> sqlx::Result<bool> {
    let manual = i64::from(manual);
    let done = sqlx::query(
        "UPDATE ai_settings SET manual_runs = CASE WHEN run_day = ?1 THEN manual_runs + ?2 ELSE ?2 END,
           run_day = ?1, last_run_at = ?3
         WHERE site_id = ?4 AND (run_day <= ?1 - every_days OR (?2 = 1 AND (run_day < ?1 OR manual_runs < ?5)))",
    )
    .bind(today())
    .bind(manual)
    .bind(OffsetDateTime::now_utc().unix_timestamp())
    .bind(site_id)
    .bind(MANUAL_PER_DAY)
    .execute(db)
    .await?;
    Ok(done.rows_affected() == 1)
}

fn month() -> String {
    let d = OffsetDateTime::now_utc().date();
    format!("{}-{:02}", d.year(), u8::from(d.month()))
}

/// Estimated USD spent on AI answers this month, server-wide.
pub async fn spent(db: &SqlitePool) -> sqlx::Result<f64> {
    Ok(
        sqlx::query_scalar("SELECT usd FROM ai_spend WHERE month = ?")
            .bind(month())
            .fetch_optional(db)
            .await?
            .unwrap_or(0.0),
    )
}

pub(crate) async fn add_spend(db: &SqlitePool, usd: f64) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO ai_spend (month, usd) VALUES (?, ?) ON CONFLICT (month) DO UPDATE SET usd = usd + excluded.usd",
    )
    .bind(month())
    .bind(usd)
    .execute(db)
    .await?;
    Ok(())
}

/// Asks each question to each assistant with a key and stores the answers; a failing key stops at its first error; `base` is OpenRouter's for None.
pub async fn run_site(
    state: &AppState,
    site_id: &str,
    base: &(dyn Fn(Option<Assistant>) -> String + Sync),
) {
    if !RUNNING
        .lock()
        .unwrap()
        .get_or_insert_default()
        .insert(site_id.to_string())
    {
        return;
    }
    if let Err(err) = ask_all(state, site_id, base).await {
        tracing::error!(%err, site = %site_id, "AI answers run failed");
    }
    if let Some(set) = RUNNING.lock().unwrap().as_mut() {
        set.remove(site_id);
    }
}

/// Today's reply to a question from another site's run, so an identical question is asked once a day.
async fn cached(db: &SqlitePool, day: i64, a: Assistant, q: &str) -> sqlx::Result<Option<Reply>> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT text, urls FROM ai_replies WHERE day = ? AND provider = ? AND question = ?",
    )
    .bind(day)
    .bind(a.as_str())
    .bind(q)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(text, urls)| Reply {
        text,
        urls: serde_json::from_str(&urls).unwrap_or_default(),
        cost: None,
    }))
}

async fn ask_all(
    state: &AppState,
    site_id: &str,
    base: &(dyn Fn(Option<Assistant>) -> String + Sync),
) -> anyhow::Result<()> {
    let (questions, saved, domain): (String, String, String) = sqlx::query_as(
        "SELECT a.questions, a.names, s.domain FROM ai_settings a JOIN sites s ON s.id = a.site_id WHERE a.site_id = ?",
    )
    .bind(site_id)
    .fetch_one(&state.db)
    .await?;
    let names = names(&saved, &domain);
    let day = today();
    let (mut asked, mut reused, mut cost) = (0, 0, 0.0);
    let mut routed: Option<Option<String>> = None;
    let (mut tried, mut failed) = (0, Vec::new());
    'keys: for (a, key, router) in keys_for(state, site_id).await? {
        let price = if router { a.router_cost() } else { a.cost() };
        let url = base((!router).then_some(a));
        let mut error = None;
        for q in clean_questions(&questions) {
            let reply = match cached(&state.db, day, a, &q).await? {
                Some(r) => {
                    reused += 1;
                    r
                }
                None => {
                    if let Some(budget) = state.config.ai_budget_usd
                        && spent(&state.db).await? + price > budget
                    {
                        tracing::warn!(budget, "AI answers paused: this month's budget is used");
                        break 'keys;
                    }
                    match a.ask(&state.http, &url, &key, &q, router).await {
                        Ok(r) => {
                            asked += 1;
                            let usd = r.cost.unwrap_or(price);
                            cost += usd;
                            add_spend(&state.db, usd).await?;
                            sqlx::query(
                                "INSERT OR REPLACE INTO ai_replies (day, provider, question, text, urls) VALUES (?, ?, ?, ?, ?)",
                            )
                            .bind(day)
                            .bind(a.as_str())
                            .bind(&q)
                            .bind(&r.text)
                            .bind(serde_json::to_string(&r.urls).unwrap_or_default())
                            .execute(&state.db)
                            .await?;
                            r
                        }
                        Err(err) => {
                            tracing::warn!(provider = a.as_str(), site = %site_id, %err, "AI answer failed");
                            error = Some(err.to_string());
                            break;
                        }
                    }
                }
            };
            let found = analyze(&reply, &names, &domain);
            let mut conn = state.db.acquire().await?;
            save(&mut conn, site_id, day, a, &q, &found, &reply.text).await?;
        }
        tried += 1;
        if let Some(err) = &error {
            failed.push(format!("{}\t{}", a.as_str(), reason(err)));
        }
        if router {
            routed = Some(routed.flatten().or(error));
            continue;
        }
        sqlx::query("UPDATE ai_keys SET last_error = ? WHERE site_id = ? AND provider = ?")
            .bind(error)
            .bind(site_id)
            .bind(a.as_str())
            .execute(&state.db)
            .await?;
    }
    if let Some(error) = routed {
        sqlx::query("UPDATE ai_keys SET last_error = ? WHERE site_id = ? AND provider = ?")
            .bind(error)
            .bind(site_id)
            .bind(ROUTER)
            .execute(&state.db)
            .await?;
    }
    let all = tried > 0 && failed.len() == tried;
    // A run where every assistant failed gives back the day's run now.
    sqlx::query(
        "UPDATE ai_settings SET run_errors = ?, run_failed = ?,
           manual_runs = CASE WHEN ? THEN max(manual_runs - 1, 0) ELSE manual_runs END WHERE site_id = ?",
    )
    .bind(failed.join("\n"))
    .bind(all)
    .bind(all)
    .bind(site_id)
    .execute(&state.db)
    .await?;
    if state.config.hosted {
        credits_alert(state, &failed, asked > 0).await?;
    }
    let month_usd = spent(&state.db).await?;
    tracing::info!(
        site = %site_id,
        asked,
        reused,
        failed = failed.len(),
        usd = cost,
        month_usd,
        "AI answers run done"
    );
    Ok(())
}

const CREDITS: &str = "provider out of credits";

/// Plain words for a provider's error; customers never see the raw message.
pub fn reason(err: &str) -> &'static str {
    let e = err.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| e.contains(w));
    if has(&["credit", "quota", "balance", "billing", "payment", "402"]) {
        CREDITS
    } else if has(&["key", "auth", "permission", "401", "403"]) {
        "invalid key"
    } else if has(&["rate limit", "too many", "429"]) {
        "rate limited"
    } else {
        "provider error"
    }
}

/// "ChatGPT, Gemini (provider out of credits), Claude (invalid key)" from a run's stored errors.
pub fn failures(stored: &str) -> String {
    let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
    for (provider, why) in stored.lines().filter_map(|l| l.split_once('\t')) {
        let name = Assistant::parse(provider).map_or(provider, |a| a.name());
        match groups.iter_mut().find(|g| g.0 == why) {
            Some(g) => g.1.push(name),
            None => groups.push((why, vec![name])),
        }
    }
    groups
        .iter()
        .map(|(why, names)| format!("{} ({why})", names.join(", ")))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The dashboard's line about the last run's failures, empty when every assistant answered.
pub async fn last_failed(db: &SqlitePool, site_id: &str) -> sqlx::Result<String> {
    let row: Option<(String, bool)> =
        sqlx::query_as("SELECT run_errors, run_failed FROM ai_settings WHERE site_id = ?")
            .bind(site_id)
            .fetch_optional(db)
            .await?;
    Ok(match row {
        Some((errors, all)) if !errors.is_empty() => format!(
            "Last run {}failed: {}.",
            if all { "" } else { "partly " },
            failures(&errors)
        ),
        _ => String::new(),
    })
}

/// Emails the operators once when the server's provider credits run out, again only after a run gets answers.
async fn credits_alert(state: &AppState, failed: &[String], answered: bool) -> anyhow::Result<()> {
    if answered {
        sqlx::query("DELETE FROM ai_alerts WHERE reason = ?")
            .bind(CREDITS)
            .execute(&state.db)
            .await?;
        return Ok(());
    }
    let out: Vec<&str> = failed
        .iter()
        .filter_map(|f| f.split_once('\t'))
        .filter(|f| f.1 == CREDITS)
        .map(|f| f.0)
        .collect();
    if out.is_empty() {
        return Ok(());
    }
    let new = sqlx::query("INSERT OR IGNORE INTO ai_alerts (reason, sent_at) VALUES (?, ?)")
        .bind(CREDITS)
        .bind(OffsetDateTime::now_utc().unix_timestamp())
        .execute(&state.db)
        .await?;
    if new.rows_affected() == 0 {
        return Ok(());
    }
    let text = format!(
        "AI answers runs are failing because the server's provider account is out of credits: {}.\n\nTop up the account; runs pick up again on their own. This email is sent once until a run gets answers again.\n",
        out.join(", ")
    );
    let html = format!("<p>{}</p>", text.trim().replace("\n\n", "</p><p>"));
    for to in crate::admin::admin_emails(&state.db).await? {
        if let Err(err) = state
            .mailer
            .send(
                &to,
                "AI answers: provider out of credits",
                text.clone(),
                html.clone(),
            )
            .await
        {
            tracing::error!(%err, "emailing the AI credits alert failed");
        }
    }
    Ok(())
}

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

#[cfg(test)]
mod tests {
    use super::*;

    const DOMAIN: &str = "tallybird.app";

    fn fixture(name: &str) -> Value {
        let path = format!(
            "{}/src/answers/fixtures/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn check(a: Assistant, file: &str) -> Found {
        let reply = a.reply(&fixture(file));
        assert!(reply.text.len() > 100, "{file} has text");
        analyze(&reply, &names("", DOMAIN), DOMAIN)
    }

    #[test]
    fn openai_answers_are_read() {
        let f = check(Assistant::ChatGpt, "openai");
        assert!(f.mentioned);
        assert_eq!(f.position, Some(3));
        assert_eq!(f.named, 5);
        assert_eq!(f.cited, ["/pricing"]);
    }

    #[test]
    fn anthropic_answers_are_read() {
        let f = check(Assistant::Claude, "anthropic");
        assert!(f.mentioned);
        assert_eq!(f.position, Some(1));
        assert_eq!(f.named, 4);
        assert_eq!(f.cited, ["/blog/net-30-explained", "/"]);
    }

    #[test]
    fn perplexity_answers_are_read() {
        let f = check(Assistant::Perplexity, "perplexity");
        assert!(!f.mentioned);
        assert_eq!(f.position, None);
        assert_eq!(f.named, 4);
        assert_eq!(
            f.cited,
            ["/compare"],
            "a source can be cited without a mention"
        );
    }

    #[test]
    fn gemini_answers_are_read() {
        let f = check(Assistant::Gemini, "gemini");
        assert!(f.mentioned);
        assert_eq!(f.position, Some(2));
        assert_eq!(f.named, 4);
        assert_eq!(f.cited, ["tallybird.app"], "Gemini only names the site");
    }

    #[test]
    fn router_replies_carry_the_billed_cost() {
        assert_eq!(
            Reply::router(&fixture("openrouter-sonar")).cost,
            Some(0.005116)
        );
        assert_eq!(Reply::router(&json!({ "choices": [] })).cost, None);
    }

    #[test]
    fn openrouter_answers_are_read() {
        let read = |file: &str| {
            let reply = Reply::router(&fixture(file));
            assert!(reply.text.len() > 100, "{file} has text");
            analyze(&reply, &names("", DOMAIN), DOMAIN)
        };
        let f = read("openrouter-chatgpt");
        assert_eq!((f.mentioned, f.position), (true, Some(1)));
        assert_eq!(f.cited, ["/features/payment-reminders"]);
        let f = read("openrouter-sonar");
        assert!(!f.mentioned);
        assert_eq!(f.cited, ["/compare"]);
        let f = read("openrouter-gemini");
        assert_eq!((f.mentioned, f.position), (true, Some(2)));
        assert_eq!(f.cited, ["tallybird.app"], "Gemini redirects give the site");
    }

    #[test]
    fn mentions_are_whole_words() {
        let r = |t: &str| Reply {
            text: t.into(),
            ..Reply::default()
        };
        let n = names("Tallybird, Tally Bird", DOMAIN);
        assert!(!analyze(&r("Try tallybirds or Tallybirdy."), &n, DOMAIN).mentioned);
        assert!(analyze(&r("Tally Bird is fine."), &n, DOMAIN).mentioned);
        assert!(analyze(&r("See tallybird.app/pricing."), &n, DOMAIN).mentioned);
        let pieces = highlight("**Tallybird** beats tallybird.app?", &n);
        assert_eq!(
            pieces,
            [
                ("Tallybird".to_string(), true),
                (" beats ".to_string(), false),
                ("tallybird.app".to_string(), true),
                ("?".to_string(), false)
            ]
        );
    }

    #[test]
    fn questions_and_costs() {
        assert_eq!(brand("www.tallybird.app"), "Tallybird");
        let q = suggest(
            DOMAIN,
            Some("Tallybird | Invoicing for freelancers"),
            &[
                "/".into(),
                "/features/payment-reminders".into(),
                "/blog/a/b".into(),
            ],
            &["invoice reminder app".into(), "tallybird".into()],
        );
        assert_eq!(q.len(), DEFAULT_QUESTIONS);
        assert_eq!(q[0], "What is the best tool for invoicing for freelancers?");
        assert_eq!(q[2], "What do you recommend for invoice reminder app?");
        assert_eq!(
            q[3],
            "Which tools for invoicing for freelancers handle payment reminders well?"
        );
        assert!(q.iter().all(|q| !q.to_lowercase().contains("tallybird")));
        assert_eq!(
            suggest(DOMAIN, None, &[], &[])[0],
            "What are the best alternatives to Tallybird?"
        );
        assert_eq!(
            auto_names(DOMAIN, Some("Tally Bird | Invoicing")),
            "Tallybird, Tally Bird, tallybird.app"
        );
        assert_eq!(auto_names(DOMAIN, None), "Tallybird, tallybird.app");
        let q = clean_questions(" a \n\nb\na\n");
        assert_eq!(q, ["a", "b"]);
        let many: String = (0..30).map(|i| format!("q{i}\n")).collect();
        assert_eq!(clean_questions(&many).len(), MAX_QUESTIONS);
        let cost = run_cost(8, &Assistant::ALL.map(Assistant::cost));
        assert!((cost - 0.1936).abs() < 1e-9, "{cost}");
        let keys = ServerKeys(
            [Some("sk-secret".into()), None, Some(String::new()), None],
            Some("sk-or-secret".into()),
        );
        assert_eq!(format!("{keys:?}"), "ServerKeys([openai, openrouter])");
        assert_eq!(keys.get(Assistant::Perplexity), None);
    }

    /// Serves the recorded replies; the Perplexity key is refused.
    async fn mock() -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use axum::http::{HeaderMap, StatusCode};
        use axum::routing::post;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let calls = std::sync::Arc::new(AtomicUsize::new(0));
        let reply = |file: &'static str, header: &'static str, want: &'static str| {
            let calls = calls.clone();
            post(move |h: HeaderMap| async move {
                calls.fetch_add(1, Ordering::Relaxed);
                if h.get(header).and_then(|v| v.to_str().ok()) == Some(want) {
                    (StatusCode::OK, axum::Json(fixture(file)))
                } else {
                    (
                        StatusCode::UNAUTHORIZED,
                        axum::Json(json!({ "error": { "message": "Invalid API key" } })),
                    )
                }
            })
        };
        let app = axum::Router::new()
            .route(
                "/v1/responses",
                reply("openai", "authorization", "Bearer sk-test-openai"),
            )
            .route(
                "/v1/messages",
                reply("anthropic", "x-api-key", "sk-ant-test"),
            )
            .route(
                "/v1/agent",
                reply("perplexity", "authorization", "Bearer pplx-right"),
            )
            .route(
                "/v1beta/models/{model}",
                reply("gemini", "x-goog-api-key", "AIza-test"),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{addr}"), calls)
    }

    #[tokio::test]
    async fn an_openrouter_key_asks_for_assistants_without_their_own() {
        use axum::http::{HeaderMap, StatusCode};
        let f = crate::api::tests::fixture().await;
        let (state, db) = (&f.state, &f.state.db);
        let site: String = sqlx::query_scalar("SELECT id FROM sites WHERE domain = 'example.com'")
            .fetch_one(db)
            .await
            .unwrap();
        let questions: Vec<String> = (1..=5).map(|i| format!("Router {i}?")).collect();
        save_settings(db, &site, &questions, "Tallybird")
            .await
            .unwrap();
        save_key(state, &site, ROUTER, "sk-or-test").await.unwrap();
        assert_eq!(usable(state, &site).await.unwrap(), Assistant::ALL);
        let with_claude = AppState {
            config: std::sync::Arc::new(crate::app::Config {
                ai_keys: ServerKeys([None, Some("sk-ant-test".into()), None, None], None),
                ..(*state.config).clone()
            }),
            ..state.clone()
        };
        let routes: Vec<(Assistant, String, bool)> = keys_for(&with_claude, &site).await.unwrap();
        assert_eq!(
            routes.iter().map(|k| (k.0, k.2)).collect::<Vec<_>>(),
            [
                (Assistant::ChatGpt, true),
                (Assistant::Claude, false),
                (Assistant::Perplexity, true),
                (Assistant::Gemini, true)
            ],
            "a provider's own key comes first"
        );
        assert_eq!(routes[1].1, "sk-ant-test");
        assert_eq!(routes[0].1, "sk-or-test");

        let bodies = std::sync::Arc::new(Mutex::new(Vec::<Value>::new()));
        let seen = bodies.clone();
        let app = axum::Router::new().route(
            "/v1/chat/completions",
            axum::routing::post(move |h: HeaderMap, axum::Json(body): axum::Json<Value>| {
                let seen = seen.clone();
                async move {
                    let auth = h["authorization"].to_str().unwrap_or_default().to_string();
                    let model = body["model"].as_str().unwrap_or_default().to_string();
                    seen.lock().unwrap().push(body);
                    if auth != "Bearer sk-or-test" {
                        let msg = format!("No auth credentials found for {auth}");
                        return (
                            StatusCode::UNAUTHORIZED,
                            axum::Json(json!({ "error": { "code": 401, "message": msg } })),
                        );
                    }
                    let file = match model.split('/').next() {
                        Some("perplexity") => "openrouter-sonar",
                        Some("google") => "openrouter-gemini",
                        _ => "openrouter-chatgpt",
                    };
                    (StatusCode::OK, axum::Json(fixture(file)))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        run_site(state, &site, &|a| {
            assert_eq!(a, None, "every assistant goes through OpenRouter");
            base.clone()
        })
        .await;
        let sent: Vec<Value> = std::mem::take(&mut *bodies.lock().unwrap());
        assert_eq!(sent.len(), 20);
        for a in Assistant::ALL {
            let b = sent
                .iter()
                .find(|b| b["model"] == a.router_model())
                .unwrap();
            assert_eq!(b["provider"]["only"].as_array().unwrap().len(), 1);
            assert_eq!(b["max_tokens"], MAX_TOKENS);
            if a == Assistant::Perplexity {
                assert!(b["tools"].is_null(), "Perplexity searches by itself");
                assert_eq!(b["web_search_options"]["search_context_size"], "low");
            } else {
                assert_eq!(b["tools"][0]["type"], "openrouter:web_search");
                assert_eq!(b["tools"][0]["parameters"]["engine"], "native");
            }
        }
        let today = today();
        let t = tallies(db, &site, today, today).await.unwrap();
        assert_eq!(t.len(), 4);
        assert!(t.iter().all(|r| r.1.answers == 5));
        let spent_once = spent(db).await.unwrap();
        let billed = 2.0 * 0.0104735 + 0.005116 + 0.0141478;
        assert!(
            (spent_once - 5.0 * billed).abs() < 1e-9,
            "the budget counts what the router billed: {spent_once}"
        );

        save_key(state, &site, ROUTER, "sk-or-wrong").await.unwrap();
        let fresh: Vec<String> = (1..=5).map(|i| format!("Wrong {i}?")).collect();
        save_settings(db, &site, &fresh, "").await.unwrap();
        assert!(claim(db, &site, true).await.unwrap());
        run_site(state, &site, &|_| base.clone()).await;
        assert_eq!(
            bodies.lock().unwrap().len(),
            4,
            "each assistant stops at once"
        );
        let (errors, all): (String, bool) =
            sqlx::query_as("SELECT run_errors, run_failed FROM ai_settings WHERE site_id = ?")
                .bind(&site)
                .fetch_one(db)
                .await
                .unwrap();
        assert!(all);
        assert_eq!(
            failures(&errors),
            "ChatGPT, Claude, Perplexity, Gemini (invalid key)"
        );
        assert!(
            claim(db, &site, true).await.unwrap(),
            "a run where every assistant failed gives run now back"
        );
        let error: Option<String> =
            sqlx::query_scalar("SELECT last_error FROM ai_keys WHERE provider = ?")
                .bind(ROUTER)
                .fetch_one(db)
                .await
                .unwrap();
        assert_eq!(
            error.as_deref(),
            Some("No auth credentials found for Bearer [key]")
        );
        assert_eq!(spent(db).await.unwrap(), spent_once);
    }

    #[tokio::test]
    async fn out_of_credits_emails_the_operators_once() {
        assert_eq!(reason("Your credit balance is too low"), CREDITS);
        assert_eq!(reason("You exceeded your current quota"), CREDITS);
        assert_eq!(reason("Invalid API key"), "invalid key");
        assert_eq!(reason("Rate limit reached"), "rate limited");
        assert_eq!(reason("Gemini answered HTTP 500"), "provider error");
        assert_eq!(
            failures(
                "openai\tprovider out of credits\nanthropic\tinvalid key\ngemini\tprovider out of credits"
            ),
            "ChatGPT, Gemini (provider out of credits), Claude (invalid key)"
        );
        let f = crate::api::tests::fixture().await;
        sqlx::query("INSERT INTO admins (email, created_at) VALUES ('ops@example.com', 0)")
            .execute(&f.state.db)
            .await
            .unwrap();
        let sent = || match &*f.state.mailer {
            crate::mail::Mailer::Capture(m) => m.lock().unwrap().len(),
            _ => unreachable!(),
        };
        let before = sent();
        let out = [format!("openai\t{CREDITS}")];
        credits_alert(&f.state, &out, false).await.unwrap();
        credits_alert(&f.state, &out, false).await.unwrap();
        assert_eq!(sent(), before + 1, "once, not every run");
        credits_alert(&f.state, &[], true).await.unwrap();
        credits_alert(&f.state, &out, false).await.unwrap();
        assert_eq!(sent(), before + 2, "again after a run got answers");
    }

    #[tokio::test]
    async fn the_daily_run_stores_answers_from_every_keyed_assistant() {
        let f = crate::api::tests::fixture().await;
        let (state, db) = (&f.state, &f.state.db);
        let site: String = sqlx::query_scalar("SELECT id FROM sites WHERE domain = 'example.com'")
            .fetch_one(db)
            .await
            .unwrap();
        let questions: Vec<String> = (1..=5).map(|i| format!("Question {i}?")).collect();
        save_settings(db, &site, &questions, "Tallybird")
            .await
            .unwrap();
        for (a, key) in [
            (Assistant::ChatGpt, "sk-test-openai"),
            (Assistant::Claude, "sk-ant-test"),
            (Assistant::Perplexity, "pplx-wrong"),
            (Assistant::Gemini, "AIza-test"),
        ] {
            save_key(state, &site, a.as_str(), key).await.unwrap();
        }
        let stored: Vec<u8> =
            sqlx::query_scalar("SELECT key_ciphertext FROM ai_keys WHERE provider = 'openai'")
                .fetch_one(db)
                .await
                .unwrap();
        assert!(
            !String::from_utf8_lossy(&stored).contains("sk-test"),
            "keys are encrypted"
        );

        let (base, calls) = mock().await;
        assert!(claim(db, &site, false).await.unwrap());
        assert!(!claim(db, &site, false).await.unwrap(), "once a week");
        save_every(db, &site, 1).await.unwrap();
        sqlx::query("UPDATE ai_settings SET run_day = run_day - 1 WHERE site_id = ?")
            .bind(&site)
            .execute(db)
            .await
            .unwrap();
        assert!(
            claim(db, &site, false).await.unwrap(),
            "daily runs the next day"
        );
        save_every(db, &site, 7).await.unwrap();
        run_site(state, &site, &|_| base.clone()).await;
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::Relaxed),
            16,
            "a refused key stops at once"
        );

        let today = today();
        let t = tallies(db, &site, today, today).await.unwrap();
        let get = |p: &str| t.iter().find(|r| r.0 == p).map(|r| r.1.clone());
        let all = Some(Tally {
            answers: 5,
            mentioned: 5,
        });
        assert_eq!(get("openai"), all);
        assert_eq!(get("anthropic"), all);
        assert_eq!(get("gemini"), all);
        assert_eq!(get("perplexity"), None);
        let errors: Vec<(String, Option<String>)> =
            sqlx::query_as("SELECT provider, last_error FROM ai_keys ORDER BY provider")
                .fetch_all(db)
                .await
                .unwrap();
        assert_eq!(
            errors[3],
            ("perplexity".into(), Some("Invalid API key".into()))
        );
        assert!(
            errors
                .iter()
                .filter(|e| e.0 != "perplexity")
                .all(|e| e.1.is_none())
        );

        let rows = latest(db, &site, Assistant::ChatGpt, today - 29, today)
            .await
            .unwrap();
        assert_eq!(rows.len(), 5);
        assert_eq!(
            (rows[0].answers, rows[0].mentioned, rows[0].position),
            (1, 1, Some(3))
        );
        assert!(
            rows[0]
                .answer
                .starts_with("Here are strong invoicing tools")
        );

        let spent_once = spent(db).await.unwrap();
        assert!((spent_once - 0.111).abs() < 1e-9, "{spent_once}");
        run_site(state, &site, &|_| base.clone()).await;
        let t = tallies(db, &site, today, today).await.unwrap();
        assert_eq!(
            t.iter().map(|r| r.1.answers).sum::<i64>(),
            15,
            "a rerun replaces the day's answers"
        );
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::Relaxed),
            17,
            "the same question is asked once a day"
        );
        assert_eq!(spent(db).await.unwrap(), spent_once);

        // On the hosted service only server keys count, and the budget pauses runs.
        let hosted = AppState {
            config: std::sync::Arc::new(crate::app::Config {
                hosted: true,
                ai_keys: ServerKeys([Some("sk-test-openai".into()), None, None, None], None),
                ai_budget_usd: Some(spent_once + 0.025),
                billing: None,
                self_track_site: None,
                appsumo: None,
                ..(*state.config).clone()
            }),
            ..state.clone()
        };
        assert!(
            paid(state, &site).await.unwrap(),
            "self-hosted runs every site"
        );
        assert!(!paid(&hosted, &site).await.unwrap());
        assert!(
            usable(&hosted, &site).await.unwrap().is_empty(),
            "free sites skip"
        );
        for plan in ["founding", "paid"] {
            sqlx::query("UPDATE accounts SET plan = ?")
                .bind(plan)
                .execute(db)
                .await
                .unwrap();
            assert!(paid(&hosted, &site).await.unwrap(), "{plan}");
        }
        assert_eq!(usable(&hosted, &site).await.unwrap(), [Assistant::ChatGpt]);
        let fresh: Vec<String> = (1..=5).map(|i| format!("Another {i}?")).collect();
        save_settings(db, &site, &fresh, "").await.unwrap();
        run_site(&hosted, &site, &|_| base.clone()).await;
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::Relaxed),
            19,
            "two questions fit the budget"
        );
        for _ in 0..MANUAL_PER_DAY {
            assert!(claim(db, &site, true).await.unwrap());
        }
        assert!(
            !claim(db, &site, true).await.unwrap(),
            "manual runs are limited"
        );
    }
}
