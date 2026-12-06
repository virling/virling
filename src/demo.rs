//! Seeds a sample site and renders its app pages to static HTML for virling.com/demo.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::Arc;

use anyhow::Context;
use time::{Duration, OffsetDateTime};

use crate::app::{self, AppState, Config};
use crate::events::{DuckStore, Event, EventStore, Payment, Read};
use crate::providers::Subscription;
use crate::{auth, channel, crypto, favicon, flags, icons, mail, sites, sync};

mod export;
mod pages;
mod seed;
pub use export::*;
use pages::*;
pub(crate) use seed::*;

const DOMAIN: &str = "tallybird.app";
const DAYS: i64 = 180;
/// Visitor timelines the demo prebuilds, taken from the first payments it reaches.
const TIMELINES: usize = 12;
/// A made-up mark for the made-up site, so the site switcher shows an icon.
const SITE_ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" rx="8" fill="#1F6F5C"/><path d="M9 9v14M13.5 9v14M18 9v14M22.5 9v14M7 20l18-8" stroke="#fff" stroke-width="2.4" stroke-linecap="round"/></svg>"##;
const BANNER: &str = r#"<div class="notice row"><span>Demo with sample data.</span><a class="b" href="https://app.virling.com/login">Start free trial</a></div>"#;

/// Where visitors come from: referrer host, utm source/medium/campaign, share of traffic, growth over the period, chance to buy.
struct Source {
    host: Option<&'static str>,
    utm: Option<(&'static str, &'static str, &'static str)>,
    weight: f64,
    growth: f64,
    convert: f64,
    paths: &'static [&'static str],
}

const BLOG: &[&str] = &[
    "/blog/how-to-invoice-a-client",
    "/blog/late-payment-email-templates",
    "/templates/freelance-invoice",
    "/blog/net-30-explained",
];
const PRODUCT: &[&str] = &["/", "/pricing", "/features/recurring-invoices", "/compare"];
const DOCS: &[&str] = &["/docs/getting-started", "/docs/stripe", "/pricing"];
/// Where a visit goes after its first page.
const NEXT: &[&str] = &[
    "/pricing",
    "/pricing",
    "/features/recurring-invoices",
    "/features/payment-reminders",
    "/docs/getting-started",
    "/docs/stripe",
    "/templates/freelance-invoice",
    "/blog/net-30-explained",
    "/compare",
    "/changelog",
    "/about",
    "/",
];
/// AI crawlers and their usual fetches a day.
const CRAWLS: &[(&str, usize)] = &[
    ("GPTBot", 42),
    ("ClaudeBot", 27),
    ("Bytespider", 16),
    ("PerplexityBot", 12),
    ("meta-externalagent", 10),
    ("OAI-SearchBot", 8),
    ("ChatGPT-User", 6),
    ("Amazonbot", 5),
    ("Claude-User", 3),
    ("Perplexity-User", 4),
    ("CCBot", 2),
];
/// Pages the crawlers read.
const CRAWLED: &[&str] = &[
    "/",
    "/pricing",
    "/blog/net-30-explained",
    "/features/recurring-invoices",
    "/docs/getting-started",
    "/compare",
    "/blog/we-stopped-chasing-invoices",
    "/changelog",
];

/// Tracked short links as (slug, name, source, channel, destination path).
const LINKS: &[(&str, &str, &str, &str, &str)] = &[
    (
        "launch-thread",
        "Launch thread on X",
        "x.com",
        "social",
        "/",
    ),
    (
        "founder-posts",
        "Founder posts on LinkedIn",
        "linkedin.com",
        "social",
        "/pricing",
    ),
    (
        "launch-day",
        "Product Hunt launch",
        "producthunt.com",
        "community",
        "/",
    ),
    (
        "weekly-digest",
        "Weekly digest footer",
        "newsletter",
        "email",
        "/changelog",
    ),
    (
        "demo-video",
        "Demo video description",
        "youtube.com",
        "social",
        "/features/recurring-invoices",
    ),
];

