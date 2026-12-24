//! Source logos, channel and provider glyphs, and flags, all shipped in the binary.
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::chart::esc;
use crate::flags;

const BRANDS: &[(&str, &str, &str)] = &[
    (
        "amazon",
        "Amazon",
        include_str!("../assets/icons/amazon.svg"),
    ),
    (
        "anthropic",
        "Anthropic",
        include_str!("../assets/icons/anthropic.svg"),
    ),
    ("apple", "Apple", include_str!("../assets/icons/apple.svg")),
    ("baidu", "Baidu", include_str!("../assets/icons/baidu.svg")),
    ("bing", "Bing", include_str!("../assets/icons/bing.svg")),
    (
        "bluesky",
        "Bluesky",
        include_str!("../assets/icons/bluesky.svg"),
    ),
    ("brave", "Brave", include_str!("../assets/icons/brave.svg")),
    (
        "bytedance",
        "ByteDance",
        include_str!("../assets/icons/bytedance.svg"),
    ),
    (
        "chatgpt",
        "ChatGPT",
        include_str!("../assets/icons/chatgpt.svg"),
    ),
    (
        "claude",
        "Claude",
        include_str!("../assets/icons/claude.svg"),
    ),
    (
        "commoncrawl",
        "Common Crawl",
        include_str!("../assets/icons/commoncrawl.svg"),
    ),
    (
        "copilot",
        "Copilot",
        include_str!("../assets/icons/copilot.svg"),
    ),
    ("creem", "Creem", include_str!("../assets/icons/creem.svg")),
    (
        "deepseek",
        "DeepSeek",
        include_str!("../assets/icons/deepseek.svg"),
    ),
    (
        "devdotto",
        "DEV",
        include_str!("../assets/icons/devdotto.svg"),
    ),
    (
        "discord",
        "Discord",
        include_str!("../assets/icons/discord.svg"),
    ),
    (
        "dodo",
        "Dodo Payments",
        include_str!("../assets/icons/dodo.svg"),
    ),
    (
        "duckduckgo",
        "DuckDuckGo",
        include_str!("../assets/icons/duckduckgo.svg"),
    ),
    (
        "ecosia",
        "Ecosia",
        include_str!("../assets/icons/ecosia.svg"),
    ),
    (
        "facebook",
        "Facebook",
        include_str!("../assets/icons/facebook.svg"),
    ),
    (
        "github",
        "GitHub",
        include_str!("../assets/icons/github.svg"),
    ),
    (
        "google",
        "Google",
        include_str!("../assets/icons/google.svg"),
    ),
    (
        "googlegemini",
        "Gemini",
        include_str!("../assets/icons/googlegemini.svg"),
    ),
    (
        "hashnode",
        "Hashnode",
        include_str!("../assets/icons/hashnode.svg"),
    ),
    (
        "indiehackers",
        "Indie Hackers",
        include_str!("../assets/icons/indiehackers.svg"),
    ),
    (
        "instagram",
        "Instagram",
        include_str!("../assets/icons/instagram.svg"),
    ),
    ("kagi", "Kagi", include_str!("../assets/icons/kagi.svg")),
    ("meta", "Meta", include_str!("../assets/icons/meta.svg")),
    (
        "lemonsqueezy",
        "Lemon Squeezy",
        include_str!("../assets/icons/lemonsqueezy.svg"),
    ),
    (
        "lobsters",
        "Lobsters",
        include_str!("../assets/icons/lobsters.svg"),
    ),
    (
        "linkedin",
        "LinkedIn",
        include_str!("../assets/icons/linkedin.svg"),
    ),
    (
        "mastodon",
        "Mastodon",
        include_str!("../assets/icons/mastodon.svg"),
    ),
    (
        "medium",
        "Medium",
        include_str!("../assets/icons/medium.svg"),
    ),
    (
        "openrouter",
        "OpenRouter",
        include_str!("../assets/icons/openrouter.svg"),
    ),
    (
        "paddle",
        "Paddle",
        include_str!("../assets/icons/paddle.svg"),
    ),
    (
        "perplexity",
        "Perplexity",
        include_str!("../assets/icons/perplexity.svg"),
    ),
    (
        "pinterest",
        "Pinterest",
        include_str!("../assets/icons/pinterest.svg"),
    ),
    ("polar", "Polar", include_str!("../assets/icons/polar.svg")),
    (
        "producthunt",
        "Product Hunt",
        include_str!("../assets/icons/producthunt.svg"),
    ),
    ("qwant", "Qwant", include_str!("../assets/icons/qwant.svg")),
    (
        "reddit",
        "Reddit",
        include_str!("../assets/icons/reddit.svg"),
    ),
    (
        "revenuecat",
        "RevenueCat",
        include_str!("../assets/icons/revenuecat.svg"),
    ),
    (
        "shopify",
        "Shopify",
        include_str!("../assets/icons/shopify.svg"),
    ),
    ("slack", "Slack", include_str!("../assets/icons/slack.svg")),
    (
        "stackoverflow",
        "Stack Overflow",
        include_str!("../assets/icons/stackoverflow.svg"),
    ),
    (
        "startpage",
        "Startpage",
        include_str!("../assets/icons/startpage.svg"),
    ),
    (
        "stripe",
        "Stripe",
        include_str!("../assets/icons/stripe.svg"),
    ),
    (
        "substack",
        "Substack",
        include_str!("../assets/icons/substack.svg"),
    ),
    (
        "telegram",
        "Telegram",
        include_str!("../assets/icons/telegram.svg"),
    ),
    (
        "threads",
        "Threads",
        include_str!("../assets/icons/threads.svg"),
    ),
    (
        "tiktok",
        "TikTok",
        include_str!("../assets/icons/tiktok.svg"),
    ),
    (
        "whatsapp",
        "WhatsApp",
        include_str!("../assets/icons/whatsapp.svg"),
    ),
    (
        "woocommerce",
        "WooCommerce",
        include_str!("../assets/icons/woocommerce.svg"),
    ),
    ("x", "X", include_str!("../assets/icons/x.svg")),
    ("yahoo", "Yahoo", include_str!("../assets/icons/yahoo.svg")),
    (
        "yandex",
        "Yandex",
        include_str!("../assets/icons/yandex.svg"),
    ),
    (
        "ycombinator",
        "Hacker News",
        include_str!("../assets/icons/ycombinator.svg"),
    ),
    (
        "youtube",
        "YouTube",
        include_str!("../assets/icons/youtube.svg"),
    ),
];

