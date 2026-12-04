use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{LazyLock, Mutex};

use axum::body::Bytes;
use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use time::{Date, Duration, OffsetDateTime};
use url::Url;

use crate::app::AppState;
use crate::events::{Event, JsError, Read};
use crate::ua::{browser, device, direct_kind, in_app_source, is_bot, is_spam_referrer, os};
use crate::{channel, crawlers};

const SESSION_IDLE: Duration = Duration::minutes(30);
const MAX_BATCH: usize = 50;
/// Event writes in flight at once, across all sites.
pub const WRITES: usize = 64;
/// Most browser errors stored from one request.
const MAX_ERRORS: usize = 5;

#[derive(Debug, Deserialize)]
pub struct Incoming {
    /// "pageview" or "goal"
    n: String,
    /// full page URL
    u: String,
    /// document.referrer
    r: Option<String>,
    /// site domain from data-site
    s: String,
    /// visitor ID from the first-party cookie; absent in cookieless mode
    v: Option<String>,
    /// screen width in CSS px
    w: Option<u32>,
    /// window.devicePixelRatio
    d: Option<f64>,
    /// goal name, exit link or error message
    g: Option<String>,
    /// navigator.language
    l: Option<String>,
    /// Navigation type of a page load (navigate, reload or back_forward); absent on route changes.
    k: Option<String>,
    /// Set by the script when the browser is automated or has no languages.
    b: Option<bool>,
    /// Browser time zone, such as Europe/Berlin.
    z: Option<String>,
    /// Seconds a page was visible, on a read.
    e: Option<u32>,
    /// Furthest scroll in percent, on a read; source line, on an error.
    x: Option<u32>,
    /// Web vitals of the page load on its first read: LCP ms, slowest interaction ms, layout shift x1000.
    p: Option<Vec<Option<f64>>>,
    /// Email on an identify; only its salted hash is kept.
    m: Option<String>,
    /// Script file of an error, without its query.
    f: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Batch {
    One(Box<Incoming>),
    Many(Vec<Incoming>),
}

/// Away at least this long before a page load counts as coming back.
const BACK_AFTER: Duration = Duration::seconds(10);

/// A visitor's current visit: its ID, last event, when the visitor last left, its UTM tags and last page.
struct Live {
    id: String,
    last: OffsetDateTime,
    left: Option<OffsetDateTime>,
    utm: Option<String>,
    page: String,
}

/// How an event arrives, for deciding whether it starts a new visit.
#[derive(Default)]
pub struct Arrival {
    /// A page load with a referrer outside the site, or none; route changes and same-site links are not.
    pub outside: bool,
    pub reload: bool,
    /// From a checkout, sign-in or same-visit domain: never a new visit while the visit is live.
    pub keep: bool,
    /// UTM tags of the landing URL.
    pub utm: Option<String>,
    /// Path of a pageview.
    pub page: Option<String>,
    /// Back or forward navigation: a return only to the visit's last page, else a move within the site.
    pub back_forward: bool,
    /// Away at least this long counts as a new visit.
    pub threshold: Duration,
}

#[derive(Default)]
pub struct Sessions {
    map: Mutex<HashMap<(String, String), Live>>,
}

impl Sessions {
    /// The live visit an exit or leave belongs to; a leave marks the visitor as gone.
    fn active(
        &self,
        site_id: &str,
        visitor_id: &str,
        now: OffsetDateTime,
        leave: bool,
    ) -> Option<String> {
        let mut map = self.map.lock().unwrap();
        let s = map.get_mut(&(site_id.to_string(), visitor_id.to_string()))?;
        (now - s.last < SESSION_IDLE).then(|| {
            s.last = now;
            if leave {
                s.left = Some(now);
            }
            s.id.clone()
        })
    }