const SOURCES: &[Source] = &[
    Source {
        host: Some("www.google.com"),
        utm: None,
        weight: 32.0,
        growth: 1.2,
        convert: 0.011,
        paths: BLOG,
    },
    Source {
        host: Some("chatgpt.com"),
        utm: None,
        weight: 4.0,
        growth: 2.6,
        convert: 0.032,
        paths: PRODUCT,
    },
    Source {
        host: Some("www.perplexity.ai"),
        utm: None,
        weight: 1.8,
        growth: 2.4,
        convert: 0.03,
        paths: PRODUCT,
    },
    Source {
        host: Some("claude.ai"),
        utm: None,
        weight: 1.5,
        growth: 3.0,
        convert: 0.034,
        paths: DOCS,
    },
    Source {
        host: Some("t.co"),
        utm: None,
        weight: 8.0,
        growth: 1.0,
        convert: 0.011,
        paths: PRODUCT,
    },
    Source {
        host: Some("news.ycombinator.com"),
        utm: None,
        weight: 2.0,
        growth: 1.0,
        convert: 0.007,
        paths: &["/blog/we-stopped-chasing-invoices", "/"],
    },
    Source {
        host: None,
        utm: Some(("newsletter", "email", "weekly-digest")),
        weight: 4.0,
        growth: 1.3,
        convert: 0.026,
        paths: &["/blog/net-30-explained", "/changelog", "/pricing"],
    },
    Source {
        host: Some("github.com"),
        utm: None,
        weight: 2.5,
        growth: 1.0,
        convert: 0.012,
        paths: DOCS,
    },
    Source {
        host: Some("www.bing.com"),
        utm: None,
        weight: 2.0,
        growth: 1.0,
        convert: 0.01,
        paths: BLOG,
    },
    Source {
        host: Some("www.reddit.com"),
        utm: None,
        weight: 2.5,
        growth: 1.1,
        convert: 0.011,
        paths: BLOG,
    },
    Source {
        host: Some("www.producthunt.com"),
        utm: Some(("producthunt.com", "community", "launch-day")),
        weight: 1.6,
        growth: 1.0,
        convert: 0.045,
        paths: PRODUCT,
    },
    Source {
        host: Some("www.indiehackers.com"),
        utm: None,
        weight: 1.2,
        growth: 1.2,
        convert: 0.05,
        paths: &["/blog/we-stopped-chasing-invoices", "/pricing"],
    },
    Source {
        host: Some("www.linkedin.com"),
        utm: Some(("linkedin.com", "social", "founder-posts")),
        weight: 3.0,
        growth: 1.5,
        convert: 0.014,
        paths: PRODUCT,
    },
    Source {
        host: Some("duckduckgo.com"),
        utm: None,
        weight: 1.5,
        growth: 1.1,
        convert: 0.012,
        paths: BLOG,
    },
    Source {
        host: Some("t.co"),
        utm: Some(("x.com", "social", "launch-thread")),
        weight: 2.0,
        growth: 1.2,
        convert: 0.014,
        paths: PRODUCT,
    },
    Source {
        host: Some("www.youtube.com"),
        utm: Some(("youtube.com", "social", "demo-video")),
        weight: 1.6,
        growth: 1.6,
        convert: 0.018,
        paths: &["/", "/features/recurring-invoices", "/pricing"],
    },
    Source {
        host: Some("stackoverflow.com"),
        utm: None,
        weight: 1.2,
        growth: 1.0,
        convert: 0.008,
        paths: DOCS,
    },
    Source {
        host: None,
        utm: None,
        weight: 18.0,
        growth: 1.2,
        convert: 0.016,
        paths: PRODUCT,
    },
];

const COUNTRIES: &[(&str, f64)] = &[
    ("US", 36.0),
    ("GB", 9.0),
    ("DE", 8.0),
    ("IN", 7.0),
    ("CA", 5.0),
    ("FR", 4.0),
    ("NL", 3.0),
    ("AU", 3.0),
    ("BR", 3.0),
    ("ES", 2.5),
    ("SE", 2.0),
    ("PL", 2.0),
    ("JP", 1.5),
    ("SG", 1.0),
];
const DEVICES: &[(&str, f64)] = &[("Desktop", 66.0), ("Mobile", 31.0), ("Tablet", 3.0)];
const BROWSERS: &[(&str, f64)] = &[
    ("Chrome", 63.0),
    ("Safari", 24.0),
    ("Firefox", 10.0),
    ("Opera", 3.0),
];
/// Monthly plans: price in cents and name.
const PLANS: &[((i64, &str), f64)] = &[
    ((1200, "Starter"), 55.0),
    ((2900, "Pro"), 35.0),
    ((7900, "Team"), 10.0),
];
/// Currency and its USD rate.
const CURRENCIES: &[((&str, f64), f64)] = &[
    (("usd", 1.0), 80.0),
    (("eur", 1.08), 13.0),
    (("gbp", 1.27), 7.0),
];