/// Simple Icons slug for a referrer host or a source name.
pub fn brand_slug(source: &str) -> Option<&'static str> {
    let s = source.trim().to_ascii_lowercase();
    let h = s.strip_prefix("www.").unwrap_or(&s);
    let h = h.strip_prefix("m.").unwrap_or(h);
    Some(match h {
        "google" => "google",
        _ if h.starts_with("google.") || h.contains(".google.") => "google",
        "x" | "twitter" | "x.com" | "t.co" | "twitter.com" => "x",
        "reddit" | "reddit.com" | "old.reddit.com" => "reddit",
        "hacker news" | "hackernews" | "hn" | "ycombinator" | "news.ycombinator.com" => {
            "ycombinator"
        }
        "lobsters" | "lobste.rs" => "lobsters",
        "linkedin" | "linkedin.com" | "lnkd.in" => "linkedin",
        "youtube" | "youtube.com" | "youtu.be" => "youtube",
        "github" | "github.com" => "github",
        "product hunt" | "producthunt" | "producthunt.com" => "producthunt",
        "facebook" | "fb" | "facebook.com" | "l.facebook.com" => "facebook",
        "instagram" | "ig" | "instagram.com" | "l.instagram.com" => "instagram",
        "duckduckgo" | "duckduckgo.com" => "duckduckgo",
        "claude" | "claude.ai" => "claude",
        "chatgpt" | "openai" | "chatgpt.com" | "chat.openai.com" | "openai.com" => "chatgpt",
        "copilot" | "copilot.microsoft.com" => "copilot",
        "deepseek" | "deepseek.com" | "chat.deepseek.com" => "deepseek",
        "perplexity" | "perplexity.ai" => "perplexity",
        "openrouter" | "openrouter.ai" => "openrouter",
        "gemini" | "gemini.google.com" => "googlegemini",
        "bluesky" | "bsky.app" | "go.bsky.app" => "bluesky",
        "threads" | "threads.com" | "threads.net" | "l.threads.com" => "threads",
        "mastodon" | "mastodon.social" | "mastodon.online" | "mstdn.social" => "mastodon",
        "tiktok" | "tiktok.com" => "tiktok",
        "pinterest" | "pinterest.com" | "pin.it" => "pinterest",
        "discord" | "discord.com" | "discordapp.com" | "discord.gg" => "discord",
        "slack" | "slack.com" | "app.slack.com" => "slack",
        "telegram" | "t.me" | "telegram.org" | "web.telegram.org" => "telegram",
        "whatsapp" | "whatsapp.com" | "web.whatsapp.com" | "wa.me" => "whatsapp",
        "substack" | "substack.com" => "substack",
        _ if h.ends_with(".substack.com") => "substack",
        "medium" | "medium.com" => "medium",
        "dev" | "devto" | "dev.to" => "devdotto",
        "hashnode" | "hashnode.com" | "hashnode.dev" => "hashnode",
        _ if h.ends_with(".hashnode.dev") => "hashnode",
        "stack overflow" | "stackoverflow" | "stackoverflow.com" => "stackoverflow",
        "indie hackers" | "indiehackers" | "indiehackers.com" => "indiehackers",
        "brave" | "search.brave.com" => "brave",
        "ecosia" | "ecosia.org" => "ecosia",
        "baidu" | "baidu.com" => "baidu",
        "bing" | "bing.com" => "bing",
        _ if h.ends_with(".bing.com") => "bing",
        "yahoo" => "yahoo",
        _ if h.starts_with("yahoo.") || h.contains(".yahoo.") => "yahoo",
        "yandex" => "yandex",
        _ if h.starts_with("yandex.") || h.contains(".yandex.") => "yandex",
        "kagi" | "kagi.com" => "kagi",
        "anthropic" | "anthropic.com" => "anthropic",
        "meta" | "meta.com" => "meta",
        "amazon" | "amazon.com" => "amazon",
        "apple" | "apple.com" => "apple",
        "bytedance" | "bytedance.com" => "bytedance",
        "common crawl" | "commoncrawl" | "commoncrawl.org" => "commoncrawl",
        "qwant" | "qwant.com" => "qwant",
        "startpage" | "startpage.com" => "startpage",
        _ => return None,
    })
}

