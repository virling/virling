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

mod collect;
pub use collect::*;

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

#[cfg(test)]
mod tests;