/// xorshift64*, so the demo data is the same on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn below(&mut self, n: usize) -> usize {
        (self.f() * n as f64) as usize % n
    }

    fn pick<T: Copy>(&mut self, items: &[(T, f64)]) -> T {
        let total: f64 = items.iter().map(|i| i.1).sum();
        let mut x = self.f() * total;
        for (item, w) in items {
            if x < *w {
                return *item;
            }
            x -= w;
        }
        items[items.len() - 1].0
    }

    fn id(&mut self, prefix: &str) -> String {
        format!("{prefix}{:016x}", self.next())
    }
}

struct Visitor {
    id: String,
    country: &'static str,
    device: &'static str,
    browser: &'static str,
    os: &'static str,
    place: Option<(&'static str, &'static str)>,
    language: &'static str,
}

/// Browser language for a visitor from `country`; about one in four outside English countries browse in US English.
fn language(country: &str, id: &str) -> &'static str {
    let roll = u8::from_str_radix(&id[id.len() - 2..], 16).unwrap_or(0);
    match country {
        "US" => "en-US",
        "GB" => "en-GB",
        "IN" => "en-IN",
        "AU" => "en-AU",
        "SG" => "en-SG",
        "CA" if roll.is_multiple_of(5) => "fr-CA",
        "CA" => "en-CA",
        _ if roll < 64 => "en-US",
        "DE" => "de-DE",
        "FR" => "fr-FR",
        "NL" => "nl-NL",
        "BR" => "pt-BR",
        "ES" => "es-ES",
        "SE" => "sv-SE",
        "PL" => "pl",
        "JP" => "ja",
        _ => "en",
    }
}

/// Region and city per country, as a proxy with location headers would report them.
const PLACES: &[(&str, &[(&str, &str)])] = &[
    (
        "US",
        &[
            ("California", "San Francisco"),
            ("New York", "New York"),
            ("Texas", "Austin"),
            ("Washington", "Seattle"),
        ],
    ),
    (
        "GB",
        &[
            ("England", "London"),
            ("England", "Manchester"),
            ("Scotland", "Edinburgh"),
        ],
    ),
    (
        "DE",
        &[
            ("Berlin", "Berlin"),
            ("Bavaria", "Munich"),
            ("Hamburg", "Hamburg"),
        ],
    ),
    (
        "IN",
        &[("Karnataka", "Bengaluru"), ("Maharashtra", "Mumbai")],
    ),
    (
        "CA",
        &[("Ontario", "Toronto"), ("British Columbia", "Vancouver")],
    ),
    ("FR", &[("Ile-de-France", "Paris")]),
    ("NL", &[("North Holland", "Amsterdam")]),
    (
        "AU",
        &[("New South Wales", "Sydney"), ("Victoria", "Melbourne")],
    ),
    ("BR", &[("Sao Paulo", "Sao Paulo")]),
    ("ES", &[("Madrid", "Madrid"), ("Catalonia", "Barcelona")]),
];
const EXITS: &[&str] = &[
    "github.com/tallybird/tallybird-js",
    "docs.stripe.com/invoicing",
    "x.com/tallybird",
    "www.youtube.com/watch",
    "www.linkedin.com/company/tallybird",
];
/// Paying customers coming back to sign in or read the changelog.
const RETURNING: Source = Source {
    host: None,
    utm: None,
    weight: 0.0,
    growth: 1.0,
    convert: 0.0,
    paths: &["/login", "/changelog", "/docs/getting-started"],
};