pub fn brand(slug: &str, size: u32) -> String {
    let Some((_, name, svg)) = BRANDS.iter().find(|b| b.0 == slug) else {
        return String::new();
    };
    static IDS: AtomicUsize = AtomicUsize::new(0);
    let svg = if svg.contains("mask0_") {
        let n = IDS.fetch_add(1, Ordering::Relaxed);
        svg.replace("mask0_", &format!("{slug}{n}_"))
    } else {
        svg.to_string()
    };
    svg.trim_end().replacen(
        "<svg ",
        &format!(
            r#"<svg class="ico" width="{size}" height="{size}" role="img" aria-label="{name}" "#
        ),
        1,
    )
}

/// Path of a solid 18x18 interface icon; empty when the glyph is a stroked one.
fn solid_path(name: &str) -> &'static str {
    match name {
        "ai" => {
            "M8 1a1 1 0 0 1 2 0v2h2a4 4 0 0 1 4 4v5a4 4 0 0 1-4 4H6a4 4 0 0 1-4-4V7a4 4 0 0 1 4-4h2z M5 8v2a1.25 1.25 0 0 0 2.5 0V8A1.25 1.25 0 0 0 5 8 M10.5 8v2a1.25 1.25 0 0 0 2.5 0V8a1.25 1.25 0 0 0-2.5 0"
        }
        "search" => {
            "M7.5 1a6.5 6.5 0 1 0 3.6 11.9l3.4 3.4a1.45 1.45 0 0 0 2-2L13 10.9A6.5 6.5 0 0 0 7.5 1M7.5 3.8a3.7 3.7 0 1 0 0 7.4 3.7 3.7 0 1 0 0-7.4"
        }
        "direct" => "M2 3Q1 1 3 2l13 5q2 1 0 2l-5 2-2 5q-1 2-2 0Z",
        "social" => {
            "M13.5 1a3 3 0 1 1-1.9 5.3L7 8.8v.4l4.6 2.5a3 3 0 1 1-1.1 2L6 11.3a3.4 3.4 0 1 1 0-4.6l4.5-2.4A3 3 0 0 1 13.5 1"
        }
        "email" => {
            "M3 3h12q2 0 2 2v8q0 2-2 2H3q-2 0-2-2V5q0-2 2-2 M4 5q-2-1-1 1l5 4q1 .8 2 0l5-4q1-2-1-1L9 8.3Z"
        }
        "community" => {
            "M7 2a3 3 0 1 1 0 6 3 3 0 1 1 0-6 M1 14q0-5 6-5t6 5q0 1-1 1H2q-1 0-1-1 M11 4a2.6 2.6 0 1 1 .2 4Q12.5 6 11 4 M13 9.5q4 .3 4 4 0 1-1 1h-1.6q.2-3-1.4-5"
        }
        "link" => {
            "M7 4.5l2-2A4.6 4.6 0 0 1 15.5 9l-2 2q-2 1-2-1l2.2-2.7a2 2 0 0 0-3-3L8 6.5q-2 0-1-2 M11 13.5l-2 2A4.6 4.6 0 0 1 2.5 9l2-2q2-1 2 1l-2.2 2.7a2 2 0 0 0 3 3l2.7-2.2q2 0 1 2 M6 10.5l4.5-4.5q2-.5 1.5 1.5L7.5 12q-2 .5-1.5-1.5"
        }
        "desktop" => {
            "M3 2h12q2 0 2 2v7q0 2-2 2h-4v1l2 1q.5 1-1 1H6q-1.5 0-1-1l2-1v-1H3q-2 0-2-2V4q0-2 2-2 M3 4v6h12V4Z"
        }
        "mobile" => {
            "M6 1h6q2 0 2 2v12q0 2-2 2H6q-2 0-2-2V3q0-2 2-2 M7 14q0 1 1 1h2q1 0 1-1t-1-1H8q-1 0-1 1"
        }
        "tablet" => {
            "M4 1h10q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V3q0-2 2-2 M4 3v10h10V3Z M8 15a1 1 0 1 0 2 0 1 1 0 1 0-2 0"
        }
        "paid" => {
            "M2 3.5q0-1.5 1.5-1.5h5q1 0 1.7.7l5.6 5.6q1.2 1.2 0 2.4l-5 5q-1.2 1.2-2.4 0L2.8 10.1Q2 9.3 2 8.3Z M5.7 4.2a1.5 1.5 0 1 0 0 3 1.5 1.5 0 1 0 0-3"
        }
        "card" => "M3 3h12q2 0 2 2v1H1V5q0-2 2-2 M1 8h16v5q0 2-2 2H3q-2 0-2-2Z M4 11v1.5h4V11Z",
        "pin" => {
            "M9 1a6 6 0 0 1 6 6q0 4.5-5 9.4-1 1-2 0Q3 11.5 3 7a6 6 0 0 1 6-6 M9 4.7a2.3 2.3 0 1 0 0 4.6 2.3 2.3 0 1 0 0-4.6"
        }
        _ => "",
    }
}