    /// The visit of an event, and whether the visitor came back to it after leaving.
    fn session_for(
        &self,
        site_id: &str,
        visitor_id: &str,
        now: OffsetDateTime,
        a: &Arrival,
    ) -> (String, bool) {
        let mut map = self.map.lock().unwrap();
        if map.len() > 200_000 {
            map.retain(|_, s| now - s.last < SESSION_IDLE);
        }
        let key = (site_id.to_string(), visitor_id.to_string());
        if let Some(s) = map.get_mut(&key)
            && now - s.last < SESSION_IDLE
            && (a.utm.is_none() || a.utm == s.utm)
        {
            let away = s.left.map(|t| now - t).filter(|_| {
                a.outside && !a.reload && (!a.back_forward || a.page.as_ref() == Some(&s.page))
            });
            if a.keep || !away.is_some_and(|d| d >= a.threshold) {
                s.last = now;
                s.left = None;
                if let Some(p) = &a.page {
                    s.page.clone_from(p);
                }
                return (s.id.clone(), away.is_some_and(|d| d >= BACK_AFTER));
            }
        }
        let id = uuid::Uuid::new_v4().to_string();
        map.insert(
            key,
            Live {
                id: id.clone(),
                last: now,
                left: None,
                utm: a.utm.clone(),
                page: a.page.clone().unwrap_or_default(),
            },
        );
        (id, false)
    }
}

/// Payment provider checkout pages.
pub fn checkout(host: &str, path: &str) -> bool {
    matches!(
        host,
        "checkout.stripe.com"
            | "buy.stripe.com"
            | "checkout.dodopayments.com"
            | "test.checkout.dodopayments.com"
            | "buy.polar.sh"
            | "sandbox.polar.sh"
            | "checkout.paddle.com"
            | "buy.paddle.com"
            | "sandbox-checkout.paddle.com"
            | "pay.rev.cat"
    ) || host.ends_with(".lemonsqueezy.com")
        || (host == "polar.sh" && path.starts_with("/checkout"))
        || (matches!(host, "creem.io" | "www.creem.io")
            && ["/checkout", "/payment", "/test/checkout", "/test/payment"]
                .iter()
                .any(|p| path.starts_with(p)))
}

/// Checkout and sign-in pages a visitor returns from in the middle of a visit.
fn checkout_or_login(host: &str, path: &str) -> bool {
    checkout(host, path)
        || matches!(host, "accounts.google.com" | "appleid.apple.com")
        || (host == "github.com" && (path.starts_with("/login") || path.starts_with("/session")))
}

/// Daily-rotating salt for cookieless visitor IDs; yesterday's salt is dropped, never stored.
pub struct DailySalt {
    inner: Mutex<(Date, RandomState)>,
}

impl Default for DailySalt {
    fn default() -> Self {
        Self {
            inner: Mutex::new((OffsetDateTime::now_utc().date(), RandomState::new())),
        }
    }
}

impl DailySalt {
    fn visitor_id(&self, site_id: &str, ip: IpAddr, user_agent: &str) -> String {
        let mut inner = self.inner.lock().unwrap();
        let today = OffsetDateTime::now_utc().date();
        if inner.0 != today {
            *inner = (today, RandomState::new());
        }
        let mut h = inner.1.build_hasher();
        h.write(site_id.as_bytes());
        h.write(ip.to_string().as_bytes());
        h.write(user_agent.as_bytes());
        format!("c-{:016x}", h.finish())
    }
}

/// Fixed windows per key, one second long unless a caller asks for longer.
#[derive(Default)]
pub struct RateLimiter {
    windows: Mutex<HashMap<String, (i64, u32)>>,
}

impl RateLimiter {
    pub(crate) fn allow(&self, key: &str, limit: u32) -> bool {
        self.allow_per(key, limit, 1)
    }

    /// At most `limit` calls for `key` in each `seconds`-long window.
    pub(crate) fn allow_per(&self, key: &str, limit: u32, seconds: i64) -> bool {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let window_end = (now / seconds + 1) * seconds;
        let mut w = self.windows.lock().unwrap();
        // Keys include client IPs, so ended windows are dropped before the map grows without bound.
        if w.len() >= 100_000 {
            w.retain(|_, (end, _)| *end > now);
        }
        let entry = w.entry(key.to_string()).or_insert((window_end, 0));
        if entry.0 != window_end {
            *entry = (window_end, 0);
        }
        entry.1 += 1;
        entry.1 <= limit
    }
}

/// Destination of an outbound click as origin and path, without query or fragment; None for same-site, same-visit or non-web links.
fn exit_link(raw: &str, domain: &str, same_visit: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    let host = url.host_str()?;
    if !matches!(url.scheme(), "http" | "https")
        || std::iter::once(domain)
            .chain(same_visit.split_whitespace())
            .any(|d| host_belongs(host, d))
    {
        return None;
    }
    Some(clip(
        format!("{}{}", host.to_ascii_lowercase(), url.path()),
        300,
    ))
}

/// Region and city appear only when the proxy sends them (Cloudflare visitor location headers, Vercel).
fn place(headers: &HeaderMap, names: &[&str]) -> Option<String> {
    names.iter().find_map(|h| {
        let raw = headers.get(*h)?.to_str().ok()?;
        // Vercel percent-encodes these; a bare value parses as one form key.
        let (v, _) = url::form_urlencoded::parse(raw.trim().as_bytes()).next()?;
        let v = clip(v.trim().to_string(), 80);
        (!v.is_empty()).then_some(v)
    })
}

/// Latitude and longitude from Cloudflare's visitor location headers, rounded to about a kilometre.
fn coords(headers: &HeaderMap) -> Option<(f32, f32)> {
    let num = |h: &str, max: f32| {
        let v: f32 = headers.get(h)?.to_str().ok()?.trim().parse().ok()?;
        (v.abs() <= max).then(|| (v * 100.0).round() / 100.0)
    };
    Some((num("cf-iplatitude", 90.0)?, num("cf-iplongitude", 180.0)?))
}

fn country(headers: &HeaderMap, skip: usize) -> Option<String> {
    ["cf-ipcountry", "x-vercel-ip-country", "x-country-code"][skip..]
        .iter()
        .find_map(|h| {
            let v = headers.get(*h)?.to_str().ok()?.trim().to_ascii_uppercase();
            (v.len() == 2 && v != "XX" && v != "T1").then_some(v)
        })
}

/// Country of a browser time zone, for requests without a country header.
fn zone_country(zone: &str) -> Option<String> {
    static ZONES: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| {
        include_str!("tz_countries.txt")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_once(' '))
            .collect()
    });
    ZONES.get(zone).map(|c| c.to_string())
}