fn visitor(rng: &mut Rng) -> Visitor {
    let device = rng.pick(DEVICES);
    let browser = rng.pick(BROWSERS);
    let os = match (device, browser) {
        ("Desktop", "Safari") => "macOS",
        ("Desktop", _) => rng.pick(&[("Windows", 55.0), ("macOS", 38.0), ("Linux", 7.0)]),
        (_, "Safari") => "iOS",
        _ => rng.pick(&[("Android", 70.0), ("iOS", 30.0)]),
    };
    let country = rng.pick(COUNTRIES);
    let place = PLACES
        .iter()
        .find(|p| p.0 == country)
        .map(|p| p.1[rng.below(p.1.len())]);
    let id = rng.id("v");
    Visitor {
        language: language(country, &id),
        id,
        country,
        device,
        browser,
        os,
        place,
    }
}

fn session(
    rng: &mut Rng,
    site: &str,
    v: &Visitor,
    src: &Source,
    ts: OffsetDateTime,
    out: &mut Vec<Event>,
) {
    let session_id = rng.id("s");
    let (utm_source, utm_medium, utm_campaign) = match src.utm {
        Some((s, m, c)) => (
            Some(s.to_string()),
            Some(m.to_string()),
            Some(c.to_string()),
        ),
        None => (None, None, None),
    };
    let channel =
        channel::classify(utm_medium.as_deref(), utm_source.as_deref(), src.host).as_str();
    let pages = rng.pick(&[
        (1, 24.0),
        (2, 22.0),
        (3, 18.0),
        (4, 14.0),
        (5, 10.0),
        (6, 7.0),
        (8, 5.0),
    ]);
    let mut path = src.paths[rng.below(src.paths.len())];
    let mut last = path;
    let mut at = ts;
    for n in 0..pages {
        if n > 0 {
            at += Duration::seconds(15 + rng.below(180) as i64);
        }
        out.push(Event {
            site_id: site.into(),
            ts: at,
            visitor_id: v.id.clone(),
            session_id: session_id.clone(),
            kind: "pageview".into(),
            name: None,
            path: path.into(),
            referrer_host: if n == 0 {
                src.host.map(Into::into)
            } else {
                None
            },
            utm_source: utm_source.clone(),
            utm_medium: utm_medium.clone(),
            utm_campaign: utm_campaign.clone(),
            utm_content: None,
            utm_term: None,
            channel: channel.into(),
            country: Some(v.country.into()),
            device: v.device.into(),
            browser: v.browser.into(),
            os: v.os.into(),
            region: v.place.map(|p| p.0.into()),
            city: v.place.map(|p| p.1.into()),
            language: Some(v.language.into()),
            direct: (channel == "Direct").then(|| {
                let n = session_id.bytes().map(usize::from).sum::<usize>() % 10;
                [
                    "Typed or bookmark",
                    "Typed or bookmark",
                    "Typed or bookmark",
                    "Typed or bookmark",
                    "Shared link",
                    "Shared link",
                    "Checkout return",
                    "Instagram app",
                    "Reddit app",
                    "Google app",
                ][n]
                    .into()
            }),
            host: Some(
                if path.starts_with("/docs") {
                    "docs.tallybird.app"
                } else {
                    DOMAIN
                }
                .into(),
            ),
        });
        last = path;
        while path == last {
            path = NEXT[rng.below(NEXT.len())];
        }
    }
    if rng.f() < 0.3 {
        let mut exit = out[out.len() - 1].clone();
        exit.ts += Duration::seconds(30);
        exit.kind = "exit".into();
        exit.name = Some(EXITS[rng.below(EXITS.len())].into());
        exit.path = last.into();
        exit.referrer_host = None;
        out.push(exit);
    }
}

/// A goal completed in the visitor's latest visit, `after` its last page; returns when.
fn goal(events: &mut Vec<Event>, visitor: &str, name: &str, after: Duration) -> OffsetDateTime {
    if events
        .last()
        .is_some_and(|e| e.visitor_id == visitor && e.kind == "exit")
    {
        events.pop();
    }
    let mut g = events
        .iter()
        .rev()
        .find(|e| e.visitor_id == visitor && e.kind == "pageview")
        .expect("the visitor has a pageview")
        .clone();
    g.ts += after;
    g.kind = "goal".into();
    g.name = Some(name.into());
    g.path = match name {
        "signup" => "/signup",
        "checkout_started" => "/checkout",
        _ => "/welcome",
    }
    .into();
    g.referrer_host = None;
    g.host = Some(DOMAIN.into());
    let ts = g.ts;
    events.push(g);
    ts
}

#[cfg(test)]
mod tests;