fn glyph_path(name: &str) -> &'static str {
    match name {
        "unattributed" => {
            r#"<circle cx="12" cy="12" r="9" stroke-dasharray="3 3"/><path d="M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .8-1 1.5v.2M12 17h.01"/>"#
        }
        "page" => {
            r#"<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5"/>"#
        }
        "language" => {
            r#"<path d="M4 5h9M8.5 3v2M6 5c0 4 3 7 6 8M11 5c0 3-2.5 7-6 9"/><path d="M13 21l4-9 4 9M14.5 18h5"/>"#
        }
        "calendar" => {
            r#"<rect x="4" y="5" width="16" height="15" rx="2.5"/><path d="M4 10h16M8.5 3v4M15.5 3v4"/>"#
        }
        "globe" => {
            r#"<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c2.4 2.4 3.4 5.2 3.4 8.5s-1 6.1-3.4 8.5c-2.4-2.4-3.4-5.2-3.4-8.5s1-6.1 3.4-8.5z"/>"#
        }
        _ => "",
    }
}

/// An interface icon, solid or stroked: direct, email, unattributed, search, link, social, community, paid, ai, card, desktop, mobile, tablet, page, pin, language or globe.
pub fn glyph(name: &str, size: u32, color: &str) -> String {
    let solid = solid_path(name);
    if !solid.is_empty() {
        return format!(
            r#"<svg class="ico" width="{size}" height="{size}" viewBox="0 0 18 18" fill="currentColor" style="color:{color}" aria-hidden="true"><path fill-rule="evenodd" d="{solid}"/></svg>"#
        );
    }
    format!(
        r#"<svg class="ico" width="{size}" height="{size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" style="color:{color}" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{}</svg>"#,
        glyph_path(name)
    )
}

pub fn channel_glyph(channel: &str) -> Option<&'static str> {
    Some(match channel {
        "Direct" => "direct",
        "Email" => "email",
        "Organic search" => "search",
        "Referral" => "link",
        "Social" => "social",
        "Communities" => "community",
        "Paid" => "paid",
        "AI" => "ai",
        "Unattributed" => "unattributed",
        _ => return None,
    })
}

