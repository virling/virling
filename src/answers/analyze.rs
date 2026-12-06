//! Brand names, suggested questions and reading a reply for mentions and products.

use super::*;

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
pub(super) fn find_word(hay: &str, needle: &str) -> Option<usize> {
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
