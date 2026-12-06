//! The collect endpoint and the tracker command and preflight responses.

use super::*;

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