/// "en" or "en-US" from a language tag such as "en-us" or "zh-Hans-CN"; `base` drops the region.
fn language(tag: &str, base: bool) -> Option<String> {
    let mut parts = tag.trim().split(['-', '_']);
    let lang = parts.next()?.to_ascii_lowercase();
    if !(2..=3).contains(&lang.len()) || !lang.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    let region = parts
        .find(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_alphabetic()))
        .filter(|_| !base);
    Some(match region {
        Some(r) => format!("{lang}-{}", r.to_ascii_uppercase()),
        None => lang,
    })
}

/// Cloudflare's published ranges (cloudflare.com/ips) as address and prefix length.
const CLOUDFLARE: [(IpAddr, u32); 22] = {
    const fn v4(a: u8, b: u8, c: u8, d: u8, bits: u32) -> (IpAddr, u32) {
        (IpAddr::V4(Ipv4Addr::new(a, b, c, d)), bits)
    }
    const fn v6(a: u16, b: u16, bits: u32) -> (IpAddr, u32) {
        (IpAddr::V6(Ipv6Addr::new(a, b, 0, 0, 0, 0, 0, 0)), bits)
    }
    [
        v4(173, 245, 48, 0, 20),
        v4(103, 21, 244, 0, 22),
        v4(103, 22, 200, 0, 22),
        v4(103, 31, 4, 0, 22),
        v4(141, 101, 64, 0, 18),
        v4(108, 162, 192, 0, 18),
        v4(190, 93, 240, 0, 20),
        v4(188, 114, 96, 0, 20),
        v4(197, 234, 240, 0, 22),
        v4(198, 41, 128, 0, 17),
        v4(162, 158, 0, 0, 15),
        v4(104, 16, 0, 0, 13),
        v4(104, 24, 0, 0, 14),
        v4(172, 64, 0, 0, 13),
        v4(131, 0, 72, 0, 22),
        v6(0x2400, 0xcb00, 32),
        v6(0x2606, 0x4700, 32),
        v6(0x2803, 0xf800, 32),
        v6(0x2405, 0xb500, 32),
        v6(0x2405, 0x8100, 32),
        v6(0x2a06, 0x98c0, 29),
        v6(0x2c0f, 0xf248, 32),
    ]
};

/// Whether cf-* headers are Cloudflare's: the peer is Cloudflare, or with trust_proxy a proxy on this host or network, such as cloudflared.
pub(crate) fn via_cloudflare(peer: IpAddr, trust_proxy: bool) -> bool {
    let peer = peer.to_canonical();
    let local = match peer {
        IpAddr::V4(a) => a.is_loopback() || a.is_private(),
        IpAddr::V6(a) => a.is_loopback() || a.is_unique_local(),
    };
    (trust_proxy && local)
        || CLOUDFLARE.iter().any(|&(net, bits)| match (peer, net) {
            (IpAddr::V4(a), IpAddr::V4(n)) => {
                u32::from(a) >> (32 - bits) == u32::from(n) >> (32 - bits)
            }
            (IpAddr::V6(a), IpAddr::V6(n)) => {
                u128::from(a) >> (128 - bits) == u128::from(n) >> (128 - bits)
            }
            _ => false,
        })
}

pub(crate) fn client_ip(
    headers: &HeaderMap,
    peer: SocketAddr,
    trust_proxy: bool,
    cf: bool,
) -> IpAddr {
    let header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok())
    };
    if cf && let Some(ip) = header("cf-connecting-ip") {
        return ip;
    }
    if trust_proxy && let Some(ip) = header("x-forwarded-for") {
        return ip;
    }
    peer.ip()
}

/// Whether an address or range is valid as an ignore-list entry.
pub(crate) fn valid_ignore(entry: &str) -> bool {
    match entry.split_once('/') {
        Some((net, len)) => net
            .parse::<IpAddr>()
            .ok()
            .zip(len.parse::<u32>().ok())
            .is_some_and(|(net, len)| len <= if net.is_ipv4() { 32 } else { 128 }),
        None => entry.parse::<IpAddr>().is_ok(),
    }
}