/// The full-color brand logo or cached favicon for a source; None when there is neither.
pub fn logo(name: &str, size: u32) -> Option<String> {
    if let Some(slug) = brand_slug(name) {
        return Some(brand(slug, size));
    }
    let host = crate::favicon::source_host(name)?;
    let v = crate::favicon::source_icon(&host)?;
    Some(format!(
        r#"<img class="ico" src="/source-icons/{}?v={v}" width="{size}" height="{size}" alt="">"#,
        esc(&host)
    ))
}

/// Logo for a source name, referrer host or channel, else the host's cached favicon, else a letter tile.
pub fn source(name: &str, size: u32) -> String {
    if let Some(l) = logo(name, size) {
        return l;
    }
    match name {
        "Unattributed" => return glyph("unattributed", size, "var(--ink-4)"),
        _ if name.eq_ignore_ascii_case("newsletter") => {
            return glyph("email", size, "var(--ink-2)");
        }
        _ => {}
    }
    if let Some(g) = channel_glyph(name) {
        return glyph(g, size, "var(--ink-2)");
    }
    let letter = name
        .trim_start_matches("www.")
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    format!(
        r#"<span class="letter" style="width:{size}px;height:{size}px;font-size:{}px" aria-hidden="true">{}</span>"#,
        size.saturating_sub(6).max(9),
        esc(&letter)
    )
}

/// Path of an image file for `source`'s logo, for email where SVG can't be inlined; empty when there is none.
pub fn source_src(name: &str) -> String {
    if let Some(slug) = brand_slug(name) {
        return format!("/assets/icons/{slug}.svg");
    }
    let g = match name {
        "Unattributed" => Some("unattributed"),
        "Newsletter" => Some("email"),
        _ => channel_glyph(name),
    };
    if let Some(g) = g {
        return format!("/assets/icons/glyph-{g}.svg");
    }
    match crate::favicon::source_host(name) {
        Some(host) => crate::favicon::source_icon(&host)
            .map(|v| format!("/source-icons/{host}?v={v}"))
            .unwrap_or_default(),
        None => String::new(),
    }
}

/// The file behind /assets/icons/{name}.svg: a browser or OS logo, a source logo, or "glyph-{name}".
pub fn file(name: &str) -> Option<String> {
    if let Some((_, svg)) = UA_ICONS.iter().find(|(s, _)| *s == name) {
        return Some(svg.to_string());
    }
    if let Some((_, _, svg)) = BRANDS.iter().find(|b| b.0 == name) {
        return Some(svg.to_string());
    }
    let name = name.strip_prefix("glyph-")?;
    let solid = solid_path(name);
    if !solid.is_empty() {
        return Some(format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 18 18" fill="#4B515C"><path fill-rule="evenodd" d="{solid}"/></svg>"##
        ));
    }
    let path = glyph_path(name);
    (!path.is_empty()).then(|| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#4B515C" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">{path}</svg>"##
        )
    })
}

/// Browser and OS logos, served as files since a list repeats them on every row.
pub const UA_ICONS: [(&str, &str); 8] = [
    (
        "googlechrome",
        include_str!("../assets/icons/googlechrome.svg"),
    ),
    ("safari", include_str!("../assets/icons/safari.svg")),
    (
        "firefoxbrowser",
        include_str!("../assets/icons/firefoxbrowser.svg"),
    ),
    ("opera", include_str!("../assets/icons/opera.svg")),
    (
        "samsunginternet",
        include_str!("../assets/icons/samsunginternet.svg"),
    ),
    ("apple", include_str!("../assets/icons/apple.svg")),
    ("android", include_str!("../assets/icons/android.svg")),
    ("linux", include_str!("../assets/icons/linux.svg")),
];