/// Whether the address is on a site's ignore list of addresses and CIDR ranges.
fn ip_ignored(list: &str, ip: IpAddr) -> bool {
    let wide = |ip: IpAddr| match ip {
        IpAddr::V4(v) => (u128::from(u32::from(v)), 32),
        IpAddr::V6(v) => (u128::from(v), 128),
    };
    let (addr, width) = wide(ip);
    list.split_whitespace().any(|entry| {
        let (net, len) = entry.split_once('/').unwrap_or((entry, "128"));
        let Ok(net) = net.parse::<IpAddr>() else {
            return false;
        };
        let (net, net_width) = wide(net);
        let Ok(len) = len.parse::<u32>() else {
            return false;
        };
        let shift = net_width - len.min(net_width);
        net_width == width
            && net.checked_shr(shift).unwrap_or(0) == addr.checked_shr(shift).unwrap_or(0)
    })
}

/// Chromium claiming macOS on a screen under 1024 device pixels: no Mac has one, headless browsers posing as Macs do.
fn impossible_mac(user_agent: &str, width: Option<u32>, ratio: Option<f64>) -> bool {
    user_agent.contains("Macintosh")
        && user_agent.contains("Chrome/")
        && width.is_some_and(|w| f64::from(w) * ratio.unwrap_or(1.0) < 1024.0)
}

pub(crate) fn host_belongs(host: &str, domain: &str) -> bool {
    let host = host.strip_prefix("www.").unwrap_or(host);
    host == domain || host.ends_with(&format!(".{domain}"))
}

pub(crate) fn valid_visitor_id(v: &str) -> bool {
    (8..=64).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Error text without URL queries or emails, so tokens and personal data are not kept.
fn scrub(text: &str, max: usize) -> String {
    let words: Vec<&str> = text
        .split_whitespace()
        .map(|w| match w.find("://") {
            Some(_) => w.split(['?', '#']).next().unwrap_or(""),
            None if w.contains('@') => "[email]",
            None => w,
        })
        .collect();
    clip(words.join(" "), max)
}

fn clip(s: String, max: usize) -> String {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

pub async fn collect(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let parse = || -> Option<Vec<Incoming>> {
        Some(match serde_json::from_slice::<Batch>(&body).ok()? {
            Batch::One(e) => vec![*e],
            Batch::Many(v) => v.into_iter().take(MAX_BATCH).collect(),
        })
    };
    if is_bot(user_agent) {
        // AI crawlers that run the script count as crawler hits, never as visitors.
        if let Some(bot) = crawlers::detect(user_agent) {
            for e in parse()
                .unwrap_or_default()
                .iter()
                .filter(|e| e.n == "pageview")
            {
                crawlers::record(&state, bot, &e.s, &e.u).await;
            }
        }
        return accepted();
    }
    let Some(incoming) = parse() else {
        return (StatusCode::BAD_REQUEST, "invalid event").into_response();
    };
    let cf = via_cloudflare(peer.ip(), state.config.trust_proxy);
    let ip = client_ip(&headers, peer, state.config.trust_proxy, cf);
    // Each list starts with its cf-* header, skipped unless the request came through Cloudflare.
    let skip = usize::from(!cf);
    let country = country(&headers, skip);
    let region = place(
        &headers,
        &["cf-region", "x-vercel-ip-country-region"][skip..],
    );
    let city = place(&headers, &["cf-ipcity", "x-vercel-ip-city"][skip..]);
    let pin = if cf { coords(&headers) } else { None };
    let browser = browser(user_agent);
    let os = os(user_agent);
    let accept_language = headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split([',', ';']).next())
        .unwrap_or("")
        .to_string();
    let now = OffsetDateTime::now_utc();

    let mut events = Vec::with_capacity(incoming.len());
    let mut bots = Vec::new();
    let mut reads = Vec::new();
    let mut errors = Vec::new();
    for e in incoming {
        let Some(site) = state
            .sites
            .by_domain(&state.db, &e.s.to_ascii_lowercase())
            .await
        else {
            continue;
        };
        if ip_ignored(&site.ignore_ips, ip) {
            continue;
        }
        if !state
            .limiter
            .allow(&site.id, state.config.events_per_second)
        {
            continue;
        }
        let Ok(page) = Url::parse(&e.u) else { continue };
        let Some(page_host) = page.host_str() else {
            continue;
        };
        if !host_belongs(page_host, &site.domain) {
            continue;
        }
        let kind = match e.n.as_str() {
            "pageview" => "pageview",
            "goal" => "goal",
            "exit" => "exit",
            "leave" => "leave",
            "ping" => "ping",
            "read" => "read",
            "identify" => "identify",
            "error" => "error",
            _ => continue,
        };
        let name = match kind {
            "goal" => match e
                .g
                .map(|g| clip(g.trim().to_string(), 64))
                .filter(|g| !g.is_empty())
            {
                Some(g) => Some(g),
                None => continue,
            },
            "exit" => match e
                .g
                .as_deref()
                .and_then(|g| exit_link(g, &site.domain, &site.same_visit))
            {
                Some(link) => Some(link),
                None => continue,
            },
            "error" => match e.g.as_deref().map(|g| scrub(g, 300)) {
                Some(m) if !m.is_empty() => Some(m),
                _ => continue,
            },
            _ => None,
        };

        let query: HashMap<String, String> = page.query_pairs().into_owned().collect();
        let utm = |k: &str| {
            query
                .get(k)
                .map(|v| clip(v.trim().to_string(), 200))
                .filter(|v| !v.is_empty())
        };
        let (utm_source, utm_medium) =
            (utm("utm_source").or_else(|| utm("ref")), utm("utm_medium"));
        let referrer = e.r.as_deref().and_then(|r| Url::parse(r).ok());
        let from = referrer
            .as_ref()
            .and_then(|r| Some((r.host_str()?.to_ascii_lowercase(), r.path())));
        let same_site = from
            .as_ref()
            .is_some_and(|(h, _)| host_belongs(h, &site.domain));
        // Returns from checkout, sign-in and same-visit domains continue the visit and are never its source.
        let keep = from.as_ref().is_some_and(|(h, path)| {
            checkout_or_login(h, path)
                || site
                    .same_visit
                    .split_whitespace()
                    .any(|d| host_belongs(h, d))
        });
        let bare = from.is_none() && utm_source.is_none();
        let referrer_host = from
            .map(|(h, _)| h)
            .filter(|_| !same_site && !keep)
            .or_else(|| utm_source.as_deref().and_then(channel::source_host))
            .or_else(|| {
                in_app_source(user_agent)
                    .filter(|_| bare)
                    .map(str::to_string)
            });
        if referrer_host.as_deref().is_some_and(is_spam_referrer) {
            continue;
        }
        let channel = channel::classify(
            utm_medium.as_deref(),
            utm_source.as_deref(),
            referrer_host.as_deref(),
        );

        let visitor_id = match e
            .v
            .filter(|v| (!site.cookieless || site.consent) && valid_visitor_id(v))
        {
            Some(v) => v,
            None => state.salt.visitor_id(&site.id, ip, user_agent),
        };
        let path = clip(page.path().to_string(), 500);
        let bot = if e.b == Some(true) {
            Some("automated")
        } else if e.w == Some(0) {
            Some("no screen")
        } else if impossible_mac(user_agent, e.w, e.d) {
            Some("impossible screen")
        } else {
            None
        };
        if kind == "identify" {
            if let (None, Some(email)) = (bot, e.m.as_deref())
                && let Err(err) =
                    crate::identify::save(&state.db, &site.id, &visitor_id, email).await
            {
                tracing::error!(%err, "saving an identify failed");
            }
            continue;
        }
        if kind == "error" {
            if bot.is_none() && errors.len() < MAX_ERRORS {
                errors.push(JsError {
                    site_id: site.id.clone(),
                    ts: now,
                    visitor_id,
                    path,
                    message: name.unwrap_or_default(),
                    source: e.f.as_deref().map(|f| scrub(f, 300)).unwrap_or_default(),
                    line: e.x.unwrap_or(0),
                });
            }
            continue;
        }
        if kind == "read" {
            if let (None, Some(secs), Some(scroll)) = (bot, e.e, e.x) {
                reads.push(Read {
                    site_id: site.id.clone(),
                    ts: now,
                    visitor_id,
                    path,
                    secs: secs.min(3600) as u16,
                    scroll: scroll.min(100) as u8,
                    vitals: match e.p.as_deref() {
                        Some(&[Some(lcp), Some(inp), Some(cls)]) if lcp > 0.0 => {
                            Some([lcp, inp, cls].map(|v| v.clamp(0.0, 600_000.0) as u32))
                        }
                        _ => None,
                    },
                });
            }
            continue;
        }
        if bot.is_none() && kind == "leave" {
            state.presence.gone(&site.id, &visitor_id);
        } else if bot.is_none() {
            state.presence.seen(&site.id, &visitor_id);
        }
        if kind == "ping" {
            continue;
        }
        let (session_id, back) = if bot.is_some() {
            (String::new(), false)
        } else if matches!(kind, "exit" | "leave") {
            // Exits only extend a live session; a late one never starts a new visit.
            match state
                .sessions
                .active(&site.id, &visitor_id, now, kind == "leave")
            {
                Some(id) => (id, false),
                None => continue,
            }
        } else {
            let load = kind == "pageview" && e.k.is_some();
            let arrival = Arrival {
                outside: load && !same_site,
                reload: e.k.as_deref() == Some("reload"),
                back_forward: e.k.as_deref() == Some("back_forward"),
                page: (kind == "pageview").then(|| path.clone()),
                keep,
                utm: (kind == "pageview")
                    .then(|| {
                        ["utm_source", "utm_medium", "utm_campaign"]
                            .map(|k| utm(k).unwrap_or_default())
                            .join("|")
                    })
                    .filter(|u| u != "||"),
                threshold: Duration::minutes(site.return_minutes),
            };
            state
                .sessions
                .session_for(&site.id, &visitor_id, now, &arrival)
        };

        let event = Event {
            site_id: site.id.clone(),
            ts: now,
            visitor_id,
            session_id,
            kind: kind.to_string(),
            name,
            path,
            referrer_host,
            utm_source,
            utm_medium,
            utm_campaign: utm("utm_campaign"),
            utm_content: utm("utm_content"),
            utm_term: utm("utm_term"),
            channel: channel.as_str().to_string(),
            country: country
                .clone()
                .or_else(|| e.z.as_deref().and_then(zone_country)),
            region: region.clone(),
            city: city.clone(),
            device: device(e.w, os).to_string(),
            browser: browser.to_string(),
            os: os.to_string(),
            host: Some(page_host.to_ascii_lowercase()),
            language: language(e.l.as_deref().unwrap_or(&accept_language), site.cookieless),
            direct: (channel == crate::channel::Channel::Direct).then(|| {
                let shared = ["fbclid", "igshid", "ttclid", "twclid", "li_fat_id", "si"]
                    .iter()
                    .any(|k| query.contains_key(*k));
                direct_kind(user_agent, keep, shared).to_string()
            }),
        };
        if let Some(reason) = bot {
            bots.push((event, reason));
            continue;
        }
        if let Some(at) = pin {
            state.pins.set(&site.id, &event.visitor_id, at);
        }
        if site.sample_data {
            let (state, site) = (state.clone(), site.clone());
            tokio::spawn(async move { crate::sample::clear(&state, &site).await });
        }
        if back {
            // A "Came back" row just before the page the visitor returned to.
            events.push(Event {
                ts: now - Duration::milliseconds(1),
                kind: "back".into(),
                name: None,
                ..event.clone()
            });
        }
        events.push(event);
    }

    if !events.is_empty() || !bots.is_empty() || !reads.is_empty() || !errors.is_empty() {
        let Ok(permit) = state.writes.clone().try_acquire_owned() else {
            state.metrics.ingest_busy.fetch_add(1, Relaxed);
            return busy();
        };
        let store = state.events.clone();
        let stored = events.len() as u64;
        let result = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            store.insert_bots(&bots)?;
            store.insert_reads(&reads)?;
            store.insert_errors(&errors)?;
            if events.is_empty() {
                return Ok(());
            }
            store.insert_events(&events)
        })
        .await;
        if !matches!(result, Ok(Ok(()))) {
            state.metrics.ingest_failures.fetch_add(1, Relaxed);
            tracing::error!(?result, "failed to store events");
            return (StatusCode::SERVICE_UNAVAILABLE, "try again").into_response();
        }
        state.metrics.events_stored.fetch_add(stored, Relaxed);
    }
    accepted()
}