/// Logo for a browser or operating system name; a plain glyph for the rest.
pub fn ua(name: &str) -> String {
    let slug = match name {
        "Chrome" | "ChromeOS" => "googlechrome",
        "Safari" => "safari",
        "Firefox" => "firefoxbrowser",
        "Opera" => "opera",
        "macOS" | "iOS" => "apple",
        "Android" => "android",
        "Linux" => "linux",
        "Samsung Internet" => "samsunginternet",
        "Windows" => return glyph("desktop", 12, "var(--ink-2)"),
        _ => return glyph("globe", 12, "var(--ink-2)"),
    };
    format!(r#"<img class="ico" src="/assets/icons/{slug}.svg" width="12" height="12" alt="">"#)
}

/// Glyph for Desktop, Mobile or Tablet; nothing when unknown.
pub fn device(name: &str) -> String {
    match name {
        "Desktop" | "Mobile" | "Tablet" => glyph(&name.to_ascii_lowercase(), 12, "var(--ink-2)"),
        _ => String::new(),
    }
}

pub fn provider(provider: &str, size: u32) -> String {
    match provider {
        "stripe" | "lemonsqueezy" | "dodo" | "polar" | "creem" | "revenuecat" | "paddle"
        | "woocommerce" | "shopify" => brand(provider, size),
        _ => glyph("card", size, "var(--ink)"),
    }
}

/// A flag image for an uppercase ISO code, or nothing when the code is unknown.
pub fn flag(code: &str) -> String {
    match flags::lookup(code) {
        Some((name, _)) => format!(
            r#"<img class="flag" src="/assets/flags/{}.svg" width="16" height="12" alt="{} flag">"#,
            code.to_ascii_lowercase(),
            esc(name)
        ),
        None => String::new(),
    }
}

/// English name for an uppercase ISO code, else the code itself.
pub fn country(code: &str) -> String {
    flags::lookup(code).map_or_else(|| code.to_string(), |(name, _)| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_known_source_has_a_bundled_logo() {
        for s in crate::channel::known_sources() {
            let icon = source(&s, 16);
            assert!(icon.contains(r#"role="img""#), "{s}: {icon}");
        }
    }

    #[test]
    fn hosts_and_names_map_to_logos() {
        for (input, slug) in [
            ("news.ycombinator.com", "ycombinator"),
            ("Hacker News", "ycombinator"),
            ("t.co", "x"),
            ("X", "x"),
            ("www.google.de", "google"),
            ("Google", "google"),
            ("m.facebook.com", "facebook"),
            ("lnkd.in", "linkedin"),
            ("Product Hunt", "producthunt"),
            ("claude.ai", "claude"),
            ("Gemini", "googlegemini"),
            ("go.bsky.app", "bluesky"),
            ("someone.substack.com", "substack"),
            ("dev.to", "devdotto"),
            ("stackoverflow.com", "stackoverflow"),
            ("search.brave.com", "brave"),
        ] {
            assert_eq!(brand_slug(input), Some(slug), "{input}");
        }
        assert_eq!(brand_slug("someblog.dev"), None);
        for (slug, ..) in BRANDS {
            assert!(brand(slug, 16).starts_with(r#"<svg class="ico" width="16""#));
        }
    }

    #[test]
    fn provider_logos_get_unique_mask_ids() {
        let (a, b) = (provider("dodo", 14), provider("dodo", 14));
        assert!(a.contains(r#"aria-label="Dodo Payments""#));
        assert!(provider("polar", 14).contains(r#"aria-label="Polar""#));
        assert!(provider("creem", 14).contains(r#"aria-label="Creem""#));
        assert!(provider("revenuecat", 14).contains(r#"aria-label="RevenueCat""#));
        assert!(provider("paddle", 14).contains(r#"aria-label="Paddle""#));
        assert!(provider("woocommerce", 14).contains(r#"aria-label="WooCommerce""#));
        assert!(provider("shopify", 14).contains(r#"aria-label="Shopify""#));
        let id = |s: &str| {
            s.split("mask id=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
                .to_string()
        };
        assert_ne!(id(&a), id(&b));
        assert!(a.contains(&format!("url(#{})", id(&a))));
    }

    #[test]
    fn sources_fall_back_to_glyphs_and_letters() {
        assert!(source("Hacker News", 14).contains(r#"aria-label="Hacker News""#));
        assert!(source("Direct", 14).contains("M2 3Q1 1 3 2l13 5"));
        assert!(source("Unattributed", 14).contains("var(--ink-4)"));
        assert!(source("<b>log", 14).contains(">&lt;</span>"));
        assert!(source("someblog.dev", 14).contains(">S</span>"));
        assert!(provider("stripe", 14).contains("Stripe"));
        assert!(provider("other", 14).contains("M1 8h16v5"));
    }

    #[test]
    fn flags_cover_iso_codes() {
        assert!(flags::FLAGS.windows(2).all(|w| w[0].0 < w[1].0), "sorted");
        assert_eq!(country("US"), "United States");
        assert_eq!(country("DE"), "Germany");
        assert_eq!(country("ZZ"), "ZZ");
        assert!(flag("IN").contains(r#"src="/assets/flags/in.svg""#));
        assert_eq!(flag("ZZ"), "");
        assert!(flags::lookup("GB").unwrap().1.starts_with("<svg"));
    }
}