/// Too many writes in flight: the tracker drops the event instead of queueing it.
fn busy() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [
            (header::RETRY_AFTER, "1"),
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
        ],
        "busy",
    )
        .into_response()
}

fn accepted() -> Response {
    (
        StatusCode::ACCEPTED,
        [(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")],
        "",
    )
        .into_response()
}

/// Stores the given ID in the first-party cookie on the registrable domain, as the script does.
const CONSENT_JS: &str = r#"var v="ID",d=document,L=location,c="virling_vid="+v,a=";path=/;SameSite=Lax;max-age=31536000"+(L.protocol=="https:"?";Secure":"");for(var p=L.hostname.split("."),i=p.length-1;i-->0&&(d.cookie=c+a+";domain="+p.slice(i).join("."),!d.cookie.includes(c)););i<0&&(d.cookie=c+a);"#;

/// The module behind virling("consent"): in consent mode it keeps the ID the visit is counted under, so the visit continues.
pub async fn command(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let mut js = String::new();
    if let Some(domain) = query.get("consent")
        && !is_bot(user_agent)
        && let Some(site) = state
            .sites
            .by_domain(&state.db, &domain.to_ascii_lowercase())
            .await
        && site.consent
    {
        let cf = via_cloudflare(peer.ip(), state.config.trust_proxy);
        let ip = client_ip(&headers, peer, state.config.trust_proxy, cf);
        js = CONSENT_JS.replace("ID", &state.salt.visitor_id(&site.id, ip, user_agent));
    }
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        js,
    )
        .into_response()
}

pub async fn preflight() -> Response {
    (
        StatusCode::NO_CONTENT,
        [
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            (header::ACCESS_CONTROL_ALLOW_METHODS, "POST"),
            (header::ACCESS_CONTROL_ALLOW_HEADERS, "content-type"),
            (header::ACCESS_CONTROL_MAX_AGE, "86400"),
        ],
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rounded_coordinates_and_rejects_bad_ones() {
        let mut h = HeaderMap::new();
        assert_eq!(coords(&h), None);
        h.insert("cf-iplatitude", "19.07598".parse().unwrap());
        h.insert("cf-iplongitude", "72.87766".parse().unwrap());
        assert_eq!(coords(&h), Some((19.08, 72.88)));
        h.insert("cf-iplatitude", "91".parse().unwrap());
        assert_eq!(coords(&h), None);
    }

    #[test]
    fn reads_region_and_city_from_proxy_headers() {
        let mut h = HeaderMap::new();
        assert_eq!(
            place(&h, &["cf-region", "x-vercel-ip-country-region"]),
            None
        );
        h.insert("x-vercel-ip-city", "S%C3%A3o%20Paulo".parse().unwrap());
        h.insert("cf-region", "Bavaria".parse().unwrap());
        assert_eq!(
            place(&h, &["cf-ipcity", "x-vercel-ip-city"]).as_deref(),
            Some("São Paulo")
        );
        assert_eq!(
            place(&h, &["cf-region", "x-vercel-ip-country-region"]).as_deref(),
            Some("Bavaria")
        );
    }

    #[test]
    fn trusts_cloudflare_headers_only_from_cloudflare() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert!(via_cloudflare(ip("162.158.12.1"), false));
        assert!(via_cloudflare(ip("::ffff:104.16.0.9"), false));
        assert!(via_cloudflare(ip("2606:4700:10::1"), false));
        assert!(!via_cloudflare(ip("203.0.113.7"), false));
        assert!(!via_cloudflare(ip("127.0.0.1"), false));
        assert!(via_cloudflare(ip("127.0.0.1"), true));
        assert!(via_cloudflare(ip("172.17.0.1"), true));
        assert!(!via_cloudflare(ip("203.0.113.7"), true));
        let mut h = HeaderMap::new();
        h.insert("cf-ipcountry", "de".parse().unwrap());
        h.insert("cf-connecting-ip", "198.51.100.4".parse().unwrap());
        h.insert("x-forwarded-for", "192.0.2.1".parse().unwrap());
        let peer = SocketAddr::from(([127, 0, 0, 1], 9));
        assert_eq!(country(&h, 0).as_deref(), Some("DE"));
        assert_eq!(country(&h, 1), None);
        assert_eq!(client_ip(&h, peer, true, true), ip("198.51.100.4"));
        assert_eq!(client_ip(&h, peer, true, false), ip("192.0.2.1"));
        assert_eq!(client_ip(&h, peer, false, false), ip("127.0.0.1"));
    }

    #[test]
    fn macs_have_desktop_screens() {
        let mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36";
        let ipad = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";
        let win = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36";
        assert!(impossible_mac(mac, Some(800), None));
        assert!(impossible_mac(mac, Some(800), Some(1.0)));
        assert!(!impossible_mac(mac, Some(960), Some(1.5)), "zoomed in");
        assert!(!impossible_mac(mac, Some(1440), None));
        assert!(!impossible_mac(mac, None, None));
        assert!(!impossible_mac(ipad, Some(820), Some(2.0)));
        assert!(!impossible_mac(ipad, Some(820), None));
        assert!(!impossible_mac(win, Some(800), None));
    }

    #[test]
    fn ignored_addresses_and_ranges_match() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let list = "203.0.113.7 198.51.100.0/24 2001:db8::/32";
        assert!(ip_ignored(list, ip("203.0.113.7")));
        assert!(!ip_ignored(list, ip("203.0.113.8")));
        assert!(ip_ignored(list, ip("198.51.100.200")));
        assert!(!ip_ignored(list, ip("198.51.101.1")));
        assert!(ip_ignored(list, ip("2001:db8:1::1")));
        assert!(!ip_ignored(list, ip("2001:db9::1")));
        assert!(!ip_ignored("", ip("203.0.113.7")));
        assert!(valid_ignore("10.0.0.0/8") && valid_ignore("::1"));
        assert!(!valid_ignore("10.0.0.0/33") && !valid_ignore("nope"));
    }

    #[test]
    fn time_zones_map_to_countries() {
        assert_eq!(zone_country("Europe/Berlin").as_deref(), Some("DE"));
        assert_eq!(zone_country("America/Sao_Paulo").as_deref(), Some("BR"));
        assert_eq!(zone_country("Asia/Kolkata").as_deref(), Some("IN"));
        assert_eq!(zone_country("Asia/Calcutta").as_deref(), Some("IN"));
        assert_eq!(zone_country("Europe/Kiev").as_deref(), Some("UA"));
        assert_eq!(zone_country("UTC"), None);
        assert_eq!(zone_country(""), None);
    }

    #[test]
    fn reads_the_operating_system() {
        let cases = [
            (
                "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X)",
                "iOS",
            ),
            ("Mozilla/5.0 (Linux; Android 14; Pixel 8)", "Android"),
            ("Mozilla/5.0 (Windows NT 10.0; Win64; x64)", "Windows"),
            ("Mozilla/5.0 (X11; CrOS x86_64 14541.0.0)", "ChromeOS"),
            ("Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0)", "macOS"),
            ("Mozilla/5.0 (X11; Linux x86_64)", "Linux"),
            ("curl/8", "Other"),
        ];
        for (ua, want) in cases {
            assert_eq!(os(ua), want, "{ua}");
        }
    }

    #[test]
    fn normalizes_browser_languages() {
        let cases = [
            ("en-US", false, Some("en-US")),
            ("en-us", false, Some("en-US")),
            ("de", false, Some("de")),
            ("zh-Hans-CN", false, Some("zh-CN")),
            ("pt_BR", false, Some("pt-BR")),
            ("es-419", false, Some("es")),
            ("en-GB", true, Some("en")),
            ("", false, None),
            ("*", false, None),
            ("english", false, None),
        ];
        for (tag, base, want) in cases {
            assert_eq!(language(tag, base).as_deref(), want, "{tag}");
        }
    }

    #[test]
    fn sessions_expire_after_idle() {
        let s = Sessions::default();
        let t = OffsetDateTime::now_utc();
        let a = Arrival::default();
        let (id, _) = s.session_for("site", "v1", t, &a);
        assert_eq!(
            id,
            s.session_for("site", "v1", t + Duration::minutes(29), &a).0
        );
        assert_ne!(
            id,
            s.session_for("site", "v1", t + Duration::minutes(60), &a).0
        );
    }

    #[test]
    fn returns_follow_the_threshold() {
        let s = Sessions::default();
        let t = OffsetDateTime::now_utc();
        let m = Duration::minutes;
        let load = |page: &str| Arrival {
            outside: true,
            page: Some(page.into()),
            threshold: m(5),
            ..Default::default()
        };
        let (a, _) = s.session_for("site", "v1", t, &load("/"));
        s.active("site", "v1", t + m(1), true);
        assert_eq!(
            s.session_for("site", "v1", t + m(3), &load("/")),
            (a.clone(), true)
        );
        s.active("site", "v1", t + m(4), true);
        let reload = Arrival {
            reload: true,
            ..load("/")
        };
        assert_eq!(s.session_for("site", "v1", t + m(12), &reload).0, a);
        s.active("site", "v1", t + m(13), true);
        let checkout = Arrival {
            keep: true,
            ..load("/welcome")
        };
        assert_eq!(s.session_for("site", "v1", t + m(23), &checkout).0, a);
        s.active("site", "v1", t + m(24), true);
        let other_page = Arrival {
            back_forward: true,
            ..load("/pricing")
        };
        assert_eq!(
            s.session_for("site", "v1", t + m(31), &other_page),
            (a.clone(), false)
        );
        s.active("site", "v1", t + m(32), true);
        let (b, back) = s.session_for("site", "v1", t + m(38), &load("/"));
        assert!(b != a && !back, "back after 6 minutes away is a new visit");
    }

    #[test]
    fn www_and_same_visit_domains_are_not_exits() {
        let exit = |url: &str| exit_link(url, "example.com", "app.example.net docs.example.org");
        assert_eq!(exit("https://example.com/pricing"), None);
        assert_eq!(exit("https://www.example.com/"), None);
        assert_eq!(exit("https://app.example.net/signup"), None);
        assert_eq!(exit("https://www.docs.example.org/a"), None);
        assert_eq!(
            exit("https://x.com/virling?a=1").as_deref(),
            Some("x.com/virling")
        );
        assert_eq!(
            exit("https://example.net/").as_deref(),
            Some("example.net/")
        );
    }

    #[test]
    fn subdomains_belong_to_site() {
        assert!(host_belongs("www.example.com", "example.com"));
        assert!(host_belongs("app.example.com", "example.com"));
        assert!(!host_belongs("example.com.evil.io", "example.com"));
        assert!(!host_belongs("notexample.com", "example.com"));
    }

    #[test]
    fn cookieless_ids_are_stable_within_a_day() {
        let salt = DailySalt::default();
        let ip: IpAddr = "203.0.113.7".parse().unwrap();
        assert_eq!(
            salt.visitor_id("s", ip, "ua"),
            salt.visitor_id("s", ip, "ua")
        );
        assert_ne!(
            salt.visitor_id("s", ip, "ua"),
            salt.visitor_id("s", ip, "other")
        );
    }
}
